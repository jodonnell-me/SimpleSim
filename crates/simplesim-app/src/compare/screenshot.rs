//! `SIMPLESIM_COMPARE=1 simplesim --screenshot out.bmp [--run] file.ssim`: the Compare
//! view drawn off screen, with the same panes, bar, titles and colour bar as the window.
//!
//! * `--run` solves every study of the project first (otherwise every pane says "Run to
//!   compare").
//! * `SIMPLESIM_COMPARE=all` ticks the first four studies instead of the default ticks
//!   (the active study and the next one with results).
//! * `SIMPLESIM_PLOT`, `SIMPLESIM_FOS`, `SIMPLESIM_SPIN`, `SIMPLESIM_THICKNESS` and
//!   `SIMPLESIM_DEFORMED` work as for the single view.
//! * `SIMPLESIM_COMPARE_PROBE=x,y,z` reads the point (mm) in every pane, as a click would.

use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

use egui::{Rect, pos2, vec2};
use simplesim_core::run::RunControl;

use super::view::{BarModel, bar_ui, draw_lines, title_lines};
use super::{CompareState, MAX_PANES, PaneSettings, RUN_TO_COMPARE, layout, scale};
use crate::results::plots;
use crate::results::{ResultsStore, Spin, legend, probe};
use crate::screenshot::{
    HEIGHT, Image, Loaded, WIDTH, bmp_bytes, criterion_from_text, deformed_from_env, draw_overlay,
    headless_device, plot_from_text, render_image,
};
use crate::view3d::ColorMap;
use crate::view3d::widget::ViewInput;

/// Height of the bar in the picture (as in the window).
const BAR_HEIGHT: f32 = 34.0;
/// Height of the probe line in the picture.
const PROBE_LINE_HEIGHT: f32 = 26.0;

/// Reads `x,y,z` (mm).
pub fn point_from_text(text: &str) -> Result<[f64; 3], String> {
    let bad = || format!("'{text}' is not a point. Use x,y,z in mm, for example 10,0,25.");
    let parts: Vec<f64> = text
        .split(',')
        .map(|p| p.trim().parse::<f64>())
        .collect::<Result<_, _>>()
        .map_err(|_| bad())?;
    match parts.as_slice() {
        [x, y, z] => Ok([*x, *y, *z]),
        _ => Err(bad()),
    }
}

/// Makes the Compare picture of `loaded` and writes it to `out` (`mode` is the value of
/// `SIMPLESIM_COMPARE`).
pub(crate) fn run(out: &Path, loaded: Loaded, solve: bool, mode: &str) -> Result<(), String> {
    let doc = loaded.doc;
    let project = doc.project();
    if !super::can_compare(project) {
        return Err("Compare needs a project with at least two studies.".into());
    }
    let mut store = ResultsStore::new();
    if solve {
        for study in &project.studies {
            let control = RunControl::new();
            let started = Instant::now();
            let results = crate::run::solve_study(project, study.id, &control)
                .map_err(|e| format!("Study '{}' did not run. {e}", study.name))?;
            store.insert(study.id, Arc::new(results), started.elapsed());
        }
    }
    let env = |name: &str| std::env::var(name).ok();
    let plot = plot_from_text(env("SIMPLESIM_PLOT").as_deref())?;
    let criterion = criterion_from_text(env("SIMPLESIM_FOS").as_deref())?;
    let spin = match env("SIMPLESIM_SPIN") {
        None => Spin::Off,
        Some(text) => Spin::from_text(&text)
            .ok_or_else(|| format!("'{text}' is not a spin. Use full, wedge or off."))?,
    };
    let settings = PaneSettings {
        criterion,
        color_map: ColorMap::Viridis,
        spin,
        show_thickness: deformed_from_env(env("SIMPLESIM_THICKNESS").as_deref()),
        show_deformed: deformed_from_env(env("SIMPLESIM_DEFORMED").as_deref()),
        ..PaneSettings::default()
    };

    let mut compare = CompareState::default();
    let active = doc.active_study().map(|s| s.id);
    compare.enter(
        project,
        &store,
        active,
        (plot, criterion),
        crate::view3d::Camera::default(),
    );
    if mode.trim().eq_ignore_ascii_case("all") {
        let first: Vec<_> = project
            .studies
            .iter()
            .take(MAX_PANES)
            .map(|s| s.id)
            .collect();
        for study in project.studies.iter().map(|s| s.id) {
            if compare.ticked().contains(&study) != first.contains(&study) {
                compare.toggle(project, study);
            }
        }
        // Unticking first could have been refused at two: tick, then untick again.
        for study in project.studies.iter().map(|s| s.id) {
            if compare.ticked().contains(&study) != first.contains(&study) {
                compare.toggle(project, study);
            }
        }
    }
    if compare.plot() != plot {
        return Err(format!(
            "{} cannot be shown for every compared study.",
            plot.label()
        ));
    }
    compare.sync(project, &store, &settings);
    if let Some(text) = env("SIMPLESIM_COMPARE_PROBE") {
        compare.probe_point(point_from_text(&text)?);
    }

    let screen = Rect::from_min_size(pos2(0.0, 0.0), vec2(WIDTH as f32, HEIGHT as f32));
    let bottom = if compare.probe().is_some() {
        PROBE_LINE_HEIGHT
    } else {
        0.0
    };
    let under_bar = Rect::from_min_max(
        pos2(0.0, BAR_HEIGHT),
        pos2(screen.right(), screen.bottom() - bottom),
    );
    let (panes_area, legend_area) = layout::split_legend(under_bar);
    let rects = layout::pane_rects(panes_area, compare.panes.len());
    let aspects: Vec<f32> = rects.iter().map(super::view::aspect_of).collect();
    compare.fit_cameras(&aspects);
    compare.place_cameras();

    // The panes, each drawn by the 3D view's renderer at its own size, laid side by side.
    let (device, queue) = headless_device()?;
    let mut image = Image {
        width: WIDTH,
        height: HEIGHT,
        rgba: [200u8, 200, 205, 255].repeat((WIDTH * HEIGHT) as usize),
    };
    let input = ViewInput {
        part: None,
        symbols: &[],
        dark: false,
        message: None,
    };
    for (pane, rect) in compare.panes.iter_mut().zip(&rects) {
        let size = [rect.width().round() as u32, rect.height().round() as u32];
        let picture = render_image(&mut pane.view, &input, &device, &queue, size)?;
        paste(
            &mut image,
            &picture,
            rect.left().round() as u32,
            rect.top().round() as u32,
        );
    }

    let model = BarModel {
        heading: None,
        studies: project
            .studies
            .iter()
            .map(|s| (s.id, s.name.clone(), compare.ticked().contains(&s.id)))
            .collect(),
        plot: compare.plot(),
        plots: compare.plots(project, &store, criterion),
        scale: compare
            .shared_range
            .map(|r| scale::scale_text(compare.plot(), r)),
        note: None,
        show_deformed: settings.show_deformed,
        dark: false,
    };
    draw_overlay(&mut image, &device, &queue, |ui, _| {
        bar_ui(
            ui,
            Rect::from_min_size(pos2(0.0, 0.0), vec2(WIDTH as f32, BAR_HEIGHT)),
            &model,
        );
        let painter = ui.painter().clone();
        painter.rect_filled(legend_area, 0.0, ui.visuals().panel_fill);
        for (index, rect) in rects.iter().enumerate() {
            draw_lines(
                &painter,
                rect.left_top() + vec2(10.0, 8.0),
                &title_lines(project, &compare, index),
                false,
            );
            if let Some(pane) = compare.panes.get(index) {
                if pane.results.is_none() {
                    painter.text(
                        rect.center(),
                        egui::Align2::CENTER_CENTER,
                        RUN_TO_COMPARE,
                        egui::FontId::proportional(16.0),
                        egui::Color32::from_gray(80),
                    );
                }
                if let Some((point, text)) = compare.probe_marker(index) {
                    let marker = probe::Probe {
                        node: 0,
                        point,
                        text,
                    };
                    probe::draw(
                        &painter.with_clip_rect(*rect),
                        *rect,
                        &pane.view,
                        &marker,
                        false,
                    );
                }
            }
        }
        if let Some(range) = compare.shared_range {
            let deform = settings
                .show_deformed
                .then(|| plots::deform_label(compare.deform_scale));
            legend::draw(
                &painter,
                legend_area,
                compare.plot(),
                &plots::legend_title(compare.plot(), criterion),
                range,
                ColorMap::Viridis,
                false,
                deform.as_deref(),
            );
        }
        if let Some(line) = compare.probe_line() {
            let strip = Rect::from_min_max(pos2(0.0, panes_area.bottom()), screen.max);
            painter.rect_filled(strip, 0.0, ui.visuals().panel_fill);
            painter.text(
                strip.left_center() + vec2(10.0, 0.0),
                egui::Align2::LEFT_CENTER,
                format!("Probe  {line}"),
                egui::FontId::proportional(14.0),
                ui.visuals().strong_text_color(),
            );
        }
    })?;
    std::fs::write(out, bmp_bytes(&image))
        .map_err(|e| format!("Could not write '{}': {e}", out.display()))
}

/// Copies `picture` into `image` with its top left corner at (x, y), cutting off what does
/// not fit.
pub fn paste(image: &mut Image, picture: &Image, x: u32, y: u32) {
    for row in 0..picture.height {
        let ty = y + row;
        if ty >= image.height {
            break;
        }
        let width = picture.width.min(image.width.saturating_sub(x)) as usize;
        let src = (row * picture.width) as usize * 4;
        let dst = ((ty * image.width + x) as usize) * 4;
        if let (Some(from), Some(to)) = (
            picture.rgba.get(src..src + width * 4),
            image.rgba.get_mut(dst..dst + width * 4),
        ) {
            to.copy_from_slice(from);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_probe_point_is_read_as_three_numbers() {
        assert_eq!(point_from_text("10, 0,25.5"), Ok([10.0, 0.0, 25.5]));
        assert!(point_from_text("10,0").is_err());
        assert!(point_from_text("a,b,c").is_err());
    }

    #[test]
    fn a_picture_is_pasted_where_asked_and_clipped() {
        let mut image = Image {
            width: 4,
            height: 3,
            rgba: vec![0; 48],
        };
        let picture = Image {
            width: 2,
            height: 2,
            rgba: vec![9; 16],
        };
        paste(&mut image, &picture, 3, 2);
        assert_eq!(image.pixel(3, 2), [9; 4]);
        assert_eq!(image.pixel(2, 2), [0; 4]);
        assert_eq!(image.pixel(3, 1), [0; 4]);
    }
}

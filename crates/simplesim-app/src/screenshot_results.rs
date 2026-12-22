//! The `SIMPLESIM_RESULTS_TAB` screenshot hook: `SIMPLESIM_RESULTS_TAB=1 simplesim
//! --screenshot out.bmp --run file.ssim` draws the 3D view of the results with the Results
//! tab at the right, both drawn by the same code as the window. `SIMPLESIM_PLOT` picks the
//! plot (for example `strain` or `e1`).
//!
//! Words, joined with commas:
//! * `1`: the tab as it is.
//! * `reaction=N`: as if the Nth row of the Reactions table (from 1) was clicked.
//! * `hot=N`: as if the Nth Hot spots row was clicked (pin and turn).
//! * `more`: Hot spots with 10 rows (the "More" button pressed once).
//! * `negative`: Hot spots list the most negative values (the choice above the list).
//! * `keep=N`: the N hottest spots kept as picked points.
//! * `moments`: the Reactions table with its moment columns.
//! * `hint`: as if the pointer was on the error estimate hint (its faces tinted in the view).
//! * `behind`: the camera turned half way round the vertical axis (to see the far side).
//! * `below`: the camera under the part, looking up (to see the underside).
//! * `open`: every folded section of the tab opened.
//! * `advanced`: Advanced mode (the picture is Simple mode otherwise).
//! * `convergence`: the Convergence group open (adaptive meshing, Advanced mode).
//! * `window`: the larger Convergence window over the view.
//! * `scroll=N`: the tab scrolled down by N pixels (to show its lower sections).

use std::path::Path;
use std::sync::Arc;

use egui::{Color32, Frame, UiBuilder};

use crate::screenshot::{self, HEIGHT, Image, Loaded, WIDTH};
use crate::view3d::widget::ViewInput;
use crate::view3d::{ColorMap, PartDisplay};

/// Width of the Results tab in the picture (pixels).
const TAB_WIDTH: u32 = 420;

/// What `SIMPLESIM_RESULTS_TAB` asks for.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Spec {
    /// Click this Reactions row (from 1).
    pub reaction: Option<usize>,
    /// Click this Hot spots row (from 1).
    pub hot: Option<usize>,
    /// Press "More" once.
    pub more: bool,
    /// Keep this many hot spots as picked points.
    pub keep: usize,
    /// List the most negative values in Hot spots.
    pub negative: bool,
    /// Show the moment columns.
    pub moments: bool,
    /// Scroll the tab down by this many pixels.
    pub scroll: f32,
    /// Draw in Advanced mode.
    pub advanced: bool,
    /// Open the Convergence group.
    pub convergence: bool,
    /// Draw the larger Convergence window.
    pub window: bool,
    /// Open the folded sections.
    pub open: bool,
    /// Tint the faces of the error estimate hint, as if the pointer was on it.
    pub hint: bool,
    /// Look at the part from the opposite side.
    pub behind: bool,
    /// Look at the part from underneath.
    pub below: bool,
    /// Also draw the work tree, the axis triad beside it and the ◀ ▶ plot buttons.
    pub buttons: bool,
}

/// Reads the hook text.
pub fn parse(text: &str) -> Result<Spec, String> {
    let mut spec = Spec::default();
    let number = |w: &str, v: &str| {
        v.parse::<usize>()
            .ok()
            .filter(|n| *n >= 1)
            .ok_or_else(|| format!("'{v}' in '{w}' is not a row number. Use 1 or more."))
    };
    for word in text.split(',').map(str::trim).filter(|w| !w.is_empty()) {
        if word == "1" {
            continue;
        } else if word == "more" {
            spec.more = true;
        } else if word == "negative" {
            spec.negative = true;
        } else if word == "below" {
            spec.below = true;
        } else if word == "behind" {
            spec.behind = true;
        } else if word == "hint" {
            spec.hint = true;
        } else if word == "open" {
            spec.open = true;
        } else if word == "buttons" {
            spec.buttons = true;
        } else if word == "convergence" {
            spec.convergence = true;
        } else if word == "window" {
            spec.window = true;
        } else if word == "advanced" {
            spec.advanced = true;
        } else if word == "moments" {
            spec.moments = true;
        } else if let Some(v) = word.strip_prefix("reaction=") {
            spec.reaction = Some(number(word, v)?);
        } else if let Some(v) = word.strip_prefix("hot=") {
            spec.hot = Some(number(word, v)?);
        } else if let Some(v) = word.strip_prefix("scroll=") {
            spec.scroll = v
                .parse::<f32>()
                .map_err(|_| format!("'{v}' in '{word}' is not a number of pixels."))?;
        } else if let Some(v) = word.strip_prefix("keep=") {
            spec.keep = number(word, v)?;
        } else {
            return Err(format!(
                "'{word}' is not understood. Use 1, reaction=N, hot=N, more, negative, keep=N, moments, advanced, convergence, window, buttons, hint, behind, below, open or scroll=N."
            ));
        }
    }
    Ok(spec)
}

/// Makes the picture and writes it to `out`. Needs `--run`.
pub(crate) fn run(out: &Path, loaded: Loaded, text: &str, solve: bool) -> Result<(), String> {
    if !solve {
        return Err("SIMPLESIM_RESULTS_TAB needs --run, so there are results to show.".into());
    }
    let spec = parse(text)?;
    let mut app = crate::app::SimpleSimApp::with_settings(crate::settings::UiSettings::default());
    if spec.advanced {
        app.settings.mode = crate::settings::UiMode::Advanced;
    }
    app.doc = loaded.doc;
    let study = app
        .doc
        .active_study()
        .ok_or("The project has no study.")?
        .id;
    let control = simplesim_core::run::RunControl::new();
    let results =
        crate::run::solve_study(app.doc.project(), study, &control).map_err(|e| e.to_string())?;
    let plot = screenshot::plot_from_text(std::env::var("SIMPLESIM_PLOT").ok().as_deref())?;
    app.results.set_results(results, &mut app.view);
    app.results.select(plot);
    app.view.show_deformed =
        screenshot::deformed_from_env(std::env::var("SIMPLESIM_DEFORMED").ok().as_deref());
    app.results
        .sync(app.doc.project(), &mut app.view, ColorMap::Viridis, false);
    app.results.reactions_mut().show_moments = spec.moments;
    if spec.negative {
        app.results.hot_mut().chosen = Some(simplesim_core::hot_spots::Extreme::Smallest);
    }
    if spec.more {
        app.results.hot_mut().more();
    }
    app.results.refresh_hot_spots();
    // Pre-compute the hint, then keep its faces tinted for the picture.
    let _ = app.results.refine_hint();

    let display = loaded
        .part
        .as_ref()
        .map(|(_, m)| PartDisplay::new(Arc::clone(m)));
    let part = loaded
        .part
        .as_ref()
        .zip(display.as_ref())
        .map(|((id, _), d)| (*id, d));
    let input = ViewInput {
        part,
        symbols: &[],
        dark: false,
        message: part.is_none().then(|| ("No part yet.".to_string(), false)),
    };
    let (device, queue) = screenshot::headless_device()?;
    let view_size = [WIDTH - TAB_WIDTH, HEIGHT];
    // Fit the camera to the part now (the render would do it), so the clicks below move
    // the fitted camera and the render keeps their view.
    let aspect = view_size[0] as f32 / view_size[1] as f32;
    if let Some(d) = &display {
        app.view.camera.fit(d.center, d.radius, aspect);
        app.view.fit_done();
    }
    if spec.below {
        app.view.request_view(glam::Vec3::NEG_Z, glam::Vec3::Y);
    }
    if spec.behind {
        let turned = glam::Quat::from_rotation_z(std::f32::consts::PI) * app.view.camera.rot;
        app.view.request_view(turned * glam::Vec3::Z, glam::Vec3::Z);
    }
    if let Some(n) = spec.reaction
        && let Some(row) = reactions_row(&app, n)
    {
        crate::layout::results_extra::focus_row(&mut app, &row, 0.0);
    }
    let kept: Vec<[f64; 3]> = app
        .results
        .hot_rows()
        .map(|rows| rows.iter().take(spec.keep).map(|r| r.spot.point).collect())
        .unwrap_or_default();
    for point in kept {
        app.results.keep_point(point);
    }
    if let Some(n) = spec.hot {
        crate::layout::results_extra::pin_and_turn(&mut app, n);
    }
    let left = screenshot::render_image(&mut app.view, &input, &device, &queue, view_size)?;
    let mut image = Image {
        width: WIDTH,
        height: HEIGHT,
        rgba: vec![245; (WIDTH * HEIGHT * 4) as usize],
    };
    for y in 0..HEIGHT as usize {
        let from = y * view_size[0] as usize * 4;
        let to = y * WIDTH as usize * 4;
        let n = view_size[0] as usize * 4;
        image.rgba[to..to + n].copy_from_slice(&left.rgba[from..from + n]);
    }
    let mut first_pass = true;
    screenshot::draw_overlay(&mut image, &device, &queue, |ui, screen| {
        let view_rect = egui::Rect::from_min_max(
            screen.min,
            egui::pos2(screen.max.x - TAB_WIDTH as f32, screen.max.y),
        );
        if spec.hint {
            app.results.show_hint_faces(ui.ctx().cumulative_frame_nr());
        }
        crate::results::draw_overlays(&mut app, ui, view_rect);
        if spec.window {
            // A new egui window is hidden on its first pass: ask for a second one.
            ui.ctx().all_styles_mut(|s| s.animation_time = 0.0);
            if std::mem::take(&mut first_pass) {
                ui.ctx().request_discard("size the window");
            }
            app.convergence.window = true;
            crate::convergence::window(&mut app, ui.ctx());
        }
        if spec.buttons {
            // A new egui area is hidden on its first pass: ask for a second one.
            ui.ctx().all_styles_mut(|s| s.animation_time = 0.0);
            if std::mem::take(&mut first_pass) {
                ui.ctx().request_discard("size the tree");
            }
            let anchor = view_rect.min + egui::vec2(8.0, 48.0);
            crate::layout::work_tree::overlay(&mut app, ui.ctx(), anchor);
            crate::results::plot_buttons::show(&mut app, ui, view_rect);
            app.view.triad_inset = crate::layout::work_tree::right_inset(&app);
            crate::view3d::widget::draw_triad(&ui.painter_at(view_rect), view_rect, &app.view);
        }
        let rect = egui::Rect::from_min_max(
            egui::pos2(screen.max.x - TAB_WIDTH as f32, screen.min.y),
            screen.max,
        );
        ui.scope_builder(UiBuilder::new().max_rect(rect), |ui| {
            Frame::NONE
                .fill(Color32::from_gray(245))
                .inner_margin(8)
                .show(ui, |ui| {
                    ui.set_min_size(rect.size() - egui::vec2(16.0, 16.0));
                    egui::ScrollArea::vertical()
                        .id_salt("results_tab_scroll")
                        .vertical_scroll_offset(spec.scroll)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            if spec.open {
                                crate::layout::results_extra::open_all_sections(ui.ctx());
                            }
                            if spec.convergence {
                                crate::convergence::open_group(ui.ctx());
                            }
                            crate::layout::results_tab::show(&mut app, ui)
                        });
                });
        });
    })?;
    std::fs::write(out, screenshot::bmp_bytes(&image))
        .map_err(|e| format!("Could not write '{}': {e}", out.display()))
}

/// The Nth (from 1) row of the Reactions table.
fn reactions_row(
    app: &crate::app::SimpleSimApp,
    n: usize,
) -> Option<crate::results::reactions::Row> {
    let results = app.results.results()?;
    crate::results::reactions::table(results)
        .rows
        .into_iter()
        .nth(n.checked_sub(1)?)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn the_hook_text_is_read() {
        assert_eq!(parse("1").unwrap(), Spec::default());
        let s = parse("reaction=2, hot=3,more,keep=4,moments").unwrap();
        assert_eq!(s.reaction, Some(2));
        assert_eq!(s.hot, Some(3));
        assert!(s.more && s.moments);
        assert_eq!(parse("scroll=300").unwrap().scroll, 300.0);
        assert_eq!(s.keep, 4);
        assert!(parse("advanced,hint").unwrap().hint);
        assert!(parse("hot=0").unwrap_err().contains("'0'"));
        assert!(parse("jump").unwrap_err().contains("'jump'"));
    }
}

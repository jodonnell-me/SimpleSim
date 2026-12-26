//! Compare in the window: the bar above the panes (tick boxes, Plot ▾, the shared scale),
//! the panes themselves, the one colour bar and the probe line under the panes.

use egui::{
    Align2, Button, Color32, ComboBox, Context, FontId, Key, Modifiers, Painter, Rect, RichText,
    Stroke, Ui, UiBuilder, pos2, vec2,
};
use egui_phosphor::regular as icons;
use simplesim_core::{Dimension, StudyId};

use super::camera::same;
use super::{PaneSettings, RUN_TO_COMPARE, can_compare, layout, scale};
use crate::app::SimpleSimApp;
use crate::results::plots::Plot;
use crate::results::{legend, plots, probe};
use crate::view3d::ViewEvent;
use crate::view3d::widget::{self, ViewInput};

/// Height of the bar above the panes (points).
const BAR_HEIGHT: f32 = 34.0;
/// Height of the probe line under the panes (points).
const PROBE_LINE_HEIGHT: f32 = 26.0;

/// The Compare button (toolbar, shortcut box): opens Compare, or leaves it. With only one
/// study it says why it cannot open.
pub fn toggle(app: &mut SimpleSimApp) {
    if app.compare.is_on() {
        app.compare.leave();
        app.status_note = "Left Compare".into();
        return;
    }
    if !can_compare(app.doc.project()) {
        app.status_note = format!("Compare: {}", super::NEEDS_TWO.to_lowercase());
        return;
    }
    let start = if app.view.flat {
        crate::view3d::Camera::default()
    } else {
        app.view.camera
    };
    let active = app.doc.active_study().map(|s| s.id);
    app.compare.enter(
        app.doc.project(),
        &app.store,
        active,
        (app.results.plots().current(), app.results.criterion()),
        start,
    );
    app.status_note = "Comparing studies side by side".into();
}

/// Esc leaves Compare. F and the standard views reach every pane through the binding
/// table (`crate::keys::dispatch`), so each pane does not act on its own.
pub fn handle_keys(app: &mut SimpleSimApp, ctx: &Context) {
    if !app.compare.is_on() || ctx.egui_wants_keyboard_input() {
        return;
    }
    if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
        toggle(app);
    }
}

/// The shared view settings, as the single view has them now.
pub fn pane_settings(app: &SimpleSimApp) -> PaneSettings {
    PaneSettings {
        criterion: app.results.criterion(),
        color_map: app.settings.color_map,
        spin: app.results.spin(),
        show_thickness: app.results.show_thickness(),
        show_deformed: app.view.show_deformed,
        true_scale: app.view.deform_scale == 1.0,
        scale: Some(app.view.deform_scale),
        animate: app.view.animate.then_some(app.view.animation_phase),
        style: app.settings.display_style,
        section: app.view.section_plane(),
        side: app.results.effective_side(),
    }
}

/// "3D", "2D plane stress", "2D plane strain" or "2D axisymmetric".
pub fn kind_label(dimension: Dimension) -> &'static str {
    match dimension {
        Dimension::Solid3d => "3D",
        Dimension::PlaneStress { .. } => "2D plane stress",
        Dimension::PlaneStrain => "2D plane strain",
        Dimension::Axisymmetric => "2D axisymmetric",
    }
}

/// Draws Compare in the 3D view's place. Leaves Compare when a set-up editor or the
/// Measure tool opens (they pick on the single view) or the project has one study left.
pub fn show(app: &mut SimpleSimApp, ui: &mut Ui, area: Rect) {
    crate::fine::side::drop_if_stale(app);
    if !app.compare.is_on() {
        // The single view is drawn again from the next frame.
        ui.ctx().request_repaint();
        return;
    }
    let design = app.compare.design_runs().is_some();
    if crate::editors::is_open(app)
        || app.measure.open
        || (!design && !can_compare(app.doc.project()))
    {
        app.compare.leave();
        return;
    }
    let settings = pane_settings(app);
    app.compare.sync(app.doc.project(), &app.store, &settings);

    let bar = Rect::from_min_size(area.min, vec2(area.width(), BAR_HEIGHT));
    let bottom = if app.compare.probe().is_some() {
        PROBE_LINE_HEIGHT
    } else {
        0.0
    };
    let under_bar = Rect::from_min_max(
        pos2(area.left(), bar.bottom()),
        pos2(area.right(), area.bottom() - bottom),
    );
    // The one colour bar has its own strip on the right, so it covers no pane.
    let (panes_area, legend_area) = layout::split_legend(under_bar);
    ui.painter()
        .rect_filled(legend_area, 0.0, ui.visuals().panel_fill);
    draw_bar(app, ui, bar);

    let rects = layout::pane_rects(panes_area, app.compare.panes.len());
    fit_if_needed(app, ui, &rects);
    draw_panes(app, ui, &rects);

    let painter = ui.painter_at(area);
    let dark = app.settings.dark;
    if app.compare.shared_range.is_some() {
        crate::results::plot_buttons::show(app, ui, legend_area);
    }
    if let Some(range) = app.compare.shared_range {
        let plot = app.compare.plot();
        let deform = app
            .compare
            .panes
            .iter()
            .any(|p| p.view.shows_deformation())
            .then(|| plots::deform_label(app.compare.deform_scale));
        legend::draw(
            &painter,
            legend::bar_area(legend_area),
            plot,
            &app.compare.legend_title(settings.criterion),
            range,
            settings.color_map,
            dark,
            deform.as_deref(),
        );
    }
    if let Some(line) = app.compare.probe_line() {
        let strip = Rect::from_min_max(pos2(area.left(), panes_area.bottom()), area.max);
        painter.rect_filled(strip, 0.0, ui.visuals().panel_fill);
        painter.text(
            strip.left_center() + vec2(10.0, 0.0),
            Align2::LEFT_CENTER,
            format!("Probe  {line}"),
            FontId::proportional(14.0),
            ui.visuals().strong_text_color(),
        );
    }
    if settings.animate.is_some() {
        ui.ctx().request_repaint();
    }
}

/// What the bar above the panes shows.
#[derive(Debug, Clone)]
pub struct BarModel {
    /// Every study: id, name, ticked.
    pub studies: Vec<(StudyId, String, bool)>,
    /// What is compared, when it is not studies to tick (a fine model).
    pub heading: Option<String>,
    /// The shown plot.
    pub plot: Plot,
    /// The plots every ticked study can show.
    pub plots: Vec<Plot>,
    /// "Shared scale: 0 – 210 MPa", once a pane has results.
    pub scale: Option<String>,
    /// A refused tick, in plain English.
    pub note: Option<String>,
    /// Deformed shape on.
    pub show_deformed: bool,
    /// Dark mode.
    pub dark: bool,
}

/// What was clicked in the bar.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct BarClicks {
    /// A tick box was clicked.
    pub toggle: Option<StudyId>,
    /// Another plot was chosen.
    pub plot: Option<Plot>,
    /// Leave was clicked.
    pub leave: bool,
    /// The deformed-shape switch was clicked.
    pub deformed: bool,
    /// Fit was clicked.
    pub fit: bool,
}

/// The bar's model for the app as it is now.
pub(crate) fn bar_model(app: &SimpleSimApp) -> BarModel {
    let project = app.doc.project();
    let compare = &app.compare;
    BarModel {
        heading: compare.fine_pair().map(|f| f.name.clone()),
        studies: match compare.design_runs() {
            _ if compare.fine_pair().is_some() => Vec::new(),
            Some(runs) => runs.iter().map(|r| (r.id, r.label.clone(), true)).collect(),
            None => project
                .studies
                .iter()
                .map(|s| (s.id, s.name.clone(), compare.ticked().contains(&s.id)))
                .collect(),
        },
        plot: compare.plot(),
        plots: crate::simple_mode::visible_plots(
            app.settings.mode,
            &compare.plots(project, &app.store, app.results.criterion()),
        ),
        scale: compare
            .shared_range
            .map(|r| scale::scale_text(compare.plot(), r)),
        note: compare.note.clone(),
        show_deformed: app.view.show_deformed,
        dark: app.settings.dark,
    }
}

/// Draws the bar into `bar`: "Compare", a tick box per study, Plot ▾, the shared scale and
/// a refusal note; on the right Leave, the deformed-shape switch and Fit. Shared by the
/// window and the screenshot.
pub fn bar_ui(ui: &mut Ui, bar: Rect, model: &BarModel) -> BarClicks {
    let mut clicks = BarClicks::default();
    ui.painter().rect_filled(bar, 0.0, ui.visuals().panel_fill);
    ui.scope_builder(
        UiBuilder::new().max_rect(bar.shrink2(vec2(8.0, 4.0))),
        |ui| {
            ui.horizontal_centered(|ui| {
                ui.label(RichText::new(format!("{} Compare", icons::SIDEBAR)).strong());
                if let Some(heading) = &model.heading {
                    ui.label(heading.as_str());
                }
                for (id, name, ticked) in &model.studies {
                    let mut on = *ticked;
                    if ui.checkbox(&mut on, name.as_str()).changed() {
                        clicks.toggle = Some(*id);
                    }
                }
                ui.separator();
                let mut chosen = model.plot;
                let combo = ComboBox::from_id_salt("compare_plot")
                    .selected_text(chosen.label())
                    .show_ui(ui, |ui| {
                        for plot in &model.plots {
                            ui.selectable_value(&mut chosen, *plot, plot.label());
                        }
                    })
                    .response;
                crate::ui_help::meta(ui, combo, crate::ui_help::more::ids::COMPARE_PLOT);
                if chosen != model.plot {
                    clicks.plot = Some(chosen);
                }
                if let Some(text) = &model.scale {
                    ui.separator();
                    let scale = ui.label(RichText::new(text).strong());
                    crate::ui_help::meta(ui, scale, crate::ui_help::more::ids::COMPARE_SCALE);
                }
                if let Some(note) = &model.note {
                    ui.label(RichText::new(note).color(crate::layout::attention_color(model.dark)));
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    use crate::ui_help::{meta, more::ids};
                    let leave = ui.button(format!("{} Leave", icons::X));
                    clicks.leave = meta(ui, leave, ids::COMPARE_LEAVE).clicked();
                    let deformed = ui.add(
                        Button::new(RichText::new(icons::CUBE_TRANSPARENT).size(14.0))
                            .selected(model.show_deformed),
                    );
                    clicks.deformed = meta(ui, deformed, ids::COMPARE_DEFORMED).clicked();
                    let fit = ui.add(Button::new(
                        RichText::new(icons::ARROWS_OUT_SIMPLE).size(14.0),
                    ));
                    clicks.fit = meta(ui, fit, ids::COMPARE_FIT).clicked();
                });
            });
        },
    );
    clicks
}

/// The bar in the window, and what its clicks do.
fn draw_bar(app: &mut SimpleSimApp, ui: &mut Ui, bar: Rect) {
    let model = bar_model(app);
    let clicks = bar_ui(ui, bar, &model);
    if let Some(study) = clicks.toggle {
        app.compare.toggle(app.doc.project(), study);
    }
    if let Some(plot) = clicks.plot {
        app.compare.set_plot(plot);
    }
    if clicks.deformed {
        app.view.show_deformed = !app.view.show_deformed;
    }
    if clicks.fit {
        app.compare.glide_to_fit();
    }
    if clicks.leave {
        toggle(app);
    }
}

/// Fits the cameras (see [`super::CompareState::fit_cameras`]) for panes of these sizes.
fn fit_if_needed(app: &mut SimpleSimApp, ui: &Ui, rects: &[Rect]) {
    let aspects: Vec<f32> = rects.iter().map(aspect_of).collect();
    if app.compare.fit_cameras(&aspects) {
        // The panes glide to a new view: draw again.
        ui.ctx().request_repaint();
    }
}

/// Width / height of a pane.
pub fn aspect_of(rect: &Rect) -> f32 {
    (rect.width() / rect.height().max(1.0)).max(1e-3)
}

/// Each pane: its 3D view with the linked camera, its title lines, the Run button when it
/// has no up-to-date results, and the probe marker.
fn draw_panes(app: &mut SimpleSimApp, ui: &mut Ui, rects: &[Rect]) {
    let dark = app.settings.dark;
    let mut probe_click = None;
    let mut run = None;
    for (index, rect) in rects.iter().enumerate() {
        let Some(pane) = app.compare.panes.get_mut(index) else {
            continue;
        };
        let flat = pane.is_flat();
        let before = app.compare.cameras.camera(pane.study, flat);
        pane.view.camera = before;
        pane.view.controls = app.view.controls.clone();
        // The cameras are fitted by `fit_cameras`, not by each pane.
        pane.view.fit_done();
        let message = pane
            .results
            .is_none()
            .then(|| (RUN_TO_COMPARE.to_string(), false));
        let input = ViewInput {
            part: None,
            symbols: &[],
            dark,
            message,
        };
        let response = widget::show(&mut pane.view, ui, app.render_state.as_ref(), *rect, &input);
        let after = pane.view.camera;
        let study = pane.study;
        if widget::stops_glide(&response, ui) {
            // A click or drag in any pane stops the panes' glide at once.
            app.compare.stop_glide();
        }
        if !same(&before, &after) {
            app.compare.cameras.moved(study, flat, &before, &after);
            ui.ctx().request_repaint();
        }
        let Some(pane) = app.compare.panes.get_mut(index) else {
            continue;
        };
        for event in pane.view.take_events() {
            if let ViewEvent::NodeProbe { node, point, value } = event {
                probe_click = Some((study, node, point, value));
            }
        }
        let painter = ui.painter_at(*rect);
        pane_title(app, &painter, index, *rect);
        if app
            .compare
            .panes
            .get(index)
            .is_some_and(|p| p.results.is_none())
        {
            let running = app.run.running_study() == Some(study);
            let at = Rect::from_center_size(rect.center() + vec2(0.0, 32.0), vec2(120.0, 28.0));
            if running {
                painter.text(
                    at.center(),
                    Align2::CENTER_CENTER,
                    "Running…",
                    FontId::proportional(14.0),
                    ui.visuals().text_color(),
                );
            } else {
                let run_button = ui.put(at, Button::new(format!("{} Run", icons::PLAY)));
                let run_button =
                    crate::ui_help::meta(ui, run_button, crate::ui_help::more::ids::COMPARE_RUN);
                if run_button.clicked() {
                    run = Some(study);
                }
            }
        }
        if let Some((point, text)) = app.compare.probe_marker(index)
            && let Some(pane) = app.compare.panes.get(index)
        {
            let marker = probe::Probe {
                node: 0,
                point,
                text,
            };
            probe::draw(&painter, *rect, &pane.view, &marker, dark);
        }
        ui.painter().rect_stroke(
            *rect,
            0.0,
            Stroke::new(1.0, ui.visuals().widgets.noninteractive.bg_stroke.color),
            egui::StrokeKind::Outside,
        );
    }
    if let Some((study, node, point, value)) = probe_click {
        app.compare.probe_click(study, node, point, value);
    }
    if let Some(study) = run {
        if crate::joint_search::waiting(app) {
            app.status_note = "Still finding joints. Run again when that is done.".into();
            return;
        }
        match app.run.start(app.doc.project(), study) {
            Ok(()) => app.status_note = "Running the study".into(),
            Err(message) => app.error = Some(message),
        }
    }
}

/// The pane's title lines over its top left: "1  Steel bracket (3D)", then its summary
/// ("Max 205 MPa · Max displacement 0.12 mm") and, for 2D results, what the numbers mean.
fn pane_title(app: &SimpleSimApp, painter: &Painter, index: usize, rect: Rect) {
    let lines = title_lines(app.doc.project(), &app.compare, index);
    draw_lines(
        painter,
        rect.left_top() + vec2(10.0, 8.0),
        &lines,
        app.settings.dark,
    );
}

/// The title lines of pane `index` (text, bold).
pub fn title_lines(
    project: &simplesim_core::Project,
    compare: &super::CompareState,
    index: usize,
) -> Vec<(String, bool)> {
    let Some(pane) = compare.panes.get(index) else {
        return Vec::new();
    };
    if let Some(run) = compare
        .design_runs()
        .and_then(|runs| runs.iter().find(|r| r.id == pane.study))
    {
        let mut lines = vec![(
            format!(
                "{}  {} ({})",
                index + 1,
                run.label,
                kind_label(run.results.dimension)
            ),
            true,
        )];
        if let Some(data) = &pane.data {
            lines.push((
                scale::pane_summary(compare.plot(), data, pane.max_displacement),
                false,
            ));
        }
        lines.extend(unreliable_line(compare.plot(), pane));
        return lines;
    }
    let Some(study) = project.study(pane.study) else {
        return Vec::new();
    };
    let mut lines = vec![(
        format!(
            "{}  {} ({})",
            index + 1,
            study.name,
            kind_label(study.dimension)
        ),
        true,
    )];
    if let Some(data) = &pane.data {
        lines.push((
            scale::pane_summary(compare.plot(), data, pane.max_displacement),
            false,
        ));
    } else if pane.results.is_some() {
        lines.push(("This plot is not available for this study".into(), false));
    }
    if let Some(note) = crate::results::plane2d::results_note(study.dimension) {
        lines.push((note.to_string(), false));
    }
    lines.extend(unreliable_line(compare.plot(), pane));
    lines
}

/// The warning under a pane whose maximum stress a sharp corner makes unreliable.
fn unreliable_line(plot: crate::results::Plot, pane: &super::Pane) -> Option<(String, bool)> {
    (crate::convergence::follows_stress(plot, None)
        && pane
            .results
            .as_deref()
            .is_some_and(crate::convergence::unreliable_maximum))
    .then(|| (crate::convergence::UNRELIABLE.to_owned(), true))
}

/// Text lines on a soft background box (the first line bold when marked).
pub fn draw_lines(painter: &Painter, at: egui::Pos2, lines: &[(String, bool)], dark: bool) {
    let (background, foreground) = if dark {
        (Color32::from_black_alpha(160), Color32::from_gray(235))
    } else {
        (Color32::from_white_alpha(210), Color32::from_gray(25))
    };
    let galleys: Vec<_> = lines
        .iter()
        .map(|(text, strong)| {
            let font = FontId::proportional(if *strong { 15.0 } else { 13.0 });
            painter.layout_no_wrap(text.clone(), font, foreground)
        })
        .collect();
    let width = galleys.iter().map(|g| g.size().x).fold(0.0, f32::max);
    let height: f32 = galleys.iter().map(|g| g.size().y + 2.0).sum();
    painter.rect_filled(
        Rect::from_min_size(at, vec2(width, height)).expand(5.0),
        0.0,
        background,
    );
    let mut y = at.y;
    for galley in galleys {
        let h = galley.size().y;
        painter.galley(pos2(at.x, y), galley, foreground);
        y += h + 2.0;
    }
}

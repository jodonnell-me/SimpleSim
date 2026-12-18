//! The centre: the 3D view, with Part info top left and the heads-up buttons along the
//! top drawn over it.

use egui::{Button, Pos2, RichText, Ui, UiBuilder, vec2};
use egui_phosphor::regular as icons;

use crate::app::SimpleSimApp;
use crate::layout::{COMING_LATER, work_tree};
use crate::settings::TreeStyle;
use crate::status::part_info;
use crate::view3d::widget::{self, ViewInput};
use crate::view3d::{PartState, StandardView, shown_part, symbols_for};

/// Heads-up buttons that arrive in a later version, in display order. The View cube button
/// sits between "Style" and "Transparency" (see [`heads_up`]).
const LATER: [(&str, &str); 4] = [
    (icons::RULER, "Scale"),
    (icons::SQUARE_HALF, "Section"),
    (icons::PALETTE, "Style"),
    (icons::CUBE_TRANSPARENT, "Transparency"),
];

/// Draws the 3D view and, in overlay mode, the work tree over it.
pub fn show(app: &mut SimpleSimApp, ui: &mut Ui) {
    let ctx = ui.ctx().clone();
    let area = ui.max_rect();

    // What to draw: the study's part (or the first part) once its drawing is ready.
    let project = app.doc.project();
    let id = shown_part(project, app.doc.active_study());
    let state = id.and_then(|id| app.parts.get(id).cloned());
    let (part, message) = match &state {
        Some(PartState::Ready(p)) => (id.map(|id| (id, p.as_ref())), None),
        Some(PartState::Loading) => (None, Some(("Reading the part…".to_string(), false))),
        Some(PartState::Failed(m)) => (None, Some((m.clone(), true))),
        None => (
            None,
            Some((
                "No part yet. Use Import part to bring in a STEP or IGES file.".to_string(),
                false,
            )),
        ),
    };
    let symbols = match (part, app.doc.active_study()) {
        (Some((id, display)), Some(study)) => symbols_for(project, study, id, display),
        _ => Vec::new(),
    };
    let input = ViewInput {
        part,
        symbols: &symbols,
        dark: app.settings.dark,
        message,
    };
    let _ = widget::show(&mut app.view, ui, app.render_state.as_ref(), area, &input);
    crate::results::draw_overlays(app, ui, area);
    if app.parts.is_loading() {
        ctx.request_repaint_after(std::time::Duration::from_millis(200));
    }

    // Heads-up row over the view.
    let header = ui
        .scope_builder(UiBuilder::new().max_rect(area), |ui| {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.add_space(6.0);
                ui.vertical(|ui| {
                    for line in part_info(
                        app.doc.project(),
                        app.doc.active_study(),
                        &app.run,
                        &app.results,
                    ) {
                        ui.label(line);
                    }
                });
                ui.add_space(12.0);
                heads_up(app, ui);
            });
        })
        .response
        .rect;

    if app.settings.tree_style == TreeStyle::Overlay {
        let anchor: Pos2 = area.left_top() + vec2(8.0, header.height() + 8.0);
        work_tree::overlay(app, &ctx, anchor);
    }
}

/// The heads-up buttons. Active: Symbols, Deformed and Max/min (only with results), Fit and Iso.
fn heads_up(app: &mut SimpleSimApp, ui: &mut Ui) {
    let symbols_icon = if app.view.show_symbols {
        icons::EYE
    } else {
        icons::EYE_SLASH
    };
    let hint = if app.view.show_symbols {
        "Symbols: hide the fixture and load symbols"
    } else {
        "Symbols: show the fixture and load symbols"
    };
    if ui
        .add(Button::new(RichText::new(symbols_icon).size(14.0)))
        .on_hover_text(hint)
        .clicked()
    {
        app.view.show_symbols = !app.view.show_symbols;
    }
    let has_results = app.view.showing_results();
    let deformed = ui
        .add_enabled(
            has_results,
            Button::new(RichText::new(icons::CUBE_TRANSPARENT).size(14.0))
                .selected(app.view.show_deformed),
        )
        .on_hover_text("Deformed shape: show the part as it bends")
        .on_disabled_hover_text("Deformed shape: available once there are results");
    if deformed.clicked() {
        app.view.show_deformed = !app.view.show_deformed;
    }
    if ui
        .add(Button::new(
            RichText::new(icons::ARROWS_OUT_SIMPLE).size(14.0),
        ))
        .on_hover_text("Fit: zoom to the whole part (F)")
        .clicked()
    {
        app.view.zoom_to_fit();
    }
    let pins_hint = if app.settings.max_min_pins {
        "Max/min: hide the highest and lowest value pins"
    } else {
        "Max/min: show pins on the highest and lowest value"
    };
    let pins = ui
        .add_enabled(
            has_results,
            Button::new(RichText::new(icons::CROSSHAIR).size(14.0))
                .selected(app.settings.max_min_pins),
        )
        .on_hover_text(pins_hint)
        .on_disabled_hover_text("Max/min: available once there are results");
    if pins.clicked() {
        app.settings.max_min_pins = !app.settings.max_min_pins;
    }
    if ui
        .add(Button::new(RichText::new(icons::CUBE).size(14.0)))
        .on_hover_text("Isometric view (Ctrl+7)")
        .clicked()
    {
        app.view.show_view(StandardView::Isometric);
    }
    let (before, after) = LATER.split_at(3);
    for (glyph, name) in before {
        ui.add_enabled(false, Button::new(RichText::new(*glyph).size(14.0)))
            .on_disabled_hover_text(format!("{name}: {COMING_LATER}"));
    }
    let cube = ui
        .add(Button::new(RichText::new(icons::CUBE_FOCUS).size(14.0)))
        .on_hover_text("View cube: pick a face, edge or corner to look at (Space)");
    if cube.clicked() {
        let at = cube.rect.center_bottom() + vec2(0.0, 90.0);
        let ctx = ui.ctx().clone();
        crate::view_cube::open_cube(app, &ctx, at);
    }
    for (glyph, name) in after {
        ui.add_enabled(false, Button::new(RichText::new(*glyph).size(14.0)))
            .on_disabled_hover_text(format!("{name}: {COMING_LATER}"));
    }
}

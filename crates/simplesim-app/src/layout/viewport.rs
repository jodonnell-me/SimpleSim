//! The centre: the 3D view, with Part info top left and the heads-up buttons along the
//! top drawn over it.

use egui::{Button, Rect, RichText, Ui, UiBuilder, vec2};
use egui_phosphor::regular as icons;

use crate::actions::Action;
use crate::app::SimpleSimApp;
use crate::editors;
use crate::layout::{COMING_LATER, heads_up_row, top_right, work_tree};
use crate::status::part_info;
use crate::ui_help::{self, ids};
use crate::view3d::section2d;
use crate::view3d::widget::{self, ViewInput};
use crate::view3d::{DisplayStyle, PartState, StandardView, shown_part, symbols_for};

/// Heads-up buttons in display order. Section and Style are live; the View cube button sits
/// just before Transparency (see [`heads_up`]). The rest arrive in a later version.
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
    app.export.view_rect = Some(area);

    // The deformation animation follows the clock; keep the frames coming while it runs.
    if app.view.animate && app.view.showing_results() {
        let seconds = ctx.input(|i| i.time);
        app.view.animation_phase = crate::view3d::animation::phase_at(seconds);
        ctx.request_repaint();
    }
    // Compare: the studies side by side take the view's place.
    if app.compare.is_on() {
        crate::compare::view::show(app, ui, area);
        return;
    }

    app.refresh_ghost();
    // What to draw: the study's part (or the first part) once its drawing is ready.
    let project = app.doc.project();
    let id = shown_part(project, app.doc.active_study());
    let state = id.and_then(|id| {
        let typed = crate::parts_scene::preview_of(app, id).map(PartState::Ready);
        typed.or_else(|| app.parts.get(id).cloned())
    });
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
    // Several parts (or the bodies of a file being imported) are drawn together.
    let several = crate::parts_scene::shown(app);
    app.view.assembly = None;
    let (part, message) = match &several {
        Some(s) if !app.view.showing_results() && !app.view.flat => (
            (s.scene.parts.first()).map(|p| (p.id, p.display.as_ref())),
            s.message.clone(),
        ),
        _ => (part, message),
    };
    // The flat view of a 2D study draws the shape itself; the 3D part is not drawn.
    let flat = app.view.flat;
    let (part, message) = if flat {
        (None, editors::section::display_message(app))
    } else {
        (part, message)
    };
    // Beams alone are no missing part, and results of beams need no words over them.
    let beams_only = (app.doc.active_study())
        .is_some_and(|s| s.parts().is_empty() && !s.frames().is_empty())
        || matches!(app.setup.editor, Some(editors::Editor::Beams(_)));
    let message = message.filter(|_| !(beams_only && part.is_none()));
    // The import window lights up the body under the pointer.
    if app.setup.choose_bodies.is_some() {
        app.view.lit_part = app.setup.choose_bodies.as_ref().and_then(|c| c.lit());
    } else if app.view.lit_part.is_some_and(|p| project.part(p).is_none()) {
        app.view.lit_part = None;
    }
    if !app.view.showing_results() && !flat {
        app.view.assembly = several.as_ref().map(|s| s.scene.clone());
    }
    let mut symbols = match (part, app.doc.active_study()) {
        (Some((id, display)), Some(study)) if app.view.assembly.is_none() => {
            symbols_for(project, study, id, display)
        }
        _ => Vec::new(),
    };
    if let (Some(scene), Some(study)) = (&app.view.assembly, app.doc.active_study()) {
        symbols = crate::parts_scene::symbols(project, study, scene);
    }
    // The ghost of the selected suggestion (only while the Agent tab is open).
    if let (Some((id, display)), Some(study)) = (part, app.doc.active_study()) {
        symbols.extend(app.agent.ghost.symbols(project, study.id, id, display));
    }
    // The material direction editor shows the arrows 1, 2 and 3 on the part.
    if let (Some((_, display)), Some(editors::Editor::Direction(d))) =
        (part, app.setup.editor.as_ref())
    {
        symbols.extend(editors::direction::arrows(d, project, display.center));
    }
    // Coordinate systems (Advanced mode): the selected one, the one the open editor uses.
    if part.is_some() && !flat {
        symbols.extend(editors::coord_system::triads(
            project,
            app.settings.mode,
            app.setup.editor.as_ref(),
            app.setup.selected_cs,
        ));
    }
    // The symbols belong to the whole part, not to the fine area's results.
    if app.results.fine_area().is_some() && app.view.showing_results() {
        symbols.clear();
    }
    // Style and symbols are personal settings; the view draws what they say.
    app.view.style = app.settings.display_style;
    app.view.show_symbols = app.settings.show_symbols;
    let input = ViewInput {
        part,
        symbols: &symbols,
        dark: app.settings.dark,
        message,
    };
    let shape = if flat {
        editors::section::displayed_shape(app)
    } else {
        None
    };
    if let Some(shape) = &shape {
        crate::view3d::section2d::apply_fit(&mut app.view, area, shape);
    }
    app.view.triad_inset = work_tree::right_inset(app);
    let response = widget::show(&mut app.view, ui, app.render_state.as_ref(), area, &input);
    if let Some(shape) = &shape {
        flat_view(app, ui, &response, area, shape);
    } else if let Some(preview) = editors::section::preview(app) {
        let painter = ui.painter_at(area);
        crate::view3d::section2d::draw_preview(&painter, &app.view.camera, area, &preview);
    }
    if let Some(editors::Editor::Mesh(m)) = app.setup.editor.as_ref()
        && app.settings.mode == crate::settings::UiMode::Advanced
    {
        // Balls and boxes of the mesh editor's local sizes.
        let painter = ui.painter_at(area);
        editors::mesh::draw_overlay(
            &painter,
            &app.view.camera,
            area,
            m,
            app.doc.project().display_units,
        );
    }
    crate::layout::connector_marks::show(app, ui, area);
    crate::layout::draw_plane::show(app, ui, area);
    if !flat {
        crate::fine::box_view::show(app, ui, area);
    }
    if let Some(editors::Editor::SplitLine(e)) = app.setup.editor.as_ref()
        && !app.view.showing_results()
    {
        let painter = ui.painter_at(area);
        e.draw_lines(&painter, &app.view.camera, area, app.doc.project());
    }
    if app.view.menu_face.is_some() && app.setup.choose_bodies.is_none() {
        response.context_menu(|ui| editors::face_menu::contents(app, ui));
    }
    crate::parts_scene::drop_material(app, ui, &response, area);
    crate::results::draw_overlays(app, ui, area);
    if crate::results::legend_rect(app, ui, area).is_some() {
        crate::results::plot_buttons::show(app, ui, area);
    }
    if let Some(rect) = crate::results::legend_rect(app, ui, area) {
        // Right-click the colour bar: "Ask AI about this".
        let legend = ui.interact(
            rect,
            egui::Id::unique("legend_ask_ai"),
            egui::Sense::click(),
        );
        legend.context_menu(|ui| {
            if let Some(subject) = app.results_subject() {
                app.ask_ai_entry(ui, subject);
            }
        });
    }
    crate::layout::section_panel::show(app, &ctx, area);
    crate::layout::iso_panel::show(app, &ctx, area);
    crate::layout::corner_cube::show(app, &ctx, area);
    crate::layout::explode_slider::show(app, &ctx, area);
    crate::diagram::show(app, &ctx);
    crate::beam_graphs::show(app, &ctx);
    if app.parts.is_loading() {
        ctx.request_repaint_after(std::time::Duration::from_millis(200));
    }

    // Part information top left; the heads-up row centred at the top (see `heads_up_row`).
    let info = ui
        .scope_builder(UiBuilder::new().max_rect(area), |ui| {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.add_space(6.0);
                // Over the grey part of a fine model the lines need a ground of their own.
                let ground = if app.view.context.is_some() {
                    ui.visuals().extreme_bg_color.gamma_multiply(0.85)
                } else {
                    egui::Color32::TRANSPARENT
                };
                egui::Frame::NONE.fill(ground).show(ui, |ui| {
                    ui.vertical(|ui| {
                        for line in part_info(
                            app.doc.project(),
                            app.doc.active_study(),
                            &app.run,
                            &app.store,
                        ) {
                            ui.label(line);
                        }
                        crate::fine::view::info(app, ui);
                    });
                });
            });
        })
        .response
        .rect;
    // The row's size is measured while it is drawn and used for the next frame.
    let size_id = heads_up_row::size_id();
    let measured: Option<egui::Vec2> = ctx.data(|d| d.get_temp(size_id));
    let reserved = top_right::reserved_width(
        app.view.section_on,
        app.view.iso_open,
        !crate::layout::corner_cube::hidden(app),
    );
    let guess = measured.unwrap_or(vec2(0.0, 24.0));
    let placed = heads_up_row::place(area, info, guess, reserved);
    let row_rect = ui
        .scope_builder(
            UiBuilder::new()
                .max_rect(Rect::from_min_size(
                    placed.at,
                    vec2(area.right() - placed.at.x, 40.0),
                ))
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
            |ui| heads_up(app, ui),
        )
        .response
        .rect;
    ctx.data_mut(|d| d.insert_temp(heads_up_row::rect_id(), row_rect));
    if measured.is_none_or(|m| (m - row_rect.size()).abs().max_elem() > 0.5) {
        ctx.data_mut(|d| d.insert_temp(size_id, row_rect.size()));
        ctx.request_repaint();
    }

    // Changes the ghost cannot draw (material, mesh, a run, …) as a line under the row.
    if !app.agent.ghost.lines().is_empty() {
        let painter = ui.painter_at(area);
        let mut y = row_rect.bottom() + 8.0;
        for line in app.agent.ghost.lines() {
            let galley = painter.layout_no_wrap(
                line.clone(),
                egui::FontId::proportional(13.0),
                ui.visuals().text_color(),
            );
            let r = egui::Align2::CENTER_TOP
                .anchor_size(egui::pos2(row_rect.center().x, y), galley.size());
            painter.rect_filled(
                r.expand(3.0),
                0.0,
                ui.visuals().extreme_bg_color.gamma_multiply(0.85),
            );
            painter.galley(r.min, galley, ui.visuals().text_color());
            y = r.bottom() + 8.0;
        }
    }

    let anchor = heads_up_row::overlay_anchor(area, info, placed, row_rect.height());
    work_tree::overlay(app, &ctx, anchor);
}

/// The face-on view of a 2D study: edge hover and clicks, then the shape, its marked
/// edges and the symbols of the fixtures and loads.
fn flat_view(
    app: &mut SimpleSimApp,
    ui: &mut Ui,
    response: &egui::Response,
    area: egui::Rect,
    shape: &editors::section::Computed,
) {
    use crate::view3d::section2d;
    // With results on screen a click reads the value there (the probe), not an edge.
    let picking = !app.view.showing_results();
    let pointer = response
        .hover_pos()
        .filter(|_| !response.dragged() && picking);
    let candidates = pointer
        .map(|p| section2d::pick_edge_candidates(&app.view.camera, area, shape, p))
        .unwrap_or_default();
    let hover = candidates.first().copied();
    if hover != app.section.hover_edge {
        app.section.hover_edge = hover;
        ui.ctx().request_repaint();
    }
    if hover.is_some() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if picking && response.clicked_by(egui::PointerButton::Primary) {
        let modifiers = ui.input(|i| i.modifiers);
        let (add, behind) = (
            app.view.controls.adds_to_selection(modifiers),
            modifiers.alt,
        );
        app.view.push_event(crate::view3d::ViewEvent::EdgeClick {
            edges: candidates,
            add,
            behind,
        });
        ui.ctx().request_repaint();
    }
    let painter = ui.painter_at(area);
    let marks = section2d::Marks {
        hover: app.section.hover_edge,
        selected: Some(&app.section.edge_selection),
        clear: !picking,
        preview: app.view.preview.as_ref(),
    };
    section2d::draw_flat(
        &painter,
        &app.view.camera,
        area,
        shape,
        marks,
        app.settings.dark,
    );
    if let Some(editors::Editor::SplitPoint(e)) = app.setup.editor.as_ref()
        && picking
    {
        e.draw_marks(
            &painter,
            &app.view.camera,
            area,
            app.doc.project(),
            app.settings.dark,
        );
    }
    if app.settings.show_symbols
        && let Some(study) = app.doc.active_study()
    {
        section2d::draw_symbols(
            &painter,
            &app.view.camera,
            area,
            shape,
            app.doc.project(),
            study,
        );
        draw_ghost_2d(&painter, app, area, shape, study);
    }
}

/// The ghost of the selected suggestion on a flat 2D view (edge symbols in light colours).
fn draw_ghost_2d(
    painter: &egui::Painter,
    app: &SimpleSimApp,
    area: Rect,
    shape: &crate::editors::section::Computed,
    study: &simplesim_core::Study,
) {
    use crate::view3d::symbols::GhostKind;
    let Some((preview, diff)) = app.agent.ghost.diff_and_preview() else {
        return;
    };
    let current = app.doc.project();
    let camera = &app.view.camera;
    let new_fixtures: Vec<_> = diff
        .added_fixtures
        .iter()
        .chain(&diff.changed_fixtures)
        .copied()
        .collect();
    let new_loads: Vec<_> = diff
        .added_loads
        .iter()
        .chain(&diff.changed_loads)
        .copied()
        .collect();
    if let Some(s) = preview.study(study.id) {
        section2d::draw_symbols_only(
            painter,
            camera,
            area,
            shape,
            preview,
            s,
            &|f| new_fixtures.contains(&f),
            &|l| new_loads.contains(&l),
            Some(GhostKind::New),
        );
    }
    section2d::draw_symbols_only(
        painter,
        camera,
        area,
        shape,
        current,
        study,
        &|f| diff.removed_fixtures.contains(&f),
        &|l| diff.removed_loads.contains(&l),
        Some(GhostKind::Removed),
    );
}

/// The heads-up buttons. Active: Symbols, Style, Deformed and Max/min (only with results), Fit, Iso and Section.
fn heads_up(app: &mut SimpleSimApp, ui: &mut Ui) {
    let symbols_icon = if app.settings.show_symbols {
        icons::EYE
    } else {
        icons::EYE_SLASH
    };
    let hint = if app.settings.show_symbols {
        "Symbols: hide the fixture and load symbols. The project does not change."
    } else {
        "Symbols: show the fixture and load symbols."
    };
    let response = ui.add(Button::new(RichText::new(symbols_icon).size(14.0)));
    if ui_help::meta_text(ui, response, ids::HU_SYMBOLS, Some(hint)).clicked() {
        app.settings.show_symbols = !app.settings.show_symbols;
    }
    let has_results = app.view.showing_results();
    let deformed = ui.add_enabled(
        has_results,
        Button::new(RichText::new(icons::CUBE_TRANSPARENT).size(14.0))
            .selected(app.view.show_deformed),
    );
    let deformed = ui_help::meta(ui, deformed, ids::HU_DEFORMED)
        .on_disabled_hover_text("Deformed shape: available once there are results");
    if deformed.clicked() {
        app.view.show_deformed = !app.view.show_deformed;
    }
    let animate = ui.add_enabled(
        has_results,
        Button::new(RichText::new(icons::PLAY).size(14.0)).selected(app.view.animate),
    );
    let animate_text = if app.view.animate {
        "Animate: stop the moving deformed shape."
    } else {
        "Animate: move the part between rest and the deformed shape."
    };
    let animate = ui_help::meta_text(ui, animate, ids::HU_ANIMATE, Some(animate_text))
        .on_disabled_hover_text("Animate: available once there are results");
    if animate.clicked() {
        app.view.animate = !app.view.animate;
    }
    crate::layout::spin_button::show(app, ui);
    let fit = ui.add(Button::new(
        RichText::new(icons::ARROWS_OUT_SIMPLE).size(14.0),
    ));
    if ui_help::meta(ui, fit, ids::HU_FIT).clicked() {
        app.view.glide_to_fit();
    }
    let pins_hint = if app.settings.max_min_pins {
        "Max/min: hide the highest and lowest value pins."
    } else {
        "Max/min: show pins on the highest and lowest value."
    };
    let pins = ui.add_enabled(
        has_results,
        Button::new(RichText::new(icons::CROSSHAIR).size(14.0)).selected(app.settings.max_min_pins),
    );
    let pins = ui_help::meta_text(ui, pins, ids::HU_MAXMIN, Some(pins_hint))
        .on_disabled_hover_text("Max/min: available once there are results");
    if pins.clicked() {
        app.settings.max_min_pins = !app.settings.max_min_pins;
    }
    let iso = ui.add_enabled(
        has_results,
        Button::new(RichText::new(icons::FUNNEL).size(14.0)).selected(app.view.iso_open),
    );
    let iso = ui_help::meta(ui, iso, ids::HU_ISO)
        .on_disabled_hover_text("Iso / clip: available once there are results");
    if iso.clicked() {
        crate::layout::iso_panel::toggle(app);
    }
    let isometric = ui.add(Button::new(RichText::new(icons::CUBE).size(14.0)));
    if ui_help::meta(ui, isometric, ids::HU_ISOMETRIC).clicked() {
        app.view.show_view(StandardView::Isometric);
    }
    for (glyph, name) in LATER {
        if name == "Section" {
            section_button(app, ui, glyph);
            continue;
        }
        if name == "Style" {
            style_button(app, ui, glyph);
            continue;
        }
        if name == "Transparency" {
            view_cube_button(app, ui);
        }
        let later_id = if name == "Scale" {
            ids::HU_SCALE
        } else {
            ids::HU_TRANSPARENCY
        };
        let later = ui.add_enabled(false, Button::new(RichText::new(glyph).size(14.0)));
        ui_help::meta(ui, later, later_id)
            .on_disabled_hover_text(format!("{name}: {COMING_LATER}"));
    }
}

/// The Section button: switches the section view (and its panel) on or off. The same
/// action is the "Section view" command in the shortcut box.
fn section_button(app: &mut SimpleSimApp, ui: &mut Ui, glyph: &str) {
    let response =
        ui.add(Button::new(RichText::new(glyph).size(14.0)).selected(app.view.section_on));
    if ui_help::meta(ui, response, ids::HU_SECTION).clicked() {
        app.pending_action = Some(Action::ToggleSection);
    }
}

/// The View cube button: opens the view cube popup under it (see [`crate::view_cube`]).
fn view_cube_button(app: &mut SimpleSimApp, ui: &mut Ui) {
    let cube = ui.add(Button::new(RichText::new(icons::CUBE_FOCUS).size(14.0)));
    let cube = ui_help::meta(ui, cube, ids::HU_VIEW_CUBE);
    if cube.clicked() {
        let at = cube.rect.center_bottom() + vec2(0.0, 90.0);
        let ctx = ui.ctx().clone();
        crate::view_cube::open_cube(app, &ctx, at);
    }
}

/// The Style button: a small menu with the four display styles. The choice is a personal
/// setting, remembered between runs.
fn style_button(app: &mut SimpleSimApp, ui: &mut Ui, glyph: &str) {
    let current = app.settings.display_style;
    let menu = ui.menu_button(RichText::new(glyph).size(14.0), |ui| {
        for style in DisplayStyle::ALL {
            if ui
                .selectable_label(current == style, style.name())
                .on_hover_text(style.hint())
                .clicked()
            {
                app.settings.display_style = style;
                ui.close();
            }
        }
    });
    let text = format!("Style: {} (click to change).", current.name());
    ui_help::meta_text(ui, menu.response, ids::HU_STYLE, Some(&text));
}

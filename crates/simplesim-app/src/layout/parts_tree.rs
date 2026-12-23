//! The "Parts" folder of the work tree (0.9.4), shown when the study has several parts: a
//! tick per part (in this study), an eye (hide on screen), its material, and the menu of a
//! part, which the 3D view shows too. A study with one part keeps the "Part" row.

use egui::{Button, RichText, Sense, Ui};
use egui_phosphor::regular as icons;
use simplesim_core::materials::starter_materials;
use simplesim_core::{Material, PartId};

use crate::app::SimpleSimApp;
use crate::editors::Which;
use crate::part_material;
use crate::parts_scene::{assembly_parts, set_study_parts};
use crate::status::TreeRow;

/// The title of the folder.
pub const FOLDER: &str = "Parts";

/// Draws the folder.
pub fn draw(app: &mut SimpleSimApp, ui: &mut Ui, row: &TreeRow, dark: bool) {
    let (mark, colour) = crate::layout::health_mark(row.health, dark);
    ui.horizontal(|ui| {
        ui.colored_label(colour, mark);
        let header = egui::CollapsingHeader::new(FOLDER)
            .id_salt(FOLDER)
            .default_open(true)
            .show(ui, |ui| {
                let ids: Vec<PartId> = app.doc.project().parts.iter().map(|p| p.id).collect();
                for id in ids {
                    part_row(app, ui, id);
                }
            });
        let header = header.header_response.interact(Sense::click());
        header.context_menu(|ui| {
            if ui.button("Show all").clicked() {
                ui.close();
                app.view.parts_view.show_all();
            }
        });
        crate::ui_help::meta_text(
            ui,
            header,
            crate::ui_help::ids::TREE_PART,
            Some(&row.summary),
        );
    });
}

fn part_row(app: &mut SimpleSimApp, ui: &mut Ui, id: PartId) {
    let project = app.doc.project();
    let (Some(part), Some(study)) = (project.part(id), app.doc.active_study()) else {
        return;
    };
    let name = part.name.clone();
    let mut in_study = study.has_part(id);
    let own = project
        .material_cell(study.material_cell)
        .is_some_and(|c| c.own.iter().any(|o| o.part == id));
    let material = match project.part_material(study, id) {
        _ if !in_study => "not in this study".to_string(),
        Some((m, _)) if own => m.name.clone(),
        Some((m, _)) => format!("{} (study)", m.name),
        None => "no material".to_string(),
    };
    let material = match &part.shell {
        Some(shell) => format!(
            "{} · {material}",
            crate::layout::thin_tree::shell_text(project, shell)
        ),
        None => material,
    };
    let hidden = app.view.parts_view.hidden.contains(&id);
    let lit = app.view.lit_part == Some(id);
    ui.horizontal(|ui| {
        let tick = ui
            .checkbox(&mut in_study, "")
            .on_hover_text("Ticked: this study analyses the part");
        if tick.changed() {
            tick_part(app, id, in_study);
        }
        let eye = if hidden { icons::EYE_SLASH } else { icons::EYE };
        let eye = ui
            .add_enabled(in_study, Button::new(eye).frame(false))
            .on_hover_text(if hidden {
                "Hidden on screen (it is still calculated). Click to show."
            } else {
                "Hide on screen. The part is still calculated."
            });
        if eye.clicked() {
            app.view.parts_view.toggle_hidden(id);
        }
        let label = ui.add(
            egui::Label::new(if lit {
                RichText::new(&name).strong()
            } else {
                RichText::new(&name)
            })
            .truncate()
            .sense(Sense::click()),
        );
        target(app, ui, &label, id);
    });
    ui.horizontal(|ui| {
        ui.add_space(44.0);
        let line = ui.add(
            egui::Label::new(RichText::new(material).weak().small())
                .truncate()
                .sense(Sense::click()),
        );
        target(app, ui, &line, id);
    });
}

/// A part's name or material line: click selects it, right-click opens its menu, and a
/// material can be dropped on it.
fn target(app: &mut SimpleSimApp, ui: &mut Ui, response: &egui::Response, id: PartId) {
    if response.clicked() {
        app.view.lit_part = (app.view.lit_part != Some(id)).then_some(id);
    }
    if response.dnd_hover_payload::<Material>().is_some() {
        ui.painter().rect_stroke(
            response.rect.expand(2.0),
            0.0,
            ui.visuals().selection.stroke,
            egui::StrokeKind::Outside,
        );
    }
    if let Some(material) = response.dnd_release_payload::<Material>() {
        part_material::assign_in_app(app, id, Some(&material));
    }
    response.context_menu(|ui| menu(app, ui, id));
}

/// Ticks or unticks a part for the active study (one undo step).
pub fn tick_part(app: &mut SimpleSimApp, id: PartId, on: bool) {
    let Some(study) = app.doc.active_study() else {
        return;
    };
    let (study, mut parts) = (study.id, study.parts());
    parts.retain(|p| *p != id);
    if on {
        parts.push(id);
    }
    if parts.is_empty() {
        app.status_note = "A study needs at least one part.".into();
        return;
    }
    set_study_parts(app, study, parts);
}

/// The menu of a part in the 3D view: its name, then [`menu`].
pub fn view_menu(app: &mut SimpleSimApp, ui: &mut Ui, id: PartId) {
    if let Some(part) = app.doc.project().part(id) {
        ui.label(RichText::new(&part.name).strong());
    }
    menu(app, ui, id);
}

/// The right-click menu of a part.
pub fn menu(app: &mut SimpleSimApp, ui: &mut Ui, id: PartId) {
    let all = assembly_parts(app.doc.project(), app.doc.active_study());
    if all.contains(&id) {
        let view = &mut app.view.parts_view;
        let hidden = view.hidden.contains(&id);
        let see = view.see_through.contains(&id);
        if ui.button(if hidden { "Show" } else { "Hide" }).clicked() {
            view.toggle_hidden(id);
            ui.close();
        }
        if ui.selectable_label(see && !hidden, "See-through").clicked() {
            view.toggle_see_through(id);
            ui.close();
        }
        if ui.button("Show only this").clicked() {
            view.show_only(id, &all);
            ui.close();
        }
        if ui.button("Show all").clicked() {
            view.show_all();
            ui.close();
        }
        ui.separator();
    }
    crate::layout::thin_tree::shell_menu(app, ui, id);
    if ui.button("Move part…").clicked() {
        ui.close();
        crate::editors::open_move_part(app, id);
    }
    if app
        .doc
        .active_study()
        .is_some_and(|s| s.has_part(id) && !s.dimension.is_2d())
    {
        material_menu(app, ui, id);
    }
    crate::reimport::menu_entry(app, ui, Some(id));
}

/// "Material": the study's again, the project's materials, or one from the library.
fn material_menu(app: &mut SimpleSimApp, ui: &mut Ui, id: PartId) {
    let mine: Vec<Material> = app.setup.user_library.materials().to_vec();
    let project = app.doc.project();
    let study_material = app
        .doc
        .active_study()
        .and_then(|s| project.material_cell(s.material_cell))
        .and_then(|c| c.material)
        .and_then(|m| project.material(m))
        .map_or("none chosen", |m| m.name.as_str());
    let same = format!("Same as the study ({study_material})");
    let in_project = project.materials.clone();
    let mut pick: Option<Option<Material>> = None;
    ui.menu_button("Material", |ui| {
        if ui.button(same).clicked() {
            pick = Some(None);
        }
        ui.separator();
        for m in &in_project {
            if ui.button(&m.name).clicked() {
                pick = Some(Some(m.clone()));
            }
        }
        ui.menu_button("From the library", |ui| {
            egui::ScrollArea::vertical()
                .max_height(320.0)
                .show(ui, |ui| {
                    for m in starter_materials().into_iter().chain(mine) {
                        if ui.button(&m.name).clicked() {
                            pick = Some(Some(m));
                        }
                    }
                });
        });
    });
    if let Some(material) = pick {
        ui.close();
        part_material::assign_in_app(app, id, material.as_ref());
    }
}

/// The right-click menu of the Joints and Connectors folders (nothing for other rows).
pub fn folder_menu(app: &mut SimpleSimApp, ui: &mut Ui, title: &str) {
    let advanced = app.settings.mode == crate::settings::UiMode::Advanced;
    if title == crate::status_assembly::JOINTS {
        if ui.button("Add joint…").clicked() {
            ui.close();
            crate::editors::open_new_joint(app);
        }
        if advanced && ui.button("Gap that counts as touching…").clicked() {
            ui.close();
            crate::editors::open_gap(app);
        }
    }
    if title == crate::status_assembly::CONNECTORS {
        let kinds: &[Which] = if advanced {
            &[Which::Bolt, Which::Pin, Which::Spring, Which::Link]
        } else {
            &[Which::Bolt]
        };
        for which in kinds {
            if ui
                .button(format!("Add {}…", which.title().to_lowercase()))
                .clicked()
            {
                ui.close();
                crate::editors::open_new_connector(app, *which);
            }
        }
    }
}

/// Extra entries of the one-part "Part" row: move it, or add another part of the project
/// to a 3D study (which makes the row a "Parts" folder).
pub fn part_row_menu(app: &mut SimpleSimApp, ui: &mut Ui) {
    let Some(study) = app.doc.active_study().filter(|s| !s.dimension.is_2d()) else {
        return;
    };
    let Some(part) = study.part else {
        return;
    };
    let others: Vec<(PartId, String)> = (app.doc.project().parts.iter())
        .filter(|p| !study.has_part(p.id))
        .map(|p| (p.id, p.name.clone()))
        .collect();
    if ui.button("Move part…").clicked() {
        ui.close();
        crate::editors::open_move_part(app, part);
    }
    // One part can only be held to the ground by a spring.
    if app.settings.mode == crate::settings::UiMode::Advanced
        && ui.button("Add spring to the ground…").clicked()
    {
        ui.close();
        crate::editors::open_new_connector(app, Which::Spring);
    }
    if !others.is_empty() {
        ui.menu_button("Add a part to this study", |ui| {
            for (id, name) in others {
                if ui.button(name).clicked() {
                    ui.close();
                    tick_part(app, id, true);
                }
            }
        });
    }
}

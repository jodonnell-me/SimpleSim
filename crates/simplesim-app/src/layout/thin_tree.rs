//! The "Beams" and "Cross-sections" folders of the work tree and the line under a shell
//! (0.9.6). A study with solids only shows none of them.

use egui::{RichText, Sense, Ui};
use egui_phosphor::regular as icons;
use simplesim_core::{Command, CrossSectionId, FrameId, PartId, Project, Quantity, Shell, StudyId};

use crate::app::SimpleSimApp;
use crate::editors;
use crate::editors::face_group::RenameDialog;
use crate::view3d::thin::face_point;

/// The title of the beams folder.
pub const BEAMS: &str = "Beams";
/// The title of the cross-sections folder.
pub const SECTIONS: &str = "Cross-sections";

/// "Shell, 2 mm" or "Shell, 1.5 to 3 mm"; "Shell, thickness missing".
pub fn shell_text(project: &Project, shell: &Shell) -> String {
    let mut thick: Vec<f64> = shell.faces.iter().filter_map(|f| f.thickness()).collect();
    if thick.len() < shell.faces.len() || thick.is_empty() {
        return "Shell, thickness missing".into();
    }
    thick.sort_by(f64::total_cmp);
    let units = project.display_units;
    let show = |mm: f64| crate::summary::fmt_number(units.to_display(Quantity::Length, mm));
    let (low, high) = (thick[0], thick[thick.len() - 1]);
    let unit = units.unit_label(Quantity::Length);
    if show(low) == show(high) {
        format!("Shell, {} {unit}", show(low))
    } else {
        format!("Shell, {} to {} {unit}", show(low), show(high))
    }
}

/// The line under the "Part" row of a shell: what it is; a double-click edits it.
pub fn shell_line(app: &mut SimpleSimApp, ui: &mut Ui) {
    let Some(study) = app.doc.active_study().filter(|s| !s.is_assembly()) else {
        return;
    };
    let project = app.doc.project();
    let Some((id, shell)) =
        (study.part).and_then(|id| Some((id, project.part(id)?.shell.as_ref()?)))
    else {
        return;
    };
    let text = shell_text(project, shell);
    ui.horizontal(|ui| {
        ui.add_space(18.0);
        ui.label(icons::STACK_SIMPLE);
        let line = ui
            .add(egui::Label::new(text).truncate().sense(Sense::click()))
            .on_hover_text("Calculated as a shell. Double-click to change.");
        if line.double_clicked() {
            editors::shell::open(app, id, None);
        }
        line.context_menu(|ui| shell_menu(app, ui, id));
    });
}

/// The menu entries of a part that have to do with shells.
pub fn shell_menu(app: &mut SimpleSimApp, ui: &mut Ui, id: PartId) {
    let Some(study) = app.doc.active_study().filter(|s| !s.dimension.is_2d()) else {
        return;
    };
    if !study.has_part(id) {
        return;
    }
    let shell = (app.doc.project().part(id)).and_then(|p| p.shell.as_ref());
    let surface = shell.is_some_and(|s| s.source == simplesim_core::ShellSource::SurfaceFile);
    let (is_shell, text) = match shell {
        Some(_) => (true, "Change the shell…"),
        None => (false, "Calculate as a shell…"),
    };
    if ui.button(text).clicked() {
        ui.close();
        editors::shell::open(app, id, None);
    }
    if is_shell && !surface && ui.button("Calculate as a solid again").clicked() {
        ui.close();
        editors::apply_and_report(app, Command::SetPartSolid { part: id });
    }
}

/// The two folders.
pub fn draw(app: &mut SimpleSimApp, ui: &mut Ui) {
    let Some(study) = app.doc.active_study().filter(|s| !s.dimension.is_2d()) else {
        return;
    };
    let (study, frames) = (study.id, study.frames().to_vec());
    let project = app.doc.project();
    // Beams of the project that are not in this study can be added again, or deleted.
    let others: Vec<(FrameId, String)> = (project.frames.iter())
        .filter(|f| !frames.contains(&f.id))
        .map(|f| (f.id, f.name.clone()))
        .collect();
    if frames.is_empty() && others.is_empty() {
        if project.cross_sections.is_empty() {
            return;
        }
        sections(app, ui);
        return;
    }
    let header = egui::CollapsingHeader::new(BEAMS)
        .id_salt(BEAMS)
        .default_open(true)
        .show(ui, |ui| {
            for frame in frames {
                frame_rows(app, ui, study, frame);
            }
            for (id, name) in &others {
                other_row(app, ui, study, *id, name);
            }
        });
    header.header_response.context_menu(|ui| {
        if ui.button("Draw new beams").clicked() {
            ui.close();
            editors::open_beams(app, None);
        }
        let others: Vec<(FrameId, String)> = (app.doc.project().frames.iter())
            .filter(|f| !app.doc.active_study().is_some_and(|s| s.has_frame(f.id)))
            .map(|f| (f.id, f.name.clone()))
            .collect();
        if !others.is_empty() {
            ui.menu_button("Add to this study", |ui| {
                for (id, name) in others {
                    if ui.button(name).clicked() {
                        ui.close();
                        in_study(app, study, id, true);
                    }
                }
            });
        }
    });
    sections(app, ui);
}

/// Beams that the study does not have: a grey row with a menu.
fn other_row(app: &mut SimpleSimApp, ui: &mut Ui, study: StudyId, id: FrameId, name: &str) {
    let text = RichText::new(format!("{name} (not in this study)")).weak();
    let row = ui
        .add(egui::Label::new(text).truncate().sense(Sense::click()))
        .on_hover_text("Right-click to add these beams to the study, or to delete them.");
    row.context_menu(|ui| {
        if ui.button("Add to this study").clicked() {
            ui.close();
            in_study(app, study, id, true);
        }
        if ui.button("Delete").clicked() {
            ui.close();
            delete_all(app, id);
        }
    });
}

/// Deletes beams: out of their studies and gone, in one undo step.
fn delete_all(app: &mut SimpleSimApp, frame: FrameId) {
    editors::apply_and_report(app, Command::DeleteFrame { frame });
}

fn in_study(app: &mut SimpleSimApp, study: StudyId, frame: FrameId, on: bool) {
    let Some(s) = app.doc.project().study(study) else {
        return;
    };
    let mut frames = s.frames().to_vec();
    frames.retain(|f| *f != frame);
    if on {
        frames.push(frame);
    }
    editors::apply_and_report(app, Command::SetStudyFrames { study, frames });
}

/// One frame with its beams.
fn frame_rows(app: &mut SimpleSimApp, ui: &mut Ui, study: StudyId, id: FrameId) {
    let project = app.doc.project();
    let Some(frame) = project.frame(id) else {
        return;
    };
    let beams: Vec<(u32, String)> = (frame.beams.iter())
        .map(|b| {
            let section = (b.section.and_then(|s| project.cross_section(s)))
                .map_or("no cross-section", |s| s.name.as_str());
            (b.id.0, format!("Beam {} · {section}", b.id.0))
        })
        .collect();
    let missing = frame.beams.iter().any(|b| b.section.is_none());
    let name = if missing {
        format!("{} {}", icons::WARNING, frame.name)
    } else {
        frame.name.clone()
    };
    let part = crate::thin_scene::frame_part(id);
    let header = egui::CollapsingHeader::new(name)
        .id_salt(("frame", id.0))
        .default_open(beams.len() <= 6)
        .show(ui, |ui| {
            for (beam, text) in &beams {
                let on = app.setup.idle_part == Some(part)
                    && app
                        .setup
                        .idle_selection
                        .contains(&simplesim_core::FaceId(*beam));
                let row = ui.add(
                    egui::Label::new(if on {
                        RichText::new(text).strong()
                    } else {
                        RichText::new(text)
                    })
                    .truncate()
                    .sense(Sense::click()),
                );
                if row.clicked() {
                    select(app, id, *beam);
                }
                if row.double_clicked() {
                    edit_beam(app, id, *beam);
                }
                row.context_menu(|ui| beam_menu(app, ui, id, *beam));
            }
        });
    let response = header.header_response;
    response.context_menu(|ui| frame_menu(app, ui, study, id));
    response.on_hover_text("Right-click to change these beams.");
}

/// Marks a beam in the view.
pub fn select(app: &mut SimpleSimApp, frame: FrameId, beam: u32) {
    let part = crate::thin_scene::frame_part(frame);
    app.setup.idle_part = Some(part);
    app.setup.idle_selection = std::iter::once(simplesim_core::FaceId(beam)).collect();
}

fn edit_beam(app: &mut SimpleSimApp, frame: FrameId, beam: u32) {
    editors::open_beams(app, Some(frame));
    if let Some(editors::Editor::Beams(e)) = app.setup.editor.as_mut()
        && face_point(simplesim_core::FaceId(beam)).is_none()
    {
        e.picked.insert(simplesim_core::BeamId(beam));
    }
}

/// The right-click menu of a beam, in the tree and in the view.
pub fn beam_menu(app: &mut SimpleSimApp, ui: &mut Ui, frame: FrameId, beam: u32) {
    let id = simplesim_core::BeamId(beam);
    let project = app.doc.project();
    let Some(f) = project.frame(frame) else {
        return;
    };
    let Some(old) = f.beam(id).copied() else {
        return;
    };
    let sections: Vec<(CrossSectionId, String)> = (project.cross_sections.iter())
        .map(|s| (s.id, s.name.clone()))
        .collect();
    if ui.button("Change…").clicked() {
        ui.close();
        edit_beam(app, frame, beam);
    }
    ui.menu_button("Cross-section", |ui| {
        for (section, name) in &sections {
            if ui.radio(old.section == Some(*section), name).clicked() {
                ui.close();
                let mut changed = old;
                changed.section = Some(*section);
                editors::apply_and_report(
                    app,
                    Command::UpdateBeams {
                        frame,
                        beams: vec![changed],
                    },
                );
            }
        }
        if ui.button("New cross-section…").clicked() {
            ui.close();
            editors::open_cross_section(app, None);
        }
    });
    if ui.button("Delete beam").clicked() {
        ui.close();
        delete_beam(app, frame, id);
    }
}

/// Deletes a beam and the points that only it ended at.
fn delete_beam(app: &mut SimpleSimApp, frame: FrameId, beam: simplesim_core::BeamId) {
    let Some(f) = app.doc.project().frame(frame) else {
        return;
    };
    let Some(b) = f.beam(beam) else {
        return;
    };
    if f.beams.len() == 1 {
        delete_all(app, frame);
        return;
    }
    let points = [b.a, b.b]
        .into_iter()
        .filter(|p| {
            !f.beams
                .iter()
                .any(|x| x.id != beam && (x.a == *p || x.b == *p))
        })
        .collect();
    editors::apply_and_report(
        app,
        Command::DeleteBeams {
            frame,
            beams: vec![beam],
            points,
        },
    );
}

fn frame_menu(app: &mut SimpleSimApp, ui: &mut Ui, study: StudyId, id: FrameId) {
    if ui.button("Edit…").clicked() {
        ui.close();
        editors::open_beams(app, Some(id));
    }
    let Some(name) = app.doc.project().frame(id).map(|f| f.name.clone()) else {
        return;
    };
    if ui.button("Rename").clicked() {
        ui.close();
        app.setup.rename = Some(RenameDialog { id: id.0, name });
    }
    material_menu(app, ui, study, id);
    crate::reimport::frame_entry(app, ui, id);
    if ui.button("Remove from this study").clicked() {
        ui.close();
        in_study(app, study, id, false);
    }
    if ui.button("Delete").clicked() {
        ui.close();
        delete_all(app, id);
    }
}

/// "Material": the study's again, or one of the project's or the library's.
fn material_menu(app: &mut SimpleSimApp, ui: &mut Ui, study: StudyId, frame: FrameId) {
    let in_project = app.doc.project().materials.clone();
    let mine = app.setup.user_library.materials().to_vec();
    let mut pick = None;
    ui.menu_button("Material", |ui| {
        if ui.button("Same as the study").clicked() {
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
                    for m in simplesim_core::materials::starter_materials()
                        .into_iter()
                        .chain(mine)
                    {
                        if ui.button(&m.name).clicked() {
                            pick = Some(Some(m));
                        }
                    }
                });
        });
    });
    if let Some(material) = pick {
        ui.close();
        match crate::part_material::assign_frame(&mut app.doc, study, frame, material.as_ref()) {
            Ok(text) => app.status_note = text,
            Err(e) => app.error = Some(e.to_string()),
        }
    }
}

fn sections(app: &mut SimpleSimApp, ui: &mut Ui) {
    let list: Vec<(CrossSectionId, String)> = (app.doc.project().cross_sections.iter())
        .map(|s| (s.id, s.name.clone()))
        .collect();
    let header = egui::CollapsingHeader::new(SECTIONS)
        .id_salt(SECTIONS)
        .default_open(list.len() <= 6)
        .show(ui, |ui| {
            for (id, name) in &list {
                let row = ui
                    .add(egui::Label::new(name).truncate().sense(Sense::click()))
                    .on_hover_text("Double-click to change.");
                if row.double_clicked() {
                    editors::open_cross_section(app, Some(*id));
                }
                row.context_menu(|ui| {
                    if ui.button("Edit…").clicked() {
                        ui.close();
                        editors::open_cross_section(app, Some(*id));
                    }
                    if ui.button("Rename").clicked() {
                        ui.close();
                        app.setup.rename = Some(RenameDialog {
                            id: id.0,
                            name: name.clone(),
                        });
                    }
                    if ui.button("Delete").clicked() {
                        ui.close();
                        // The core says why a section in use cannot be deleted.
                        editors::apply_and_report(app, Command::Delete { id: id.0 });
                    }
                });
            }
        });
    header.header_response.context_menu(|ui| {
        if ui.button("New cross-section…").clicked() {
            ui.close();
            editors::open_cross_section(app, None);
        }
    });
}

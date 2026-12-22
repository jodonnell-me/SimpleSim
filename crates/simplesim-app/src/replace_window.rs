//! Replacing the CAD file of an assembly (0.9.4): the window that lists each part with the
//! body of the new file it becomes, lets the user choose where there is no clear match, and
//! shows what happens to faces and items before anything changes. Replace applies
//! `Command::ReplaceBodies`: one undo step.

use egui::{Align2, Context, RichText, Window, vec2};
use egui_phosphor::regular as icons;
use simplesim_core::{PartId, Project, StudyId};
use simplesim_mesh::{BodiesUpdate, CadBody};

use crate::app::SimpleSimApp;
use crate::import_window::size_text;

/// The words for a part whose body is gone.
pub const GONE: &str = "Not in the new file";

/// The 3D studies that new bodies join: those that use a replaced part, else the active
/// one.
fn studies_for(app: &SimpleSimApp, update: &BodiesUpdate) -> Vec<StudyId> {
    let used: Vec<StudyId> = app
        .doc
        .project()
        .studies
        .iter()
        .filter(|s| !s.dimension.is_2d() && update.parts.iter().any(|r| s.has_part(r.part)))
        .map(|s| s.id)
        .collect();
    if !used.is_empty() {
        return used;
    }
    app.doc
        .active_study()
        .filter(|s| !s.dimension.is_2d())
        .map(|s| s.id)
        .into_iter()
        .collect()
}

/// The parts that still need the user's choice: unclear, with no body chosen.
pub fn to_choose(update: &BodiesUpdate) -> Vec<PartId> {
    update
        .unclear
        .iter()
        .copied()
        .filter(|p| update.choice(*p).is_none())
        .collect()
}

/// Applies the replacement as one undo step.
pub fn apply(app: &mut SimpleSimApp, update: &BodiesUpdate) -> Result<(), String> {
    let studies = studies_for(app, update);
    let done = crate::part_edits::apply(&mut app.doc, vec![update.command(studies)])
        .map_err(|e| e.to_string())?;
    let description = done.outcomes.into_iter().next().map(|o| o.description);
    app.setup.close_editor();
    app.setup.idle_selection.clear();
    app.view.zoom_to_fit();
    app.status_note = description.unwrap_or_default();
    crate::parts_scene::show_problems(app, &done.problems);
    Ok(())
}

fn body_text(project: &Project, body: &CadBody) -> String {
    format!("{} ({})", body.label(), size_text(project, body.size))
}

/// Draws the window while a replacement waits.
pub fn show(app: &mut SimpleSimApp, ctx: &Context) {
    let Some(mut update) = app.setup.reimport.bodies.take() else {
        return;
    };
    let project = app.doc.project();
    let area = app.export.view_rect.unwrap_or_else(|| ctx.content_rect());
    let waiting = to_choose(&update);
    let mut chosen: Option<(PartId, Option<u32>)> = None;
    let mut replace = false;
    let mut cancel = false;
    Window::new("Replace with a newer STEP file")
        .collapsible(false)
        .resizable(false)
        .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
        .show(ctx, |ui| {
            ui.set_max_width(560.0);
            ui.label(RichText::new(format!("From {}", update.step.file_name)).strong());
            ui.add_space(4.0);
            egui::ScrollArea::vertical()
                .max_height((area.height() * 0.6).max(160.0))
                .show(ui, |ui| {
                    egui::Grid::new("matches").striped(true).show(ui, |ui| {
                        ui.label(RichText::new("Part").strong());
                        ui.label(RichText::new("Body in the new file").strong());
                        ui.label("");
                        ui.end_row();
                        for r in &update.parts {
                            let name = project.part(r.part).map_or("", |p| p.name.as_str());
                            ui.label(name);
                            let now = update.choice(r.part);
                            let unclear = update.unclear.contains(&r.part);
                            let text = match now.and_then(|j| update.bodies.get(j as usize)) {
                                Some(b) => body_text(project, b),
                                None if unclear => "Choose…".to_string(),
                                None => GONE.to_string(),
                            };
                            egui::ComboBox::from_id_salt(("match", r.part.0))
                                .width(280.0)
                                .selected_text(text)
                                .show_ui(ui, |ui| {
                                    for b in &update.bodies {
                                        let on = now == Some(b.index);
                                        if ui.selectable_label(on, body_text(project, b)).clicked()
                                        {
                                            chosen = Some((r.part, Some(b.index)));
                                        }
                                    }
                                    if ui
                                        .selectable_label(now.is_none() && !unclear, GONE)
                                        .clicked()
                                    {
                                        chosen = Some((r.part, None));
                                    }
                                });
                            if unclear {
                                ui.label(
                                    RichText::new("No clear match: please check")
                                        .color(ui.visuals().warn_fg_color),
                                );
                            } else {
                                ui.label("");
                            }
                            ui.end_row();
                        }
                    });
                    ui.add_space(6.0);
                    match update.report(project) {
                        Ok(report) => {
                            for line in report.lines() {
                                ui.label(line);
                            }
                        }
                        Err(why) => {
                            ui.label(why);
                        }
                    }
                });
            ui.add_space(6.0);
            ui.label(RichText::new("You can undo this with Undo.").weak());
            ui.horizontal(|ui| {
                replace = ui
                    .add_enabled(
                        waiting.is_empty(),
                        egui::Button::new(format!("{} Replace", icons::CHECK)),
                    )
                    .on_hover_text("Use the new file and keep what was found")
                    .on_disabled_hover_text("Choose a body for every part marked Choose…")
                    .clicked();
                cancel = ui
                    .button(format!("{} Cancel", icons::X))
                    .on_hover_text("Keep the old file")
                    .clicked();
            });
        });
    if let Some((part, body)) = chosen {
        update.choose(app.doc.project(), part, body);
    }
    if replace {
        if let Err(e) = apply(app, &update) {
            app.error = Some(format!(
                "Could not replace with '{}'. {e}",
                update.step.file_name
            ));
            app.setup.reimport.bodies = Some(update);
        }
    } else if !cancel {
        app.setup.reimport.bodies = Some(update);
    }
}

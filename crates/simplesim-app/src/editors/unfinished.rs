//! A drawing of beams that is not finished is not lost by accident (0.9.6): another editor,
//! a tool that closes it, New, Open or closing the window ask first (OK keeps, Discard,
//! Stay), and Ctrl+Z and Ctrl+Y act on the drawing while it is open.

use egui::{Context, Id, Modal, RichText};

use super::{BeamEditor, Editor};
use crate::app::{Discard, SimpleSimApp};

/// The question that is on screen.
pub struct Asking {
    drawing: Box<BeamEditor>,
    /// What waits for the answer besides what is open already (New, Open, …).
    then: Option<Discard>,
}

/// The unfinished drawing that is open (also one that waits behind the cross-section
/// editor).
fn open_drawing(app: &SimpleSimApp) -> Option<&BeamEditor> {
    let editor = match &app.setup.editor {
        Some(Editor::Beams(e)) => Some(e),
        Some(Editor::CrossSection(_)) => match app.setup.suspended.as_deref() {
            Some(Editor::Beams(e)) => Some(e),
            _ => None,
        },
        _ => None,
    };
    editor.map(|e| &**e).filter(|e| e.unfinished())
}

/// A copy of it, to keep.
fn copy_of_drawing(app: &SimpleSimApp) -> Option<Box<BeamEditor>> {
    open_drawing(app).map(|e| Box::new(BeamEditor::clone(e)))
}

/// Keeps a copy of the unfinished drawing. Call after anything that may have changed it.
pub fn remember(app: &mut SimpleSimApp) {
    match &app.setup.editor {
        Some(Editor::Beams(_)) => {
            app.setup.drawing = copy_of_drawing(app);
        }
        Some(Editor::CrossSection(_)) if open_drawing(app).is_some() => {
            app.setup.drawing = copy_of_drawing(app);
        }
        _ => {}
    }
}

/// Asks when something else took the place of the unfinished drawing. Call once a frame,
/// before the panels are drawn.
pub fn check(app: &mut SimpleSimApp) {
    let Some(token) = app.setup.drawing.as_ref().map(|d| d.token) else {
        return;
    };
    let there = match (&app.setup.editor, app.setup.suspended.as_deref()) {
        (Some(Editor::Beams(e)), _) => e.token == token,
        (Some(Editor::CrossSection(_)), Some(Editor::Beams(e))) => e.token == token,
        _ => false,
    };
    if there {
        return;
    }
    if matches!(app.setup.suspended.as_deref(), Some(Editor::Beams(e)) if e.token == token) {
        app.setup.suspended = None;
    }
    if let Some(drawing) = app.setup.drawing.take() {
        app.setup.asking = Some(Asking {
            drawing,
            then: None,
        });
    }
}

/// Before New, Open or closing the window: asks about an unfinished drawing first. True
/// when the question is up and `what` has to wait.
pub fn hold(app: &mut SimpleSimApp, what: Discard) -> bool {
    if app.setup.asking.is_some() {
        return true;
    }
    let Some(drawing) = copy_of_drawing(app) else {
        return false;
    };
    app.setup.close_editor();
    app.setup.drawing = None;
    app.setup.asking = Some(Asking {
        drawing,
        then: Some(what),
    });
    true
}

/// Ctrl+Z and Ctrl+Y while beams are drawn act on the drawing, never on the project (that
/// would close the editor). True when the editor took it.
pub fn undo_redo(app: &mut SimpleSimApp, redo: bool) -> bool {
    let waiting = open_drawing(app).is_some();
    match app.setup.editor.as_mut() {
        Some(Editor::Beams(e)) => {
            let done = if redo { e.redo() } else { e.undo() };
            app.status_note = match (done, redo) {
                (true, false) => "Took back the last step of the drawing",
                (true, true) => "Did the step of the drawing again",
                (false, false) => {
                    "Nothing to take back in this drawing. Close it to undo earlier steps"
                }
                (false, true) => "Nothing to do again in this drawing",
            }
            .to_owned();
            remember(app);
            if app
                .setup
                .drawing
                .as_ref()
                .is_some_and(|_| open_drawing(app).is_none())
            {
                app.setup.drawing = None;
            }
            true
        }
        Some(Editor::CrossSection(_)) if waiting => {
            app.status_note = "Close the cross-section first.".to_owned();
            true
        }
        _ => false,
    }
}

/// Goes back to the drawing.
fn stay(app: &mut SimpleSimApp, drawing: Box<BeamEditor>) {
    crate::measure::close(app);
    super::section::close_panel(app);
    if let Some(study) = drawing.study {
        app.doc.set_active_study(study);
    }
    app.setup.drawing = Some(Box::new(BeamEditor::clone(&drawing)));
    app.setup.editor = Some(Editor::Beams(drawing));
}

/// The question, while it is up.
pub fn dialog(app: &mut SimpleSimApp, ctx: &Context) {
    let Some(asking) = app.setup.asking.take() else {
        return;
    };
    let commands = asking.drawing.commands(app.doc.project());
    let mut answer = None;
    Modal::new(Id::unique("unfinished beams question")).show(ctx, |ui| {
        ui.set_width(380.0);
        ui.label(
            RichText::new("Keep the beams you are drawing?")
                .strong()
                .size(16.0),
        );
        ui.add_space(4.0);
        ui.label("OK keeps them, Discard throws the drawing away, Stay goes back to it.");
        if let Err(why) = &commands {
            ui.label(
                RichText::new(format!("They cannot be kept yet. {why}"))
                    .color(ui.visuals().warn_fg_color),
            );
        }
        ui.add_space(10.0);
        ui.horizontal(|ui| {
            let ok = egui::Button::new(RichText::new("OK").strong());
            if ui.add_enabled(commands.is_ok(), ok).clicked() {
                answer = Some(Answer::Keep);
            }
            if ui.button("Discard").clicked() {
                answer = Some(Answer::Discard);
            }
            if ui.button("Stay").clicked() {
                answer = Some(Answer::Stay);
            }
        });
    });
    match (answer, commands) {
        (Some(Answer::Stay), _) => stay(app, asking.drawing),
        (Some(Answer::Discard), _) => {
            if let Some(what) = asking.then {
                app.request_discard_in(what, Some(ctx));
            }
        }
        (Some(Answer::Keep), Ok(commands)) => {
            let description = asking.drawing.description();
            match super::apply_commands(app, commands, &description) {
                Ok(()) => {
                    if let Some(what) = asking.then {
                        app.request_discard_in(what, Some(ctx));
                    }
                }
                Err(why) => {
                    app.error = Some(why);
                    stay(app, asking.drawing);
                }
            }
        }
        _ => app.setup.asking = Some(asking),
    }
}

/// The three answers.
#[derive(Clone, Copy)]
enum Answer {
    Keep,
    Discard,
    Stay,
}

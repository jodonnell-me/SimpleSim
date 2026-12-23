//! The "Import parts" window (0.9.4): a CAD file with several solid bodies lists them with
//! a tick each, all ticked at the start. Pointing at a row lights the body up in the 3D
//! view. Each ticked body becomes its own part, at its place in the file.

use std::sync::Arc;

use egui::{Align2, Context, RichText, Window, vec2};
use simplesim_core::{PartId, Project, Quantity};
use simplesim_mesh::CadBody;

use crate::app::SimpleSimApp;
use crate::import;
use crate::view3d::{AssemblyScene, PartDisplay, ScenePart};

/// The open window.
pub struct BodiesChoice {
    /// The file the bodies are from.
    pub file_name: String,
    bytes: Vec<u8>,
    /// The bodies of the file.
    pub bodies: Vec<CadBody>,
    displays: Vec<Arc<PartDisplay>>,
    /// The tick of each body.
    pub ticked: Vec<bool>,
    /// The body whose row the pointer is on.
    pub hover: Option<usize>,
}

/// The stand-in id of body `i` in the preview: parts that are not in the project yet.
fn preview_id(i: usize) -> PartId {
    PartId(u64::MAX - i as u64)
}

impl BodiesChoice {
    /// The window for these bodies, all ticked.
    pub fn new(file_name: String, bytes: Vec<u8>, bodies: Vec<CadBody>) -> Self {
        let displays = bodies
            .iter()
            .map(|b| Arc::new(PartDisplay::new(Arc::new(b.part.display.clone()))))
            .collect();
        let ticked = vec![true; bodies.len()];
        Self {
            file_name,
            bytes,
            bodies,
            displays,
            ticked,
            hover: None,
        }
    }

    /// What the 3D view shows meanwhile: the bodies, unticked ones see-through.
    pub fn scene(&self) -> AssemblyScene {
        let ids: Vec<PartId> = (0..self.bodies.len()).map(preview_id).collect();
        let parts = ids
            .iter()
            .zip(&self.displays)
            .zip(&self.ticked)
            .map(|((id, display), ticked)| ScenePart {
                id: *id,
                display: Arc::clone(display),
                offset: Default::default(),
                see_through: !ticked,
            })
            .collect();
        AssemblyScene { parts, all: ids }
    }

    /// The preview part to light up.
    pub fn lit(&self) -> Option<PartId> {
        self.hover.map(preview_id)
    }

    /// The indices of the ticked bodies.
    pub fn chosen(&self) -> Vec<u32> {
        self.bodies
            .iter()
            .zip(&self.ticked)
            .filter(|(_, t)| **t)
            .map(|(b, _)| b.index)
            .collect()
    }
}

/// "40 × 40 × 10 mm" in the project's display units.
pub fn size_text(project: &Project, size: [f64; 3]) -> String {
    let units = project.display_units;
    let side = |v: f64| {
        let v = units.to_display(Quantity::Length, v);
        // Three decimals at most, without trailing zeros.
        format!("{}", (v * 1000.0).round() / 1000.0 + 0.0)
    };
    format!(
        "{} × {} × {} {}",
        side(size[0]),
        side(size[1]),
        side(size[2]),
        units.unit_label(Quantity::Length)
    )
}

/// Draws the window while it is open.
pub fn show(app: &mut SimpleSimApp, ctx: &Context) {
    let Some(mut choice) = app.setup.choose_bodies.take() else {
        return;
    };
    let project = app.doc.project();
    let two_d = app.doc.active_study().is_some_and(|s| s.dimension.is_2d());
    let area = app.export.view_rect.unwrap_or_else(|| ctx.content_rect());
    // Right of the work tree and inside the 3D view, so that the tree, the status line and
    // the study manager stay clear.
    let left = crate::layout::work_tree::right_inset(app) + 12.0;
    let mut accept = false;
    let mut cancel = false;
    let mut hover = None;
    Window::new("Import parts")
        .collapsible(false)
        .resizable(false)
        .pivot(Align2::LEFT_BOTTOM)
        .default_pos(area.left_bottom() + vec2(left, -8.0))
        .constrain_to(area)
        .show(ctx, |ui| {
            ui.label(format!(
                "'{}' has {} solid bodies. Each ticked body becomes its own part.",
                choice.file_name,
                choice.bodies.len()
            ));
            ui.add_space(4.0);
            egui::ScrollArea::vertical()
                // The heading, the sentence and the buttons need the rest of the height.
                .max_height((area.height() - 190.0).clamp(60.0, 360.0))
                .show(ui, |ui| {
                    egui::Grid::new("bodies").striped(true).show(ui, |ui| {
                        ui.label(RichText::new("Name").strong());
                        ui.label(RichText::new("Size X × Y × Z").strong());
                        ui.end_row();
                        for (i, body) in choice.bodies.iter().enumerate() {
                            let tick = ui.checkbox(&mut choice.ticked[i], body.label());
                            let size = ui.label(size_text(project, body.size));
                            if tick.hovered() || size.hovered() {
                                hover = Some(i);
                            }
                            ui.end_row();
                        }
                    });
                });
            let count = choice.chosen().len();
            let refused = two_d && count > 1;
            if refused {
                ui.label(RichText::new(import::ONE_PART_2D).color(ui.visuals().warn_fg_color));
            }
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                let text = match count {
                    1 => "Import 1 part".to_string(),
                    n => format!("Import {n} parts"),
                };
                accept = ui
                    .add_enabled(count > 0 && !refused, egui::Button::new(text))
                    .clicked();
                cancel = ui.button("Cancel").clicked();
            });
        });
    choice.hover = hover;
    if cancel {
        app.status_note = "Import cancelled".into();
        app.view.zoom_to_fit();
    } else if accept {
        apply(app, choice);
    } else {
        app.setup.choose_bodies = Some(choice);
    }
}

/// Imports the ticked bodies (one undo step).
pub fn apply(app: &mut SimpleSimApp, choice: BodiesChoice) {
    let chosen = choice.chosen();
    let added = import::add_bodies(
        &mut app.doc,
        &choice.file_name,
        choice.bytes.clone(),
        &choice.bodies,
        &chosen,
    );
    match added {
        Ok(parts) => {
            let ticked = choice
                .bodies
                .iter()
                .zip(&choice.displays)
                .zip(&choice.ticked)
                .filter(|(_, t)| **t);
            for (((_, display), _), part) in ticked.zip(&parts) {
                app.parts
                    .insert_ready(app.doc.project(), *part, Arc::clone(&display.mesh));
            }
            app.view.zoom_to_fit();
            app.status_note = match parts.len() {
                1 => "Added 1 part".to_string(),
                n => format!("Added {n} parts"),
            };
        }
        Err(e) => {
            app.error = Some(format!("Could not add '{}'. {e}", choice.file_name));
            app.setup.choose_bodies = Some(choice);
        }
    }
}

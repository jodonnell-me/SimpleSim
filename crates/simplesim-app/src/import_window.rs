//! The "Import parts" window (0.9.4): a CAD file with several solid bodies lists them with
//! a tick each, all ticked at the start. Pointing at a row lights the body up in the 3D
//! view. Each ticked body becomes its own part, at its place in the file.

use std::sync::Arc;

use egui::{Align2, Context, RichText, Window, vec2};
use simplesim_core::{BeamFrame, FrameId, PartId, Project, Quantity};
use simplesim_mesh::{CadBody, CadFile, CadLines, CadSurfaces};

use crate::app::SimpleSimApp;
use crate::import;
use crate::view3d::thin::frame_display;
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
    /// The loose surfaces of the file, their tick and their thickness as typed.
    pub surfaces: Option<Surfaces>,
    /// The loose lines of the file and their tick.
    pub lines: Option<Lines>,
    /// What the user should know about the file.
    pub notes: Vec<String>,
    /// The bodies were made from the surfaces: one or the other.
    sewn: bool,
}

/// The surfaces offered by the window.
pub struct Surfaces {
    /// What was read.
    pub found: CadSurfaces,
    display: Arc<PartDisplay>,
    /// Import them.
    pub ticked: bool,
    /// Their thickness as typed, in display units.
    pub thickness: String,
}

/// The lines offered by the window.
pub struct Lines {
    /// What was read.
    pub found: CadLines,
    display: Arc<PartDisplay>,
    /// Import them.
    pub ticked: bool,
}

/// The drawing of lines: thin rods, as beams without a cross-section are drawn.
fn line_display(lines: &CadLines) -> Arc<PartDisplay> {
    let frame = BeamFrame {
        id: FrameId(0),
        name: String::new(),
        points: lines.points.clone(),
        beams: lines.beams.clone(),
        source: None,
    };
    let mesh = frame_display(&Project::new(""), &frame, false);
    Arc::new(PartDisplay::new(Arc::new(mesh)))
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
            surfaces: None,
            lines: None,
            notes: Vec::new(),
            sewn: false,
        }
    }

    /// The window for a file with surfaces or lines: solids are ticked at the start when
    /// there are any.
    pub fn of_file(file_name: String, bytes: Vec<u8>, cad: CadFile) -> Self {
        let solids = !cad.bodies.is_empty();
        let mut choice = Self::new(file_name, bytes, cad.bodies);
        choice.sewn = cad.sewn;
        choice.notes = cad.notes;
        choice.surfaces = cad.surfaces.map(|found| Surfaces {
            display: Arc::new(PartDisplay::new(Arc::new(found.part.display.clone()))),
            found,
            ticked: !solids,
            thickness: String::new(),
        });
        choice.lines = cad.lines.map(|found| {
            choice.notes.extend(found.notes.clone());
            Lines {
                display: line_display(&found),
                found,
                ticked: !solids,
            }
        });
        choice
    }

    /// True when the file has surfaces or lines.
    pub fn is_mixed(&self) -> bool {
        self.surfaces.is_some() || self.lines.is_some()
    }

    /// The typed thickness of the surfaces in mm, or why Import is off.
    pub fn thickness(&self, project: &Project) -> Result<Option<f64>, String> {
        let Some(s) = self.surfaces.as_ref().filter(|s| s.ticked) else {
            return Ok(None);
        };
        let units = project.display_units;
        crate::editors::value_of(&s.thickness)
            .filter(|v| *v > 0.0)
            .map(|v| Some(units.from_display(Quantity::Length, v)))
            .ok_or_else(|| {
                format!(
                    "Type the thickness of the surfaces in {}.",
                    units.unit_label(Quantity::Length)
                )
            })
    }

    /// What the 3D view shows meanwhile: the bodies, unticked ones see-through.
    pub fn scene(&self) -> AssemblyScene {
        let bodies = (self.displays.iter().zip(&self.ticked)).map(|(d, t)| (d, *t));
        let rest = (self.surfaces.iter().map(|s| (&s.display, s.ticked)))
            .chain(self.lines.iter().map(|l| (&l.display, l.ticked)));
        let all: Vec<_> = bodies.chain(rest).collect();
        let ids: Vec<PartId> = (0..all.len()).map(preview_id).collect();
        let parts = ids
            .iter()
            .zip(all)
            .map(|(id, (display, ticked))| ScenePart {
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
            if choice.is_mixed() {
                ui.label(format!("Tick what to import from '{}'.", choice.file_name));
            } else {
                ui.label(format!(
                    "'{}' has {} solid bodies. Each ticked body becomes its own part.",
                    choice.file_name,
                    choice.bodies.len()
                ));
            }
            ui.add_space(4.0);
            egui::ScrollArea::vertical()
                // The heading, the sentence and the buttons need the rest of the height.
                .max_height((area.height() - 190.0).clamp(60.0, 360.0))
                .show(ui, |ui| {
                    rows(&mut choice, project, ui, &mut hover);
                });
            let count = choice.chosen().len();
            let surfaces = choice.surfaces.as_ref().is_some_and(|s| s.ticked);
            let lines = choice.lines.as_ref().is_some_and(|l| l.ticked);
            let why = if two_d && (surfaces || lines) {
                Some(import::SHELLS_NOT_IN_2D.to_owned())
            } else if two_d && count > 1 {
                Some(import::ONE_PART_2D.to_owned())
            } else {
                choice.thickness(project).err()
            };
            if let Some(why) = &why {
                ui.label(RichText::new(why).color(ui.visuals().warn_fg_color));
            }
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                let text = match count {
                    _ if choice.is_mixed() => "Import".to_string(),
                    1 => "Import 1 part".to_string(),
                    n => format!("Import {n} parts"),
                };
                let any = count > 0 || surfaces || lines;
                accept = ui
                    .add_enabled(any && why.is_none(), egui::Button::new(text))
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

/// The tick list: bodies, then surfaces with their thickness, then lines, then what the
/// reader says about the file.
fn rows(
    choice: &mut BodiesChoice,
    project: &Project,
    ui: &mut egui::Ui,
    hover: &mut Option<usize>,
) {
    let unit = project.display_units.unit_label(Quantity::Length);
    let count = |n: usize, one: &str| match n {
        1 => format!("1 {one}"),
        n => format!("{n} {one}s"),
    };
    let mut bodies_ticked = false;
    if !choice.bodies.is_empty() {
        egui::Grid::new("bodies").striped(true).show(ui, |ui| {
            ui.label(RichText::new("Name").strong());
            ui.label(RichText::new("Size X × Y × Z").strong());
            ui.end_row();
            for (i, body) in choice.bodies.iter().enumerate() {
                let tick = ui.checkbox(&mut choice.ticked[i], body.label());
                bodies_ticked |= tick.changed() && choice.ticked[i];
                let size = ui.label(size_text(project, body.size));
                if tick.hovered() || size.hovered() {
                    *hover = Some(i);
                }
                ui.end_row();
            }
        });
    }
    let sewn = choice.sewn;
    let first = choice.bodies.len();
    if let Some(s) = &mut choice.surfaces {
        ui.add_space(4.0);
        let n = count(s.found.part.faces.len(), "surface");
        let tick = ui.checkbox(&mut s.ticked, format!("{n}, calculated as a shell"));
        if tick.hovered() {
            *hover = Some(first);
        }
        // A closed skin is one solid or one shell, not both.
        if sewn && tick.changed() && s.ticked {
            choice.ticked.iter_mut().for_each(|t| *t = false);
        }
        if sewn && bodies_ticked {
            s.ticked = false;
        }
        ui.horizontal(|ui| {
            ui.add_space(22.0);
            ui.label(format!("Thickness ({unit})"));
            ui.add(egui::TextEdit::singleline(&mut s.thickness).desired_width(60.0));
        });
    }
    let next = first + usize::from(choice.surfaces.is_some());
    if let Some(l) = &mut choice.lines {
        ui.add_space(4.0);
        let n = count(l.found.lines.len(), "line");
        if ui
            .checkbox(&mut l.ticked, format!("{n}, calculated as beams"))
            .hovered()
        {
            *hover = Some(next);
        }
    }
    for note in &choice.notes {
        ui.add_space(4.0);
        ui.label(RichText::new(crate::glyphs::glyphs(note)).color(ui.visuals().warn_fg_color));
    }
}

/// Imports the ticked bodies (one undo step).
pub fn apply(app: &mut SimpleSimApp, choice: BodiesChoice) {
    if choice.is_mixed() {
        apply_mixed(app, choice);
        return;
    }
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

/// Imports the ticked bodies, surfaces and lines of a file with surfaces or lines.
fn apply_mixed(app: &mut SimpleSimApp, choice: BodiesChoice) {
    let chosen = choice.chosen();
    let added = choice.thickness(app.doc.project()).and_then(|thickness| {
        let surfaces = choice.surfaces.as_ref().filter(|s| s.ticked);
        let what = import::Mixed {
            bodies: &choice.bodies,
            ticked: &chosen,
            surfaces: surfaces.map(|s| &s.found).zip(thickness),
            lines: (choice.lines.as_ref())
                .filter(|l| l.ticked)
                .map(|l| &l.found),
        };
        import::add_mixed(&mut app.doc, &choice.file_name, choice.bytes.clone(), &what)
    });
    match added {
        Ok(added) => {
            let ticked = (choice.displays.iter().zip(&choice.ticked)).filter(|(_, t)| **t);
            for ((display, _), part) in ticked.zip(&added.bodies) {
                app.parts
                    .insert_ready(app.doc.project(), *part, Arc::clone(&display.mesh));
            }
            if let (Some(part), Some(s)) = (added.surface, &choice.surfaces) {
                app.parts
                    .insert_ready(app.doc.project(), part, Arc::clone(&s.display.mesh));
            }
            app.view.zoom_to_fit();
            app.status_note = format!("Imported '{}'", choice.file_name);
        }
        Err(e) => {
            app.error = Some(format!("Could not add '{}'. {e}", choice.file_name));
            app.setup.choose_bodies = Some(choice);
        }
    }
}

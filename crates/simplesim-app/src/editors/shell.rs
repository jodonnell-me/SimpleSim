//! The Shell editor (0.9.6): pick the faces of a thin solid (one side of the sheet), see the
//! measured thickness and change it, face by face. A part from a file with surfaces is
//! edited here too: it needs typed thicknesses, and Advanced mode says whether a surface is
//! the middle, the top or the bottom of the sheet.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::Duration;

use egui::{Context, RichText, Ui};
use simplesim_core::run::RunControl;
use simplesim_core::{
    Command, DisplayUnits, FaceId, PartEdgeId, PartId, Project, Quantity, ShellFace, ShellSource,
    SurfacePosition,
};

use super::number_box::{self, Kept};
use super::{Click, HelpArea, Verdict, face_label, header};
use crate::app::SimpleSimApp;
use crate::settings::UiMode;

/// Why a shell cannot be made in a 2D study.
pub const NOT_IN_2D: &str =
    "Shells work in 3D studies only. Choose a 3D study, or start one with New study.";

/// What measuring the picked faces found.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Measured {
    /// The measured thickness of each face; `None` where it is not one number (mm).
    pub thickness: BTreeMap<FaceId, Option<f64>>,
    /// The CAD edges of the faces.
    pub edges: Vec<PartEdgeId>,
    /// What the user should know.
    pub notes: Vec<String>,
}

type Answer = Result<Measured, String>;

struct Job {
    faces: BTreeSet<FaceId>,
    control: RunControl,
    rx: Receiver<Answer>,
}

impl Drop for Job {
    fn drop(&mut self) {
        self.control.cancel();
    }
}

/// The state of the Shell editor.
pub struct ShellEditor {
    /// The part.
    pub part: PartId,
    /// True for a part from a file with surfaces only.
    pub surface_file: bool,
    was_shell: bool,
    /// The faces of the shell.
    pub faces: BTreeSet<FaceId>,
    /// Typed thicknesses, in display units (empty or absent: the measured one).
    pub typed: BTreeMap<FaceId, String>,
    /// The typed thicknesses the shell has now, as put in the boxes.
    kept: BTreeMap<FaceId, Kept>,
    /// The units the boxes are in.
    units: DisplayUnits,
    /// The value to give every face.
    pub all: String,
    /// Where the surface of a file lies in the sheet.
    pub position: BTreeMap<FaceId, SurfacePosition>,
    /// The last measurement and the faces it was made for.
    pub measured: Option<(BTreeSet<FaceId>, Answer)>,
    job: Option<Job>,
}

impl ShellEditor {
    /// The editor for `part`, with what its shell has now.
    pub fn new(project: &Project, part: PartId) -> Option<Self> {
        let p = project.part(part)?;
        let units = project.display_units;
        let shell = p.shell.as_ref();
        let surface_file = shell.is_some_and(|s| s.source == ShellSource::SurfaceFile);
        let mut editor = Self {
            part,
            surface_file,
            was_shell: shell.is_some(),
            faces: BTreeSet::new(),
            typed: BTreeMap::new(),
            kept: BTreeMap::new(),
            units,
            all: String::new(),
            position: BTreeMap::new(),
            measured: None,
            job: None,
        };
        if let Some(shell) = shell {
            for f in &shell.faces {
                editor.faces.insert(f.face);
                if let Some(t) = f.typed {
                    let kept = Kept::new(units, t);
                    editor.typed.insert(f.face, kept.text.clone());
                    editor.kept.insert(f.face, kept);
                }
                if let Some(x) = f.position {
                    editor.position.insert(f.face, x);
                }
            }
            // What is stored need not be measured again. No edges stored: not measured yet.
            if !surface_file && !shell.edges.is_empty() {
                editor.measured = Some((
                    editor.faces.clone(),
                    Ok(Measured {
                        thickness: shell.faces.iter().map(|f| (f.face, f.measured)).collect(),
                        edges: shell.edges.clone(),
                        notes: Vec::new(),
                    }),
                ));
            }
        }
        Some(editor)
    }

    /// The project's units changed: the boxes keep their lengths.
    pub fn set_units(&mut self, units: DisplayUnits) {
        if units == self.units {
            return;
        }
        for (face, text) in &mut self.typed {
            let kept = self.kept.remove(face);
            if let Some(new) = number_box::follow_units(text, kept, self.units, units) {
                self.kept.insert(*face, new);
            }
        }
        number_box::follow_units(&mut self.all, None, self.units, units);
        self.units = units;
    }

    /// True while the thickness is being measured.
    pub fn is_measuring(&self) -> bool {
        !self.surface_file
            && !self.faces.is_empty()
            && !(self.measured.as_ref()).is_some_and(|(f, _)| *f == self.faces)
    }

    /// Takes a finished measurement and starts one for faces that have none.
    pub fn measure(&mut self, project: &Project, ctx: Option<&Context>) {
        if let Some(job) = &self.job {
            let answer = match job.rx.try_recv() {
                Ok(answer) => Some(answer),
                Err(TryRecvError::Empty) => None,
                Err(TryRecvError::Disconnected) => {
                    Some(Err("Measuring the thickness stopped unexpectedly.".into()))
                }
            };
            if let Some(answer) = answer {
                self.measured = Some((job.faces.clone(), answer));
                self.job = None;
            }
        }
        if !self.is_measuring() {
            self.job = None;
            return;
        }
        if self.job.as_ref().is_some_and(|j| j.faces == self.faces) {
            if let Some(ctx) = ctx {
                ctx.request_repaint_after(Duration::from_millis(100));
            }
            return;
        }
        let Some(part) = project.part(self.part).cloned() else {
            return;
        };
        let faces: Vec<FaceId> = self.faces.iter().copied().collect();
        let units = project.display_units;
        let control = RunControl::default();
        let (tx, rx) = channel();
        let stop = control.clone();
        let spawned = simplesim_mesh::background::spawn("measure-thickness", move || {
            let _ = tx.send(measure(&part, &faces, units, &stop));
        });
        match spawned {
            Ok(_) => {
                self.job = Some(Job {
                    faces: self.faces.clone(),
                    control,
                    rx,
                });
                if let Some(ctx) = ctx {
                    ctx.request_repaint_after(Duration::from_millis(100));
                }
            }
            Err(e) => {
                let why = format!("Could not start measuring the thickness. {e}");
                self.measured = Some((self.faces.clone(), Err(why)));
            }
        }
    }

    /// The measurement that fits the picked faces.
    fn current(&self) -> Option<&Answer> {
        (self.measured.as_ref())
            .filter(|(f, _)| *f == self.faces)
            .map(|(_, a)| a)
    }

    /// The measured thickness of a face (mm), also of an earlier pick.
    pub fn measured_of(&self, face: FaceId) -> Option<f64> {
        let (_, answer) = self.measured.as_ref()?;
        answer
            .as_ref()
            .ok()?
            .thickness
            .get(&face)
            .copied()
            .flatten()
    }

    /// Gives every picked face the typed value.
    pub fn give_all(&mut self) {
        for f in &self.faces {
            self.typed.insert(*f, self.all.clone());
        }
    }

    /// The faces and edges OK would send, or why OK is off.
    pub fn shell(&self, project: &Project) -> Result<(Vec<ShellFace>, Vec<PartEdgeId>), String> {
        if self.faces.is_empty() {
            return Err("Click the faces of the thin sheet, on one side only.".into());
        }
        let part = project.part(self.part).ok_or("The part is gone.")?;
        let measured = if self.surface_file {
            None
        } else {
            match self.current() {
                None => return Err("Measuring the thickness…".into()),
                Some(Err(why)) => return Err(why.clone()),
                Some(Ok(m)) => Some(m),
            }
        };
        let units = project.display_units;
        let mut faces = Vec::new();
        for &face in &self.faces {
            let mut f = ShellFace::new(face);
            f.measured = measured.and_then(|m| m.thickness.get(&face).copied().flatten());
            let text = self.typed.get(&face).map_or("", |t| t.trim());
            if !text.is_empty() {
                let mm = number_box::length_of(units, text, self.kept.get(&face));
                f.typed = Some(mm.filter(|v| *v > 0.0).ok_or_else(|| {
                    format!(
                        "The thickness of face {} must be a number above zero.",
                        face.0
                    )
                })?);
            }
            if f.thickness().is_none() {
                return Err(format!("Type the thickness of face {}.", face.0));
            }
            if self.surface_file {
                f.position = self.position.get(&face).copied();
            }
            faces.push(f);
        }
        let edges = match measured {
            Some(m) => m.edges.clone(),
            None => part.edges.iter().map(|e| e.id).collect(),
        };
        Ok((faces, edges))
    }

    /// The commands OK applies (none when nothing changed), or why OK is off.
    pub fn commands(&self, project: &Project) -> Result<Vec<Command>, String> {
        let (faces, edges) = self.shell(project)?;
        // Nothing edited: no undo step, and Redo stays.
        let now = project.part(self.part).and_then(|p| p.shell.as_ref());
        if now.is_some_and(|s| same_faces(&s.faces, &faces) && s.edges == edges) {
            return Ok(Vec::new());
        }
        let command = Command::SetPartShell {
            part: self.part,
            faces,
            edges,
        };
        super::picks::plan(project, |g| g.apply(command).map(drop))
    }

    /// OK's state.
    pub fn verdict(&self, project: &Project) -> Verdict {
        self.commands(project).map(|c| c.into_iter().next())
    }

    /// The name of the undo step.
    pub fn description(&self, project: &Project) -> String {
        let name = project.part(self.part).map_or("", |p| p.name.as_str());
        format!("Set the shell of '{name}'")
    }
}

/// The same faces with the same values, in any order.
fn same_faces(a: &[ShellFace], b: &[ShellFace]) -> bool {
    a.len() == b.len() && a.iter().all(|f| b.contains(f))
}

/// Measures the faces, as the background thread does.
fn measure(
    part: &simplesim_core::Part,
    faces: &[FaceId],
    units: DisplayUnits,
    control: &RunControl,
) -> Answer {
    let picked =
        simplesim_mesh::pick_shell(part, faces, units, control).map_err(|e| e.to_string())?;
    Ok(Measured {
        thickness: (picked.faces.iter())
            .map(|f| (f.face, f.measured))
            .collect(),
        edges: picked.edges,
        notes: picked.notes,
    })
}

/// Draws the editor. True when "Calculate as a solid again" was clicked.
pub fn draw(
    editor: &mut ShellEditor,
    project: &Project,
    ui: &mut Ui,
    mode: UiMode,
    verdict: &Verdict,
    solid_again: &mut bool,
) -> Click {
    let click = header(ui, "Shell", verdict, HelpArea::Shells);
    let Some(part) = project.part(editor.part) else {
        return click;
    };
    let units = project.display_units;
    let unit = units.unit_label(Quantity::Length);
    ui.label(format!("Part '{}'", part.name));
    ui.label(
        RichText::new(if editor.surface_file {
            "The file has surfaces without a thickness: type it."
        } else {
            "Click the faces of the thin sheet, on one side only. The shell is made half the \
             thickness below them."
        })
        .weak(),
    );
    ui.add_space(4.0);
    ui.label(RichText::new(format!("Faces and thickness ({unit})")).strong());
    let mut remove = None;
    egui::Grid::new("shell_faces").show(ui, |ui| {
        for &face in &editor.faces {
            let kind = part.faces.iter().find(|f| f.id == face).map(|f| f.kind);
            ui.label(face_label(face, kind));
            let hint = editor.measured_of(face).map_or_else(
                || "type it".to_owned(),
                |t| number_box::length_text(units, t),
            );
            let text = editor.typed.entry(face).or_default();
            number_box::show(ui, text, &hint, 56.0);
            if ui.small_button("×").clicked() {
                remove = Some(face);
            }
            ui.end_row();
        }
    });
    if let Some(face) = remove {
        editor.faces.remove(&face);
    }
    if editor.faces.is_empty() {
        ui.label(RichText::new("No faces picked yet.").weak());
    } else if !editor.surface_file {
        let text = if editor.is_measuring() {
            "Measuring the thickness…"
        } else {
            "Grey numbers are measured. Type a number to use another thickness."
        };
        ui.label(RichText::new(text).weak());
    }
    if editor.faces.len() > 1 {
        ui.horizontal(|ui| {
            ui.label("All faces");
            number_box::show(ui, &mut editor.all, "", 56.0);
            if ui.button("Set all").clicked() {
                editor.give_all();
            }
        });
    }
    let set = !editor.position.is_empty();
    if editor.surface_file && !editor.faces.is_empty() && (mode == UiMode::Advanced || set) {
        position_choice(editor, ui);
    }
    let warn = ui.visuals().warn_fg_color;
    match editor.current() {
        Some(Err(why)) => {
            ui.label(RichText::new(why).color(warn));
        }
        Some(Ok(m)) => {
            for note in &m.notes {
                ui.label(RichText::new(crate::glyphs::glyphs(note)).color(warn));
            }
        }
        None => {}
    }
    // What loses faces when OK is clicked.
    if let Ok((faces, edges)) = editor.shell(project)
        && let Ok(lost) = simplesim_core::shell::plan(project, editor.part, &faces, &edges)
    {
        for line in lost {
            ui.label(RichText::new(line).color(warn));
        }
    }
    if editor.was_shell && !editor.surface_file {
        ui.add_space(6.0);
        if ui.button("Calculate as a solid again").clicked() {
            *solid_again = true;
        }
    }
    click
}

fn position_name(p: SurfacePosition) -> &'static str {
    match p {
        SurfacePosition::Middle => "the middle",
        SurfacePosition::Top => "the top",
        SurfacePosition::Bottom => "the bottom",
    }
}

/// "The surface is the middle / top / bottom of the sheet", for the picked faces.
fn position_choice(editor: &mut ShellEditor, ui: &mut Ui) {
    let of = |f: &FaceId| {
        editor
            .position
            .get(f)
            .copied()
            .unwrap_or(SurfacePosition::Middle)
    };
    let mut values = editor.faces.iter().map(of);
    let first = values.next().unwrap_or(SurfacePosition::Middle);
    let same = values.all(|v| v == first);
    ui.add_space(4.0);
    let mut chosen = None;
    ui.label("The surface in the file is");
    egui::ComboBox::from_id_salt("shell_position")
        .selected_text(if same {
            position_name(first)
        } else {
            "not the same for all faces"
        })
        .width(170.0)
        .show_ui(ui, |ui| {
            for p in [
                SurfacePosition::Middle,
                SurfacePosition::Top,
                SurfacePosition::Bottom,
            ] {
                if ui
                    .selectable_label(same && p == first, position_name(p))
                    .clicked()
                {
                    chosen = Some(p);
                }
            }
        });
    ui.label(RichText::new("of the sheet.").weak());
    if let Some(p) = chosen {
        editor.position = editor.faces.iter().map(|f| (*f, p)).collect();
    }
}

/// Opens the editor for a part of the active study, with `face` picked if given.
pub fn open(app: &mut SimpleSimApp, part: PartId, face: Option<FaceId>) {
    let project = app.doc.project();
    if app.doc.active_study().is_some_and(|s| s.dimension.is_2d()) {
        app.status_note = NOT_IN_2D.into();
        return;
    }
    let Some(mut editor) = ShellEditor::new(project, part) else {
        return;
    };
    if project
        .part(part)
        .is_some_and(|p| !p.split_lines.is_empty())
    {
        app.error = Some(
            "This part has split lines, which do not work yet on a part calculated as a shell. \
             Delete the split lines first."
                .into(),
        );
        return;
    }
    editor.faces.extend(face);
    super::show_editor(app, super::Editor::Shell(Box::new(editor)));
}

/// The toolbar and menu entry "Shell": the part of the selected face, the selected part, or
/// the study's first.
pub fn open_for_selection(app: &mut SimpleSimApp) {
    let project = app.doc.project();
    let Some(study) = app.doc.active_study() else {
        app.error = Some("Import a part first.".into());
        return;
    };
    let parts = study.parts();
    let selected = (app.view.lit_part).or_else(|| {
        app.setup
            .idle_part
            .filter(|_| !app.setup.idle_selection.is_empty())
    });
    let part = selected
        .filter(|p| parts.contains(p))
        .or_else(|| parts.first().copied())
        .filter(|p| project.part(*p).is_some());
    let Some(part) = part else {
        app.status_note = if study.dimension.is_2d() {
            NOT_IN_2D.into()
        } else {
            "A shell is made from a part. Use Import part first.".into()
        };
        return;
    };
    let faces = app.setup.idle_selection.clone();
    let of_part = app.setup.idle_part == Some(part);
    open(app, part, None);
    if of_part && let Some(super::Editor::Shell(e)) = app.setup.editor.as_mut() {
        e.faces.extend(faces);
    }
}

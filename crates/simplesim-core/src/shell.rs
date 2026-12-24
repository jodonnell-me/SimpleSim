//! Parts calculated as a shell: a surface with a thickness instead of a solid (file format
//! version 12; owner decisions 2026-12-23, `docs/UI.md`, 0.9.6).
//!
//! # The data
//! [`crate::Part::shell`] is absent for a solid. A shell is made of CAD faces of the part,
//! which keep their numbers, so a load, fixture, group or mesh control on them still means
//! the same. All faces of the file stay in [`crate::Part::faces`]; those that are not in the
//! shell are not calculated, and nothing can be put on them.
//!
//! The faces come from one of two places ([`ShellSource`]):
//! - **picked faces of a thin solid**: the shell is half the thickness below them;
//! - **a file with surfaces only**: the surface is the middle of the sheet, or its top or
//!   bottom ([`SurfacePosition`]).
//!
//! # Thickness
//! A thickness that was typed wins over the measured one. Measuring needs the CAD kernel, so
//! the front end does it and `Command::SetPartShell` carries the result. A face without a
//! thickness is allowed in the project, but [`problems`] names it and it stops a run.
//!
//! # A changed CAD file
//! Faces are found again as for any part ([`crate::reimport`]) and keep their typed
//! thickness and position. Measured thicknesses are cleared, as a face can be the same while
//! the sheet is not: the front end measures again and sends `SetPartShell`. New faces of a
//! surface file join the shell without a thickness (so a run cannot leave them out without a
//! word); new faces of a solid do not, as the user picks those.

use crate::command::{CommandError, Effects};
use crate::ids::*;
use crate::model::*;
use crate::reimport::{EdgeMatch, FaceMatch};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::sync::Arc;

/// How a part is calculated as a shell.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Shell {
    /// Where its faces come from.
    pub source: ShellSource,
    /// Its faces, by face number. Empty only when a replaced CAD file has none of them.
    pub faces: Vec<ShellFace>,
    /// The CAD edges of those faces, for loads, fixtures and joints on edges. Empty when not
    /// known: they are then not checked.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub edges: Vec<PartEdgeId>,
}

/// Where the faces of a shell come from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShellSource {
    /// Picked faces of a thin solid. The shell is half the thickness below them.
    SolidFaces,
    /// The faces of a CAD file with surfaces only.
    SurfaceFile,
}

/// One face of a shell.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ShellFace {
    /// The face.
    pub face: FaceId,
    /// The thickness measured on the solid (mm).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub measured: Option<f64>,
    /// The thickness typed by the user (mm); it wins over the measured one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub typed: Option<f64>,
    /// Where the CAD face is in the sheet; `None`: as at the start (see
    /// [`Shell::position`]). Always `None` for picked faces of a solid.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub position: Option<SurfacePosition>,
}

/// Where the CAD face is in the thickness of the sheet. The top is the side its normal
/// points to (for a solid: the outside).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SurfacePosition {
    /// The CAD face is the middle of the sheet.
    Middle,
    /// The CAD face is the top: the sheet is below it.
    Top,
    /// The CAD face is the bottom: the sheet is above it.
    Bottom,
}

impl SurfacePosition {
    /// How far the middle of the sheet is from the CAD face along the face's normal (mm),
    /// for a sheet of this thickness.
    pub fn middle_offset(self, thickness: f64) -> f64 {
        match self {
            Self::Middle => 0.0,
            Self::Top => -thickness / 2.0,
            Self::Bottom => thickness / 2.0,
        }
    }
}

impl ShellFace {
    /// A face with nothing known yet.
    pub fn new(face: FaceId) -> Self {
        Self {
            face,
            measured: None,
            typed: None,
            position: None,
        }
    }

    /// The thickness to calculate with (mm): the typed one, else the measured one.
    pub fn thickness(&self) -> Option<f64> {
        self.typed.or(self.measured)
    }
}

impl Shell {
    /// The entry of a face; `None` when the face is not in the shell.
    pub fn face(&self, id: FaceId) -> Option<&ShellFace> {
        self.faces.iter().find(|f| f.face == id)
    }

    /// Where a face of this shell is in its sheet.
    pub fn position(&self, face: &ShellFace) -> SurfacePosition {
        face.position.unwrap_or(match self.source {
            ShellSource::SolidFaces => SurfacePosition::Top,
            ShellSource::SurfaceFile => SurfacePosition::Middle,
        })
    }

    /// True when the edge is on the shell, or its edges are not known.
    pub fn has_edge(&self, id: PartEdgeId) -> bool {
        self.edges.is_empty() || self.edges.contains(&id)
    }
}

impl Project {
    /// True when the part is calculated as a shell.
    pub fn is_shell(&self, part: PartId) -> bool {
        self.part(part).is_some_and(|p| p.shell.is_some())
    }
}

/// What must be fixed before a study with this part can run, as whole sentences (empty: it
/// is a solid, or fine).
pub fn problems(part: &Part) -> Vec<String> {
    let Some(shell) = &part.shell else {
        return Vec::new();
    };
    if shell.faces.is_empty() {
        return vec![format!(
            "The shell of part '{}' needs faces: it has none. Pick its faces again.",
            part.name
        )];
    }
    let missing = (shell.faces.iter())
        .filter(|f| f.thickness().is_none())
        .count();
    match missing {
        0 => Vec::new(),
        n => vec![format!(
            "Part '{}' is calculated as a shell, and {} no thickness. Type the thickness.",
            part.name,
            if n == 1 {
                "1 of its faces has".to_string()
            } else {
                format!("{n} of its faces have")
            }
        )],
    }
}

/// The checks of `Project::validate`.
pub(crate) fn check(p: &Project, out: &mut Vec<String>) {
    for part in &p.parts {
        let Some(shell) = &part.shell else { continue };
        let name = &part.name;
        let mut seen = BTreeSet::new();
        for f in &shell.faces {
            if !seen.insert(f.face) {
                out.push(format!(
                    "The shell of part '{name}' has face {} twice.",
                    f.face.0
                ));
            }
            if !part.faces.is_empty() && !part.faces.iter().any(|x| x.id == f.face) {
                out.push(format!(
                    "The shell of part '{name}' uses face {}, which is not on the part.",
                    f.face.0
                ));
            }
            let bad = |t: Option<f64>| t.is_some_and(|t| !(t.is_finite() && t > 0.0));
            if bad(f.typed) || bad(f.measured) {
                out.push(format!(
                    "The shell of part '{name}': a thickness must be a number above zero."
                ));
            }
            if shell.source == ShellSource::SolidFaces && f.position.is_some() {
                out.push(format!(
                    "The shell of part '{name}' is made from faces of a solid, so it always \
                     lies half the thickness below them. Only a surface from a file with \
                     surfaces can be the middle, top or bottom of the sheet."
                ));
            }
        }
        for e in &shell.edges {
            if !part.edges.is_empty() && part.edge(*e).is_none() {
                out.push(format!(
                    "The shell of part '{name}' uses edge {}, which is not on the part.",
                    e.0
                ));
            }
        }
        if !part.split_lines.is_empty() {
            out.push(format!(
                "Part '{name}' has split lines, which do not work yet on a part calculated as a \
                 shell. Delete the split lines, or calculate the part as a solid."
            ));
        }
        for g in p.face_groups.iter().filter(|g| g.part == part.id) {
            for f in g.faces.iter().filter(|f| shell.face(**f).is_none()) {
                out.push(not_in_shell(
                    &format!("Face group '{}'", g.name),
                    "face",
                    f.0,
                    name,
                ));
            }
        }
        for s in p.studies.iter().filter(|s| s.dimension.is_2d()) {
            if s.has_part(part.id) {
                out.push(format!(
                    "Study '{}' is 2D, and shells only work in 3D. Calculate part '{name}' as a \
                     solid, or use a 3D study.",
                    s.name
                ));
            }
        }
    }
}

/// "Load 'Push' uses face 3 of part 'Plate', which is not in its shell."
pub(crate) fn not_in_shell(who: &str, what: &str, id: u32, part: &str) -> String {
    format!("{who} uses {what} {id} of part '{part}', which is not in its shell.")
}

fn no_part(id: PartId) -> CommandError {
    CommandError::NotFound {
        kind: "part",
        id: id.0,
    }
}

/// `Command::AddSurfacePart`.
pub(crate) fn add_surface_part(
    p: &mut Project,
    name: &str,
    step: &StepFile,
    (faces, edges): (&[Face], &[PartEdge]),
    studies: &[StudyId],
    fx: &mut Effects,
) -> Result<(), CommandError> {
    if faces.is_empty() {
        return Err(CommandError::Rejected(format!(
            "The file '{}' has no surfaces.",
            step.file_name
        )));
    }
    let mut shell_faces: Vec<ShellFace> = faces.iter().map(|f| ShellFace::new(f.id)).collect();
    shell_faces.sort_by_key(|f| f.face);
    let id = PartId(p.allocate_id());
    p.parts.push(Part {
        id,
        name: name.to_string(),
        step: step.clone(),
        faces: Arc::new(faces.to_vec()),
        edges: Arc::new(edges.to_vec()),
        split_lines: Vec::new(),
        division: None,
        body: None,
        placement: None,
        file_geometry: None,
        shell: Some(Shell {
            source: ShellSource::SurfaceFile,
            faces: shell_faces,
            edges: edges.iter().map(|e| e.id).collect(),
        }),
    });
    fx.created.push(id.0);
    for study in studies {
        let s = p.study(*study).ok_or(CommandError::NotFound {
            kind: "study",
            id: study.0,
        })?;
        let mut parts = s.parts();
        parts.push(id);
        crate::assembly::set_parts(p, *study, &parts)?;
        fx.touched.push(*study);
    }
    Ok(())
}

/// `Command::SetPartShell`: makes the part a shell, or changes its shell. Gives what it did
/// to the items on the part, in plain English.
pub(crate) fn set(
    p: &mut Project,
    part: PartId,
    faces: &[ShellFace],
    edges: &[PartEdgeId],
    fx: &mut Effects,
) -> Result<Vec<String>, CommandError> {
    let old = p.part(part).ok_or_else(|| no_part(part))?.shell.clone();
    if faces.is_empty() {
        return Err(CommandError::Rejected(
            "Pick at least one face for the shell.".into(),
        ));
    }
    let mut shell = Shell {
        source: old.as_ref().map_or(ShellSource::SolidFaces, |s| s.source),
        faces: Vec::new(),
        edges: edges.to_vec(),
    };
    shell.edges.sort_unstable();
    shell.edges.dedup();
    let start = shell.position(&ShellFace::new(FaceId(0)));
    shell.faces = (faces.iter())
        .map(|f| ShellFace {
            position: f.position.filter(|x| *x != start),
            ..*f
        })
        .collect();
    shell.faces.sort_by_key(|f| f.face);
    if old.as_ref() == Some(&shell) {
        return Ok(Vec::new());
    }
    if let Some(x) = p.part_mut(part) {
        x.shell = Some(shell);
    }
    fx.touched
        .extend(crate::command::studies_with(p, |s| s.has_part(part)));
    Ok(drop_items_off_shell(p, part))
}

/// Takes the faces and edges that are not in the part's shell out of every item on the part.
/// An item that loses all of them is kept and needs faces or edges, as after a changed CAD
/// file. Automatic joints that the user never changed are not named: they are found again.
fn drop_items_off_shell(p: &mut Project, part: PartId) -> Vec<String> {
    let Some(shell) = p.part(part).and_then(|x| x.shell.clone()) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut say = |who: &str, what: &str, before: usize, after: usize| {
        if after == before {
            return;
        }
        out.push(if after == 0 {
            format!(
                "{who} is on {what} that are not in the shell. It is kept and marked \"needs \
                 {what}\": pick its {what} again or delete it."
            )
        } else {
            format!(
                "{who} loses {} of its {before} {what}, which are not in the shell.",
                before - after
            )
        });
    };
    for g in p.face_groups.iter_mut().filter(|g| g.part == part) {
        let before = g.faces.len();
        g.faces.retain(|f| shell.face(*f).is_some());
        say(
            &format!("Face group '{}'", g.name),
            "faces",
            before,
            g.faces.len(),
        );
    }
    let names: Vec<String> = (crate::design::thickness_faces(p).into_iter())
        .filter(|x| x.1 == part)
        .map(|x| x.0)
        .collect();
    for (who, faces) in (names.into_iter()).zip(crate::design::thickness_faces_mut(p, part)) {
        let before = faces.len();
        faces.retain(|f| shell.face(*f).is_some());
        say(&who, "faces", before, faces.len());
    }
    for (owner, t) in crate::split::owned_targets_mut(p) {
        let (what, before, after) = match t {
            Target::Faces { part: on, faces } if *on == part => {
                let before = faces.len();
                faces.retain(|f| shell.face(*f).is_some());
                ("faces", before, faces.len())
            }
            Target::PartEdges { part: on, edges } if *on == part => {
                let before = edges.len();
                edges.retain(|e| shell.has_edge(*e));
                ("edges", before, edges.len())
            }
            _ => continue,
        };
        if !owner.untouched {
            say(&owner.who, what, before, after);
        }
    }
    out
}

/// Works out what `Command::SetPartShell` with these values does to the items on the part:
/// one plain-English line for each that loses faces or edges. Changes nothing.
pub fn plan(
    project: &Project,
    part: PartId,
    faces: &[ShellFace],
    edges: &[PartEdgeId],
) -> Result<Vec<String>, String> {
    let mut trial = project.clone();
    set(&mut trial, part, faces, edges, &mut Effects::default()).map_err(|e| e.to_string())
}

/// `Command::SetPartSolid`: back to a solid. Automatic joints that only a shell can have go,
/// with a note for each that the user had changed;
/// items on its edges and joints made by hand are left to `Project::validate`, which names
/// the ones that need a shell.
pub(crate) fn make_solid(
    p: &mut Project,
    part: PartId,
    fx: &mut Effects,
) -> Result<(), CommandError> {
    let x = p.part_mut(part).ok_or_else(|| no_part(part))?;
    match x.shell.as_ref().map(|s| s.source) {
        None => return Ok(()),
        Some(ShellSource::SurfaceFile) => {
            return Err(CommandError::Rejected(format!(
                "Part '{}' comes from a file with surfaces only, so it can only be calculated as \
                 a shell.",
                x.name
            )));
        }
        Some(ShellSource::SolidFaces) => x.shell = None,
    }
    let blocking = loads_on_edges(p, part);
    if !blocking.is_empty() {
        let (word, them) = match blocking.len() {
            1 => ("load", "it"),
            _ => ("loads", "them"),
        };
        return Err(CommandError::Rejected(format!(
            "Part '{}' cannot be a solid again: a solid takes no load on an edge, and what is on \
             edges of the part blocks the change ({word} {}). Delete {them}, or move {them} to a \
             face, first.",
            p.part_name(part),
            blocking.join(", ")
        )));
    }
    for i in 0..p.studies.len() {
        let mut joints = std::mem::take(&mut p.studies[i].assembly.joints);
        joints.retain(|j| {
            let stays = j.by_hand
                || !j.is_on_part(part)
                || crate::assembly::joint_problem(p, &j.a, &j.b, j.kind).is_none();
            if !stays && j.edited {
                fx.notes.push(format!(
                    "Joint '{}' only works on a shell, so it is deleted, with what you changed \
                     on it.",
                    j.name
                ));
            }
            stays
        });
        p.studies[i].assembly.joints = joints;
    }
    fx.touched
        .extend(crate::command::studies_with(p, |s| s.has_part(part)));
    Ok(())
}

/// The loads on edges of the part, each with its study, for the message that names them.
fn loads_on_edges(p: &Project, part: PartId) -> Vec<String> {
    let on_edges = |t: &Target| matches!(t, Target::PartEdges { part: x, .. } if *x == part);
    (p.load_cells.iter())
        .flat_map(|cell| {
            let study = p.studies.iter().find(|s| s.load_cell == cell.id);
            (cell.loads.iter())
                .filter(move |l| on_edges(&l.target))
                .map(move |l| match study {
                    Some(s) => format!("'{}' of study '{}'", l.name, s.name),
                    None => format!("'{}'", l.name),
                })
        })
        .collect()
}

/// The shell of `old` once its CAD file is replaced: `same_file` when the new file is the
/// identical one.
pub(crate) fn after_replace(
    old: &Part,
    new_faces: &[Face],
    same_file: bool,
    m: &FaceMatch,
    em: &EdgeMatch,
) -> Option<Shell> {
    let shell = old.shell.as_ref()?;
    let mut faces: Vec<ShellFace> = (shell.faces.iter())
        .filter_map(|f| {
            Some(ShellFace {
                face: m.new_id(f.face)?,
                measured: f.measured.filter(|_| same_file),
                ..*f
            })
        })
        .collect();
    if shell.source == ShellSource::SurfaceFile {
        let known: BTreeSet<FaceId> = m.pairs.values().map(|(n, _)| *n).collect();
        let new = new_faces.iter().filter(|f| !known.contains(&f.id));
        faces.extend(new.map(|f| ShellFace::new(f.id)));
    }
    faces.sort_by_key(|f| f.face);
    Some(Shell {
        source: shell.source,
        faces,
        edges: if same_file {
            em.map_list(&shell.edges).0
        } else {
            Vec::new()
        },
    })
}

/// What replacing the CAD file does to the shell of `old`, for the re-import report.
pub(crate) fn replace_lines(old: &Part, new_faces: &[Face], m: &FaceMatch) -> Vec<String> {
    let (Some(before), Some(after)) = (
        old.shell.as_ref(),
        after_replace(old, new_faces, false, m, &EdgeMatch::default()),
    ) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let lost = (before.faces.iter())
        .filter(|f| m.new_id(f.face).is_none())
        .count();
    let new = after.faces.len() + lost - before.faces.len();
    if lost > 0 {
        out.push(format!(
            "The shell lost {lost} of its {} faces.",
            before.faces.len()
        ));
    }
    if new > 0 {
        out.push(format!(
            "{new} new {} the shell and {} a thickness.",
            if new == 1 { "face joins" } else { "faces join" },
            if new == 1 { "needs" } else { "need" }
        ));
    }
    if before.faces.iter().any(|f| f.measured.is_some()) {
        out.push("The thickness of the shell must be measured again in the new file.".into());
    }
    out
}

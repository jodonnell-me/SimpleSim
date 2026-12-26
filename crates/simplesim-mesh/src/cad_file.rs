//! Everything a CAD file holds: solid bodies, loose surfaces and loose lines, also mixed
//! (0.9.6, issue #363).
//!
//! [`read_cad`] reads a file for the import window. Solids become parts as before
//! ([`crate::new_bodies`]), all loose surfaces together one part that is calculated as a shell
//! ([`CadSurfaces::add_part`]), and all loose lines together one frame of beams
//! ([`crate::CadLines::add_frame`]).
//!
//! Many files with a solid also hold loose lines and surfaces that the designer used for
//! drawing. So the window should tick the solids only at the start, when there are any.
//!
//! Surfaces that enclose a space can be a solid that was saved as surfaces, or a tank meant as
//! a shell. The file cannot tell. [`CadFile::bodies`] then has the solid made from them, as
//! before 0.9.6, and [`CadFile::surfaces`] the same surfaces ([`CadFile::sewn`]).

use std::collections::BTreeSet;

use simplesim_core::run::DisplayMesh;
use simplesim_core::{Command, Face, Part, StepFile, StudyId};

use crate::MeshError;
use crate::bodies::{CadBody, read_opened};
use crate::fit::{V, cross, norm, sub, unit};
use crate::import::{
    ImportedPart, TempFile, add_curves, add_face_to_display, cad_extension, coarse_mesh,
    face_facts, open_solid, part_edge_facts_as, read_logged,
};
use crate::lines::{CadLines, SHORTEST_BEAM, beams_of};
use crate::loose::{Surfaces, loose, open_surface_part, open_surfaces};
use crate::session::Session;
use crate::sides::consistent;

/// What a CAD file holds.
#[derive(Debug, Clone, PartialEq)]
pub struct CadFile {
    /// The solid bodies.
    pub bodies: Vec<CadBody>,
    /// The bodies were made from the surfaces of a file without solids: offer both.
    pub sewn: bool,
    /// The surfaces that belong to no solid.
    pub surfaces: Option<CadSurfaces>,
    /// The lines that belong to no surface.
    pub lines: Option<CadLines>,
    /// What the user should know about the file: what could not be read and was left out, and
    /// surfaces that lie on each other. ([`CadLines::notes`] has those about the lines.)
    pub notes: Vec<String>,
}

/// The loose surfaces of a CAD file.
#[derive(Debug, Clone, PartialEq)]
pub struct CadSurfaces {
    /// Their faces, edges and drawing. The normal of a flat face points to the top of its
    /// sheet, which is the same side for all faces of a connected sheet.
    pub part: ImportedPart,
}

/// A line of the list in the import window.
#[derive(Debug, Clone, PartialEq)]
pub struct CadItem {
    /// What it is.
    pub kind: CadItemKind,
    /// Its name: "Plate", "Surfaces", "Lines".
    pub label: String,
    /// What it becomes: "solid body", "3 surfaces, calculated as a shell", ...
    pub detail: String,
    /// Whether it should be ticked at the start.
    pub ticked: bool,
}

/// The kinds of [`CadItem`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CadItemKind {
    /// The solid body with this number ([`CadBody::index`]).
    Solid(u32),
    /// All loose surfaces.
    Surfaces,
    /// All loose lines.
    Lines,
}

impl CadFile {
    /// The list for the import window: the bodies, then the surfaces, then the lines.
    pub fn items(&self) -> Vec<CadItem> {
        let count = |n: usize, one: &str| match n {
            1 => format!("1 {one}"),
            n => format!("{n} {one}s"),
        };
        let mut out: Vec<CadItem> = (self.bodies.iter())
            .map(|b| CadItem {
                kind: CadItemKind::Solid(b.index),
                label: b.label(),
                detail: if self.sewn {
                    "solid body, made from the surfaces around it".into()
                } else {
                    "solid body".into()
                },
                ticked: true,
            })
            .collect();
        if let Some(x) = &self.surfaces {
            out.push(CadItem {
                kind: CadItemKind::Surfaces,
                label: "Surfaces".into(),
                detail: format!(
                    "{}, calculated as a shell",
                    count(x.part.faces.len(), "surface")
                ),
                ticked: self.bodies.is_empty(),
            });
        }
        if let Some(x) = &self.lines {
            out.push(CadItem {
                kind: CadItemKind::Lines,
                label: "Lines".into(),
                detail: format!("{}, calculated as beams", count(x.lines.len(), "line")),
                ticked: self.bodies.is_empty(),
            });
        }
        out
    }
}

impl CadSurfaces {
    /// The command that adds them as a part and puts it in the 3D studies `studies`.
    pub fn add_part(&self, name: &str, step: StepFile, studies: Vec<StudyId>) -> Command {
        Command::AddSurfacePart {
            name: name.to_string(),
            step,
            faces: self.part.faces.clone(),
            edges: self.part.edges.clone(),
            studies,
        }
    }
}

/// Reads everything in a STEP or IGES file. Lengths come out in mm.
pub fn read_cad(file_name: &str, bytes: &[u8]) -> Result<CadFile, MeshError> {
    let ext = cad_extension(file_name, bytes)?;
    let file = TempFile::write(&ext, bytes)?;
    read_logged(|s| {
        let mut volumes = open_solid(s, file.path(), false)?;
        let (loose_surfaces, curves) = loose(s)?;
        let mut notes = Vec::new();
        // One bad kind does not keep the others out. It is only an error when nothing is left.
        let mut wrong: Option<MeshError> = None;
        let mut leave_out = |what: &str, e: MeshError, notes: &mut Vec<String>| {
            notes.push(format!(
                "{what} of this file could not be read and were left out: {e}"
            ));
            wrong.get_or_insert(e);
        };
        let mut too_short = false;
        let lines = match curves.as_slice() {
            [] => None,
            some => match beams_of(s, some) {
                Ok(l) => {
                    too_short = l.beams.is_empty();
                    Some(l).filter(|l| !l.beams.is_empty())
                }
                Err(e) => {
                    leave_out("The lines", e, &mut notes);
                    None
                }
            },
        };
        let mut bodies = read_opened(s, &volumes)?;
        let mut sewn = false;
        let mut surfaces = None;
        if !loose_surfaces.is_empty() {
            let found = match open_surfaces(s, file.path()) {
                Ok(Some(found)) => import_surfaces(s, &found).map(Some),
                Ok(None) => Ok(None),
                Err(e) => Err(e),
            };
            match found {
                Ok(part) => surfaces = part.map(|part| CadSurfaces { part }),
                Err(e) => leave_out("The surfaces", e, &mut notes),
            }
            if let Some(x) = &surfaces {
                notes.extend(doubled(&x.part));
            }
            if volumes.is_empty() {
                volumes = open_solid(s, file.path(), true)?;
                bodies = read_opened(s, &volumes)?;
                sewn = !bodies.is_empty();
            }
        }
        if bodies.is_empty() && surfaces.is_none() && lines.is_none() {
            return Err(wrong.unwrap_or_else(|| {
                if too_short {
                    return MeshError::Input(format!(
                        "There are only lines in \"{file_name}\", and all of them are too short to be \
                         beams (shorter than about {SHORTEST_BEAM} mm). Check the units in the CAD \
                         program and save the file again."
                    ));
                }
                MeshError::Input(format!(
                    "There is no solid body, surface or line in \"{file_name}\". Save the part \
                     again from the CAD program and try once more."
                ))
            }));
        }
        Ok(CadFile {
            bodies,
            sewn,
            surfaces,
            lines,
            notes,
        })
    })
}

/// A note about surfaces that lie on each other: same kind, area and centre.
fn doubled(part: &ImportedPart) -> Option<String> {
    let mut pairs = Vec::new();
    for (i, f) in part.faces.iter().enumerate() {
        let same = |g: &&Face| {
            let size = f.area.sqrt();
            g.kind == f.kind
                && (g.area - f.area).abs() <= 1e-6 * f.area
                && norm(sub(g.centroid.to_array(), f.centroid.to_array())) <= 1e-5 * size
                && match (f.normal, g.normal) {
                    (Some(m), Some(n)) => m.dot(n).abs() > 0.9999,
                    _ => true,
                }
        };
        if let Some(g) = part.faces[..i].iter().find(same) {
            pairs.push(format!("{} and {}", g.id.0, f.id.0));
        }
    }
    let more = pairs.len().saturating_sub(5);
    pairs.truncate(5);
    (!pairs.is_empty()).then(|| {
        format!(
            "Some surfaces lie on each other: {}{}. The shell is then twice as stiff there. Leave \
             one of each pair out in the CAD file.",
            pairs.join(", "),
            if more > 0 {
                format!(" and {more} more")
            } else {
                String::new()
            }
        )
    })
}

/// Facts and drawing of the surfaces in the open model.
fn import_surfaces(s: &mut Session, found: &Surfaces) -> Result<ImportedPart, MeshError> {
    let xyz = coarse_mesh(s, found.diagonal)?;
    let at = |n: usize| xyz.get(&n).copied().unwrap_or_default();
    let mut tris: Vec<Vec<[usize; 3]>> = Vec::with_capacity(found.faces.len());
    for (_, tag) in &found.faces {
        let nodes = s.element_nodes(2, *tag)?;
        tris.push(nodes.as_chunks::<3>().0.to_vec());
    }
    let turn = consistent(&tris, at).turn;
    let mut faces = Vec::with_capacity(tris.len());
    let mut display = DisplayMesh::default();
    for (((id, tag), tris), turn) in found.faces.iter().zip(&tris).zip(turn) {
        let corners: Vec<[V; 3]> = (tris.iter())
            .map(|t| {
                let [a, b, c] = t.map(at);
                if turn { [a, c, b] } else { [a, b, c] }
            })
            .collect();
        let facet = |t: &[V; 3]| cross(sub(t[1], t[0]), sub(t[2], t[0]));
        let largest = (corners.iter())
            .map(facet)
            .max_by(|a, b| norm(*a).total_cmp(&norm(*b)));
        let top = largest.and_then(unit);
        faces.push(face_facts(s, *tag, *id, found.diagonal, top)?);
        add_face_to_display(&mut display, *id, &corners);
    }
    let edges: Vec<(u32, i32)> = found.edges.iter().map(|(id, t)| (id.0, *t)).collect();
    let facts = part_edge_facts_as(s, edges.iter().copied(), found.diagonal)?;
    let curves: BTreeSet<i32> = edges.into_iter().map(|(_, t)| t).collect();
    add_curves(s, &curves, &xyz, &mut display)?;
    Ok(ImportedPart {
        faces,
        edges: facts,
        display,
    })
}

/// The faces, edges and drawing of a part made from a file with surfaces only, at its place
/// in the project.
pub(crate) fn import_surface_part(part: &Part) -> Result<ImportedPart, MeshError> {
    let ext = cad_extension(&part.step.file_name, &part.step.bytes)?;
    let file = TempFile::write(&ext, &part.step.bytes)?;
    let mut out = read_logged(|s| {
        let found = open_surface_part(s, file.path(), part)?;
        import_surfaces(s, &found)
    })?;
    if !part.faces.is_empty() {
        out.faces = part.faces.to_vec();
        out.edges = part.edges.to_vec();
    }
    Ok(out)
}

/// The drawing of loose lines: one polyline for each line, along its beams.
pub fn draw_lines(lines: &CadLines) -> DisplayMesh {
    let at = |id| {
        (lines.points.iter())
            .find(|p| p.id == id)
            .map(|p| p.position.to_array())
    };
    let mut out = DisplayMesh::default();
    for l in &lines.lines {
        let mut path: Vec<V> = Vec::new();
        for b in lines.beams.iter().filter(|b| b.line == Some(l.id)) {
            if path.is_empty() {
                path.extend(at(b.a));
            }
            path.extend(at(b.b));
        }
        out.edges.push(path);
    }
    out
}

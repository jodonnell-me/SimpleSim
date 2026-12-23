//! CAD files with several solid bodies: importing the ticked ones as parts, and replacing
//! the whole file by a changed version (file format version 10; owner decisions 2026-12-22,
//! `docs/UI.md`, 0.9.4 section 1).
//!
//! Each body becomes a part of its own ([`crate::Part::body`] says which one it is); the
//! parts share the one embedded file. Reading the bodies needs the CAD kernel, so the front
//! end does it (`simplesim_mesh::bodies`) and gives the facts to `Command::AddBodies` and
//! `Command::ReplaceBodies`.
//!
//! [`match_bodies`] finds, for every old body, "the same body" in the new file: by name
//! first, then by position and size.

use crate::command::{CommandError, Effects, SectionEdges};
use crate::geom::Vec3;
use crate::ids::*;
use crate::model::*;
use crate::reimport::ReimportReport;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// One solid body of a CAD file, with its faces and edges at their place in the file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NewBody {
    /// Name for the part.
    pub name: String,
    /// Which body of the file; `None` when the file has only one.
    #[serde(default)]
    pub body: Option<PartBody>,
    /// Its faces.
    pub faces: Vec<Face>,
    /// Its CAD edges.
    #[serde(default)]
    pub edges: Vec<PartEdge>,
}

/// What becomes of one part when its CAD file is replaced.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BodyReplacement {
    /// The part.
    pub part: PartId,
    /// The same body in the new file, or `None` when the new file does not have it. The
    /// part keeps its own name.
    pub now: Option<NewBody>,
}

/// What identifies a body of a CAD file (box and volume in the file's place).
#[derive(Debug, Clone, PartialEq)]
pub struct BodyFacts {
    /// Name in the file.
    pub name: Option<String>,
    /// Middle of its box (mm).
    pub centre: Vec3,
    /// Size of its box, X × Y × Z (mm).
    pub size: [f64; 3],
    /// Volume (mm³).
    pub volume: f64,
}

/// How a body was found again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BodyMatchHow {
    /// The same name, which only this body has in both files.
    Name,
    /// The nearest body of about the same size.
    Position,
}

/// Largest distance between the centres for a match by position, as a fraction of the size
/// of the whole file's box (as for faces, [`crate::reimport::POSITION_TOLERANCE`]).
pub const BODY_POSITION_TOLERANCE: f64 = 0.10;
/// Largest ratio between the two volumes for a match by position.
pub const BODY_VOLUME_RATIO: f64 = 2.0;

/// Finds each old body in the new file: `out[i]` is the number of the new body and how it
/// was found.
///
/// 1. A name that exactly one old and one new body have is the same body, wherever it is.
/// 2. Each body left is compared with each new body left. A pair is a candidate when the
///    centres are at most [`BODY_POSITION_TOLERANCE`] × the file's size apart and the larger
///    volume is at most [`BODY_VOLUME_RATIO`] × the smaller. Pairs with the same name come
///    first, then the smallest score: centre distance / size + |ln(volume ratio)| + the
///    difference of the box sides / size. Each new body is used once.
pub fn match_bodies(old: &[BodyFacts], new: &[BodyFacts]) -> Vec<Option<(usize, BodyMatchHow)>> {
    let mut out = vec![None; old.len()];
    let mut used = vec![false; new.len()];
    let once = |list: &[BodyFacts], name: &str| {
        let mut hits = (0..list.len()).filter(|i| list[*i].name.as_deref() == Some(name));
        let first = hits.next();
        if hits.next().is_some() { None } else { first }
    };
    for (i, o) in old.iter().enumerate() {
        if let Some(name) = &o.name
            && once(old, name).is_some()
            && let Some(j) = once(new, name)
        {
            out[i] = Some((j, BodyMatchHow::Name));
            used[j] = true;
        }
    }
    let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for b in old.iter().chain(new) {
        let c = b.centre.to_array();
        for k in 0..3 {
            lo[k] = lo[k].min(c[k] - b.size[k] / 2.0);
            hi[k] = hi[k].max(c[k] + b.size[k] / 2.0);
        }
    }
    let size = (0..3).map(|k| (hi[k] - lo[k]).powi(2)).sum::<f64>().sqrt();
    let mut pairs: Vec<(bool, f64, usize, usize)> = Vec::new();
    for (i, o) in old.iter().enumerate().filter(|(i, _)| out[*i].is_none()) {
        for (j, n) in new.iter().enumerate().filter(|(j, _)| !used[*j]) {
            let far = o.centre.minus(n.centre).length() / size;
            let ratio = (o.volume / n.volume).ln().abs();
            let near = far <= BODY_POSITION_TOLERANCE && ratio <= BODY_VOLUME_RATIO.ln();
            if !near {
                continue; // also when a size is not a number
            }
            let sides: f64 = (0..3).map(|k| (o.size[k] - n.size[k]).abs()).sum();
            let other_name = o.name.is_none() || o.name != n.name;
            pairs.push((other_name, far + ratio + sides / size, i, j));
        }
    }
    pairs.sort_by(|a, b| {
        (a.0.cmp(&b.0))
            .then(a.1.total_cmp(&b.1))
            .then((a.2, a.3).cmp(&(b.2, b.3)))
    });
    for (_, _, i, j) in pairs {
        if out[i].is_none() && !used[j] {
            out[i] = Some((j, BodyMatchHow::Position));
            used[j] = true;
        }
    }
    out
}

/// What replacing a CAD file with several bodies does, to show before it is applied.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct BodiesReport {
    /// The parts found again, each with what happens to its faces and items.
    pub matched: Vec<(PartId, ReimportReport)>,
    /// Bodies that become new parts.
    pub added: Vec<String>,
    /// Parts whose body is gone: they leave their 3D studies.
    pub missing: Vec<MissingPart>,
}

/// A part whose body is not in the new file.
#[derive(Debug, Clone, PartialEq)]
pub struct MissingPart {
    /// The part.
    pub part: PartId,
    /// Its name.
    pub name: String,
    /// Fixtures, loads, mesh controls, joints and connectors on it: they are kept and need
    /// faces.
    pub items: Vec<String>,
}

impl BodiesReport {
    /// Plain-English lines for the window and the command line.
    pub fn lines(&self) -> Vec<String> {
        let mut out = Vec::new();
        for (_, r) in &self.matched {
            out.push(format!("Part '{}' was found in the new file.", r.part_name));
            out.extend(r.lines());
        }
        for name in &self.added {
            out.push(format!("'{name}' is new: it becomes a part."));
        }
        for m in &self.missing {
            out.push(format!(
                "Part '{}' is not in the new file. It is taken out of its 3D studies and stays \
                 in the project until you delete it.",
                m.name
            ));
            for who in &m.items {
                out.push(format!("{who} was on it. It is kept and needs faces."));
            }
        }
        out
    }
}

/// Works out what `Command::ReplaceBodies` with these values would do, without changing
/// anything. `Err` when a part does not exist.
pub fn plan(
    project: &Project,
    step: &StepFile,
    parts: &[BodyReplacement],
    added: &[NewBody],
    sections_updated: &[SectionId],
) -> Result<BodiesReport, String> {
    let mut out = BodiesReport {
        added: added.iter().map(|b| b.name.clone()).collect(),
        ..BodiesReport::default()
    };
    for r in parts {
        let part = project
            .part(r.part)
            .ok_or_else(|| format!("There is no part with id {}.", r.part))?;
        match &r.now {
            Some(b) => {
                let one = crate::reimport::plan(
                    project,
                    r.part,
                    step,
                    &b.faces,
                    &b.edges,
                    sections_updated,
                )
                .ok_or_else(|| {
                    format!("Part '{}' cannot be compared with the new file.", part.name)
                })?;
                out.matched.push((r.part, one));
            }
            None => out.missing.push(MissingPart {
                part: r.part,
                name: part.name.clone(),
                items: items_on(project, r.part),
            }),
        }
    }
    Ok(out)
}

/// The items of 3D studies on a part, each once.
fn items_on(p: &Project, part: PartId) -> Vec<String> {
    let mut trial = p.clone();
    let mut out = Vec::new();
    for (who, t) in crate::split::targets_mut(&mut trial) {
        if p.target_part(t) == Some(part) && !out.contains(&who) {
            out.push(who);
        }
    }
    out
}

fn missing_part(id: PartId) -> CommandError {
    CommandError::NotFound {
        kind: "part",
        id: id.0,
    }
}

/// Adds bodies as parts, and those parts to 3D study `study`.
pub(crate) fn add(
    p: &mut Project,
    step: &StepFile,
    bodies: &[NewBody],
    studies: &[StudyId],
    fx: &mut Effects,
) -> Result<(), CommandError> {
    let mut new = Vec::new();
    for b in bodies {
        let id = PartId(p.allocate_id());
        p.parts.push(Part {
            id,
            name: b.name.clone(),
            step: step.clone(),
            faces: Arc::new(b.faces.clone()),
            edges: Arc::new(b.edges.clone()),
            split_lines: Vec::new(),
            division: None,
            body: b.body.clone(),
            placement: None,
            file_geometry: None,
            shell: None,
        });
        fx.created.push(id.0);
        new.push(id);
    }
    if new.is_empty() {
        return Ok(());
    }
    for study in studies {
        let s = p.study(*study).ok_or(CommandError::NotFound {
            kind: "study",
            id: study.0,
        })?;
        if s.dimension.is_2d() {
            return Err(CommandError::Rejected(format!(
                "Study '{}' is 2D, and a 2D study works with one part only. Import the part \
                 into a 3D study.",
                s.name
            )));
        }
        let mut parts = s.parts();
        parts.extend(&new);
        crate::assembly::set_parts(p, *study, &parts)?;
        fx.touched.push(*study);
    }
    Ok(())
}

/// `Command::ReplaceBodies`.
pub(crate) fn replace(
    p: &mut Project,
    step: &StepFile,
    parts: &[BodyReplacement],
    added: &[NewBody],
    studies: &[StudyId],
    sections: &[SectionEdges],
    fx: &mut Effects,
) -> Result<(), CommandError> {
    let mut seen = Vec::new();
    for r in parts {
        if p.part(r.part).is_none() {
            return Err(missing_part(r.part));
        }
        if seen.contains(&r.part) {
            return Err(CommandError::Rejected(format!(
                "Part '{}' is named twice.",
                p.part_name(r.part)
            )));
        }
        seen.push(r.part);
    }
    if let Some(se) = sections.iter().find(|se| {
        p.section(se.section)
            .is_some_and(|s| !seen.contains(&s.part))
    }) {
        return Err(CommandError::Rejected(format!(
            "Section {} is not cut from a part of this file.",
            se.section
        )));
    }
    let mut touched = Vec::new();
    for r in parts {
        let Some(b) = &r.now else {
            touched.extend(leave_studies(p, r.part));
            continue;
        };
        let own: Vec<SectionEdges> = sections
            .iter()
            .filter(|se| p.section(se.section).is_none_or(|s| s.part == r.part))
            .cloned()
            .collect();
        let same_body = p.part(r.part).is_some_and(|x| x.body == b.body);
        touched.extend(crate::reimport::replace_part_geometry(
            p,
            r.part,
            step,
            b.body.as_ref(),
            (&b.faces, &b.edges),
            &own,
        )?);
        if !same_body {
            touched.extend(
                p.studies
                    .iter()
                    .filter(|s| s.has_part(r.part))
                    .map(|s| s.id),
            );
        }
    }
    add(p, step, added, studies, fx)?;
    fx.touched.extend(touched);
    Ok(())
}

/// Takes a part whose body is gone out of the 3D studies; every item on it keeps its place
/// in the project with no faces. The part itself stays (2D studies, coordinate systems and
/// groups may still use it) until the user deletes it.
fn leave_studies(p: &mut Project, part: PartId) -> Vec<StudyId> {
    let mut touched = Vec::new();
    for s in p.studies.iter_mut() {
        if s.dimension.is_2d() || !s.has_part(part) {
            continue;
        }
        let left: Vec<PartId> = s.parts().into_iter().filter(|x| *x != part).collect();
        s.part = left.first().copied();
        s.assembly.more_parts = left.get(1..).unwrap_or_default().to_vec();
        touched.push(s.id);
    }
    let groups: Vec<FaceGroupId> = p
        .face_groups
        .iter()
        .filter(|g| g.part == part)
        .map(|g| g.id)
        .collect();
    for (_, t) in crate::split::targets_mut(p) {
        match t {
            Target::Faces { part: on, faces } if *on == part => faces.clear(),
            Target::PartEdges { part: on, edges } if *on == part => edges.clear(),
            Target::FaceGroup { group } if groups.contains(group) => {
                *t = Target::Faces {
                    part,
                    faces: Vec::new(),
                };
            }
            _ => {}
        }
    }
    touched
}

#[cfg(test)]
mod tests {
    use super::*;

    fn body(name: Option<&str>, x: f64, side: f64) -> BodyFacts {
        BodyFacts {
            name: name.map(str::to_string),
            centre: Vec3::new(x, 0.0, 0.0),
            size: [side; 3],
            volume: side * side * side,
        }
    }

    #[test]
    fn bodies_are_found_by_name_then_by_place_and_size() {
        let old = [
            body(Some("Plate"), 0.0, 10.0),
            body(Some("Bolt"), 50.0, 4.0),
            body(Some("Bolt"), 100.0, 4.0),
            body(None, 150.0, 8.0),
        ];
        // The plate moved far and grew; the bolts changed order; the last body is gone and
        // one of another size stands in its place.
        let new = [
            body(Some("Bolt"), 101.0, 4.0),
            body(Some("Bolt"), 51.0, 4.2),
            body(Some("Plate"), 200.0, 30.0),
            body(None, 150.0, 3.0),
        ];
        assert_eq!(
            match_bodies(&old, &new),
            [
                Some((2, BodyMatchHow::Name)),
                Some((1, BodyMatchHow::Position)),
                Some((0, BodyMatchHow::Position)),
                None,
            ]
        );
    }

    #[test]
    fn a_renamed_body_is_found_by_place() {
        let old = [body(Some("A"), 0.0, 10.0), body(Some("B"), 50.0, 10.0)];
        let new = [body(Some("C"), 1.0, 10.0), body(Some("B"), 50.0, 10.0)];
        assert_eq!(
            match_bodies(&old, &new),
            [
                Some((0, BodyMatchHow::Position)),
                Some((1, BodyMatchHow::Name))
            ]
        );
        assert!(match_bodies(&[], &new).is_empty());
        assert_eq!(match_bodies(&old, &[]), [None, None]);
    }
}

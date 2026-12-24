//! CAD files with several solid bodies: listing them, importing the ticked ones as parts,
//! and finding them again in a changed file (0.9.4, issue #338).
//!
//! [`read_bodies`] reads every body of a file once; [`new_bodies`] turns the ticked ones into
//! what `Command::AddBodies` takes. A file with one body gives exactly the faces, edges and
//! numbers of [`import_cad`](crate::import_cad).
//!
//! In a file with several bodies, the faces of a body are numbered 1, 2, … in the order of
//! the CAD kernel's numbers for the whole file, and its edges likewise; that is how
//! `open_part_file` numbers them again when it takes the body out of the file.

use std::collections::BTreeSet;
use std::path::Path;

use simplesim_core::bodies::{
    BodiesReport, BodyFacts, BodyMatchHow, BodyReplacement, NewBody, match_bodies,
};
use simplesim_core::run::DisplayMesh;
use simplesim_core::{
    Command, FaceId, Part, PartBody, PartId, Project, ShellSource, StepFile, StudyId, Vec3,
};

use crate::MeshError;
use crate::fit::{V, norm, sub};
use crate::import::{
    self, ImportedPart, TempFile, cad_extension, open_part_file, open_solid, solid_curves,
};
use crate::loose::loose;
use crate::reimport::{SectionUpdates, reimport_body_sections};
use crate::session::Session;

/// One solid body of a CAD file.
#[derive(Debug, Clone, PartialEq)]
pub struct CadBody {
    /// Its place in the file, from 0.
    pub index: u32,
    /// Its name in the file, if it has one.
    pub name: Option<String>,
    /// Middle of its box (mm).
    pub centre: Vec3,
    /// Size of its box, X × Y × Z (mm).
    pub size: [f64; 3],
    /// Volume (mm³).
    pub volume: f64,
    /// The file holds other bodies or loose surfaces too. The part must then say which body it is
    /// ([`Part::body`]). Loose lines do not matter.
    pub not_alone: bool,
    /// Its faces, edges and drawing, at their place in the file.
    pub part: ImportedPart,
}

impl CadBody {
    /// The name shown in a list: the file's, or "Body 3".
    pub fn label(&self) -> String {
        match &self.name {
            Some(n) => n.clone(),
            None => format!("Body {}", self.index + 1),
        }
    }

    fn facts(&self) -> BodyFacts {
        BodyFacts {
            name: self.name.clone(),
            centre: self.centre,
            size: self.size,
            volume: self.volume,
        }
    }
}

/// A solid with less volume than this share of the cube of its size has none.
const NO_VOLUME: f64 = 1e-9;

fn no_solid() -> MeshError {
    MeshError::Input(
        "SimpleSim could not find a solid body in this file. Export the part as a solid (not just \
         surfaces) and try again."
            .into(),
    )
}

/// Every solid of the file, in the CAD kernel's order; sewn from surfaces when it has none.
fn open_all(s: &mut Session, path: &Path) -> Result<Vec<i32>, MeshError> {
    let mut volumes = open_solid(s, path, false)?;
    if volumes.is_empty() {
        volumes = open_solid(s, path, true)?;
    }
    if volumes.is_empty() {
        return Err(no_solid());
    }
    Ok(volumes.into_iter().map(|(_, t)| t).collect())
}

/// The name of a solid: the last of the names it is under. STEP files without names get
/// one from the writing library ("Open CASCADE STEP translator 7.7 1.1"), which says nothing.
fn body_name(path: &str) -> Option<String> {
    let last = path.rsplit('/').next().unwrap_or_default().trim();
    let made_up = last.starts_with("Open CASCADE STEP translator");
    (!last.is_empty() && !made_up).then(|| last.to_string())
}

fn facts_of(s: &mut Session, volume: i32) -> Result<BodyFacts, MeshError> {
    let (lo, hi) = s.bounding_box(3, volume)?;
    let mid = |k: usize| (lo[k] + hi[k]) / 2.0;
    Ok(BodyFacts {
        name: body_name(&s.entity_name(3, volume)?),
        centre: Vec3::new(mid(0), mid(1), mid(2)),
        size: sub(hi, lo),
        volume: s.occ_mass(3, volume)?,
    })
}

/// Every solid body of a STEP or IGES file with its faces, edges and drawing.
pub fn read_bodies(file_name: &str, bytes: &[u8]) -> Result<Vec<CadBody>, MeshError> {
    let ext = cad_extension(file_name, bytes)?;
    let file = TempFile::write(&ext, bytes)?;
    import::read_logged(|s| {
        let volumes = open_all(s, file.path())?;
        let bodies = read_solids(s, &volumes)?;
        if bodies.is_empty() {
            return Err(no_solid());
        }
        Ok(bodies)
    })
}

/// The given solids of the open model as bodies.
pub(crate) fn read_opened(
    s: &mut Session,
    volumes: &[(i32, i32)],
) -> Result<Vec<CadBody>, MeshError> {
    let tags: Vec<i32> = volumes.iter().map(|(_, t)| *t).collect();
    if tags.is_empty() {
        return Ok(Vec::new());
    }
    read_solids(s, &tags)
}

/// Without solids that have no volume, which surfaces lying on each other are sewn into. The
/// others keep their place in the file.
fn read_solids(s: &mut Session, volumes: &[i32]) -> Result<Vec<CadBody>, MeshError> {
    let mut facts = Vec::with_capacity(volumes.len());
    let mut solid = Vec::with_capacity(volumes.len());
    for (v, index) in volumes.iter().zip(0u32..) {
        let f = facts_of(s, *v)?;
        if f.volume > NO_VOLUME * norm(f.size).powi(3) {
            facts.push((index, f));
            solid.push(*v);
        }
    }
    if solid.is_empty() {
        return Ok(Vec::new());
    }
    let (surfaces, _) = loose(s)?;
    let not_alone = volumes.len() > 1 || !surfaces.is_empty();
    let parts = match solid.as_slice() {
        [one] if !not_alone => vec![import::import_opened(s, *one)?],
        many => import_many(s, many)?,
    };
    Ok(parts
        .into_iter()
        .zip(facts)
        .map(|(part, (index, f))| CadBody {
            index,
            name: f.name,
            centre: f.centre,
            size: f.size,
            volume: f.volume,
            not_alone,
            part,
        })
        .collect())
}

/// The faces of a solid with their numbers in the body: their order in the file.
fn faces_of(s: &mut Session, volume: i32) -> Result<Vec<(FaceId, i32)>, MeshError> {
    let faces: BTreeSet<i32> = (s.boundary(3, volume, false)?.iter())
        .map(|(_, t)| t.abs())
        .collect();
    Ok((1u32..).map(FaceId).zip(faces).collect())
}

/// Facts and drawings of several solids in the open model.
fn import_many(s: &mut Session, volumes: &[i32]) -> Result<Vec<ImportedPart>, MeshError> {
    let (lo, hi) = s.bounding_box(-1, -1)?;
    let node_xyz = import::coarse_mesh(s, norm(sub(hi, lo)))?;
    let mut out = Vec::with_capacity(volumes.len());
    for &volume in volumes {
        let (lo, hi) = s.bounding_box(3, volume)?;
        let diag = norm(sub(hi, lo));
        let mut faces = Vec::new();
        let mut display = DisplayMesh::default();
        for (id, tag) in faces_of(s, volume)? {
            let (tris, outward) = import::face_triangles(s, tag, volume, diag, &node_xyz)?;
            faces.push(import::face_facts(s, tag, id, diag, outward)?);
            import::add_face_to_display(&mut display, id, &tris);
        }
        let curves = solid_curves(s, volume)?;
        let numbered: Vec<(u32, i32)> = (1u32..).zip(curves.iter().copied()).collect();
        let edges = import::part_edge_facts_as(s, numbered, diag)?;
        import::add_curves(s, &curves, &node_xyz, &mut display)?;
        out.push(ImportedPart {
            faces,
            edges,
            display,
        });
    }
    Ok(out)
}

/// The drawing of a part without split lines that is one body of a file or was moved, with
/// the faces and edges stored in the project. It is made at the part's place in the file and
/// then moved, so the same part looks the same everywhere.
pub(crate) fn import_placed(part: &Part) -> Result<ImportedPart, MeshError> {
    let display = if part.body.is_none() {
        crate::import_cad(&part.step.file_name, &part.step.bytes)?.display
    } else {
        let at_home = Part {
            placement: None,
            file_geometry: None,
            faces: part.file_faces().clone(),
            edges: part.file_edges().clone(),
            ..part.clone()
        };
        let ext = cad_extension(&part.step.file_name, &part.step.bytes)?;
        let file = TempFile::write(&ext, &part.step.bytes)?;
        import::read_logged(|s| {
            let volumes = open_part_file(s, file.path(), &at_home)?;
            let Some(&(_, volume)) = volumes.first() else {
                return Err(MeshError::Input("The part has no solid body.".into()));
            };
            let (lo, hi): (V, V) = s.bounding_box(3, volume)?;
            let faces: Vec<(FaceId, Vec<i32>)> = (faces_of(s, volume)?.into_iter())
                .map(|(id, t)| (id, vec![t]))
                .collect();
            import::display_of(s, volume, norm(sub(hi, lo)), &faces)
        })?
    };
    Ok(ImportedPart {
        faces: part.faces.to_vec(),
        edges: part.edges.to_vec(),
        display: match &part.placement {
            Some(p) => p.display(&display),
            None => display,
        },
    })
}

/// The part's name in the project for a file with one body: the file name without its
/// extension.
fn file_stem(file_name: &str) -> String {
    Path::new(file_name)
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "Part".into())
}

/// The bodies with a number in `ticked`, as `Command::AddBodies` takes them. The only body
/// of a file is named after the file; one of several keeps its own name, with a number behind
/// it when the project or the list has that name already ("Bolt", "Bolt 2").
pub fn new_bodies(
    project: &Project,
    file_name: &str,
    bodies: &[CadBody],
    ticked: &[u32],
) -> Vec<NewBody> {
    let mut taken: Vec<String> = project.parts.iter().map(|p| p.name.clone()).collect();
    let only = bodies.len() == 1;
    let mut out = Vec::new();
    for b in bodies.iter().filter(|b| ticked.contains(&b.index)) {
        let name = if only {
            file_stem(file_name)
        } else {
            let label = b.label();
            let mut name = label.clone();
            let mut n = 2;
            while taken.contains(&name) {
                name = format!("{label} {n}");
                n += 1;
            }
            name
        };
        taken.push(name.clone());
        out.push(NewBody {
            name,
            body: b.not_alone.then(|| PartBody {
                index: b.index,
                name: b.name.clone(),
            }),
            faces: b.part.faces.clone(),
            edges: b.part.edges.clone(),
        });
    }
    out
}

/// A changed CAD file read and compared with the parts made from the old one, ready to show
/// ([`BodiesUpdate::report`]) and to apply ([`BodiesUpdate::command`]).
#[derive(Debug, Clone, PartialEq)]
pub struct BodiesUpdate {
    /// The new file.
    pub step: StepFile,
    /// Every part made from the old file, with its body in the new one.
    pub parts: Vec<BodyReplacement>,
    /// Bodies that the old file did not have.
    pub added: Vec<NewBody>,
    /// Names of bodies that were in the old file but in no part of the project (not ticked
    /// at the import, or deleted since). They are not added.
    pub left_out: Vec<String>,
    /// New shapes of the parts' 2D sections.
    pub sections: SectionUpdates,
    /// The bodies of the new file, for drawing.
    pub bodies: Vec<CadBody>,
    /// Parts whose body has no clear match, so the user should choose: found only by
    /// position and changed, or not found while the new file has bodies that are not
    /// used.
    pub unclear: BTreeSet<PartId>,
    /// Bodies of the new file that were in the old one but in no part: not added.
    skipped: BTreeSet<u32>,
}

impl BodiesUpdate {
    /// The body of the new file that `part` becomes, `None` when it is taken as gone.
    pub fn choice(&self, part: PartId) -> Option<u32> {
        let now = self.parts.iter().find(|r| r.part == part)?.now.as_ref()?;
        Some(now.body.as_ref().map_or(0, |b| b.index))
    }

    /// Takes `body` of the new file (`None`: not in the new file) as the body of `part`,
    /// instead of what was found. Another part that had it is left without one. The bodies
    /// to add, the ones left out and the 2D shapes follow. `part` is no longer unclear.
    pub fn choose(&mut self, project: &Project, part: PartId, body: Option<u32>) {
        let mut chosen: Vec<(PartId, Option<u32>)> =
            (self.parts.iter().map(|r| (r.part, self.choice(r.part)))).collect();
        for (id, now) in &mut chosen {
            if *id == part {
                *now = body;
            } else if body.is_some() && *now == body {
                *now = None;
                self.unclear.insert(*id);
            }
        }
        self.unclear.remove(&part);
        self.build(project, &chosen);
    }

    /// Fills `parts`, `added`, `left_out` and `sections` for these choices.
    fn build(&mut self, project: &Project, chosen: &[(PartId, Option<u32>)]) {
        let file_name = self.step.file_name.clone();
        let one = |index: u32| new_bodies(project, &file_name, &self.bodies, &[index]).pop();
        let mut parts = Vec::new();
        let mut sections = SectionUpdates::default();
        for &(id, index) in chosen {
            let now = index.and_then(one);
            if let Some(b) = &now {
                let own =
                    reimport_body_sections(project, id, &self.step, b.body.as_ref(), &b.faces);
                sections.edges.extend(own.edges);
                sections.kept.extend(own.kept);
                sections.kept_of.extend(own.kept_of);
            }
            parts.push(BodyReplacement { part: id, now });
        }
        let taken: BTreeSet<u32> = chosen.iter().filter_map(|c| c.1).collect();
        let free = |j: &u32| !taken.contains(j);
        let count = self.bodies.len() as u32;
        let new: Vec<u32> = (0..count)
            .filter(|j| free(j) && !self.skipped.contains(j))
            .collect();
        let mut added = new_bodies(project, &file_name, &self.bodies, &new);
        if self.bodies.len() == 1 {
            // Named after the file; keep the names in the project different.
            for b in &mut added {
                b.name = free_name(project, &b.name);
            }
        }
        self.left_out = (self.skipped.iter().filter(|j| free(j)))
            .filter_map(|j| Some(self.bodies.get(*j as usize)?.label()))
            .collect();
        self.parts = parts;
        self.added = added;
        self.sections = sections;
    }

    /// What the update does, before it is applied.
    pub fn report(&self, project: &Project) -> Result<BodiesReport, String> {
        let mut report = simplesim_core::bodies::plan(
            project,
            &self.step,
            &self.parts,
            &self.added,
            &self.sections.updated(),
        )?;
        for (part, r) in &mut report.matched {
            for (section, why) in &self.sections.kept_of {
                if project.section(*section).is_some_and(|s| s.part == *part) {
                    r.kept_reasons.push(why.clone());
                }
            }
        }
        let left = (self.parts.first()).and_then(|r| surfaces_left(project, r.part));
        if let (Some(note), Some((_, r))) = (left, report.matched.first_mut()) {
            r.kept_reasons.push(note);
        }
        Ok(report)
    }

    /// The command that applies it; the new bodies join the 3D studies `studies`.
    pub fn command(&self, studies: Vec<StudyId>) -> Command {
        Command::ReplaceBodies {
            step: self.step.clone(),
            parts: self.parts.clone(),
            added: self.added.clone(),
            studies,
            sections: self.sections.edges.clone(),
        }
    }
}

/// True for a part made from the surfaces of a CAD file.
fn is_surface_part(project: &Project, part: PartId) -> bool {
    (project.part(part).and_then(|p| p.shell.as_ref()))
        .is_some_and(|s| s.source == ShellSource::SurfaceFile)
}

/// [`parts_of_file`] without the parts made from its surfaces.
pub(crate) fn solid_parts_of_file(project: &Project, part: PartId) -> Vec<PartId> {
    (parts_of_file(project, part).into_iter())
        .filter(|p| !is_surface_part(project, *p))
        .collect()
}

/// What to say when the solids of a file are replaced and parts from its surfaces stay.
pub(crate) fn surfaces_left(project: &Project, part: PartId) -> Option<String> {
    let names: Vec<String> = (parts_of_file(project, part).into_iter())
        .filter(|p| is_surface_part(project, *p))
        .map(|p| format!("'{}'", project.part_name(p)))
        .collect();
    if names.is_empty() {
        return None;
    }
    Some(format!(
        "Not replaced: {}, made from the surfaces of the same file. It keeps the old file; to \
         use the new one, replace it too.",
        names.join(", ")
    ))
}

/// The parts made from the same CAD file as `part`, itself included, in project order.
pub fn parts_of_file(project: &Project, part: PartId) -> Vec<PartId> {
    let Some(sha) = project.part(part).map(|p| p.step.sha256.as_str()) else {
        return Vec::new();
    };
    (project.parts.iter())
        .filter(|p| p.step.sha256 == sha)
        .map(|p| p.id)
        .collect()
}

/// Reads a changed version of the CAD file of `part` and finds the bodies of the old file in
/// it ([`match_bodies`]), for all parts made from that file. A file with one body replaced by
/// one with one body always matches, as `ReplacePartGeometry` does.
pub fn replace_file(
    project: &Project,
    part: PartId,
    file_name: &str,
    bytes: &[u8],
) -> Result<BodiesUpdate, MeshError> {
    if is_surface_part(project, part) {
        return Err(MeshError::Input(
            "That part comes from the surfaces of its file, not from a solid body.".into(),
        ));
    }
    // A part from the surfaces of the same file is no body: it is replaced by itself.
    let group = solid_parts_of_file(project, part);
    let old = project
        .part(part)
        .ok_or_else(|| MeshError::Input("The part was not found.".into()))?;
    let bodies = read_bodies(file_name, bytes)?;
    let before = {
        let ext = cad_extension(&old.step.file_name, &old.step.bytes)?;
        let file = TempFile::write(&ext, &old.step.bytes)?;
        import::read_logged(|s| {
            let mut out = Vec::new();
            for v in open_all(s, file.path())? {
                out.push(facts_of(s, v)?);
            }
            Ok(out)
        })?
    };
    let after: Vec<BodyFacts> = bodies.iter().map(CadBody::facts).collect();
    let found: Vec<Option<(usize, BodyMatchHow)>> = if before.len() == 1 && after.len() == 1 {
        vec![Some((0, BodyMatchHow::Name))]
    } else {
        match_bodies(&before, &after)
    };
    let step = StepFile::new(file_name, bytes.to_vec());
    let mut chosen = Vec::new();
    let mut in_project = BTreeSet::new();
    let mut unclear = BTreeSet::new();
    let spare = (0..after.len()).any(|j| !found.iter().flatten().any(|f| f.0 == j));
    for id in group {
        let Some(p) = project.part(id) else { continue };
        let index = p.body.as_ref().map_or(0, |b| b.index) as usize;
        in_project.insert(index);
        let now = found.get(index).copied().flatten();
        let clear = match now {
            Some((_, BodyMatchHow::Name)) => true,
            Some((j, BodyMatchHow::Position)) => {
                (before.get(index).zip(after.get(j))).is_some_and(|(a, b)| unchanged(a, b))
            }
            None => !spare,
        };
        if !clear {
            unclear.insert(id);
        }
        chosen.push((id, now.map(|(j, _)| j as u32)));
    }
    let skipped = (found.iter().enumerate())
        .filter(|(i, _)| !in_project.contains(i))
        .filter_map(|(_, m)| Some((*m)?.0 as u32))
        .collect();
    let mut out = BodiesUpdate {
        step,
        parts: Vec::new(),
        added: Vec::new(),
        left_out: Vec::new(),
        sections: SectionUpdates::default(),
        bodies,
        unclear,
        skipped,
    };
    out.build(project, &chosen);
    Ok(out)
}

/// True when the two bodies have the same place, box and volume.
fn unchanged(a: &BodyFacts, b: &BodyFacts) -> bool {
    let tiny = 1e-6 * norm(a.size);
    norm(sub(a.centre.to_array(), b.centre.to_array())) <= tiny
        && norm(sub(a.size, b.size)) <= tiny
        && (a.volume - b.volume).abs() <= 1e-6 * a.volume
}

fn free_name(project: &Project, name: &str) -> String {
    let taken = |n: &str| project.parts.iter().any(|p| p.name == n);
    if !taken(name) {
        return name.to_string();
    }
    let mut n = 2;
    while taken(&format!("{name} {n}")) {
        n += 1;
    }
    format!("{name} {n}")
}

#[cfg(test)]
mod tests {
    use super::body_name;

    #[test]
    fn names_come_from_the_end_of_the_path() {
        assert_eq!(body_name("Shapes/Machine/Plate").as_deref(), Some("Plate"));
        assert_eq!(body_name("Lid").as_deref(), Some("Lid"));
        assert_eq!(body_name(""), None);
        let made_up =
            "Shapes/Open CASCADE STEP translator 7.7 1/Open CASCADE STEP translator 7.7 1.1";
        assert_eq!(body_name(made_up), None);
    }
}

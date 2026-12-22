//! Several parts of a project open in one Gmsh model, each at its place: for finding the
//! joints between them and for meshing them together.

use std::collections::{BTreeMap, BTreeSet};

use simplesim_core::{FaceId, Part, PartEdgeId};

use crate::MeshError;
use crate::import::{TempFile, cad_extension, check_numbers, place_volume, solid_tags};
use crate::session::Session;

/// One part in the model.
pub(crate) struct OpenPart<'a> {
    pub part: &'a Part,
    /// Tag of its solid.
    pub volume: i32,
    /// Tags of its faces: face `n` of the part is `faces[n - 1]`.
    faces: Vec<i32>,
    /// Tags of its edges, likewise.
    edges: Vec<i32>,
}

impl OpenPart<'_> {
    /// The tag of a face of the part.
    pub fn face_tag(&self, id: FaceId) -> Result<i32, MeshError> {
        self.numbered(&self.faces, id.0, "face")
    }

    /// The edges of the part with their tags.
    pub fn edge_ids(&self) -> impl Iterator<Item = (PartEdgeId, i32)> {
        (1..).map(PartEdgeId).zip(self.edges.iter().copied())
    }

    /// The faces of the part with their tags.
    pub fn face_ids(&self) -> impl Iterator<Item = (FaceId, i32)> {
        (1..).map(FaceId).zip(self.faces.iter().copied())
    }

    fn numbered(&self, tags: &[i32], id: u32, what: &str) -> Result<i32, MeshError> {
        (id as usize)
            .checked_sub(1)
            .and_then(|i| tags.get(i).copied())
            .ok_or_else(|| {
                MeshError::Input(format!(
                    "Part '{}' has no {what} {id} in its CAD file. Replace the CAD file.",
                    self.part.name
                ))
            })
    }
}

/// Clears the model and puts `parts` in it, in order, each once at its place. Each CAD file
/// is read once. The parts share nothing, also where they touch. Faces and edges are checked
/// against the stored ones (see `import::check_numbers`). Parts with split lines are refused:
/// a study with several parts has none.
pub(crate) fn open_parts<'a>(
    s: &mut Session,
    parts: &[&'a Part],
) -> Result<Vec<OpenPart<'a>>, MeshError> {
    s.clear()?;
    if let Some(p) = parts.iter().find(|p| !p.split_lines.is_empty()) {
        return Err(MeshError::Input(format!(
            "Part '{}' has split lines, which do not work with several parts yet.",
            p.name
        )));
    }
    // The solids of each file.
    let mut files: BTreeMap<&str, Vec<i32>> = BTreeMap::new();
    let mut volumes: Vec<i32> = Vec::with_capacity(parts.len());
    for part in parts {
        let sha = part.step.sha256.as_str();
        if !files.contains_key(sha) {
            files.insert(sha, read_file(s, part)?);
        }
        let solids = files.get(sha).map_or(&[][..], Vec::as_slice);
        let index = part.body.as_ref().map_or(0, |b| b.index);
        let whole = part.body.is_some() || solids.len() == 1;
        let volume = solids.get(index as usize).copied().filter(|_| whole);
        volumes.push(volume.ok_or_else(|| {
            MeshError::Input(format!(
                "The body of part '{}' is not in its CAD file. Replace the CAD file.",
                part.name
            ))
        })?);
    }
    // A body used by several parts is copied for the later ones, before any of them moves.
    let mut seen: BTreeSet<i32> = BTreeSet::new();
    for v in &mut volumes {
        if !seen.insert(*v) {
            let copy = s.occ_copy(&[(3, *v)])?;
            *v = (copy.first())
                .map(|(_, t)| *t)
                .ok_or_else(|| MeshError::Gmsh("a body could not be copied".into()))?;
            seen.insert(*v);
        }
    }
    let unused: Vec<(i32, i32)> = (files.values().flatten())
        .filter(|t| !volumes.contains(t))
        .map(|t| (3, *t))
        .collect();
    if !unused.is_empty() {
        s.occ_remove(&unused, true)?;
    }
    for (part, v) in parts.iter().zip(&volumes) {
        place_volume(s, *v, part)?;
    }
    s.occ_synchronize()?;
    let mut out = Vec::with_capacity(parts.len());
    for (part, volume) in parts.iter().zip(volumes) {
        let (faces, edges) = solid_tags(s, volume)?;
        check_numbers(s, volume, part, &faces, &edges)?;
        out.push(OpenPart {
            part,
            volume,
            faces,
            edges,
        });
    }
    Ok(out)
}

/// Adds the solids of a part's CAD file to the model; sewn from surfaces when it has none.
fn read_file(s: &mut Session, part: &Part) -> Result<Vec<i32>, MeshError> {
    let ext = cad_extension(&part.step.file_name, &part.step.bytes)?;
    let file = TempFile::write(&ext, &part.step.bytes)?;
    s.set_string("Geometry.OCCTargetUnit", "MM")?;
    let mut solids = Vec::new();
    for heal in [0.0, 1.0] {
        s.set_number("Geometry.OCCSewFaces", heal)?;
        s.set_number("Geometry.OCCMakeSolids", heal)?;
        let read = s.occ_import_shapes(file.path())?;
        solids = (read.iter().filter(|(d, _)| *d == 3))
            .map(|(_, t)| *t)
            .collect();
        if !solids.is_empty() {
            break;
        }
        if !read.is_empty() {
            s.occ_remove(&read, true)?;
        }
    }
    Ok(solids)
}

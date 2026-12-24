//! Re-importing a changed CAD file into an existing part (issue #121).
//!
//! A part's faces are numbered by the CAD reader, so a changed file gives new numbers.
//! [`match_faces`] finds, for every old face, "the same face" in the new file:
//!
//! 1. **Fingerprint.** A new face with exactly the same fingerprint (kind, area, centre
//!    and normal / axis / radius, see `simplesim_mesh::import_cad`) is the same face.
//! 2. **Nearest.** Each old face left over is compared with each new face left over of
//!    the same kind. A pair is a candidate only when all of these hold:
//!    * the centres are at most [`POSITION_TOLERANCE`] × the part size apart (part size =
//!      diagonal of the box around the centres of all old and new faces);
//!    * the larger area is at most [`AREA_RATIO_LIMIT`] × the smaller;
//!    * planes: the outward normals are at most [`ANGLE_TOLERANCE_DEG`] apart;
//!    * cylinders and cones: the axes are at most [`ANGLE_TOLERANCE_DEG`] apart (either
//!      sign);
//!    * cylinders and spheres: the larger radius is at most [`RADIUS_RATIO_LIMIT`] × the
//!      smaller.
//!
//!    Candidates are taken best first (score = centre distance / part size +
//!    |ln(area ratio)| + |ln(radius ratio)|; ties by old id, then new id) and each new
//!    face is used once.
//!
//! CAD edges of the part (`Part::edges`, used by supports along a line) are found the
//! same way by [`match_edges`]: same fingerprint first, then the same kind of edge
//! whose midpoint is at most [`POSITION_TOLERANCE`] × the part size away (part size =
//! diagonal of the box around the ends and midpoints of all old and new edges) and whose
//! larger length is at most [`LENGTH_RATIO_LIMIT`] × the smaller (score = midpoint
//! distance / part size + |ln(length ratio)|, best first, each new edge used once). When
//! the old edges are not known (a part from a version 4 file), an edge keeps its id only
//! if the CAD file is identical; otherwise it is lost.
//!
//! # Split lines
//! A changed file removes every split line of the part and every split point of its
//! sections before the match (owner decision 2026-12-21, [`crate::split`]): items on all
//! the pieces go back to the whole face or edge, items on only some keep none ("needs
//! faces"). The identical file keeps the splits.
//!
//! An old face with no match is "lost". [`plan`] turns the match into a
//! [`ReimportReport`] for the user before anything changes; the command
//! `ReplacePartGeometry` applies the same match.

use crate::command::{CommandError, SectionEdges};
use crate::coords::CsDefinition;
use crate::geom::{Axis, Vec3};
use crate::ids::{FaceId, LoadId, PartEdgeId, PartId, SectionId, StudyId};
use crate::model::*;
use crate::units::Quantity;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;

/// Largest centre distance for a match by position, as a fraction of the part size.
pub const POSITION_TOLERANCE: f64 = 0.10;
/// Largest angle between plane normals or between cylinder / cone axes (degrees).
pub const ANGLE_TOLERANCE_DEG: f64 = 1.0;
/// Largest ratio of the larger to the smaller face area.
pub const AREA_RATIO_LIMIT: f64 = 2.0;
/// Largest ratio of the larger to the smaller radius (cylinders and spheres).
pub const RADIUS_RATIO_LIMIT: f64 = 1.25;
/// Largest ratio of the larger to the smaller edge length (CAD edges of a part).
pub const LENGTH_RATIO_LIMIT: f64 = 2.0;

/// How an old face was found in the new file.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum MatchHow {
    /// Same fingerprint: the face did not change.
    Fingerprint,
    /// Same kind, nearest by position within the tolerances.
    Nearest {
        /// Distance between the old and new centres (mm).
        distance: f64,
    },
}

/// The result of [`match_faces`]: where each old face went.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct FaceMatch {
    /// Old face id → (new face id, how it was found). Old faces not here are lost.
    pub pairs: BTreeMap<FaceId, (FaceId, MatchHow)>,
}

impl FaceMatch {
    /// The new id of an old face, or `None` if the face is lost.
    pub fn new_id(&self, old: FaceId) -> Option<FaceId> {
        self.pairs.get(&old).map(|(n, _)| *n)
    }

    /// How many old faces were found by fingerprint.
    pub fn by_fingerprint(&self) -> usize {
        self.pairs
            .values()
            .filter(|(_, h)| matches!(h, MatchHow::Fingerprint))
            .count()
    }

    /// How many old faces were found by position.
    pub fn by_position(&self) -> usize {
        self.pairs.len() - self.by_fingerprint()
    }

    /// Maps a list of old face ids: the new ids of the faces found (in the same order,
    /// without repeats) and the old ids of the faces lost.
    pub fn map_list(&self, faces: &[FaceId]) -> (Vec<FaceId>, Vec<FaceId>) {
        let mut kept = Vec::new();
        let mut lost = Vec::new();
        for f in faces {
            match self.new_id(*f) {
                Some(n) if !kept.contains(&n) => kept.push(n),
                Some(_) => {}
                None => lost.push(*f),
            }
        }
        (kept, lost)
    }
}

/// Size of the part for the position tolerance: the diagonal of the box around all
/// face centres, or the square root of the total area if that box is flat to a point.
fn part_size(old: &[Face], new: &[Face]) -> f64 {
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for f in old.iter().chain(new) {
        let c = f.centroid.to_array();
        for k in 0..3 {
            lo[k] = lo[k].min(c[k]);
            hi[k] = hi[k].max(c[k]);
        }
    }
    let diag = Vec3::new(hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]).length();
    if diag.is_finite() && diag > 0.0 {
        diag
    } else {
        old.iter().chain(new).map(|f| f.area).sum::<f64>().sqrt()
    }
}

/// |ln(a / b)|, or `None` when either is not positive or the ratio is above `limit`.
fn log_ratio(a: f64, b: f64, limit: f64) -> Option<f64> {
    if !(a > 0.0 && b > 0.0) {
        return None;
    }
    let r = (a / b).ln().abs();
    (r <= limit.ln() + 1e-12).then_some(r)
}

/// True when two unit-ish directions are within the angle tolerance (`either_sign`
/// allows opposite directions, for axes).
fn directions_agree(a: Vec3, b: Vec3, either_sign: bool) -> bool {
    let (Some(a), Some(b)) = (a.normalized(), b.normalized()) else {
        return false;
    };
    let d = a.dot(b);
    let d = if either_sign { d.abs() } else { d };
    d >= ANGLE_TOLERANCE_DEG.to_radians().cos()
}

/// The score of a candidate pair (lower is better), or `None` if it fails a tolerance.
fn score(o: &Face, n: &Face, size: f64) -> Option<(f64, f64)> {
    if o.kind != n.kind {
        return None;
    }
    let distance = n.centroid.minus(o.centroid).length();
    if distance.is_nan() || distance > POSITION_TOLERANCE * size {
        return None;
    }
    let mut s = distance / size + log_ratio(o.area, n.area, AREA_RATIO_LIMIT)?;
    match o.kind {
        FaceKind::Plane => {
            if let (Some(a), Some(b)) = (o.normal, n.normal)
                && !directions_agree(a, b, false)
            {
                return None;
            }
        }
        FaceKind::Cylinder | FaceKind::Cone => {
            if let (Some(a), Some(b)) = (o.axis, n.axis)
                && !directions_agree(a.direction, b.direction, true)
            {
                return None;
            }
        }
        FaceKind::Sphere | FaceKind::Other => {}
    }
    if matches!(o.kind, FaceKind::Cylinder | FaceKind::Sphere)
        && let (Some(a), Some(b)) = (o.radius, n.radius)
    {
        s += log_ratio(a, b, RADIUS_RATIO_LIMIT)?;
    }
    Some((s, distance))
}

/// Finds each old face in the new face list. See the module documentation for the rules.
pub fn match_faces(old: &[Face], new: &[Face]) -> FaceMatch {
    let mut out = FaceMatch::default();
    let mut used: BTreeSet<FaceId> = BTreeSet::new();
    // 1. Fingerprints. If several new faces share a fingerprint, prefer the same id.
    let mut by_fp: HashMap<&str, Vec<&Face>> = HashMap::new();
    for n in new {
        by_fp.entry(n.fingerprint.as_str()).or_default().push(n);
    }
    for o in old {
        let Some(list) = by_fp.get(o.fingerprint.as_str()) else {
            continue;
        };
        let free = |n: &&&Face| !used.contains(&n.id);
        let pick = list
            .iter()
            .filter(free)
            .find(|n| n.id == o.id)
            .or_else(|| list.iter().find(free));
        if let Some(n) = pick {
            used.insert(n.id);
            out.pairs.insert(o.id, (n.id, MatchHow::Fingerprint));
        }
    }
    // 2. Nearest of the same kind, best candidates first.
    let size = part_size(old, new);
    let mut candidates: Vec<(f64, FaceId, FaceId, f64)> = Vec::new();
    for o in old.iter().filter(|o| !out.pairs.contains_key(&o.id)) {
        for n in new.iter().filter(|n| !used.contains(&n.id)) {
            if let Some((s, d)) = score(o, n, size) {
                candidates.push((s, o.id, n.id, d));
            }
        }
    }
    candidates.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)).then(a.2.cmp(&b.2)));
    for (_, o, n, distance) in candidates {
        if out.pairs.contains_key(&o) || used.contains(&n) {
            continue;
        }
        used.insert(n);
        out.pairs.insert(o, (n, MatchHow::Nearest { distance }));
    }
    out
}

/// The result of [`match_edges`]: where each old CAD edge of a part went.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct EdgeMatch {
    /// Old edge id → (new edge id, how it was found). Old edges not here are lost.
    pub pairs: BTreeMap<PartEdgeId, (PartEdgeId, MatchHow)>,
}

impl EdgeMatch {
    /// The new id of an old edge, or `None` if the edge is lost.
    pub fn new_id(&self, old: PartEdgeId) -> Option<PartEdgeId> {
        self.pairs.get(&old).map(|(n, _)| *n)
    }

    /// Maps a list of old edge ids: the new ids of the edges found (in the same order,
    /// without repeats) and the old ids of the edges lost.
    pub fn map_list(&self, edges: &[PartEdgeId]) -> (Vec<PartEdgeId>, Vec<PartEdgeId>) {
        let mut kept = Vec::new();
        let mut lost = Vec::new();
        for e in edges {
            match self.new_id(*e) {
                Some(n) if !kept.contains(&n) => kept.push(n),
                Some(_) => {}
                None => lost.push(*e),
            }
        }
        (kept, lost)
    }
}

/// Size of the part for the edge position tolerance: the diagonal of the box around the
/// ends and midpoints of all old and new edges, or the total length if that box is a
/// point.
fn edge_part_size(old: &[PartEdge], new: &[PartEdge]) -> f64 {
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for e in old.iter().chain(new) {
        for p in [e.start, e.end, e.midpoint] {
            let c = p.to_array();
            for k in 0..3 {
                lo[k] = lo[k].min(c[k]);
                hi[k] = hi[k].max(c[k]);
            }
        }
    }
    let diag = Vec3::new(hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]).length();
    if diag.is_finite() && diag > 0.0 {
        diag
    } else {
        old.iter().chain(new).map(|e| e.length).sum()
    }
}

/// Finds each old CAD edge in the new edge list. See the module documentation for the
/// rules.
pub fn match_edges(old: &[PartEdge], new: &[PartEdge]) -> EdgeMatch {
    let mut out = EdgeMatch::default();
    let mut used: BTreeSet<PartEdgeId> = BTreeSet::new();
    let mut by_fp: HashMap<&str, Vec<&PartEdge>> = HashMap::new();
    for n in new {
        by_fp.entry(n.fingerprint.as_str()).or_default().push(n);
    }
    for o in old {
        let Some(list) = by_fp.get(o.fingerprint.as_str()) else {
            continue;
        };
        let free = |n: &&&PartEdge| !used.contains(&n.id);
        let pick = list
            .iter()
            .filter(free)
            .find(|n| n.id == o.id)
            .or_else(|| list.iter().find(free));
        if let Some(n) = pick {
            used.insert(n.id);
            out.pairs.insert(o.id, (n.id, MatchHow::Fingerprint));
        }
    }
    let size = edge_part_size(old, new);
    let mut candidates: Vec<(f64, PartEdgeId, PartEdgeId, f64)> = Vec::new();
    for o in old.iter().filter(|o| !out.pairs.contains_key(&o.id)) {
        for n in new
            .iter()
            .filter(|n| !used.contains(&n.id) && n.kind == o.kind)
        {
            let distance = o.midpoint.minus(n.midpoint).length();
            // A distance that is not a number is never a match.
            if distance.is_nan() || distance > POSITION_TOLERANCE * size {
                continue;
            }
            let Some(lr) = log_ratio(o.length, n.length, LENGTH_RATIO_LIMIT) else {
                continue;
            };
            candidates.push((distance / size + lr, o.id, n.id, distance));
        }
    }
    candidates.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)).then(a.2.cmp(&b.2)));
    for (_, o, n, distance) in candidates {
        if out.pairs.contains_key(&o) || used.contains(&n) {
            continue;
        }
        used.insert(n);
        out.pairs.insert(o, (n, MatchHow::Nearest { distance }));
    }
    out
}

/// Where the edges of `old` go when its CAD file becomes `step` with `new_edges`: by
/// [`match_edges`] when the old edges are known; otherwise every id that the new file
/// has, if the file is identical (same CAD reader numbering), and none if not.
fn edge_match_for(
    old: &Part,
    step: &StepFile,
    new_edges: &[PartEdge],
    used: &[PartEdgeId],
) -> EdgeMatch {
    if !old.edges.is_empty() {
        return match_edges(old.file_edges(), new_edges);
    }
    let mut out = EdgeMatch::default();
    if old.step.sha256 == step.sha256 {
        for id in used {
            if new_edges.is_empty() || new_edges.iter().any(|e| e.id == *id) {
                out.pairs.insert(*id, (*id, MatchHow::Fingerprint));
            }
        }
    }
    out
}

/// Every CAD edge list of `part` in the project (fixtures, loads, joints made by hand and
/// connectors on edges of the part), with who owns it, in project order.
pub(crate) fn edge_lists(p: &Project, part: PartId) -> Vec<(String, Vec<PartEdgeId>)> {
    let mut out = Vec::new();
    let mut target = |who: String, t: &Target| {
        if let Target::PartEdges { part: tp, edges } = t
            && *tp == part
        {
            out.push((who, edges.clone()));
        }
    };
    for c in &p.fixture_cells {
        for f in &c.fixtures {
            target(format!("Fixture '{}'", f.name), &f.target);
        }
    }
    for c in &p.load_cells {
        for l in &c.loads {
            target(format!("Load '{}'", l.name), &l.target);
        }
    }
    for a in p.studies.iter().map(|s| &s.assembly) {
        // Automatic joints are found again.
        for j in a.joints.iter().filter(|j| j.by_hand) {
            target(format!("Joint '{}'", j.name), &j.a);
            target(format!("Joint '{}'", j.name), &j.b);
        }
        for c in &a.connectors {
            for t in c.kind.targets() {
                target(format!("Connector '{}'", c.name), t);
            }
        }
    }
    out
}

/// What re-importing does to one item (fixture, load, joint, connector) on CAD edges of the
/// part.
#[derive(Debug, Clone, PartialEq)]
pub struct EdgeChange {
    /// Who it is, for example "Fixture 'Line support'".
    pub who: String,
    /// How many edges it had before.
    pub edges_before: usize,
    /// The old ids of its edges that were not found.
    pub lost: Vec<PartEdgeId>,
}

impl EdgeChange {
    /// True when the item lost every edge it had (it is kept, marked "needs edges").
    pub fn lost_all(&self) -> bool {
        self.edges_before > 0 && self.lost.len() == self.edges_before
    }
}

/// What re-importing does to one fixture, load, mesh control, face group or section.
#[derive(Debug, Clone, PartialEq)]
pub struct ItemChange {
    /// Who it is, for example "Load 'Pressure 1'" or "Face group 'Holes'".
    pub who: String,
    /// How many faces it had before.
    pub faces_before: usize,
    /// The old ids of its faces that were not found.
    pub lost: Vec<FaceId>,
    /// Plain-English description of each lost face ("a round hole or pin, 20 mm
    /// across"), in the project's display units.
    pub lost_descriptions: Vec<String>,
}

impl ItemChange {
    /// True when the item lost every face it had (it is kept, marked "needs faces").
    pub fn lost_all(&self) -> bool {
        self.faces_before > 0 && self.lost.len() == self.faces_before
    }
}

/// What re-importing a part would do, shown to the user before anything changes.
#[derive(Debug, Clone, PartialEq)]
pub struct ReimportReport {
    /// The part's name.
    pub part_name: String,
    /// How many faces the part had.
    pub faces_before: usize,
    /// How many faces the new file has.
    pub faces_after: usize,
    /// How the old faces were found.
    pub matching: FaceMatch,
    /// Split lines of the part and split points of its sections that are removed because
    /// the file changed (their names).
    pub splits_removed: Vec<String>,
    /// What removing them does to items that were on only some of the pieces: one
    /// plain-English line each.
    pub split_items: Vec<String>,
    /// Items that lose at least one face, in project order (face groups, fixtures,
    /// loads, mesh controls).
    pub changed: Vec<ItemChange>,
    /// Fixtures on CAD edges of the part that lose at least one edge, in project order.
    pub edges_changed: Vec<EdgeChange>,
    /// Sections cut on a flat face that is gone: they change to a cutting plane at the
    /// same place.
    pub sections_to_plane: Vec<String>,
    /// Sections of the part whose 2D shape (edges) is not updated by this re-import.
    pub sections_kept: Vec<String>,
    /// Material cells whose material direction came from a face that is gone: they keep
    /// their directions as they were.
    pub orientations_kept: Vec<String>,
    /// Plain-English reasons why sections keep their old 2D shape, one line each (set
    /// by a caller that tried to compute new edges, for example with
    /// `simplesim_mesh::reimport_sections`). When not empty, these lines replace the
    /// generic "keeps the 2D shape" lines.
    pub kept_reasons: Vec<String>,
    /// Coordinate systems made from a face and an edge, and centrifugal loads spinning
    /// about a face or edge, whose face or edge is gone: plain-English lines. They keep
    /// their axes (as three points, or as a typed line).
    pub picks_kept: Vec<String>,
    /// What happens to the shell of a part calculated as one: plain-English lines.
    pub shell: Vec<String>,
    /// Fine models of studies of the part when the file changed: their box stays at the
    /// same place, which may not be round the same detail any more (their names).
    pub fine_models_kept: Vec<String>,
}

impl ReimportReport {
    /// True when re-importing changes nothing that uses the faces.
    pub fn nothing_lost(&self) -> bool {
        self.changed.is_empty()
            && self.splits_removed.is_empty()
            && self.edges_changed.is_empty()
            && self.sections_to_plane.is_empty()
            && self.orientations_kept.is_empty()
            && self.picks_kept.is_empty()
            && self.shell.is_empty()
    }

    /// The report as plain-English lines, for the app dialog and the command line.
    pub fn lines(&self) -> Vec<String> {
        let m = &self.matching;
        let found = m.pairs.len();
        let after = if self.faces_after == 1 {
            "1 face".to_owned()
        } else {
            format!("{} faces", self.faces_after)
        };
        let mut out = vec![format!(
            "{found} of {} faces found in the new file ({} unchanged, {} found by position). \
             The new file has {after}.",
            self.faces_before,
            m.by_fingerprint(),
            m.by_position(),
        )];
        if !self.splits_removed.is_empty() {
            let names: Vec<String> = self
                .splits_removed
                .iter()
                .map(|n| format!("'{n}'"))
                .collect();
            let (what, them) = if names.len() == 1 {
                ("split", "it")
            } else {
                ("splits", "them")
            };
            out.push(format!(
                "The CAD file changed, so the {what} {} will be removed. Make {them} again on the new part if you need {them}.",
                names.join(", ")
            ));
        }
        out.extend(self.split_items.iter().cloned());
        out.extend(self.shell.iter().cloned());
        for c in &self.changed {
            let was = match c.lost_descriptions.as_slice() {
                [one] => format!(" (was {one})"),
                many if !many.is_empty() => format!(" (were {})", many.join("; ")),
                _ => String::new(),
            };
            if c.lost_all() {
                out.push(format!(
                    "{} lost all its faces{was}. It is kept and marked \"needs faces\": \
                     pick its faces again or delete it.",
                    c.who
                ));
            } else {
                // A partial loss means the item had at least two faces.
                out.push(format!(
                    "{} lost {} of its {} faces{was}.",
                    c.who,
                    c.lost.len(),
                    c.faces_before
                ));
            }
        }
        for c in &self.edges_changed {
            if c.lost_all() {
                out.push(format!(
                    "{} lost all its edges. It is kept and marked \"needs edges\": pick \
                     its edges again or delete it.",
                    c.who
                ));
            } else {
                out.push(format!(
                    "{} lost {} of its {} edges.",
                    c.who,
                    c.lost.len(),
                    c.edges_before
                ));
            }
        }
        for s in &self.sections_to_plane {
            out.push(format!(
                "Section '{s}' was cut on a flat face that is gone. It now uses a cutting \
                 plane at the same place."
            ));
        }
        for c in &self.orientations_kept {
            out.push(format!(
                "Material cell '{c}' took its material direction from a face that is gone. \
                 It keeps the same direction; pick a face again to change it."
            ));
        }
        out.extend(self.picks_kept.iter().cloned());
        for f in &self.fine_models_kept {
            out.push(format!(
                "Fine model '{f}' keeps its box at the same place. Check that it is still \
                 around the detail you want to see."
            ));
        }
        out.extend(self.kept_reasons.iter().cloned());
        for s in self
            .sections_kept
            .iter()
            .filter(|_| self.kept_reasons.is_empty())
        {
            out.push(format!(
                "Section '{s}' keeps the 2D shape of the old file. Change the section to \
                 update it."
            ));
        }
        if self.nothing_lost() {
            out.push("Every fixture, load and face group keeps all its faces and edges.".into());
        }
        out
    }
}

/// Rounds to 4 significant digits for display.
fn round4(x: f64) -> f64 {
    if x == 0.0 || !x.is_finite() {
        return x;
    }
    let p = 10f64.powi(3 - x.abs().log10().floor() as i32);
    (x * p).round() / p
}

/// Plain-English description of a face, in the project's display units.
pub fn describe_face(project: &Project, f: &Face) -> String {
    let u = project.display_units;
    let len = |x: f64| {
        format!(
            "{} {}",
            round4(u.to_display(Quantity::Length, x)),
            u.unit_label(Quantity::Length)
        )
    };
    let area = format!(
        "{} {}",
        round4(u.to_display(Quantity::Area, f.area)),
        u.unit_label(Quantity::Area)
    );
    match (f.kind, f.radius) {
        (FaceKind::Plane, _) => format!("a flat face of {area}"),
        (FaceKind::Cylinder, Some(r)) => format!("a round hole or pin, {} across", len(2.0 * r)),
        (FaceKind::Cylinder, None) => format!("a round face of {area}"),
        (FaceKind::Cone, _) => format!("a cone-shaped face of {area}"),
        (FaceKind::Sphere, Some(r)) => format!("a ball-shaped face, {} across", len(2.0 * r)),
        (FaceKind::Sphere, None) => format!("a ball-shaped face of {area}"),
        (FaceKind::Other, _) => format!("a curved face of {area}"),
    }
}

/// Every face list in the project on `part`, with who owns it, in project order: face
/// groups, fixtures, loads, mesh controls, design studies of a thickness, joints, connectors.
pub(crate) fn face_lists(p: &Project, part: PartId) -> Vec<(String, Vec<FaceId>)> {
    let mut out = Vec::new();
    for g in p.face_groups.iter().filter(|g| g.part == part) {
        out.push((format!("Face group '{}'", g.name), g.faces.clone()));
    }
    let mut target = |who: String, t: &Target| {
        if let Target::Faces { part: tp, faces } = t
            && *tp == part
        {
            out.push((who, faces.clone()));
        }
    };
    for c in &p.fixture_cells {
        for f in &c.fixtures {
            target(format!("Fixture '{}'", f.name), &f.target);
        }
    }
    for c in &p.load_cells {
        for l in &c.loads {
            target(format!("Load '{}'", l.name), &l.target);
        }
    }
    for c in &p.mesh_cells {
        for m in &c.settings.controls {
            if let MeshRegion::Target { target: t } = &m.region {
                target(format!("A mesh control in '{}'", c.name), t);
            }
        }
    }
    for (who, on, faces) in crate::design::thickness_faces(p) {
        let faces = faces.clone();
        target(who, &Target::Faces { part: on, faces });
    }
    for s in &p.studies {
        // The faces of automatic joints are found again, not carried over.
        for j in s.assembly.joints.iter().filter(|j| j.by_hand) {
            target(format!("Joint '{}'", j.name), &j.a);
            target(format!("Joint '{}'", j.name), &j.b);
        }
        for c in &s.assembly.connectors {
            for t in c.kind.targets() {
                target(format!("Connector '{}'", c.name), t);
            }
        }
    }
    out
}

/// Works out what replacing `part`'s CAD file with `new_step` (faces `new_faces`, CAD
/// edges `new_edges`) would do, without changing anything. `sections_updated` lists the sections whose new edges the caller will pass
/// with the command; other sections of the part are reported as keeping their old 2D
/// shape. `None` if the part does not exist.
pub fn plan(
    project: &Project,
    part: PartId,
    new_step: &StepFile,
    new_faces: &[Face],
    new_edges: &[PartEdge],
    sections_updated: &[SectionId],
) -> Option<ReimportReport> {
    let changed_file = project.part(part)?.step.sha256 != new_step.sha256;
    let splits = splits_on(project, part);
    let mut split_items = Vec::new();
    let undivided;
    let project = if changed_file && !splits.is_empty() {
        let mut p = project.clone();
        // It cannot fail for a valid project; if it did, the command would say why.
        split_items = crate::split::remove_all_splits(&mut p, part).ok()?.1.lines;
        undivided = p;
        &undivided
    } else {
        project
    };
    let old = project.part(part)?;
    if old.division.is_some() {
        // The identical file keeps the split lines and everything on their pieces.
        let whole = old.whole_faces();
        return Some(ReimportReport {
            part_name: old.name.clone(),
            faces_before: whole.len(),
            faces_after: whole.len(),
            matching: match_faces(whole, whole),
            splits_removed: Vec::new(),
            split_items: Vec::new(),
            changed: Vec::new(),
            edges_changed: Vec::new(),
            sections_to_plane: Vec::new(),
            sections_kept: Vec::new(),
            orientations_kept: Vec::new(),
            kept_reasons: Vec::new(),
            picks_kept: Vec::new(),
            shell: Vec::new(),
            fine_models_kept: Vec::new(),
        });
    }
    let matching = match_faces(old.file_faces(), new_faces);
    let lists = edge_lists(project, part);
    let mut used: Vec<PartEdgeId> = lists.iter().flat_map(|(_, e)| e.iter().copied()).collect();
    used.extend(picked_edges(project, part));
    let edge_matching = edge_match_for(old, new_step, new_edges, &used);
    let edges_changed = lists
        .into_iter()
        .filter_map(|(who, edges)| {
            let (_, lost) = edge_matching.map_list(&edges);
            (!lost.is_empty()).then_some(EdgeChange {
                who,
                edges_before: edges.len(),
                lost,
            })
        })
        .collect();
    let face = |id: FaceId| old.faces.iter().find(|f| f.id == id);
    let mut changed = Vec::new();
    for (who, faces) in face_lists(project, part) {
        let (_, lost) = matching.map_list(&faces);
        if lost.is_empty() {
            continue;
        }
        let lost_descriptions = lost
            .iter()
            .map(|id| match face(*id) {
                Some(f) => describe_face(project, f),
                None => format!("face {}, which was not on the part", id.0),
            })
            .collect();
        changed.push(ItemChange {
            who,
            faces_before: faces.len(),
            lost,
            lost_descriptions,
        });
    }
    let mut sections_to_plane = Vec::new();
    let mut sections_kept = Vec::new();
    for s in project.sections.iter().filter(|s| s.part == part) {
        if let SectionSource::FlatFace { face } = s.source
            && matching.new_id(face).is_none()
        {
            sections_to_plane.push(s.name.clone());
        }
        if !sections_updated.contains(&s.id) {
            sections_kept.push(s.name.clone());
        }
    }
    let orientations_kept = project
        .material_cells
        .iter()
        .filter(|c| {
            c.orientations().any(|o| match o.source {
                OrientationSource::Face {
                    part: p,
                    face: Some(f),
                    ..
                } => p == part && matching.new_id(f).is_none(),
                _ => false,
            })
        })
        .map(|c| c.name.clone())
        .collect();
    let picks_kept = picks_kept(project, part, &matching, &edge_matching);
    let shell = if changed_file {
        crate::shell::replace_lines(old, new_faces, &matching)
    } else {
        Vec::new()
    };
    Some(ReimportReport {
        orientations_kept,
        part_name: old.name.clone(),
        faces_before: old.faces.len(),
        faces_after: new_faces.len(),
        matching,
        splits_removed: if changed_file { splits } else { Vec::new() },
        split_items,
        changed,
        edges_changed,
        sections_to_plane,
        sections_kept,
        kept_reasons: Vec::new(),
        picks_kept,
        shell,
        fine_models_kept: project
            .studies
            .iter()
            .filter(|s| changed_file && s.has_part(part))
            .flat_map(|s| s.fine_models.iter().map(|f| f.name.clone()))
            .collect(),
    })
}

/// The names of the split lines of `part` and of the split points of its sections.
fn splits_on(p: &Project, part: PartId) -> Vec<String> {
    let lines = p
        .parts
        .iter()
        .filter(|x| x.id == part)
        .flat_map(|x| x.split_lines.iter().map(|s| s.name.clone()));
    let points = p
        .sections
        .iter()
        .filter(|s| s.part == part)
        .flat_map(|s| s.split_points.iter().map(|x| x.name.clone()));
    lines.chain(points).collect()
}

/// Where section `s` (of `old`) is cut after the part's faces become `new_faces`, given
/// the face match `m`: a cutting plane stays as it is; a flat face follows that face; a
/// flat face that is gone becomes a cutting plane at the old face's centre and normal.
/// `Err` (plain English) when the face turned slightly (the section's in-plane axes no
/// longer lie in its plane) or was not a known flat face.
fn source_after(
    old: &Part,
    new_faces: &[Face],
    m: &FaceMatch,
    s: &Section,
) -> Result<SectionSource, String> {
    let SectionSource::FlatFace { face } = s.source else {
        return Ok(s.source.clone());
    };
    match m.new_id(face) {
        Some(n) => {
            // The section's in-plane axes were set for the old face; a face that turned
            // (found by position within 1°) would leave them out of plane.
            let normal_of = |list: &[Face], id: FaceId| {
                list.iter()
                    .find(|f| f.id == id)
                    .and_then(|f| f.normal?.normalized())
            };
            if let (Some(a), Some(b)) = (normal_of(&old.faces, face), normal_of(new_faces, n))
                && a.minus(b).length() > crate::validate::DIRECTION_TOLERANCE
            {
                return Err(format!(
                    "Section '{}' is cut on a face that is turned slightly in the new \
                     file. Change the section to a cutting plane first, then replace \
                     the part.",
                    s.name
                ));
            }
            Ok(SectionSource::FlatFace { face: n })
        }
        None => old
            .faces
            .iter()
            .find(|f| f.id == face)
            .and_then(|f| Some((f.centroid, f.normal?)))
            .map(|(origin, normal)| SectionSource::Plane { origin, normal })
            .ok_or_else(|| {
                format!(
                    "Section '{}' is cut on face {}, which is not a known flat face of \
                     part '{}'. Change the section first.",
                    s.name, face.0, old.name
                )
            }),
    }
}

/// Where `section` will be cut once `ReplacePartGeometry` gives its part `new_faces`
/// (see the command). The caller uses it to compute the section's new edges
/// (`simplesim_mesh::section_shape`) before applying the command. `Err` in plain
/// English when the section or its part does not exist, or the command would refuse
/// the section.
pub fn section_source_after(
    project: &Project,
    section: SectionId,
    new_faces: &[Face],
) -> Result<SectionSource, String> {
    let s = project
        .section(section)
        .ok_or_else(|| format!("There is no section with id {section}."))?;
    let old = project
        .part(s.part)
        .ok_or_else(|| format!("Section '{}' uses a part that does not exist.", s.name))?;
    // A section is cut from the whole part: its flat face is a whole face.
    if let Some(place) = &old.placement {
        let m = match_faces(old.file_faces(), new_faces);
        let placed: Vec<Face> = new_faces.iter().map(|f| place.face(f)).collect();
        return source_after(old, &placed, &m, s);
    }
    let m = match_faces(old.whole_faces(), new_faces);
    source_after(&old.without_splits(), new_faces, &m, s)
}

/// Checks new edges for a section with the `UpdateSection` rules, without changing
/// anything: `Err` names every fixture, load, mesh control and edge group that uses an
/// edge the new shape does not have. A caller can then leave that section out of
/// `ReplacePartGeometry` (it keeps its old edges) instead of the whole command being
/// refused. The section's split points do not count: a changed CAD file removes them.
pub fn check_section_edges(project: &Project, new: &SectionEdges) -> Result<(), String> {
    let old = project
        .section(new.section)
        .ok_or_else(|| format!("There is no section with id {}.", new.section))?
        .without_splits();
    if new.edges.is_empty() {
        return Ok(());
    }
    let mut trial = project.clone();
    crate::split::remove_split_points(&mut trial, new.section).map_err(|e| e.to_string())?;
    crate::command::remap_section_edges(&mut trial, &old, &new.edges).map_err(|e| e.to_string())
}

/// Applies `Command::ReplacePartGeometry` (see its documentation). Returns the studies
/// whose results it makes out of date. On `Err` the caller discards `p`. `faces` and `edges`
/// are at their place in the CAD file; a moved part stays moved. `body` is the body of the
/// new file.
pub(crate) fn replace_part_geometry(
    p: &mut Project,
    part: PartId,
    step: &StepFile,
    body: Option<&PartBody>,
    (faces, edges): (&[Face], &[PartEdge]),
    sections: &[SectionEdges],
) -> Result<Vec<StudyId>, CommandError> {
    let old = p
        .part(part)
        .ok_or(CommandError::NotFound {
            kind: "part",
            id: part.0,
        })?
        .clone();
    for se in sections {
        let s = p.section(se.section).ok_or(CommandError::NotFound {
            kind: "section",
            id: se.section.0,
        })?;
        if s.part != part {
            return Err(CommandError::Rejected(format!(
                "Section '{}' is not cut from part '{}'.",
                s.name, old.name
            )));
        }
    }
    let mut split_studies = Vec::new();
    if old.step.sha256 != step.sha256 {
        split_studies = crate::split::remove_all_splits(p, part)?.0;
    }
    let old = p.part(part).cloned().unwrap_or(old);
    if old.division.is_some() {
        // Only the identical file gets here with split lines: they stay, with their
        // pieces and everything on them.
        for se in sections {
            crate::split::update_section_edges(p, se.section, &se.edges)?;
        }
        return Ok(p
            .studies
            .iter()
            .filter(|s| sections.iter().any(|se| s.section == Some(se.section)))
            .map(|s| s.id)
            .collect());
    }
    let changed = old.step.sha256 != step.sha256
        || old.file_faces().as_slice() != faces
        || old.file_edges().as_slice() != edges;
    let m = match_faces(old.file_faces(), faces);
    let mut used: Vec<PartEdgeId> = edge_lists(p, part)
        .into_iter()
        .flat_map(|(_, e)| e)
        .collect();
    used.extend(picked_edges(p, part));
    let em = edge_match_for(&old, step, edges, &used);

    // Face lists: keep the faces found, under their new ids.
    for g in p.face_groups.iter_mut().filter(|g| g.part == part) {
        g.faces = m.map_list(&g.faces).0;
    }
    let remap = |t: &mut Target| match t {
        Target::Faces { part: tp, faces } if *tp == part => *faces = m.map_list(faces).0,
        Target::PartEdges { part: tp, edges } if *tp == part => *edges = em.map_list(edges).0,
        _ => {}
    };
    for c in &mut p.fixture_cells {
        for f in &mut c.fixtures {
            remap(&mut f.target);
        }
    }
    for c in &mut p.load_cells {
        for l in &mut c.loads {
            remap(&mut l.target);
        }
    }
    for c in &mut p.mesh_cells {
        for mc in &mut c.settings.controls {
            if let MeshRegion::Target { target } = &mut mc.region {
                remap(target);
            }
        }
    }
    for faces in crate::design::thickness_faces_mut(p, part) {
        *faces = m.map_list(faces).0;
    }
    for a in p.studies.iter_mut().map(|s| &mut s.assembly) {
        for j in &mut a.joints {
            remap(&mut j.a);
            remap(&mut j.b);
        }
        for c in &mut a.connectors {
            c.kind.targets_mut().into_iter().for_each(remap);
        }
    }

    // Sections on a flat face follow it, or keep its plane when it is gone.
    let old_part = old.clone();
    let placed: Vec<Face> = match &old.placement {
        Some(place) => faces.iter().map(|f| place.face(f)).collect(),
        None => faces.to_vec(),
    };
    for sec in p.sections.iter_mut().filter(|s| s.part == part) {
        sec.source = source_after(&old_part, &placed, &m, sec).map_err(CommandError::Rejected)?;
    }

    // New section edges, with the UpdateSection rules.
    for se in sections {
        crate::split::update_section_edges(p, se.section, &se.edges)?;
    }

    // Spin axes picked on the part, as they are before the change (a lost face or edge
    // keeps this axis as a typed line).
    let old_spin: Vec<(LoadId, Option<Axis>)> = spin_loads(p, part)
        .into_iter()
        .map(|(id, axis)| (id, crate::coords::spin_axis(p, &axis).ok()))
        .collect();

    if let Some(target) = p.part_mut(part) {
        target.step = step.clone();
        target.faces = Arc::new(faces.to_vec());
        target.edges = Arc::new(edges.to_vec());
        target.file_geometry = None;
        target.place(old.placement);
        let same = old.step.sha256 == step.sha256;
        target.shell = crate::shell::after_replace(&old, faces, same, &m, &em);
        target.body = body.cloned();
    }

    let mut moved_systems = Vec::new();
    for i in 0..p.coordinate_systems.len() {
        let CsDefinition::FaceEdge {
            part: on,
            face,
            edge,
        } = p.coordinate_systems[i].definition
        else {
            continue;
        };
        if on != part {
            continue;
        }
        let before = p.coordinate_systems[i].frame;
        let followed = match (m.new_id(face), em.new_id(edge)) {
            (Some(face), Some(edge)) => {
                let def = CsDefinition::FaceEdge { part, face, edge };
                crate::coords::resolve(p, &def).ok().map(|f| (def, f))
            }
            _ => None,
        };
        let (definition, frame) = followed.unwrap_or_else(|| (three_points(&before), before));
        if frame != before {
            moved_systems.push(p.coordinate_systems[i].id);
        }
        p.coordinate_systems[i].definition = definition;
        p.coordinate_systems[i].frame = frame;
    }
    let mut moved_loads = Vec::new();
    for (id, old_axis) in &old_spin {
        let mut now = None;
        if let Some(load) = p
            .load_cells
            .iter_mut()
            .flat_map(|c| c.loads.iter_mut())
            .find(|l| l.id == *id)
            && let LoadKind::Centrifugal { axis, .. } = &mut load.kind
        {
            let mapped = match axis {
                SpinAxis::Face { face, .. } => {
                    m.new_id(*face).map(|face| SpinAxis::Face { part, face })
                }
                SpinAxis::Edge { edge, .. } => {
                    em.new_id(*edge).map(|edge| SpinAxis::Edge { part, edge })
                }
                _ => None,
            };
            match (mapped, old_axis) {
                (Some(a), _) => *axis = a,
                (None, Some(line)) => *axis = SpinAxis::Line { axis: *line },
                (None, None) => {}
            }
            now = Some(axis.clone());
        }
        let resolved = now.and_then(|a| crate::coords::spin_axis(p, &a).ok());
        if resolved != *old_axis {
            moved_loads.push(*id);
        }
    }

    // Material directions picked on a face follow the face; if it is gone they keep
    // their vectors (Project::warnings says so).
    let mut direction_cells = Vec::new();
    for i in 0..p.material_cells.len() {
        let mut cell = p.material_cells[i].clone();
        for o in cell.orientations_mut() {
            let OrientationSource::Face {
                part: on,
                face: Some(f),
                normal_is,
                other,
            } = o.source
            else {
                continue;
            };
            if on != part {
                continue;
            }
            let source = OrientationSource::Face {
                part,
                face: m.new_id(f),
                normal_is,
                other,
            };
            *o = match m.new_id(f) {
                Some(_) => crate::orthotropic::resolve_orientation(p, &source).map_err(|e| {
                    CommandError::Rejected(format!(
                        "Material cell '{}': {e} Set its material direction again first, then \
                         replace the part.",
                        p.material_cells[i].name
                    ))
                })?,
                None => MaterialOrientation {
                    source,
                    ..o.clone()
                },
            };
        }
        if cell != p.material_cells[i] && crate::command::cell_is_orthotropic(p, cell.id) {
            direction_cells.push(cell.id);
        }
        p.material_cells[i] = cell;
    }

    if !changed && sections.is_empty() {
        return Ok(Vec::new());
    }
    let part_sections: Vec<SectionId> = p
        .sections
        .iter()
        .filter(|s| s.part == part)
        .map(|s| s.id)
        .collect();
    Ok(p.studies
        .iter()
        .filter(|s| {
            s.has_part(part)
                || split_studies.contains(&s.id)
                || s.section.is_some_and(|x| part_sections.contains(&x))
                || direction_cells.contains(&s.material_cell)
                || moved_systems
                    .iter()
                    .any(|cs| crate::command::studies_using_system(p, *cs).contains(&s.id))
                || p.load_cell(s.load_cell)
                    .is_some_and(|c| c.loads.iter().any(|l| moved_loads.contains(&l.id)))
        })
        .map(|s| s.id)
        .collect())
}

/// CAD edges of `part` picked by coordinate systems (face + edge) and centrifugal spin
/// axes, so the edge match covers them.
fn picked_edges(p: &Project, part: PartId) -> Vec<PartEdgeId> {
    let mut out: Vec<PartEdgeId> = p
        .coordinate_systems
        .iter()
        .filter_map(|c| match c.definition {
            CsDefinition::FaceEdge { part: on, edge, .. } if on == part => Some(edge),
            _ => None,
        })
        .collect();
    out.extend(
        spin_loads(p, part)
            .into_iter()
            .filter_map(|(_, a)| match a {
                SpinAxis::Edge { edge, .. } => Some(edge),
                _ => None,
            }),
    );
    out
}

/// Centrifugal loads whose spin axis is a face or edge of `part`, with that axis.
fn spin_loads(p: &Project, part: PartId) -> Vec<(LoadId, SpinAxis)> {
    let mut out = Vec::new();
    for c in &p.load_cells {
        for l in &c.loads {
            if let LoadKind::Centrifugal { axis, .. } = &l.kind
                && let SpinAxis::Face { part: on, .. } | SpinAxis::Edge { part: on, .. } = axis
                && *on == part
            {
                out.push((l.id, axis.clone()));
            }
        }
    }
    out
}

/// A three-point definition that gives exactly `frame` (origin, origin + x, origin + y).
pub(crate) fn three_points(frame: &crate::coords::Frame) -> CsDefinition {
    let plus = |a: Vec3, b: Vec3| Vec3::new(a.x + b.x, a.y + b.y, a.z + b.z);
    CsDefinition::ThreePoints {
        origin: frame.origin,
        x_point: plus(frame.origin, frame.x),
        xy_point: plus(frame.origin, frame.y),
    }
}

/// The lines of [`ReimportReport::picks_kept`].
fn picks_kept(p: &Project, part: PartId, m: &FaceMatch, em: &EdgeMatch) -> Vec<String> {
    let mut out = Vec::new();
    for c in &p.coordinate_systems {
        if let CsDefinition::FaceEdge {
            part: on,
            face,
            edge,
        } = c.definition
            && on == part
            && (m.new_id(face).is_none() || em.new_id(edge).is_none())
        {
            out.push(format!(
                "Coordinate system '{}' was made from a face or edge that is gone. It keeps \
                 its axes, now as three typed points.",
                c.name
            ));
        }
    }
    for (id, axis) in spin_loads(p, part) {
        let lost = match axis {
            SpinAxis::Face { face, .. } => m.new_id(face).is_none(),
            SpinAxis::Edge { edge, .. } => em.new_id(edge).is_none(),
            _ => false,
        };
        if lost {
            let name = p.name_of(id.0).unwrap_or("?");
            out.push(format!(
                "Load '{name}' spins about a face or edge that is gone. It keeps the same \
                 axis, now as a typed line."
            ));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::geom::Axis;

    fn plane(id: u32, c: [f64; 3], n: [f64; 3], area: f64) -> Face {
        Face {
            id: FaceId(id),
            kind: FaceKind::Plane,
            area,
            centroid: Vec3::new(c[0], c[1], c[2]),
            normal: Some(Vec3::new(n[0], n[1], n[2])),
            axis: None,
            radius: None,
            fingerprint: format!("plane {c:?} {n:?} {area}"),
        }
    }

    fn hole(id: u32, c: [f64; 3], r: f64) -> Face {
        Face {
            id: FaceId(id),
            kind: FaceKind::Cylinder,
            area: 2.0 * std::f64::consts::PI * r * 10.0,
            centroid: Vec3::new(c[0], c[1], c[2]),
            normal: None,
            axis: Some(Axis {
                origin: Vec3::new(c[0], c[1], 0.0),
                direction: Vec3::new(0.0, 0.0, 1.0),
            }),
            radius: Some(r),
            fingerprint: format!("cyl {c:?} {r}"),
        }
    }

    /// A 100 × 50 × 10 plate: 6 planes and a hole at x.
    fn plate(hole_x: Option<f64>) -> Vec<Face> {
        let mut v = vec![
            plane(1, [0.0, 25.0, 5.0], [-1.0, 0.0, 0.0], 500.0),
            plane(2, [100.0, 25.0, 5.0], [1.0, 0.0, 0.0], 500.0),
            plane(3, [50.0, 0.0, 5.0], [0.0, -1.0, 0.0], 1000.0),
            plane(4, [50.0, 50.0, 5.0], [0.0, 1.0, 0.0], 1000.0),
        ];
        let a = 5000.0 - hole_x.map_or(0.0, |_| std::f64::consts::PI * 64.0);
        // Moving the hole shifts the top and bottom centres a little.
        let cx = hole_x.map_or(50.0, |x| 50.0 - (x - 50.0) * 0.05);
        v.push(plane(5, [cx, 25.0, 0.0], [0.0, 0.0, -1.0], a));
        v.push(plane(6, [cx, 25.0, 10.0], [0.0, 0.0, 1.0], a));
        if let Some(x) = hole_x {
            v.push(hole(7, [x, 25.0, 5.0], 8.0));
        }
        v
    }

    #[test]
    fn identical_faces_all_match_by_fingerprint() {
        let a = plate(Some(50.0));
        let m = match_faces(&a, &a);
        assert_eq!(m.pairs.len(), 7);
        assert_eq!(m.by_fingerprint(), 7);
        for f in &a {
            assert_eq!(m.new_id(f.id), Some(f.id));
        }
    }

    #[test]
    fn renumbered_faces_follow_their_fingerprint() {
        let a = plate(Some(50.0));
        let mut b = a.clone();
        for f in &mut b {
            f.id = FaceId(f.id.0 + 100);
        }
        b.reverse();
        let m = match_faces(&a, &b);
        assert_eq!(m.by_fingerprint(), 7);
        assert_eq!(m.new_id(FaceId(7)), Some(FaceId(107)));
    }

    #[test]
    fn a_moved_hole_is_found_by_position() {
        let a = plate(Some(50.0));
        let mut b = plate(Some(55.0));
        // New numbering: the hole comes first.
        for f in &mut b {
            f.id = FaceId(if f.id.0 == 7 { 1 } else { f.id.0 + 1 });
        }
        let m = match_faces(&a, &b);
        assert_eq!(m.pairs.len(), 7);
        assert_eq!(m.by_fingerprint(), 4, "four side faces are unchanged");
        assert_eq!(m.new_id(FaceId(7)), Some(FaceId(1)));
        assert_eq!(m.new_id(FaceId(5)), Some(FaceId(6)));
        assert_eq!(m.new_id(FaceId(6)), Some(FaceId(7)));
        match m.pairs[&FaceId(7)].1 {
            MatchHow::Nearest { distance } => assert!((distance - 5.0).abs() < 1e-12),
            MatchHow::Fingerprint => panic!("the hole moved"),
        }
    }

    #[test]
    fn a_removed_hole_is_lost_and_the_rest_found() {
        let a = plate(Some(50.0));
        let b = plate(None);
        let m = match_faces(&a, &b);
        assert_eq!(m.pairs.len(), 6);
        assert_eq!(m.new_id(FaceId(7)), None);
        assert_eq!(m.new_id(FaceId(6)), Some(FaceId(6)));
    }

    #[test]
    fn tolerances_refuse_far_flipped_or_resized_faces() {
        let o = plane(1, [0.0, 0.0, 0.0], [0.0, 0.0, 1.0], 100.0);
        let size = 100.0;
        // 11 mm away in a 100 mm part: over 10 %.
        let far = plane(2, [11.0, 0.0, 0.0], [0.0, 0.0, 1.0], 100.0);
        assert!(score(&o, &far, size).is_none());
        let near = plane(2, [9.0, 0.0, 0.0], [0.0, 0.0, 1.0], 100.0);
        assert!(score(&o, &near, size).is_some());
        // Opposite normal (the other side of a plate).
        let flipped = plane(2, [0.0, 0.0, 0.0], [0.0, 0.0, -1.0], 100.0);
        assert!(score(&o, &flipped, size).is_none());
        // 2° tilt is over 1°; 0.5° is within.
        let t = |deg: f64| {
            let r = f64::to_radians(deg);
            plane(2, [0.0; 3], [r.sin(), 0.0, r.cos()], 100.0)
        };
        assert!(score(&o, &t(2.0), size).is_none());
        assert!(score(&o, &t(0.5), size).is_some());
        // Area more than doubled.
        let big = plane(2, [0.0; 3], [0.0, 0.0, 1.0], 201.0);
        assert!(score(&o, &big, size).is_none());
        // Radius 8 → 11 is over 25 %; 8 → 9.5 is within.
        let h = hole(1, [0.0; 3], 8.0);
        let mut h2 = hole(2, [0.0; 3], 11.0);
        h2.area = h.area;
        assert!(score(&h, &h2, size).is_none());
        let mut h3 = hole(2, [0.0; 3], 9.5);
        h3.area = h.area;
        assert!(score(&h, &h3, size).is_some());
        // Kinds must agree.
        assert!(score(&o, &h, size).is_none());
    }

    #[test]
    fn each_new_face_is_used_once_and_the_nearest_wins() {
        // Two old holes, one new hole between them but nearer the second.
        let a = vec![hole(1, [0.0, 0.0, 5.0], 8.0), hole(2, [6.0, 0.0, 5.0], 8.0)];
        let b = vec![
            hole(9, [4.0, 0.0, 5.0], 8.0),
            // Far away, so the part is about 100 mm across.
            plane(10, [100.0, 0.0, 0.0], [0.0, 0.0, 1.0], 100.0),
        ];
        let m = match_faces(&a, &b);
        assert_eq!(m.new_id(FaceId(2)), Some(FaceId(9)));
        assert_eq!(m.new_id(FaceId(1)), None);
    }

    #[test]
    fn faces_are_described_in_display_units() {
        let mut p = Project::new("t");
        assert_eq!(
            describe_face(&p, &hole(1, [0.0; 3], 10.0)),
            "a round hole or pin, 20 mm across"
        );
        assert_eq!(
            describe_face(&p, &plane(1, [0.0; 3], [0.0, 0.0, 1.0], 1234.56)),
            "a flat face of 1235 mm²"
        );
        p.display_units = crate::units::DisplayUnits::Ips;
        assert_eq!(
            describe_face(&p, &hole(1, [0.0; 3], 12.7)),
            "a round hole or pin, 1 in across"
        );
    }
}

//! Finds the places where the stress does not settle as the mesh becomes finer.
//!
//! **Theory.** At a sharp inside corner (and at the border of a fixture) the exact
//! elastic stress has no limit: it grows as r^(λ − 1) near the corner, with λ < 1 fixed by
//! the angle and by what is held (M. L. Williams, "Stress singularities resulting from
//! various boundary conditions in angular corners of plates in extension", J. Appl. Mech.
//! 19 (1952) 526–528 — to be checked). On a mesh of size h the highest calculated stress
//! therefore rises as h^(λ − 1): for a 90° inside corner (270° of material) λ = 0.5445, so
//! halving h raises it by 37 %, for ever. At a rounding or a hole the stress has a limit
//! and the rise dies out. The error of the elements at the corner, as a stress error, does
//! not fall either, whereas in a smooth field it falls as h^p.
//!
//! **What is asked for a finding** — all of these, so that a real rounding or a hole is
//! never reported:
//! 1. *Shape:* the place is an edge of the part (a corner of the 2D shape) where the
//!    material turns by more than 180°, or the border of a fixture where one side is held
//!    and the other free in a way that has a singular solution, or an edge that a fixture
//!    holds by itself. The angle is that of the CAD shape, which the mesher reads
//!    ([`simplesim_core::run::CadAngles`]), not that of the mesh: a rounding made of one flat
//!    facet looks like a corner in the mesh, but its CAD faces meet at 180°. Where the CAD
//!    angle is not known, nothing is reported. In 3D the place is the whole line, not a
//!    point. A hole or a rounding has no such edge.
//! 2. *Rising stress:* between two passes with elements there at least [`REFINED`] times
//!    smaller, ln(σ₂/σ₁) / ln(h₁/h₂) is at least [`RATE`]. For an inside corner one such
//!    comparison is enough, because the shape alone proves that the exact stress has no
//!    limit; for a fixture border, where it depends on more than the shape, two in a row.
//! 3. *Error that does not fall:* over the same comparisons the element error (as a share
//!    of the part's stress level) falls slower than h^[`SLOW`].
//! 4. *It matters:* the error there is above the target, or the stress there is close to
//!    the highest one.
//!
//! The numbers in capitals are SimpleSim's choices; the tests in `tests/adaptive.rs` and
//! `docs/BENCHMARKS.md` (section 13) show the measured rates on both sides of them.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use simplesim_core::adaptive::{SharpCorner, SharpEvidence, SharpKind};
use simplesim_core::error_estimate::ErrorEstimate;
use simplesim_core::run::{FeMesh, PartKeys, Point};
use simplesim_core::{
    EdgeId, FaceGroup, FaceId, Fixture, FixtureKind, Movement, PartEdgeId, PartId, Project, Study,
    Target,
};

use super::sheets::{self, OnSheets};
use super::sizes::{corners, distance};

/// Material angle (degrees) from which an edge is an inside corner.
pub(super) const INSIDE_ANGLE: f64 = 190.0;
/// Material angle from which the border of a face held in every direction is singular. For
/// ν = 0.3 in plane strain the limit is about 61° (Williams 1952 — to be checked); a
/// little more is asked, since the rise just above the limit is too slow to matter.
const HELD_ANGLE: f64 = 75.0;
/// Material angle from which the border of a face that can slide is singular: a sliding
/// face is a mirror, so the angle counts twice and the limit is 90° (a cut through a
/// symmetric part, at 90°, is not singular).
const SLIDING_ANGLE: f64 = 100.0;
/// How much smaller the elements must be for a comparison of two passes.
const REFINED: f64 = 1.25;
/// The rate of rise that counts as "does not settle" (0.4555 for a 90° inside corner).
const RATE: f64 = 0.1;
/// The rate of fall of the error below which it "does not fall" (1 for Tet4 / Tri3 and 2
/// for Tet10 / Tri6 in a smooth field; below 0 at a singular place).
const SLOW: f64 = 0.5;
/// The stress, as a share of the highest, from which a place matters whatever its error.
const HIGH: f64 = 0.9;
/// Along a line that was found, nodes down to this share of its highest stress belong to it.
const ALONG: f64 = 0.5;
/// The radius left out: this many element sizes at the time it was found ...
const RADIUS_SIZES: f64 = 2.0;
/// ... but at most this share of the model's diagonal. (Elements that touch the place are
/// always left out.)
const RADIUS_SHARE: f64 = 0.02;

/// How a face or edge is held.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Hold {
    /// Only one direction (a roller, a symmetry plane, a round face free to turn or slide).
    Slides,
    /// In every direction that matters.
    Held,
}

/// What the fixtures of a study hold.
#[derive(Debug, Default)]
pub(crate) struct Held {
    faces: BTreeMap<FaceId, Hold>,
    edges: BTreeMap<EdgeId, Hold>,
    part_edges: BTreeSet<PartEdgeId>,
    sheets: OnSheets,
}

impl Held {
    /// Reads the unsuppressed fixtures of `study`. Springs are left out: they do not force
    /// a movement, so their border has no such corner. Faces and edges are numbered within
    /// their part or section, so only those of this study's own are read; those of a part
    /// under their keys in the mesh.
    pub(crate) fn of(project: &Project, study: &Study) -> Held {
        let mut out = Held {
            sheets: OnSheets::of(project, study),
            ..Held::default()
        };
        let Some(cell) = project.fixture_cell(study.fixture_cell) else {
            return out;
        };
        let parts = study.parts().into_iter().filter_map(|p| project.part(p));
        let keys = PartKeys::of(parts);
        let own = |part: PartId| keys.iter().find(|k| k.part == part);
        for f in cell.fixtures.iter().filter(|f| !f.suppressed) {
            let Some(hold) = hold_of(&f.kind, study.dimension.is_2d()) else {
                continue;
            };
            let of_part = |part: PartId, faces: &[FaceId]| -> Vec<FaceId> {
                let k = own(part);
                k.map_or_else(Vec::new, |k| faces.iter().map(|f| k.face(*f)).collect())
            };
            let (faces, edges): (Vec<FaceId>, &[EdgeId]) = match &f.target {
                Target::Faces { part, faces } => (of_part(*part, faces), &[]),
                Target::FaceGroup { group } => match project.face_group(*group) {
                    Some(g) => (of_part(g.part, &g.faces), &[]),
                    _ => continue,
                },
                Target::Edges { section, edges } if Some(*section) == study.section => {
                    (Vec::new(), edges)
                }
                Target::EdgeGroup { group } => match project.edge_group(*group) {
                    Some(g) if Some(g.section) == study.section => (Vec::new(), &g.edges),
                    _ => continue,
                },
                Target::PartEdges { part, edges } => {
                    if let Some(k) = own(*part) {
                        out.part_edges.extend(edges.iter().map(|e| k.edge(*e)));
                    }
                    continue;
                }
                _ => continue,
            };
            for id in faces {
                let h = out.faces.entry(id).or_insert(hold);
                *h = (*h).max(hold);
            }
            for id in edges {
                let h = out.edges.entry(*id).or_insert(hold);
                *h = (*h).max(hold);
            }
        }
        out
    }
}

impl Held {
    /// The same for the fixtures of a 3D study with one part, without its project.
    fn by_fixtures(fixtures: &[Fixture], groups: &[FaceGroup]) -> Held {
        let mut out = Held::default();
        for f in fixtures.iter().filter(|f| !f.suppressed) {
            let Some(hold) = hold_of(&f.kind, false) else {
                continue;
            };
            let faces = match &f.target {
                Target::Faces { faces, .. } => faces.as_slice(),
                Target::FaceGroup { group } => {
                    (groups.iter().find(|g| g.id == *group)).map_or(&[][..], |g| g.faces.as_slice())
                }
                Target::PartEdges { edges, .. } => {
                    out.part_edges.extend(edges);
                    continue;
                }
                Target::Body
                | Target::Edges { .. }
                | Target::EdgeGroup { .. }
                | Target::Beams { .. }
                | Target::BeamPoints { .. } => continue,
            };
            for id in faces {
                let h = out.faces.entry(*id).or_insert(hold);
                *h = (*h).max(hold);
            }
        }
        out
    }
}

/// The pieces of CAD edges of a 3D mesh of one part where the exact stress has no limit **by
/// the shape and the fixtures alone** (point 1 of the module's text), without passes to show
/// it: for one mesh only.
pub(crate) fn by_shape_alone(
    mesh: &FeMesh,
    fixtures: &[Fixture],
    groups: &[FaceGroup],
) -> Vec<(PartEdgeId, SharpKind, [usize; 2])> {
    let found = lines_3d(mesh, &Held::by_fixtures(fixtures, groups));
    let line = |(key, kind, ends)| match key {
        Key::Line(edge) => Some((edge, kind, ends)),
        Key::Point(_) | Key::Corner(_) => None,
    };
    found.into_iter().filter_map(line).collect()
}

pub(super) fn hold_of(kind: &FixtureKind, two_d: bool) -> Option<Hold> {
    match kind {
        FixtureKind::Fixed | FixtureKind::Hinge => Some(Hold::Held),
        FixtureKind::Roller => Some(Hold::Slides),
        FixtureKind::Displacement { x, y, z, .. } => {
            let given = [x.is_some(), y.is_some(), z.is_some() && !two_d];
            match given.iter().filter(|g| **g).count() {
                0 => None,
                1 => Some(Hold::Slides),
                _ => Some(Hold::Held),
            }
        }
        FixtureKind::Cylindrical { radial, axial, .. } => {
            let free = |m: &Movement| matches!(m, Movement::Free);
            Some(if free(radial) || free(axial) {
                Hold::Slides
            } else {
                Hold::Held
            })
        }
        FixtureKind::Elastic { .. } => None,
    }
}

/// Names a place in every mesh of the study: a CAD edge (3D), the edges that meet at a corner of
/// a shell's outline, or the section edges that meet at a corner (2D).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Key {
    /// Before the lines, so that a line does not claim what belongs to a corner at its end.
    Point(Vec<PartEdgeId>),
    Line(PartEdgeId),
    Corner(Vec<EdgeId>),
}

/// The numbers at one node of a place.
#[derive(Debug, Clone, Copy)]
struct At {
    node: usize,
    position: Point,
    /// Von Mises stress (MPa).
    stress: f64,
    /// Mean size of the elements round it (mm).
    h: f64,
    /// Their error as a share of the part's stress level (%).
    percent: f64,
}

/// One place that could be singular by its shape, with the numbers of one pass.
#[derive(Debug, Clone)]
struct Place {
    kind: SharpKind,
    /// Line pieces (3D), or one piece with both ends the same (2D).
    pieces: Vec<[At; 2]>,
}

/// The candidate places of one pass.
#[derive(Debug, Clone, Default)]
pub(crate) struct Trace(BTreeMap<Key, Place>);

fn sub(a: Point, b: Point) -> Point {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot(a: Point, b: Point) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub(crate) fn pair(a: usize, b: usize) -> (usize, usize) {
    (a.min(b), a.max(b))
}

/// Whether the border between two sides held as `a` and `b` is singular at this angle of the
/// material.
pub(super) fn border_is_singular(a: Option<Hold>, b: Option<Hold>, angle: f64) -> bool {
    match (a.max(b), a.min(b)) {
        (Some(Hold::Held), None) => angle >= HELD_ANGLE,
        (Some(Hold::Slides), None) | (Some(Hold::Held), Some(Hold::Slides)) => {
            angle >= SLIDING_ANGLE
        }
        _ => false,
    }
}

/// Reads the candidate places of a solved pass.
pub(crate) fn trace(
    mesh: &FeMesh,
    held: &Held,
    von_mises: &[f64],
    est: &ErrorEstimate,
    h: &[f64],
) -> Trace {
    let found = if mesh.is_2d() {
        corners_2d(mesh, held)
    } else {
        let mut found = lines_3d(mesh, held);
        found.extend(sheets::places(mesh, &held.sheets));
        found
    };
    if found.is_empty() {
        return Trace::default();
    }
    // Numbers at the nodes in question only.
    let mut at: HashMap<usize, (f64, u32, f64, f64)> = HashMap::new();
    for (_, _, ends) in &found {
        for &n in ends {
            at.insert(n, (0.0, 0, 0.0, 0.0));
        }
    }
    for (e, &size) in h.iter().enumerate() {
        for n in corners(mesh, e) {
            if let Some(v) = at.get_mut(n) {
                v.0 += size;
                v.1 += 1;
                v.2 += est.element_error_energy.get(e).copied().unwrap_or(0.0);
                v.3 += est.element_volume.get(e).copied().unwrap_or(0.0);
            }
        }
    }
    let total: f64 =
        est.element_error_energy.iter().sum::<f64>() + est.element_energy.iter().sum::<f64>();
    let volume: f64 = est.element_volume.iter().sum();
    let level = if volume > 0.0 { total / volume } else { 0.0 };
    let read = |n: usize| -> Option<At> {
        let (size, count, error, vol) = *at.get(&n)?;
        (count > 0).then(|| At {
            node: n,
            position: mesh.nodes[n],
            stress: von_mises.get(n).copied().unwrap_or(0.0),
            h: size / f64::from(count),
            percent: if level > 0.0 && vol > 0.0 {
                100.0 * (error / vol / level).sqrt()
            } else {
                0.0
            },
        })
    };
    let mut out = Trace::default();
    for (key, kind, [a, b]) in found {
        if let (Some(a), Some(b)) = (read(a), read(b)) {
            out.0
                .entry(key)
                .or_insert_with(|| Place {
                    kind,
                    pieces: Vec::new(),
                })
                .pieces
                .push([a, b]);
        }
    }
    out
}

pub(super) type Found = Vec<(Key, SharpKind, [usize; 2])>;

/// The CAD faces at each piece of a CAD edge.
pub(crate) fn sides_3d(mesh: &FeMesh) -> HashMap<(usize, usize), Vec<FaceId>> {
    let mut sides: HashMap<(usize, usize), Vec<FaceId>> = HashMap::new();
    for &[a, b] in mesh.edge_lines.values().flatten() {
        sides.insert(pair(a, b), Vec::new());
    }
    for (&face, tris) in &mesh.face_tris {
        for t in tris {
            for [i, j] in [[0, 1], [1, 2], [2, 0]] {
                if let Some(v) = sides.get_mut(&pair(t[i], t[j])) {
                    v.push(face);
                }
            }
        }
    }
    sides
}

/// 3D: the pieces of CAD edges that are inside corners, fixture borders or held edges.
fn lines_3d(mesh: &FeMesh, held: &Held) -> Found {
    let sides = sides_3d(mesh);
    let mut out = Vec::new();
    for (&edge, pieces) in &mesh.edge_lines {
        let angles = mesh.cad_angles.lines.get(&edge);
        for (i, &[a, b]) in pieces.iter().enumerate() {
            if sheets::on_sheet(mesh, a) {
                continue;
            }
            let key = Key::Line(edge);
            if held.part_edges.contains(&edge) {
                out.push((key, SharpKind::HeldEdge, [a, b]));
                continue;
            }
            let (Some(angle), Some(&[fa, fb])) = (
                angles.and_then(|v| v.get(i).copied().flatten()),
                sides.get(&pair(a, b)).map(Vec::as_slice),
            ) else {
                continue;
            };
            let hold = |f: FaceId| held.faces.get(&f).copied();
            if angle >= INSIDE_ANGLE {
                out.push((key, SharpKind::InsideCorner, [a, b]));
            } else if border_is_singular(hold(fa), hold(fb), angle) {
                out.push((key, SharpKind::FixtureBorder, [a, b]));
            }
        }
    }
    out
}

/// 2D: the corners of the shape (and the split points) that are inside corners or fixture
/// borders. A corner on the axis of an axisymmetric study is a point of the full shape,
/// not a ring, and is not looked at.
fn corners_2d(mesh: &FeMesh, held: &Held) -> Found {
    let mut at: BTreeMap<usize, BTreeSet<EdgeId>> = BTreeMap::new();
    for (&edge, segs) in &mesh.edge_segs {
        for &n in segs.iter().flatten() {
            if mesh.cad_angles.corners.contains_key(&n) {
                at.entry(n).or_default().insert(edge);
            }
        }
    }
    let mut out = Vec::new();
    for (node, edges) in at {
        let edges: Vec<EdgeId> = edges.into_iter().collect();
        let (Some(&angle), &[ea, eb]) = (mesh.cad_angles.corners.get(&node), edges.as_slice())
        else {
            continue;
        };
        let hold = |e: EdgeId| held.edges.get(&e).copied();
        let kind = if angle >= INSIDE_ANGLE {
            SharpKind::InsideCorner
        } else if border_is_singular(hold(ea), hold(eb), angle) {
            SharpKind::FixtureBorder
        } else {
            continue;
        };
        out.push((Key::Corner(edges), kind, [node, node]));
    }
    out
}

/// The distance from `p` to the piece `a`–`b` and the position along it (0 to 1).
pub(crate) fn to_piece(p: Point, a: Point, b: Point) -> (f64, f64) {
    let d = sub(b, a);
    let l2 = dot(d, d);
    let t = if l2 > 0.0 {
        (dot(sub(p, a), d) / l2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let foot = [a[0] + t * d[0], a[1] + t * d[1], a[2] + t * d[2]];
    (distance(p, foot), t)
}

/// (stress, h, percent) of a place at the point nearest `p`.
fn read_at(place: &Place, p: Point) -> Option<(f64, f64, f64)> {
    let mut best: Option<(f64, (f64, f64, f64))> = None;
    for [a, b] in &place.pieces {
        let (d, t) = to_piece(p, a.position, b.position);
        if best.is_none_or(|(bd, _)| d < bd) {
            let mix = |x: f64, y: f64| x + t * (y - x);
            best = Some((
                d,
                (
                    mix(a.stress, b.stress),
                    mix(a.h, b.h),
                    mix(a.percent, b.percent),
                ),
            ));
        }
    }
    best.map(|b| b.1)
}

/// What the passes say about one node.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Verdict {
    /// The stress keeps rising and the error does not fall; the last measured rate.
    Rising(f64),
    /// There was a comparison, and it does not show that.
    Settling,
    /// The elements there have not become enough smaller yet.
    Unknown,
}

fn verdict(kind: SharpKind, key: &Key, now: &At, before: &[Trace]) -> Verdict {
    let needed = if matches!(kind, SharpKind::InsideCorner | SharpKind::HeldCorner) {
        1
    } else {
        2
    };
    let mut last = (now.stress, now.h, now.percent);
    let mut rate = None;
    let mut seen = 0;
    for old in before.iter().rev() {
        let Some(then) = old.0.get(key).and_then(|p| read_at(p, now.position)) else {
            continue;
        };
        if then.1 < REFINED * last.1 {
            continue;
        }
        let finer = (then.1 / last.1).ln();
        if !(then.0 > 0.0 && last.0 > 0.0 && then.2 > 0.0 && last.2 > 0.0) {
            return Verdict::Settling;
        }
        let rise = (last.0 / then.0).ln() / finer;
        let fall = (then.2 / last.2).ln() / finer;
        if rise < RATE || fall > SLOW {
            return Verdict::Settling;
        }
        rate = rate.or(Some(rise));
        seen += 1;
        if seen == needed {
            return rate.map_or(Verdict::Unknown, Verdict::Rising);
        }
        last = then;
    }
    Verdict::Unknown
}

/// The area round a sharp corner that is left out, kept from pass to pass.
#[derive(Debug, Clone)]
pub(crate) struct Zone {
    key: Key,
    pub(crate) corner: SharpCorner,
}

/// Adds the places that the passes so far show to be sharp corners to `zones`.
/// `trace_now` belongs to the newest pass, `before` to the earlier ones in order.
pub(crate) fn find(
    mesh: &FeMesh,
    trace_now: &Trace,
    before: &[Trace],
    zones: &mut Vec<Zone>,
    target_percent: f64,
    highest: f64,
    diagonal: f64,
) {
    for (key, place) in &trace_now.0 {
        let mut hot: Option<(At, f64)> = None;
        for now in place.pieces.iter().flatten() {
            if now.percent <= target_percent && now.stress < HIGH * highest {
                continue;
            }
            let corner = |z: &Zone| {
                let away = distance(z.corner.position, now.position);
                matches!(z.key, Key::Point(_)) && away <= z.corner.radius.max(1.5 * now.h)
            };
            if matches!(key, Key::Line(_)) && zones.iter().any(corner) {
                continue;
            }
            if let Verdict::Rising(rate) = verdict(place.kind, key, now, before)
                && hot.is_none_or(|(h, _)| now.stress > h.stress)
            {
                hot = Some((*now, rate));
            }
        }
        let Some((hot, rate)) = hot else {
            continue;
        };
        // 2D has one point; in 3D the pieces near as high as the hottest node belong too.
        let mut pieces: Vec<[Point; 2]> = place
            .pieces
            .iter()
            .filter(|p| p.iter().all(|a| a.stress >= ALONG * hot.stress))
            .map(|[a, b]| [a.position, b.position])
            .collect();
        if pieces.is_empty() {
            pieces.push([hot.position; 2]);
        }
        let radius = (RADIUS_SIZES * hot.h).min(RADIUS_SHARE * diagonal);
        if let Some(z) = zones.iter_mut().find(|z| z.key == *key) {
            for p in pieces {
                if !z.corner.pieces.contains(&p) {
                    z.corner.pieces.push(p);
                }
            }
            continue;
        }
        let (part_edges, edges) = match key {
            Key::Line(id) => (vec![mesh.cad_edge(*id)], Vec::new()),
            Key::Point(ids) => (ids.iter().map(|e| mesh.cad_edge(*e)).collect(), Vec::new()),
            Key::Corner(ids) => (Vec::new(), ids.clone()),
        };
        zones.push(Zone {
            key: key.clone(),
            corner: SharpCorner {
                kind: place.kind,
                evidence: SharpEvidence::Passes { rate },
                position: hot.position,
                pieces,
                radius,
                part_edges,
                edges,
            },
        });
    }
}

/// The findings with those of one kind that have their mark at the same node put
/// together: the user sees one place where, for example, two held edges meet.
pub(crate) fn merged(found: Vec<SharpCorner>) -> Vec<SharpCorner> {
    fn join<T: PartialEq>(into: &mut Vec<T>, from: Vec<T>) {
        for v in from {
            if !into.contains(&v) {
                into.push(v);
            }
        }
    }
    let mut out: Vec<SharpCorner> = Vec::new();
    for c in found {
        let same = |o: &&mut SharpCorner| o.kind == c.kind && o.position == c.position;
        match out.iter_mut().find(same) {
            Some(o) => {
                o.radius = o.radius.max(c.radius);
                join(&mut o.pieces, c.pieces);
                join(&mut o.part_edges, c.part_edges);
                join(&mut o.edges, c.edges);
            }
            None => out.push(c),
        }
    }
    out
}

/// Puts each corner's mark at the node with the highest stress on it now.
pub(crate) fn move_marks(trace_now: &Trace, zones: &mut [Zone]) {
    for z in zones {
        let hot = trace_now
            .0
            .get(&z.key)
            .into_iter()
            .flat_map(|p| p.pieces.iter().flatten())
            .max_by(|a, b| a.stress.total_cmp(&b.stress).then(b.node.cmp(&a.node)));
        if let Some(a) = hot {
            z.corner.position = a.position;
        }
    }
}

/// Which elements of `mesh` are left out: those that touch a corner's line (or point), or
/// have their middle within its radius.
pub(crate) fn left_out(mesh: &FeMesh, zones: &[Zone], diagonal: f64) -> Vec<bool> {
    let count = mesh.element_count();
    let mut out = vec![false; count];
    let touch = 1e-6 * diagonal;
    for z in zones {
        let c = &z.corner;
        let near =
            |p: Point, reach: f64| c.pieces.iter().any(|[a, b]| to_piece(p, *a, *b).0 <= reach);
        // A first look with the box of the pieces keeps large meshes quick.
        let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
        for p in c.pieces.iter().flatten() {
            for i in 0..3 {
                lo[i] = lo[i].min(p[i] - c.radius - touch);
                hi[i] = hi[i].max(p[i] + c.radius + touch);
            }
        }
        let in_box = |p: Point| (0..3).all(|i| p[i] >= lo[i] && p[i] <= hi[i]);
        // A curved line is a slightly different chain of chords in every mesh: nodes on
        // the CAD edge itself count as touching.
        let on_line: BTreeSet<usize> = match &z.key {
            Key::Line(id) => mesh
                .edge_lines
                .get(id)
                .into_iter()
                .flatten()
                .flatten()
                .copied()
                .filter(|&n| in_box(mesh.nodes[n]) && near(mesh.nodes[n], c.radius))
                .collect(),
            Key::Point(_) | Key::Corner(_) => BTreeSet::new(),
        };
        for (e, flag) in out.iter_mut().enumerate() {
            if *flag {
                continue;
            }
            let nodes = corners(mesh, e);
            if !nodes.iter().any(|&n| in_box(mesh.nodes[n])) {
                let mid = middle(mesh, nodes);
                if !in_box(mid) {
                    continue;
                }
            }
            *flag = near(middle(mesh, nodes), c.radius)
                || nodes
                    .iter()
                    .any(|n| on_line.contains(n) || near(mesh.nodes[*n], touch));
        }
    }
    out
}

fn middle(mesh: &FeMesh, nodes: &[usize]) -> Point {
    let n = nodes.len().max(1) as f64;
    std::array::from_fn(|i| nodes.iter().map(|&v| mesh.nodes[v][i]).sum::<f64>() / n)
}

/// When the run ends before the passes could show anything about the place of the highest
/// stress (`at`): the sharp corner within one element of it, by its shape alone. `None` when the passes showed that it
/// settles.
pub(crate) fn by_shape(
    mesh: &FeMesh,
    trace_now: &Trace,
    before: &[Trace],
    zones: &[Zone],
    at: Point,
) -> Option<SharpCorner> {
    for (key, place) in &trace_now.0 {
        if zones.iter().any(|z| z.key == *key) {
            continue;
        }
        for [a, b] in &place.pieces {
            // The stress along a line of a sheet may well settle.
            if matches!(key, Key::Line(_)) && sheets::on_sheet(mesh, a.node) {
                continue;
            }
            // On a coarse mesh the highest calculated value is often one element away.
            let (away, along) = to_piece(at, a.position, b.position);
            if away > a.h.max(b.h) {
                continue;
            }
            if [a, b]
                .iter()
                .any(|n| verdict(place.kind, key, n, before) == Verdict::Settling)
            {
                return None;
            }
            let (part_edges, edges) = match key {
                Key::Line(id) => (vec![mesh.cad_edge(*id)], Vec::new()),
                Key::Point(ids) => (ids.iter().map(|e| mesh.cad_edge(*e)).collect(), Vec::new()),
                Key::Corner(ids) => (Vec::new(), ids.clone()),
            };
            return Some(SharpCorner {
                kind: place.kind,
                evidence: SharpEvidence::Shape,
                position: std::array::from_fn(|i| {
                    a.position[i] + along * (b.position[i] - a.position[i])
                }),
                pieces: vec![[a.position, b.position]],
                radius: 0.0,
                part_edges,
                edges,
            });
        }
    }
    None
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn findings_of_one_kind_at_one_node_become_one() {
        let at = |kind, x: f64, edge: u32| SharpCorner {
            kind,
            evidence: SharpEvidence::Passes { rate: 0.2 },
            position: [x, 0.0, 0.0],
            pieces: vec![[[x, 0.0, 0.0], [x, f64::from(edge), 0.0]]],
            radius: f64::from(edge),
            part_edges: vec![(None, PartEdgeId(edge))],
            edges: Vec::new(),
        };
        let border = SharpKind::FixtureBorder;
        let found = merged(vec![
            at(border, 1.0, 1),
            at(border, 1.0, 2),
            at(border, 5.0, 3),
            at(SharpKind::InsideCorner, 1.0, 4),
        ]);
        assert_eq!(found.len(), 3);
        assert_eq!(found[0].part_edges, [1, 2].map(|e| (None, PartEdgeId(e))));
        assert_eq!((found[0].pieces.len(), found[0].radius), (2, 2.0));
    }
}

//! Finding the joints of a study with several parts: faces that touch, gaps, and parts that
//! go into each other (0.9.4, issue #339).
//!
//! [`find_joints`] measures one study. [`with_joints`] is the one place that the window, the
//! command line and MCP use to change a project: it adds to any commands the
//! `SetFoundJoints` commands that bring every joint up to date, to be applied in the same
//! undo step ([`apply_with_joints`] does both).
//!
//! # What counts as touching
//! Two faces touch where they look at each other (outward normals more than
//! [`OPPOSED`] apart) and the distance between them, measured square to the faces, is at most
//! the gap limit: the joint's own, else the study's, else
//! [`default_gap_limit`]. Faces that go into each other by no more than the limit touch as
//! well. The touching area must be wider than the default limit, so two parts that only meet
//! along an edge are not joined.
//!
//! * Two parallel flat faces: the shared area is exact (one face is moved onto the other and
//!   cut away by the CAD kernel).
//! * Any other pair (a pin in a hole, a ball in a cup, slightly tilted plates): the smaller
//!   face is sampled on a grid of [`FINE`] × [`FINE`] points over the part of it that is near
//!   the other face. Gaps are exact at the points; the area is as good as the grid (within a
//!   few percent).
//!
//! # Overlap
//! The common solid of two parts is made by the CAD kernel. Every point of its surface lies
//! on the surface of one of the parts; its distance to the surface of the other part says how
//! deep it is. The depth of the overlap is the largest such distance: for a block sunk into
//! a plate how far it is sunk, and for a pin pressed into a hole that is too small the
//! difference of the radii.
//!
//! That distance is small everywhere for two copies of a part at nearly the same place, so
//! the depth is at least the mean thickness of the common solid, 2 × volume / surface (exact
//! for a thin layer: V = t·A, S ≈ 2·A; never more than the thickness for any other shape).

use std::collections::BTreeMap;

use simplesim_core::assembly::{
    FoundJoint, FoundJoints, JointFacts, PartOverlap, default_gap_limit, joints_key, stale_studies,
};
use simplesim_core::{
    Command, CommandError, FaceId, Outcome, Part, PartId, Project, Study, StudyId, Target,
};

use crate::MeshError;
use crate::fit::{V, add, cross, dot, norm, scale, sub, unit};
use crate::import::read_logged;
use crate::open_parts::{OpenPart, open_parts};
use crate::session::Session;
use crate::sheet_joints::{self, Search};

/// Largest cosine between the outward normals of faces that look at each other (about 154°
/// apart or more).
pub const OPPOSED: f64 = -0.9;
/// Points along each side of the grid that finds where a face is near another.
const COARSE: usize = 24;
/// Points along each side of the grid that measures.
pub const FINE: usize = 40;
/// Precision of the CAD kernel (mm): added to a limit, so a gap typed as the limit counts.
const PRECISION: f64 = 1e-7;

type Bounds = (V, V);

fn grown((lo, hi): Bounds, by: f64) -> Bounds {
    (lo.map(|x| x - by), hi.map(|x| x + by))
}

fn common(a: Bounds, b: Bounds) -> Option<Bounds> {
    let lo: V = std::array::from_fn(|k| a.0[k].max(b.0[k]));
    let hi: V = std::array::from_fn(|k| a.1[k].min(b.1[k]));
    (0..3).all(|k| lo[k] <= hi[k]).then_some((lo, hi))
}

fn diagonal((lo, hi): Bounds) -> f64 {
    norm(sub(hi, lo))
}

/// Distance from a point to a box (0 inside).
fn to_box(p: V, (lo, hi): Bounds) -> f64 {
    let out: V = std::array::from_fn(|k| (lo[k] - p[k]).max(p[k] - hi[k]).max(0.0));
    norm(out)
}

/// A face of an open part.
struct Side {
    id: FaceId,
    tag: i32,
    area: f64,
    bounds: Bounds,
    /// Outward normal and a point, for a flat face.
    flat: Option<(V, V)>,
    /// +1 when Gmsh's normal points out of the part, −1 when it points in.
    sign: f64,
}

struct Body<'a> {
    open: OpenPart<'a>,
    bounds: Bounds,
    sides: Vec<Side>,
}

fn read_body<'a>(s: &mut Session, open: OpenPart<'a>) -> Result<Body<'a>, MeshError> {
    let bounds = s.bounding_box(3, open.volume)?;
    let mut sides = Vec::new();
    for f in open.part.faces.iter() {
        let tag = open.face_tag(f.id)?;
        let flat = f.normal.map(|n| (n.to_array(), f.centroid.to_array()));
        sides.push(Side {
            id: f.id,
            tag,
            area: f.area,
            bounds: s.bounding_box(2, tag)?,
            flat,
            sign: outward_sign(s, open.volume, tag, diagonal(bounds))?,
        });
    }
    Ok(Body {
        open,
        bounds,
        sides,
    })
}

/// Whether Gmsh's normal of a face points out of its solid (+1) or into it (−1).
pub(crate) fn outward_sign(
    s: &mut Session,
    volume: i32,
    tag: i32,
    diag: f64,
) -> Result<f64, MeshError> {
    let step = 1e-4 * diag;
    for (_, uv, p) in inner_points(s, tag, 9)?.into_iter().take(12) {
        let Some(n) = s.normals(tag, &[uv])?.first().copied().and_then(unit) else {
            continue;
        };
        let ahead = s.is_inside(volume, add(p, scale(n, step)))?;
        let behind = s.is_inside(volume, sub(p, scale(n, step)))?;
        if ahead != behind {
            return Ok(if ahead { -1.0 } else { 1.0 });
        }
    }
    Err(MeshError::Gmsh(
        "the outside of a face could not be found".into(),
    ))
}

/// The middles of the cells of an n × n grid over the range `lo` to `hi` of a face.
fn grid(lo: [f64; 2], hi: [f64; 2], n: usize) -> Vec<[f64; 2]> {
    let at = |k: usize, i: usize| lo[k] + (hi[k] - lo[k]) * (i as f64 + 0.5) / n as f64;
    (0..n * n).map(|c| [at(0, c / n), at(1, c % n)]).collect()
}

/// Points of a grid over a face that lie inside its outline: index, parameters, position.
/// The grid is made finer until some do.
pub(crate) fn inner_points(
    s: &mut Session,
    tag: i32,
    n: usize,
) -> Result<Vec<(usize, [f64; 2], V)>, MeshError> {
    let (lo, hi) = s.parametrization_bounds(tag)?;
    for n in [n, 3 * n, 9 * n] {
        let uv = grid(lo, hi, n);
        let points = s.surface_points(tag, &uv)?;
        let mut out = Vec::new();
        for (i, (uv, p)) in uv.into_iter().zip(points).enumerate() {
            if s.is_on_surface(tag, p)? {
                out.push((i, uv, p));
            }
        }
        if !out.is_empty() {
            return Ok(out);
        }
    }
    Ok(Vec::new())
}

/// Where two faces touch.
#[derive(Debug, Clone, Copy)]
struct Touch {
    area: f64,
    gap: f64,
    overlap: f64,
}

/// Where faces `a` and `b` touch within `limit`; `None` when the area is not wider than
/// `strip`.
fn touch(
    s: &mut Session,
    a: &Side,
    b: &Side,
    limit: f64,
    strip: f64,
) -> Result<Option<Touch>, MeshError> {
    let limit = limit + PRECISION;
    let Some(near) = common(grown(a.bounds, limit), grown(b.bounds, limit)) else {
        return Ok(None);
    };
    let found = match (a.flat, b.flat) {
        (Some((na, pa)), Some((nb, pb))) => {
            if dot(na, nb) > OPPOSED {
                return Ok(None);
            }
            let reach = diagonal(a.bounds).min(diagonal(b.bounds));
            if norm(cross(na, nb)) * reach <= PRECISION {
                let gap = dot(sub(pb, pa), na);
                if gap.abs() > limit {
                    return Ok(None);
                }
                Some(Touch {
                    area: flat_area(s, a, b, scale(na, -gap))?,
                    gap: gap.max(0.0),
                    overlap: (-gap).max(0.0),
                })
            } else {
                sampled(s, a, b, near, limit)?
            }
        }
        _ => sampled(s, a, b, near, limit)?,
    };
    Ok(found.filter(|t| t.area > strip * diagonal(near)))
}

/// A piece of a face of a part, after the parts were cut by each other.
pub(crate) struct Piece {
    /// The solid it belongs to.
    pub volume: i32,
    pub tag: i32,
    /// Outward normal and a point, for a flat face.
    pub flat: Option<(V, V)>,
}

/// Smallest mean width (mm) of a contact that [`pieces_touch`] reports: far below the limit
/// of the search ([`default_gap_limit`]), so it sees everything that the search counts.
const LEFT_OVER: f64 = 1e-4;

/// Whether any piece of `a` touches any piece of `b` within `limit`, measured as the search
/// for joints does it. Changes no entity of the model.
pub(crate) fn pieces_touch(
    s: &mut Session,
    a: &[Piece],
    b: &[Piece],
    limit: f64,
) -> Result<bool, MeshError> {
    let mut read = |list: &[Piece]| -> Result<Vec<Bounds>, MeshError> {
        list.iter().map(|p| s.bounding_box(2, p.tag)).collect()
    };
    let (boxes_a, boxes_b) = (read(a)?, read(b)?);
    let side = |s: &mut Session, p: &Piece, bounds: Bounds| -> Result<Side, MeshError> {
        let (lo, hi) = s.bounding_box(3, p.volume)?;
        Ok(Side {
            id: FaceId(0),
            tag: p.tag,
            area: s.occ_mass(2, p.tag)?,
            bounds,
            flat: p.flat,
            sign: outward_sign(s, p.volume, p.tag, norm(sub(hi, lo)))?,
        })
    };
    for (p, on_p) in a.iter().zip(boxes_a) {
        for (q, on_q) in b.iter().zip(&boxes_b) {
            if common(grown(on_p, limit), grown(*on_q, limit)).is_none() {
                continue;
            }
            let (x, y) = (side(s, p, on_p)?, side(s, q, *on_q)?);
            if touch(s, &x, &y, limit, LEFT_OVER)?.is_some() {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

/// Area shared by two parallel flat faces once `b` is moved by `by` into the plane of `a`:
/// `a` less what is left when `b` is cut away. (Gmsh's common part of two flat faces is
/// empty when one lies wholly inside the other.)
fn flat_area(s: &mut Session, a: &Side, b: &Side, by: V) -> Result<f64, MeshError> {
    let x = s.occ_copy(&[(2, a.tag)])?;
    let y = s.occ_copy(&[(2, b.tag)])?;
    s.occ_translate(&y, by)?;
    let left = s.occ_boolean_entities(0, &x, &y, true, true)?;
    let mut area = 0.0;
    for (_, t) in left.iter().filter(|(d, _)| *d == 2) {
        area += s.occ_mass(2, *t)?;
    }
    if !left.is_empty() {
        s.occ_remove(&left, true)?;
    }
    Ok(a.area - area)
}

/// [`touch`] measured at points of the smaller face.
fn sampled(
    s: &mut Session,
    a: &Side,
    b: &Side,
    near: Bounds,
    limit: f64,
) -> Result<Option<Touch>, MeshError> {
    let (on, other) = if a.area <= b.area { (a, b) } else { (b, a) };
    // First the range of the face that is near the other one.
    let (mut lo, mut hi) = s.parametrization_bounds(on.tag)?;
    for _ in 0..6 {
        let points = s.surface_points(on.tag, &grid(lo, hi, COARSE))?;
        // The longest step between neighbours: nothing between the points is farther away.
        let mut step = 0.0_f64;
        for (i, p) in points.iter().enumerate() {
            for next in [(i % COARSE + 1 < COARSE).then_some(i + 1), Some(i + COARSE)] {
                if let Some(q) = next.and_then(|j| points.get(j)) {
                    step = step.max(norm(sub(*p, *q)));
                }
            }
        }
        let mut cells = [[usize::MAX, 0], [usize::MAX, 0]];
        for (i, p) in points.iter().enumerate() {
            if to_box(*p, near) <= 1.5 * step {
                for (range, c) in cells.iter_mut().zip([i / COARSE, i % COARSE]) {
                    *range = [range[0].min(c), range[1].max(c)];
                }
            }
        }
        if cells[0][0] == usize::MAX {
            return Ok(None);
        }
        let mut share = 1.0;
        for k in 0..2 {
            let cell = (hi[k] - lo[k]) / COARSE as f64;
            let (first, last) = (cells[k][0].saturating_sub(1), cells[k][1] + 2);
            let (from, to) = (first as f64 * cell, last.min(COARSE) as f64 * cell);
            share *= (to - from) / (hi[k] - lo[k]);
            (lo[k], hi[k]) = (lo[k] + from, lo[k] + to);
        }
        if share > 0.5 {
            break;
        }
    }
    let uv = grid(lo, hi, FINE);
    let points = s.surface_points(on.tag, &uv)?;
    let kept: Vec<usize> = (0..uv.len())
        .filter(|i| to_box(points[*i], near) <= 0.0)
        .collect();
    if kept.is_empty() {
        return Ok(None);
    }
    let uv: Vec<[f64; 2]> = kept.iter().map(|i| uv[*i]).collect();
    let points: Vec<V> = kept.iter().map(|i| points[*i]).collect();
    let normals = s.normals(on.tag, &uv)?;
    let stretch = s.surface_stretch(on.tag, &uv)?;
    let feet = s.closest_on_surface(other.tag, &points)?;
    let foot_uv = s.surface_parameters(other.tag, &feet)?;
    let foot_normals = s.normals(other.tag, &foot_uv)?;
    let cell = (hi[0] - lo[0]) * (hi[1] - lo[1]) / (FINE * FINE) as f64;
    let mut out = Touch {
        area: 0.0,
        gap: 0.0,
        overlap: 0.0,
    };
    for (i, p) in points.iter().enumerate() {
        let (Some(n), Some(m)) = (unit(normals[i]), unit(foot_normals[i])) else {
            continue;
        };
        if on.sign * other.sign * dot(n, m) > OPPOSED {
            continue;
        }
        // Along the outward normal: above 0 a gap, below 0 the faces are in each other.
        let gap = on.sign * dot(sub(feet[i], *p), n);
        if norm(sub(feet[i], *p)) > limit
            || !s.is_on_surface(on.tag, *p)?
            || !s.is_on_surface(other.tag, feet[i])?
        {
            continue;
        }
        out.area += stretch[i] * cell;
        out.gap = out.gap.max(gap);
        out.overlap = out.overlap.max(-gap);
    }
    Ok((out.area > 0.0).then_some(out))
}

/// The faces of one part, the faces of another that they touch, and the facts.
type Touching = (Vec<FaceId>, Vec<FaceId>, JointFacts);

/// The faces of `a` and `b` that touch; `only`: the faces of each to look at (all when
/// `None`).
fn touching(
    s: &mut Session,
    a: &Body,
    b: &Body,
    only: Option<(&[FaceId], &[FaceId])>,
    limit: f64,
    strip: f64,
) -> Result<Option<Touching>, MeshError> {
    let (mut on_a, mut on_b): (Vec<FaceId>, Vec<FaceId>) = (Vec::new(), Vec::new());
    let mut facts = JointFacts {
        area: 0.0,
        gap: 0.0,
        overlap: 0.0,
        length: None,
        distance: None,
    };
    for x in &a.sides {
        for y in &b.sides {
            if only.is_some_and(|(p, q)| !p.contains(&x.id) || !q.contains(&y.id)) {
                continue;
            }
            let Some(t) = touch(s, x, y, limit, strip)? else {
                continue;
            };
            facts.area += t.area;
            facts.gap = facts.gap.max(t.gap);
            facts.overlap = facts.overlap.max(t.overlap);
            for (list, id) in [(&mut on_a, x.id), (&mut on_b, y.id)] {
                if !list.contains(&id) {
                    list.push(id);
                }
            }
        }
    }
    Ok((!on_a.is_empty()).then_some((on_a, on_b, facts)))
}

/// Exact distance from a point to the surface of a body.
fn to_surface(s: &mut Session, p: V, body: &Body) -> Result<f64, MeshError> {
    let mut sides: Vec<(f64, &Side)> = (body.sides.iter())
        .map(|x| (to_box(p, x.bounds), x))
        .collect();
    sides.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut best = f64::INFINITY;
    for (at_least, side) in sides {
        if at_least >= best {
            break;
        }
        let foot = s.closest_on_surface(side.tag, &[p])?;
        let Some(foot) = foot.first().copied() else {
            continue;
        };
        let d = norm(sub(foot, p));
        if d >= best {
            continue; // the face is part of that surface, so it is no nearer
        }
        if s.is_on_surface(side.tag, foot)? {
            best = d;
        } else {
            let point = s.occ_add_point(p)?;
            let exact = s.occ_distance((0, point), (2, side.tag));
            s.occ_remove(&[(0, point)], false)?;
            best = best.min(exact?.0);
        }
    }
    Ok(best)
}

/// How deep parts `a` and `b` go into each other (mm) and the volume they share (mm³);
/// `None` when they do not.
fn overlap(s: &mut Session, a: &Body, b: &Body) -> Result<Option<(f64, f64)>, MeshError> {
    let Some(near) = common(a.bounds, b.bounds) else {
        return Ok(None);
    };
    if (0..3).any(|k| near.1[k] - near.0[k] <= 4.0 * PRECISION) {
        return Ok(None); // they touch at most
    }
    let volumes = [(3, a.open.volume), (3, b.open.volume)];
    match s.occ_boolean_entities(2, &volumes[..1], &volumes[1..], false, false) {
        Ok(pieces) => {
            s.occ_synchronize()?;
            let result = piece_depth(s, a, b, &pieces);
            if !pieces.is_empty() {
                s.occ_remove(&pieces, true)?;
                s.occ_synchronize()?;
            }
            result
        }
        // The kernel could not make the common solid: look for points of one part inside
        // the other instead. The shared volume is then not known.
        Err(MeshError::Gmsh(_)) => {
            let mut depth = 0.0_f64;
            for (on, other) in [(a, b), (b, a)] {
                for side in &on.sides {
                    for (_, _, p) in inner_points(s, side.tag, FINE)? {
                        if to_box(p, near) <= 0.0 && s.is_inside(other.open.volume, p)? {
                            depth = depth.max(to_surface(s, p, other)?);
                        }
                    }
                }
            }
            Ok((depth > PRECISION).then_some((depth, 0.0)))
        }
        Err(e) => Err(e),
    }
}

fn piece_depth(
    s: &mut Session,
    a: &Body,
    b: &Body,
    pieces: &[(i32, i32)],
) -> Result<Option<(f64, f64)>, MeshError> {
    let (mut depth, mut volume) = (0.0_f64, 0.0);
    for (_, piece) in pieces.iter().filter(|(d, _)| *d == 3) {
        let shared = s.occ_mass(3, *piece)?;
        volume += shared;
        let mut points: Vec<V> = Vec::new();
        let mut surface = 0.0;
        for (_, face) in s.boundary(3, *piece, false)? {
            surface += s.occ_mass(2, face.abs())?;
            points.extend(inner_points(s, face.abs(), 9)?.iter().map(|x| x.2));
            for (_, curve) in s.boundary(2, face.abs(), false)? {
                let (t0, t1) = s.curve_bounds(curve.abs())?;
                let t: Vec<f64> = (0..=8)
                    .map(|i| t0 + (t1 - t0) * f64::from(i) / 8.0)
                    .collect();
                points.extend(s.curve_points(curve.abs(), &t)?);
            }
        }
        if surface > 0.0 {
            depth = depth.max(2.0 * shared / surface);
        }
        for p in points {
            depth = depth.max(to_surface(s, p, a)?).max(to_surface(s, p, b)?);
        }
    }
    Ok((depth > PRECISION).then_some((depth, volume)))
}

/// Searches a study with several parts for joints and overlaps; `None` for a study that has
/// no joints to find. The result is for `Command::SetFoundJoints`.
pub fn find_joints(project: &Project, study: StudyId) -> Result<Option<FoundJoints>, MeshError> {
    let (Some(key), Some(st)) = (joints_key(project, study), project.study(study)) else {
        return Ok(None);
    };
    let mut parts = Vec::new();
    for id in st.parts() {
        parts.push(project.part(id).ok_or_else(|| {
            MeshError::Input(format!("A part of study '{}' is missing.", st.name))
        })?);
    }
    let thin = simplesim_core::assembly::has_shells_or_beams(project, st);
    let solids: Vec<&Part> = (parts.iter().copied())
        .filter(|p| p.shell.is_none())
        .collect();
    if !thin {
        return solid_joints(st, key, &solids, None).map(Some);
    }
    // The box around everything, as for solids, from facts that the parts carry.
    let default = default_gap_limit(sheet_joints::diagonal(project, st));
    let gap_limit = st.assembly.gap_limit.unwrap_or(default);
    let mut found = if solids.len() < 2 {
        FoundJoints {
            key,
            gap_limit,
            pairs: Vec::new(),
            sheets: Vec::new(),
            by_hand: Vec::new(),
            overlaps: Vec::new(),
        }
    } else {
        solid_joints(st, key, &solids, Some(default))?
    };
    // One mesh after the other: this asks for the CAD kernel itself.
    let search = Search::new(project, st, gap_limit, default)?;
    let (pairs, sheets) = search.found();
    found.pairs.extend(pairs);
    found.sheets = sheets;
    found.by_hand.extend(search.by_hand());
    Ok(Some(found))
}

/// The joints and overlaps between solids. `default`: the gap limit at the start, if it is not
/// that of these solids alone.
fn solid_joints(
    st: &Study,
    key: String,
    parts: &[&Part],
    default: Option<f64>,
) -> Result<FoundJoints, MeshError> {
    read_logged(|s| {
        let mut bodies = Vec::with_capacity(parts.len());
        for open in open_parts(s, parts)? {
            bodies.push(read_body(s, open)?);
        }
        let mut all: Bounds = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
        for b in &bodies {
            for k in 0..3 {
                all.0[k] = all.0[k].min(b.bounds.0[k]);
                all.1[k] = all.1[k].max(b.bounds.1[k]);
            }
        }
        let default = default.unwrap_or_else(|| default_gap_limit(diagonal(all)));
        let gap_limit = st.assembly.gap_limit.unwrap_or(default);
        let mut found = FoundJoints {
            key: key.clone(),
            gap_limit,
            pairs: Vec::new(),
            sheets: Vec::new(),
            by_hand: Vec::new(),
            overlaps: Vec::new(),
        };
        let place: BTreeMap<PartId, usize> = (bodies.iter().enumerate())
            .map(|(i, b)| (b.open.part.id, i))
            .collect();
        for j in st.active_joints().filter(|j| j.by_hand) {
            let (
                Target::Faces {
                    part: pa,
                    faces: fa,
                },
                Target::Faces {
                    part: pb,
                    faces: fb,
                },
            ) = (&j.a, &j.b)
            else {
                continue;
            };
            let (Some(a), Some(b)) = (place.get(pa), place.get(pb)) else {
                continue;
            };
            let limit = j.gap_limit.unwrap_or(gap_limit);
            let only = Some((fa.as_slice(), fb.as_slice()));
            let t = touching(s, &bodies[*a], &bodies[*b], only, limit, default.min(limit))?;
            found.by_hand.push((j.id, t.map(|x| x.2)));
        }
        for (i, a) in bodies.iter().enumerate() {
            for b in &bodies[i + 1..] {
                let (pa, pb) = (a.open.part.id, b.open.part.id);
                let limits = (st.active_joints())
                    .filter(|j| j.joins(pa, pb))
                    .map(|j| j.gap_limit.unwrap_or(gap_limit));
                let limit = limits.reduce(f64::max).unwrap_or(gap_limit);
                if common(grown(a.bounds, limit), grown(b.bounds, limit)).is_none() {
                    continue;
                }
                if !st.active_joints().any(|j| j.by_hand && j.joins(pa, pb))
                    && let Some((a_faces, b_faces, facts)) =
                        touching(s, a, b, None, limit, default.min(limit))?
                {
                    found.pairs.push(FoundJoint {
                        a: pa,
                        a_faces,
                        b: pb,
                        b_faces,
                        facts,
                    });
                }
                if let Some((depth, volume)) = overlap(s, a, b)?
                    && depth > limit + PRECISION
                {
                    found.overlaps.push(PartOverlap {
                        a: pa,
                        b: pb,
                        depth,
                        volume,
                    });
                }
            }
        }
        Ok(found)
    })
}

/// [`find_joints`] with the reason in words, as the runner of design studies takes it
/// (`simplesim_solver::design_run::run_design`).
pub fn joints_for_row(project: &Project, study: StudyId) -> Result<Option<FoundJoints>, String> {
    find_joints(project, study).map_err(|e| e.to_string())
}

/// Commands together with the ones that bring the joints up to date.
#[derive(Debug, Clone, PartialEq)]
pub struct JointUpdate {
    /// The commands to apply, in order, as one undo step.
    pub commands: Vec<Command>,
    /// Why the joints of a study could not be found, in plain English (normally empty). The
    /// change itself can still be made: the study's joints then stay out of date, and a run
    /// is refused until they are found.
    pub problems: Vec<String>,
}

/// Works out what `commands` do to the joints of every study: the same commands, followed by
/// `SetFoundJoints` for each study whose joints no longer match its parts. Nothing is
/// applied. Works on a copy of the project, so it can run on a background thread; the result
/// fits `project` as long as nothing else changed it. With no commands it only refreshes.
/// `Err` when one of `commands` is refused.
pub fn with_joints(
    project: &Project,
    mut commands: Vec<Command>,
) -> Result<JointUpdate, CommandError> {
    let mut after = simplesim_core::Session::new(project.clone());
    for c in &commands {
        after.apply(c.clone())?;
    }
    let after = after.project();
    let mut problems = Vec::new();
    for study in stale_studies(after) {
        match find_joints(after, study) {
            Ok(Some(found)) => commands.push(Command::SetFoundJoints { study, found }),
            Ok(None) => {}
            Err(e) => {
                let name = after.study(study).map_or("", |s| s.name.as_str());
                problems.push(format!(
                    "The joints of study '{name}' could not be found. {e}"
                ));
            }
        }
    }
    Ok(JointUpdate { commands, problems })
}

/// Applies `commands` and brings the joints up to date, all in one undo step named after the
/// first command. Gives the outcomes of `commands` (without those of the joints) and the
/// problems of [`JointUpdate`].
pub fn apply_with_joints(
    session: &mut simplesim_core::Session,
    commands: Vec<Command>,
) -> Result<(Vec<Outcome>, Vec<String>), CommandError> {
    let own = commands.len();
    let update = with_joints(session.project(), commands)?;
    let name = (update.commands.first())
        .map(|c| c.describe_in(session.project()))
        .unwrap_or_default();
    let mut outcomes = session.apply_group(name, |g| {
        (update.commands.into_iter())
            .map(|c| g.apply(c))
            .collect::<Result<Vec<Outcome>, CommandError>>()
    })?;
    outcomes.truncate(own);
    Ok((outcomes, update.problems))
}

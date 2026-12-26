//! Where the middle of a sheet ends at a fold (issue #368).
//!
//! The mesh lies on the picked CAD faces. When those are the outside of a folded sheet, each of them
//! runs on to the outer corner, but the middles of the sheets meet half a thickness before it: every
//! leg would be half a thickness too long, and a leg of 10 thicknesses that is loaded sideways would
//! move 3 · 0.5/10 = 15 % too much (deflection of a cantilever ~ L³). With the inside picked the
//! legs are too short by the same.
//!
//! So the sheet is made shorter or longer where it meets the other one: at the fold its middle goes to
//! the place p where both middles meet ([`super::shells::middle_point`]). What it has to move for that
//! **in its own plane** is
//!
//! ```text
//!   d = (1 − n nᵀ) (p − m)          m: the middle straight below the CAD node, n: the normal
//! ```
//!
//! which is t/2 · tan(β/2) for two sheets of thickness t that turn by β. That is geometry only: nothing
//! is tuned. A free edge has no other sheet, so d = 0 there. Where the CAD faces are the middles
//! already, p = m and nothing moves.
//!
//! **The nodes near the fold** move along, or small elements would be turned over. Within [`BAND`] · |d|
//! the movement is the harmonic one (∇²d = 0, on the triangles of the corners), which falls evenly from
//! d to 0 and, between two folds, goes evenly from one to the other. Elements get shorter by up to
//! 1/[`BAND`]. Nodes on the edges of a CAD face only move along them, if they are straight there, so the
//! outline stays where it is and round holes stay round. On curved sheets a node that moves by d follows the
//! curve: with δ = (∂n/∂x) d the normal becomes n + δ, and the surface is ½ δ·d lower.
//!
//! **Where three sheets meet**, at the corner of a box, the middles meet in a point that is also off along
//! each fold. The nodes of a fold near such a corner therefore move along it by the same rule, with
//! both of their sheets.
//!
//! **Loads on faces** stay on the whole CAD face, with their arms, as the pressure on the outside also acts
//! on the corner. Weight, edges, joints and connectors are on the sheet as it is calculated.

use super::shells::{NEARLY_FLAT, middle_point};
use crate::element2d::TRI_EDGES;
use crate::surface::{add_scaled, dot, norm, sub, unit};
use simplesim_core::run::{FeMesh, Point};
use std::collections::{BTreeMap, BTreeSet, BinaryHeap, HashMap};

/// Over how many times its length a movement at a fold fades out.
const BAND: f64 = 4.0;
/// Normals that differ by less belong to one smooth sheet.
const SAME: f64 = 1e-3;
/// An element may not lose more than this share of its area.
const LEFT: f64 = 0.4;
/// Movements below this share of the thickness are round-off.
const NOTHING: f64 = 1e-6;
/// How often the movements in a band are improved at most, and when they are good enough.
const ROUNDS: usize = 5000;
const GOOD: f64 = 1e-7;

/// By element: the middle at its nodes, and the normals there.
pub(super) type Moved = BTreeMap<usize, (Vec<Point>, Vec<Point>)>;

/// The middles of the elements that are not straight below their CAD face.
#[derive(Default)]
pub(super) struct Middles {
    pub moved: Moved,
    /// How far the nodes of folds go along them, beside [`middle_point`].
    pub slides: BTreeMap<usize, Point>,
    /// Faces (keys) with a fold where the other sheet is too near, so that they kept their length.
    pub kept: BTreeSet<simplesim_core::FaceId>,
}

/// A node of a sheet: at a fold every sheet has its own.
type Spot = (usize, usize);

/// The sheets round one node: the normal, and the way to the middle along it.
type Round = Vec<(Point, f64)>;

struct Folds<'m> {
    mesh: &'m FeMesh,
    round: &'m HashMap<usize, Round>,
    /// Where they meet at the folds of [`super::wedges`].
    points: &'m BTreeMap<usize, Point>,
}

impl Folds<'_> {
    /// Which of the sheets round the node this normal belongs to. Pieces of one smooth sheet with several
    /// thicknesses count as one.
    fn spot(&self, node: usize, normal: Point) -> Spot {
        let round = self.round.get(&node).map_or(&[][..], Vec::as_slice);
        let own = (round.iter()).position(|(n, _)| norm(sub(*n, normal)) < SAME);
        (node, own.unwrap_or(0))
    }

    /// The spots of the corners of an element.
    fn corners(&self, e: usize) -> [Spot; 3] {
        let (t, n) = (self.mesh.shells.tris[e], self.mesh.shells.normals[e]);
        std::array::from_fn(|k| self.spot(t[k], n[k]))
    }

    /// Whether sheets meet here that are not one smooth sheet.
    fn is_fold(&self, node: usize) -> bool {
        self.round.get(&node).is_some_and(|r| {
            (r.iter()).any(|(n, _)| (r.iter()).any(|(m, _)| norm(sub(*n, *m)) >= SAME))
        })
    }

    /// From a node of a fold to where the middles meet.
    fn way(&self, node: usize) -> Point {
        let x = self.mesh.nodes[node];
        if let Some(p) = self.points.get(&node) {
            return sub(*p, x);
        }
        let round = self.round.get(&node).map_or(&[][..], Vec::as_slice);
        sub(middle_point(x, round, NEARLY_FLAT), x)
    }

    /// The part of `way` in the plane of a sheet at a node. (From the CAD node x it is the same as from
    /// the middle m = x + offset n.)
    fn in_sheet(&self, (node, own): Spot, way: Point) -> Point {
        match self.round.get(&node).and_then(|r| r.get(own)) {
            Some((n, _)) => add_scaled(way, -dot(way, *n), *n),
            None => [0.0; 3],
        }
    }

    /// How far the node between two corners goes along their fold.
    fn slide(&self, ways: &BTreeMap<usize, Point>, [a, b]: [usize; 2]) -> Point {
        let of = |n: usize| ways.get(&n).copied().unwrap_or_default();
        match unit(sub(self.mesh.nodes[b], self.mesh.nodes[a])) {
            Some(t) => t.map(|v| 0.5 * v * (dot(of(a), t) + dot(of(b), t))),
            None => [0.0; 3],
        }
    }

    /// Where the corners on folds go: to the meeting place, and along the fold near the corners of boxes.
    fn ways(&self, lines: &HashMap<usize, Vec<Point>>) -> BTreeMap<usize, Point> {
        let (shells, nodes) = (&self.mesh.shells, &self.mesh.nodes);
        let mut edges: BTreeMap<[usize; 2], Vec<Point>> = BTreeMap::new();
        for (t, n) in shells.tris.iter().zip(&shells.normals) {
            for [a, b] in TRI_EDGES {
                let (a, b) = if t[a] < t[b] { (a, b) } else { (b, a) };
                edges.entry([t[a], t[b]]).or_default().push(n[a]);
            }
        }
        let mut beside: BTreeMap<usize, Vec<(usize, f64)>> = BTreeMap::new();
        for ([a, b], normals) in &edges {
            if normals.iter().any(|n| norm(sub(*n, normals[0])) >= SAME) {
                let l = norm(sub(nodes[*a], nodes[*b]));
                beside.entry(*a).or_default().push((*b, l));
                beside.entry(*b).or_default().push((*a, l));
            }
        }
        let folds = self.round.keys().copied().filter(|n| self.is_fold(*n));
        let mut out: BTreeMap<usize, Point> = folds.map(|n| (n, self.way(n))).collect();
        // Those that can go along a straight fold, and that way.
        let tangent = |n: usize| match lines.get(&n).map(Vec::as_slice) {
            Some([a, b]) if straight(a, b) => Some(*a),
            _ => None,
        };
        let first = out.clone();
        let mut left: BTreeMap<usize, f64> = BTreeMap::new();
        let mut open: BinaryHeap<(Far, usize)> = BinaryHeap::new();
        for (n, list) in beside.iter().filter(|(n, _)| tangent(**n).is_none()) {
            for (m, l) in list {
                let Some(t) = tangent(*m) else { continue };
                let along = first.get(n).map_or(0.0, |w| dot(*w, t).abs());
                open.push((Far(BAND * along - l), *m));
            }
        }
        while let Some((Far(r), n)) = open.pop() {
            if r <= 0.0 || left.get(&n).is_some_and(|l| *l >= r) {
                continue;
            }
            left.insert(n, r);
            for (m, l) in beside.get(&n).into_iter().flatten() {
                if tangent(*m).is_some() {
                    open.push((Far(r - l), *m));
                }
            }
        }
        // Evenly from one end of the band to the other.
        let mut slides: BTreeMap<usize, Point> = left.keys().map(|n| (*n, [0.0; 3])).collect();
        let size = first.values().map(|w| norm(*w)).fold(0.0, f64::max);
        for _ in 0..ROUNDS {
            let mut change = 0.0_f64;
            for n in left.keys() {
                let Some(t) = tangent(*n) else { continue };
                let (mut sum, mut whole) = (0.0, 0.0);
                for (m, l) in beside.get(n).into_iter().flatten() {
                    let there = match tangent(*m) {
                        Some(_) => slides.get(m),
                        None => first.get(m),
                    };
                    sum += there.map_or(0.0, |w| dot(*w, t)) / l;
                    whole += 1.0 / l;
                }
                let new = t.map(|v| v * sum / whole.max(f64::MIN_POSITIVE));
                let before = slides.insert(*n, new).unwrap_or_default();
                change = change.max(norm(sub(new, before)));
            }
            if change <= GOOD * size {
                break;
            }
        }
        for (n, d) in slides {
            if let Some(w) = out.get_mut(&n) {
                *w = add_scaled(*w, 1.0, d);
            }
        }
        out
    }
}

/// Whether two directions are opposite.
fn straight(a: &Point, b: &Point) -> bool {
    norm(std::array::from_fn(|k| a[k] + b[k])) < SAME
}

/// Which way a node can go in its sheet.
enum Free {
    /// Square to this normal.
    InSheet(Point),
    /// Along this line.
    Along(Point),
    No,
}

impl Free {
    fn of(&self, d: Point) -> Point {
        match self {
            Self::InSheet(n) => add_scaled(d, -dot(d, *n), *n),
            Self::Along(t) => t.map(|v| v * dot(d, *t)),
            Self::No => [0.0; 3],
        }
    }
}

/// `round`: the sheets round every node; `points`: where the middles are at the folds of [`super::wedges`].
pub(super) fn middles(
    mesh: &FeMesh,
    round: &HashMap<usize, Round>,
    points: &BTreeMap<usize, Point>,
) -> Middles {
    let shells = &mesh.shells;
    let folds = Folds {
        mesh,
        round,
        points,
    };
    let mut out = Middles::default();
    if !round.keys().any(|n| folds.is_fold(*n)) {
        return out;
    }
    let thin = shells
        .faces
        .iter()
        .map(|f| f.thickness)
        .fold(f64::INFINITY, f64::min);
    let lines = lines(mesh);
    let ways = folds.ways(&lines);
    // What the sheets have to move at the folds.
    let mut given: BTreeMap<Spot, Point> = BTreeMap::new();
    for e in 0..shells.tris.len() {
        for s in folds.corners(e) {
            if let Some(way) = ways.get(&s.0) {
                given.entry(s).or_insert_with(|| folds.in_sheet(s, *way));
            }
        }
    }
    let moves = |d: &Point| norm(*d) > NOTHING * thin;
    if !given.values().any(moves) {
        return out;
    }
    let mut at: BTreeMap<Spot, Vec<usize>> = BTreeMap::new();
    for e in 0..shells.tris.len() {
        folds
            .corners(e)
            .iter()
            .for_each(|s| at.entry(*s).or_default().push(e));
    }
    // A movement that leaves too little of an element is taken back, for all folds that share its band.
    loop {
        let moved = spread(&folds, &given, &at, &lines, moves);
        let bad: Vec<usize> = (0..shells.tris.len())
            .filter(|e| !fits(&folds, *e, &moved))
            .collect();
        if bad.is_empty() {
            out.moved = place(&folds, &ways, &given, &moved, &at, moves);
            break;
        }
        // From the bad elements through all that move, to the folds.
        let mut open: Vec<Spot> = bad.iter().flat_map(|e| folds.corners(*e)).collect();
        let mut seen: BTreeSet<Spot> = open.iter().copied().collect();
        let mut taken = false;
        while let Some(s) = open.pop() {
            if let Some(d) = given.get_mut(&s).filter(|d| moves(d)) {
                *d = [0.0; 3];
                taken = true;
                let on = at.get(&s).into_iter().flatten();
                (out.kept).extend(on.filter_map(|e| shells.face_of(*e)).map(|f| f.face));
            }
            for e in at.get(&s).into_iter().flatten() {
                for next in folds.corners(*e) {
                    let near = given.contains_key(&next) || moved.contains_key(&next);
                    if near && seen.insert(next) {
                        open.push(next);
                    }
                }
            }
        }
        if !taken {
            break;
        }
    }
    for (n, way) in &ways {
        let slide = sub(*way, folds.way(*n));
        if norm(slide) > 0.0 {
            out.slides.insert(*n, slide);
        }
    }
    for (e, t) in shells.tris.iter().enumerate() {
        for (k, [a, b]) in TRI_EDGES.into_iter().enumerate() {
            let Some(mid) = shells.tri_mid.get(e).map(|m| m[k]) else {
                continue;
            };
            if folds.is_fold(mid) {
                let slide = folds.slide(&ways, [t[a], t[b]]);
                if norm(slide) > NOTHING * thin {
                    out.slides.insert(mid, slide);
                }
            }
        }
    }
    out
}

/// The directions of the edges of CAD faces at the corners on them, folds and free edges alike.
fn lines(mesh: &FeMesh) -> HashMap<usize, Vec<Point>> {
    let shells = &mesh.shells;
    let mut edges: BTreeMap<[usize; 2], Vec<usize>> = BTreeMap::new();
    for (i, f) in shells.faces.iter().enumerate() {
        for e in f.elements.clone() {
            let t = shells.tris[e];
            for [a, b] in TRI_EDGES {
                let key = [t[a].min(t[b]), t[a].max(t[b])];
                edges.entry(key).or_default().push(i);
            }
        }
    }
    let mut out: HashMap<usize, Vec<Point>> = HashMap::new();
    for ([a, b], faces) in edges {
        if matches!(faces.as_slice(), [f, g] if f == g) {
            continue;
        }
        if let Some(way) = unit(sub(mesh.nodes[b], mesh.nodes[a])) {
            out.entry(a).or_default().push(way);
            out.entry(b).or_default().push(way.map(|v| -v));
        }
    }
    out
}

/// A spot with the way it can go, and its neighbours with their weights.
type Row = (Spot, Free, Vec<(Spot, f64)>);

/// The movements of all spots that move, from those at the folds.
fn spread(
    folds: &Folds,
    given: &BTreeMap<Spot, Point>,
    at: &BTreeMap<Spot, Vec<usize>>,
    lines: &HashMap<usize, Vec<Point>>,
    moves: impl Fn(&Point) -> bool,
) -> BTreeMap<Spot, Point> {
    let nodes = &folds.mesh.nodes;
    // How much of its band is left at every spot, along the edges of the elements.
    let mut left: BTreeMap<Spot, f64> = BTreeMap::new();
    let mut open: BinaryHeap<(Far, Spot)> = BinaryHeap::new();
    for (s, d) in given.iter().filter(|(_, d)| moves(d)) {
        open.push((Far(BAND * norm(*d)), *s));
    }
    while let Some((Far(r), s)) = open.pop() {
        if left.get(&s).is_some_and(|l| *l >= r) {
            continue;
        }
        left.insert(s, r);
        for e in at.get(&s).into_iter().flatten() {
            for next in folds.corners(*e) {
                let rest = r - norm(sub(nodes[next.0], nodes[s.0]));
                let more = left.get(&next).is_none_or(|l| *l < rest);
                if rest > 0.0 && more && !given.contains_key(&next) {
                    open.push((Far(rest), next));
                }
            }
        }
    }
    // The equations ∇²d = 0 on the corners, with linear shape functions: the weight of an edge is half the
    // sum of the cotangents opposite to it. Never below zero, so that nothing moves more than the folds.
    let mut out: BTreeMap<Spot, Point> = given
        .iter()
        .filter(|(_, d)| moves(d))
        .map(|(s, d)| (*s, *d))
        .collect();
    let mut rows: Vec<Row> = Vec::new();
    for s in left.keys().filter(|s| !given.contains_key(s)) {
        let mut row: BTreeMap<Spot, f64> = BTreeMap::new();
        for e in at.get(s).into_iter().flatten() {
            let c = folds.corners(*e);
            for k in 0..3 {
                let (i, j, o) = (k, (k + 1) % 3, (k + 2) % 3);
                let (a, b) = (
                    sub(nodes[c[i].0], nodes[c[o].0]),
                    sub(nodes[c[j].0], nodes[c[o].0]),
                );
                let area = norm(crate::coupling::cross(a, b));
                let cot = dot(a, b) / area.max(f64::MIN_POSITIVE);
                for (from, to) in [(c[i], c[j]), (c[j], c[i])] {
                    if from == *s {
                        *row.entry(to).or_default() += 0.5 * cot;
                    }
                }
            }
        }
        let free = match lines.get(&s.0).map(Vec::as_slice) {
            None => {
                let n = folds.round.get(&s.0).and_then(|r| r.first());
                Free::InSheet(n.map_or([0.0; 3], |r| r.0))
            }
            Some([a, b]) if straight(a, b) => Free::Along(*a),
            Some(_) => Free::No,
        };
        let row = row.into_iter().map(|(t, w)| (t, w.max(1e-3))).collect();
        rows.push((*s, free, row));
    }
    let size = out.values().map(|d| norm(*d)).fold(0.0, f64::max);
    for round in 0..ROUNDS {
        let mut change = 0.0_f64;
        // To and fro, which is faster than one way only.
        let count = rows.len();
        for i in 0..count {
            let (s, free, row) = &rows[if round % 2 == 0 { i } else { count - 1 - i }];
            let (mut sum, mut whole) = ([0.0; 3], 0.0);
            for (t, w) in row {
                sum = add_scaled(sum, *w, out.get(t).copied().unwrap_or_default());
                whole += w;
            }
            let d = free.of(sum.map(|v| v / whole.max(f64::MIN_POSITIVE)));
            let before = out.insert(*s, d).unwrap_or_default();
            change = change.max(norm(sub(d, before)));
        }
        if change <= GOOD * size {
            break;
        }
    }
    out
}

/// A length to sort by, the longest first.
#[derive(PartialEq)]
struct Far(f64);
impl Eq for Far {}
impl Ord for Far {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.0.total_cmp(&other.0)
    }
}
impl PartialOrd for Far {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

/// Whether enough is left of an element.
fn fits(folds: &Folds, e: usize, moved: &BTreeMap<Spot, Point>) -> bool {
    let corners = folds.corners(e);
    if !corners.iter().any(|s| moved.contains_key(s)) {
        return true;
    }
    let x = corners.map(|s| folds.mesh.nodes[s.0]);
    let y: [Point; 3] = std::array::from_fn(|k| {
        add_scaled(
            x[k],
            1.0,
            moved.get(&corners[k]).copied().unwrap_or_default(),
        )
    });
    let area = |p: &[Point; 3]| crate::coupling::cross(sub(p[1], p[0]), sub(p[2], p[0]));
    let before = area(&x);
    dot(area(&y), before) > LEFT * dot(before, before)
}

/// The middles and normals of the elements that move.
fn place(
    folds: &Folds,
    ways: &BTreeMap<usize, Point>,
    given: &BTreeMap<Spot, Point>,
    moved: &BTreeMap<Spot, Point>,
    at: &BTreeMap<Spot, Vec<usize>>,
    moves: impl Fn(&Point) -> bool,
) -> Moved {
    let shells = &folds.mesh.shells;
    // How the normal changes on the way d: the mean of the elements round a spot.
    let bend = |s: Spot, d: Point| -> Point {
        let on = at.get(&s).map_or(&[][..], Vec::as_slice);
        let mut sum = [0.0; 3];
        for e in on {
            let (t, n) = (shells.tris[*e], shells.normals[*e]);
            let x = t.map(|i| folds.mesh.nodes[i]);
            let (a, b) = (sub(x[1], x[0]), sub(x[2], x[0]));
            let (aa, ab, bb) = (dot(a, a), dot(a, b), dot(b, b));
            let det = (aa * bb - ab * ab).max(f64::MIN_POSITIVE);
            let (da, db) = (dot(d, a), dot(d, b));
            let (r, q) = ((bb * da - ab * db) / det, (aa * db - ab * da) / det);
            sum = add_scaled(sum, r, sub(n[1], n[0]));
            sum = add_scaled(sum, q, sub(n[2], n[0]));
        }
        sum.map(|v| v / on.len().max(1) as f64)
    };
    let mut out = Moved::new();
    for f in &shells.faces {
        let offset = f.position.middle_offset(f.thickness);
        for e in f.elements.clone() {
            let corners = folds.corners(e);
            if !corners.iter().any(|s| moved.contains_key(s)) {
                continue;
            }
            let own = corners.map(|s| moved.get(&s).copied().unwrap_or_default());
            let mut turned: Vec<Point> = (0..3).map(|k| bend(corners[k], own[k])).collect();
            let mut shifts = own.to_vec();
            let (nodes, normals) = (shells.nodes_of(e), shells.normals_of(e));
            for (k, [a, b]) in TRI_EDGES.into_iter().enumerate() {
                let Some((node, n)) = nodes.get(3 + k).zip(normals.get(3 + k)) else {
                    continue;
                };
                let half: Point = std::array::from_fn(|c| 0.5 * (own[a][c] + own[b][c]));
                // At a fold that took its movement back the nodes between the corners stay too.
                let ends = [a, b].map(|c| given.get(&corners[c]));
                let at_fold = folds.is_fold(*node) && ends.iter().flatten().all(|d| moves(d));
                shifts.push(match at_fold {
                    true => {
                        let slide = folds.slide(ways, [corners[a].0, corners[b].0]);
                        let way = add_scaled(folds.way(*node), 1.0, slide);
                        folds.in_sheet(folds.spot(*node, *n), way)
                    }
                    false => add_scaled(half, -dot(half, *n), *n),
                });
                turned.push(std::array::from_fn(|c| 0.5 * (turned[a][c] + turned[b][c])));
            }
            let mut places = Vec::with_capacity(nodes.len());
            let mut new_normals = Vec::with_capacity(nodes.len());
            for (((node, n), d), change) in nodes.iter().zip(&normals).zip(&shifts).zip(&turned) {
                let new = unit(add_scaled(*n, 1.0, *change)).unwrap_or(*n);
                let on = add_scaled(folds.mesh.nodes[*node], 1.0, *d);
                let on = add_scaled(on, -0.5 * dot(*change, *d), *n);
                places.push(add_scaled(on, offset, new));
                new_normals.push(new);
            }
            out.insert(e, (places, new_normals));
        }
    }
    out
}

impl super::Thin<'_> {
    /// Notes on faces that could not end where the middles meet.
    pub(super) fn folds_too_near(&self, project: &simplesim_core::Project) -> Vec<String> {
        let mut by_part: BTreeMap<_, Vec<u32>> = BTreeMap::new();
        for f in &self.middles.kept {
            let (part, face) = self.mesh.cad_face(*f);
            by_part.entry(part).or_default().push(face.0);
        }
        (by_part.into_iter())
            .map(|(part, faces)| {
                let faces: Vec<String> = faces.iter().map(|f| format!("face {f}")).collect();
                let who = part.map_or_else(String::new, |p| {
                    format!("Part '{}': ", project.part_name(p))
                });
                format!(
                    "{who}the fold at {} is right beside a hole, a corner or another fold. The sheets are \
                     calculated up to the edge of the picked faces there and not up to where their \
                     middles meet, so the movement near this fold is less exact.",
                    simplesim_core::command::join_and(&faces)
                )
            })
            .collect()
    }
}

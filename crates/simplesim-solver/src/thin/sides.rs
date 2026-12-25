//! The real sides of a sheet, where a pressure acts (0.9.6, owner decision 2026-12-24: "Pressure on a curved
//! sheet should interact with the real surface").
//!
//! The mesh lies on the drawn surface: the middle, the top or the bottom of the sheet. A pressure pushes on the
//! top or the bottom ([`super::push`] says which), and that has another area where the sheet is curved
//! or folded. So the load is put where it really is, with the shape functions of the element: its force and its
//! moment about any point are those of the pressure on that side.
//!
//! # On an element
//! The side is x + δ n: the drawn point moved by δ along the direction through the thickness. For a surface with
//! the mean curvature H and the Gaussian curvature K its area is 1 + 2 H δ + K δ² times the drawn one (parallel
//! surfaces; M. P. do Carmo, *Differential Geometry of Curves and Surfaces*, section 3-5 — to be checked), and
//! the element has that by itself ([`Shell::pushed_load`]).
//!
//! # At a fold
//! There the sides of two sheets do not end at the same place: they cross, or leave a gap. The real side ends where
//! both meet, at the point p with nᵢ·(p − x) = δᵢ for all sheets round the corner ([`middle_point`]). The
//! strip between the end of the element's side and p is added, or taken off where the side is shorter:
//!
//! ```text
//!   dF = −v dA,   dA = ∂X/∂t × ∂X/∂s,   X(s, t) = (1 − t) A(s) + t P(s)
//! ```
//!
//! with A the edge of the element's side and P the line where the sides meet. Its moment is kept too. Where
//! the thickness changes in a smooth sheet P is halfway up the step, so each side takes half of the step.
//!
//! So the sides of a closed skin are a closed surface, and an even pressure on it has no resultant: ∮ n dA = 0 and
//! ∮ x × n dA = 0 (theorem of Gauss). Without the strips a tank with one round and one flat end would push
//! itself away.
//!
//! **Which sides meet:** those that enclose the same space at the edge. Seen along the edge, going round from a sheet
//! on the side in question, it is the first sheet that comes. So on a plate with a wall on it, the side with the wall
//! ends at the wall, and the other side goes on.
//!
//! # At a joint of two parts
//! The meshes do not share nodes there. Where edges of sheets are joined to edges of others ([`Meet`]), each
//! side looks for the other one at its own nodes: the nearest place on the other's edge, with the normal and the side
//! there, gives the plane nᵢ·(p − x) = δᵢ + nᵢ·(xᵢ − x). The rest is as at a fold. Both find the same line but for
//! what the meshes differ, so little is left over of an even pressure. An edge that stands on a face covers a
//! strip of it, which is not taken off; [`Thin::covered`] tells the user.
//!
//! # A force per area with a direction
//! It keeps its direction, so it cannot be cut into a part square to the sheet and one along it, with an area for each:
//! a load along X on a quarter of a tube would then push along Y too. Instead the share |n·d| of the whole force, with
//! the direction d and the normal n, acts on the real side, and the rest on the drawn surface. Its size is that on
//! the drawn surface times
//!
//! ```text
//!   f = 1 + (real area/drawn area − 1) |n·d|
//! ```
//!
//! Square to the sheet that is the rule for a pressure; along the sheet nothing says on which side it is, and it is the
//! drawn surface; in between it goes evenly from one to the other. (Chosen here; not from a book.) At a
//! fold the same share of it is on the strip, by its area along the normal of the sheet. So on the step where a
//! thickness changes, which is square to the sheet, there is none of it, but there is a pressure.
//!
//! # What stays as it is drawn
//! * A flat sheet: a group of connected sheets whose normals are all the same way, with no edge joined at an angle
//!   to another part. Both sides have the drawn area, and the results are the same to the last bit as without
//!   this.
//! * Forces in N and torques: the whole is what was typed.
//!
//! # Equations
//! Their sign on the drawn surface says which side is pushed, and their value counts at the place on that side.
//! Where they have no value there, or the other sign, the value on the drawn surface or zero does.

use super::shells::{NEARLY_FLAT, middle_point};
use super::{Groups, ShellPart, Thin};
use crate::coupling::cross;
use crate::element2d::TRI_EDGES;
use crate::shell::{Shell, Side};
use crate::solve::SolveError;
use crate::surface::{add_scaled, dot, norm, sub, unit};
use crate::ties::Grid;
use simplesim_core::run::{Point, ShellFaceMesh, ShellMesh};
use simplesim_core::shell::SurfacePosition;
use simplesim_core::thin_results::{CoveredLoad, PushedSide};
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// By side (top, bottom): ∫ v dA on the drawn surface and on the real side, with the size v of the pressure.
pub(super) type Areas = [[f64; 2]; 2];

/// Normals that differ by less are the same way.
const SAME: f64 = 1e-6;
/// Below this share of the load of a part a difference is not told.
const TOLD: f64 = 0.01;
/// Gauss's rule with three points on 0..1, exact to degree 5 (as in every textbook; the test of the
/// boxes checks it).
const ALONG: [(f64, f64); 3] = [
    (0.112_701_665_379_258_31, 5.0 / 18.0),
    (0.5, 8.0 / 18.0),
    (0.887_298_334_620_741_7, 5.0 / 18.0),
];
/// The same with two points.
const ACROSS: [f64; 2] = [0.211_324_865_405_187_1, 0.788_675_134_594_812_9];

/// An edge of an element on one side of the sheet: the element, the edge of [`TRI_EDGES`], 0 the top, 1 the bottom.
type SideEdge = (usize, usize, usize);

/// Edges of sheets that a joint holds to edges of others: (element, edge) on both sides, and how far apart they can
/// be (mm).
pub(super) struct Meet {
    pub edges: [Vec<(usize, usize)>; 2],
    pub far: f64,
}

/// Edges of sheets that stand on others: (element, edge), the elements below, and the name of the joint.
pub(super) struct Stand {
    pub edges: Vec<(usize, usize)>,
    pub on: Vec<usize>,
    pub joint: String,
}

/// An edge of an element of another part beside an edge of the mesh, and by node of that edge the nearest place on the
/// other part's edges with its normal.
struct Guest {
    beside: Beside,
    at: Vec<(usize, Point, Point)>,
}

/// How the sides of the sheets of a study go on over the edges of the elements.
pub(super) struct Sides {
    /// For every element whether its sheet is flat.
    flat: Vec<bool>,
    /// Where the side of the element does not end where that of its neighbour does: the line where both meet, by the
    /// nodes of the edge (its two ends, then the middle).
    ends: HashMap<SideEdge, Vec<Point>>,
}

/// From the drawn surface to a side (0 the top, 1 the bottom), along the normal.
fn way_to(face: &ShellFaceMesh, side: usize) -> f64 {
    let side = [SurfacePosition::Top, SurfacePosition::Bottom][side];
    face.position.middle_offset(face.thickness) - side.middle_offset(face.thickness)
}

/// The nodes of an edge in an element.
fn of_edge(k: usize, nodes: usize) -> impl Iterator<Item = usize> {
    let [a, b] = TRI_EDGES[k];
    [a, b].into_iter().chain((nodes == 6).then_some(3 + k))
}

/// An element at an edge, seen along it.
#[derive(Clone)]
struct Beside {
    element: usize,
    edge: usize,
    /// Into the element, and its normal; both square to the edge.
    inwards: Point,
    normal: Point,
    /// Its place in the list of guests, if it is of another part.
    guest: Option<usize>,
}

impl Beside {
    fn new(shells: &ShellMesh, nodes: &[Point], element: usize, edge: usize) -> Self {
        let (t, normals) = (shells.tris[element], shells.normals_of(element));
        let [a, b] = TRI_EDGES[edge];
        let along = unit(sub(nodes[t[b]], nodes[t[a]])).unwrap_or_default();
        let mean = add_scaled(normals[a], 1.0, normals[b]);
        let inwards = unit(cross(mean, along)).unwrap_or_default();
        Self {
            element,
            edge,
            inwards,
            normal: cross(along, inwards),
            guest: None,
        }
    }

    /// The sheet that comes first when going round the edge from this one on the side `side`, and its side that
    /// looks here.
    fn next(&self, side: usize, all: &[Self]) -> Option<(usize, usize)> {
        let up = self.normal.map(|c| if side == 0 { c } else { -c });
        let angle = |o: &Self| {
            let a = dot(o.inwards, up).atan2(dot(o.inwards, self.inwards));
            if a > 0.0 {
                a
            } else {
                a + std::f64::consts::TAU
            }
        };
        let others = all.iter().enumerate();
        let (j, a) = others
            .filter(|(_, o)| (o.element, o.edge) != (self.element, self.edge))
            .map(|(j, o)| (j, angle(o)))
            .min_by(|a, b| a.1.total_cmp(&b.1))?;
        let back = add_scaled(self.inwards.map(|c| a.sin() * c), -a.cos(), up);
        Some((j, usize::from(dot(all[j].normal, back) < 0.0)))
    }
}

/// An edge of an element, where its nodes are and the normals there.
type Line = ((usize, usize), Vec<Point>, Vec<Point>);

/// The place on a line of two or three nodes (the ends, then the middle) that is nearest to `x`: where it is, 0 to 1,
/// and the place. By Newton's method from the nearest place on the chord.
fn nearest(line: &[Point], x: Point) -> (f64, Point) {
    let chord = sub(line[1], line[0]);
    let mut s = dot(sub(x, line[0]), chord) / dot(chord, chord).max(f64::MIN_POSITIVE);
    let sum =
        |h: &[f64]| (h.iter().zip(line)).fold([0.0; 3], |sum, (h, x)| add_scaled(sum, *h, *x));
    for _ in 0..5 {
        s = s.clamp(0.0, 1.0);
        let (h, dh) = line_shape(s, line.len());
        let way = sum(&dh);
        s += dot(sub(x, sum(&h)), way) / dot(way, way).max(f64::MIN_POSITIVE);
    }
    s = s.clamp(0.0, 1.0);
    (s, sum(&line_shape(s, line.len()).0))
}

/// A box round such a line. One with three nodes stays between its ends and the point that both its tangents there go
/// through (its Bézier points).
fn box_of_line(line: &[Point]) -> (Point, Point) {
    let mut all = line[..2].to_vec();
    if let Some(m) = line.get(2) {
        all.push([0, 1, 2].map(|c| 2.0 * m[c] - 0.5 * (line[0][c] + line[1][c])));
    }
    let lo = [0, 1, 2].map(|c| all.iter().map(|x| x[c]).fold(f64::INFINITY, f64::min));
    let hi = [0, 1, 2].map(|c| all.iter().map(|x| x[c]).fold(f64::NEG_INFINITY, f64::max));
    (lo, hi)
}

/// The nearest place on many edges.
#[derive(Debug, PartialEq)]
struct Near<'l> {
    /// How far it is (mm).
    far: f64,
    /// Where along the edge, 0 to 1.
    along: f64,
    place: Point,
    edge: (usize, usize),
    /// At the nodes of the edge.
    normals: &'l [Point],
}

/// Many edges, to look for the nearest one.
struct Lines<'l> {
    list: &'l [Line],
    grid: Grid,
}

impl<'l> Lines<'l> {
    fn new(list: &'l [Line], far: f64) -> Self {
        let boxes: Vec<(Point, Point)> = list.iter().map(|o| box_of_line(&o.1)).collect();
        let grid = Grid::new(&boxes, far);
        Self { list, grid }
    }

    /// The nearest one to `x`, if not farther away than `reach`; the first of several that are as near.
    fn nearest(&self, x: Point, reach: f64) -> Option<Near<'l>> {
        let near = (self.grid).near((x.map(|v| v - reach), x.map(|v| v + reach)));
        let all = near.into_iter().map(|i| {
            let (edge, line, normals) = &self.list[i];
            let (along, place) = nearest(line, x);
            Near {
                far: norm(sub(place, x)),
                along,
                place,
                edge: *edge,
                normals,
            }
        });
        (all.min_by(|a, b| a.far.total_cmp(&b.far))).filter(|x| x.far <= reach)
    }
}

/// The edges of other parts beside those that joints hold, by the corners of the edge in the mesh. `flat`: whether the
/// sheet of an element is flat. Not where both are, and in line.
fn guests(
    shells: &ShellMesh,
    nodes: &[Point],
    meets: &[Meet],
    flat: impl Fn(usize) -> bool,
) -> BTreeMap<[usize; 2], Vec<Guest>> {
    let mut out: BTreeMap<[usize; 2], Vec<Guest>> = BTreeMap::new();
    for meet in meets {
        for side in 0..2 {
            let others: Vec<Line> = (meet.edges[1 - side].iter())
                .map(|&(e, k)| {
                    let (ids, normals) = (shells.nodes_of(e), shells.normals_of(e));
                    let at: Vec<usize> = of_edge(k, ids.len()).collect();
                    (
                        (e, k),
                        at.iter().map(|i| nodes[ids[*i]]).collect(),
                        at.iter().map(|i| normals[*i]).collect(),
                    )
                })
                .collect();
            let others = Lines::new(&others, meet.far);
            let find = |x: Point, reach: f64| others.nearest(x, reach);
            for &(e, k) in &meet.edges[side] {
                let t = shells.tris[e];
                let [a, b] = TRI_EDGES[k].map(|i| t[i]);
                let (x, y) = (nodes[a], nodes[b]);
                let middle = std::array::from_fn(|c| 0.5 * (x[c] + y[c]));
                let length = norm(sub(x, y));
                let Some(near) = find(middle, meet.far + 0.05 * length) else {
                    continue;
                };
                let (far, (other, edge)) = (near.far, near.edge);
                let beside = Beside::new(shells, nodes, other, edge);
                let own = shells.normals[e][0];
                if flat(e) && flat(other) && norm(cross(own, beside.normal)) < SAME {
                    continue;
                }
                let list = out.entry([a.min(b), a.max(b)]).or_default();
                if list.iter().any(|g| g.beside.element == other) {
                    continue;
                }
                let ids = shells.nodes_of(e);
                let at = of_edge(k, ids.len()).filter_map(|i| {
                    // That place is not farther from here than the one found from the middle, but for a bent edge.
                    let Near {
                        along,
                        place,
                        normals,
                        ..
                    } = find(nodes[ids[i]], far + 2.0 * length)?;
                    let (h, _) = line_shape(along, normals.len());
                    let sum = (h.iter().zip(normals))
                        .fold([0.0; 3], |sum, (h, n)| add_scaled(sum, *h, *n));
                    Some((ids[i], place, unit(sum)?))
                });
                list.push(Guest {
                    beside,
                    at: at.collect(),
                });
            }
        }
    }
    out
}

impl Sides {
    fn new(shells: &ShellMesh, nodes: &[Point], meets: &[Meet]) -> Self {
        let count = shells.tris.len();
        // For every element the group of connected sheets that it is in.
        let mut joined = Groups::new(nodes.len());
        for [a, b, c] in &shells.tris {
            joined.join(*a, *b);
            joined.join(*a, *c);
        }
        let piece: Vec<usize> = shells.tris.iter().map(|t| joined.root(t[0])).collect();
        let mut first: HashMap<usize, Point> = HashMap::new();
        let mut bent: BTreeSet<usize> = BTreeSet::new();
        for (e, piece) in piece.iter().enumerate() {
            for n in shells.normals_of(e) {
                let own = *first.entry(*piece).or_insert(n);
                if norm(cross(own, n)) > SAME {
                    bent.insert(*piece);
                }
            }
        }
        let guests = guests(shells, nodes, meets, |e| !bent.contains(&piece[e]));
        for all in guests.values().flatten() {
            bent.insert(piece[all.beside.element]);
        }
        let flat: Vec<bool> = piece.iter().map(|p| !bent.contains(p)).collect();
        let mut out = Self {
            flat,
            ends: HashMap::new(),
        };
        if bent.is_empty() {
            return out;
        }

        let mut edges: BTreeMap<[usize; 2], Vec<Beside>> = BTreeMap::new();
        for (e, t) in shells
            .tris
            .iter()
            .enumerate()
            .filter(|(e, _)| !out.flat[*e])
        {
            for (k, [a, b]) in TRI_EDGES.into_iter().enumerate() {
                let key = [t[a].min(t[b]), t[a].max(t[b])];
                (edges.entry(key).or_default()).push(Beside::new(shells, nodes, e, k));
            }
        }
        let mut others: Vec<&Guest> = Vec::new();
        for (key, list) in &guests {
            for g in list {
                let guest = Some(others.len());
                others.push(g);
                let own = edges.entry(*key).or_default();
                own.push(Beside {
                    guest,
                    ..g.beside.clone()
                });
            }
        }
        // Every node of every element has a place on both sides. Those that enclose the same space belong
        // together.
        let place = |e: usize, i: usize, side: usize| (6 * e + i) * 2 + side;
        let mut spaces = Groups::new(12 * count);
        let at = |e: usize, i: usize, side: usize| {
            let by = shells.face_of(e).map_or(0.0, |f| way_to(f, side));
            (shells.normals_of(e)[i], by)
        };
        let mut open: Vec<SideEdge> = Vec::new();
        // Planes of sheets of other parts, by place.
        let mut planes: Vec<(usize, (Point, f64))> = Vec::new();
        for all in edges.values().filter(|all| all.len() > 1) {
            for own in all.iter().filter(|b| b.guest.is_none()) {
                let ids = shells.nodes_of(own.element);
                for side in 0..2 {
                    let Some((j, there)) = own.next(side, all) else {
                        continue;
                    };
                    let other = all[j].element;
                    let theirs = shells.nodes_of(other);
                    let mut apart = false;
                    if let Some(g) = all[j].guest {
                        let by = shells.face_of(other).map_or(0.0, |f| way_to(f, there));
                        for i in of_edge(own.edge, ids.len()) {
                            let Some((_, y, m)) = others[g].at.iter().find(|x| x.0 == ids[i])
                            else {
                                continue;
                            };
                            let (x, (n, d)) = (nodes[ids[i]], at(own.element, i, side));
                            let gap = norm(sub(add_scaled(x, d, n), add_scaled(*y, by, *m)));
                            apart |= gap > SAME * d.abs().max(by.abs());
                            let plane = (*m, by + dot(*m, sub(*y, x)));
                            planes.push((place(own.element, i, side), plane));
                        }
                        if apart {
                            open.push((own.element, own.edge, side));
                        }
                        continue;
                    }
                    for i in of_edge(own.edge, ids.len()) {
                        let Some(o) = theirs.iter().position(|n| *n == ids[i]) else {
                            continue;
                        };
                        spaces.join(place(own.element, i, side), place(other, o, there));
                        let ((n, d), (m, c)) = (at(own.element, i, side), at(other, o, there));
                        let gap = norm(sub(n.map(|x| d * x), m.map(|x| c * x)));
                        apart |= gap > SAME * d.abs().max(c.abs());
                    }
                    if apart {
                        open.push((own.element, own.edge, side));
                    }
                }
            }
        }
        let mut wanted: BTreeMap<usize, Vec<(Point, f64)>> = BTreeMap::new();
        for (e, k, side) in &open {
            for i in of_edge(*k, shells.nodes_of(*e).len()) {
                wanted.entry(spaces.root(place(*e, i, *side))).or_default();
            }
        }
        for e in (0..count).filter(|e| !out.flat[*e]) {
            for i in 0..shells.nodes_of(e).len() {
                for side in 0..2 {
                    let Some(list) = wanted.get_mut(&spaces.root(place(e, i, side))) else {
                        continue;
                    };
                    let (n, d) = at(e, i, side);
                    let same = |(m, c): &(Point, f64)| {
                        norm(sub(*m, n)) < SAME && (c - d).abs() <= SAME * d.abs()
                    };
                    if !list.iter().any(same) {
                        list.push((n, d));
                    }
                }
            }
        }
        for (at, plane) in planes {
            if let Some(list) = wanted.get_mut(&spaces.root(at)) {
                list.push(plane);
            }
        }
        for (e, k, side) in open {
            let ids = shells.nodes_of(e);
            let line = of_edge(k, ids.len())
                .map(|i| {
                    let sheets = wanted.get(&spaces.root(place(e, i, side)));
                    let sheets = sheets.map_or(&[][..], Vec::as_slice);
                    middle_point(nodes[ids[i]], sheets, NEARLY_FLAT)
                })
                .collect();
            out.ends.insert((e, k, side), line);
        }
        out
    }
}

/// The value on the real side for one on the drawn surface, both along the normal: see "Equations".
pub(super) fn on_real_side(drawn: f64, real: Result<f64, SolveError>) -> f64 {
    match real {
        Ok(v) if v.is_finite() && v * drawn >= 0.0 => v,
        Ok(v) if v.is_finite() => 0.0,
        _ => drawn,
    }
}

/// The force per area (MPa, global axes) at a point, for the unit normal there.
pub(super) type Traction<'t> = &'t dyn Fn(Point, Point) -> Result<Point, SolveError>;

impl Thin<'_> {
    fn sides(&self) -> &Sides {
        self.sides
            .get_or_init(|| Sides::new(&self.mesh.shells, &self.mesh.nodes, &self.meets))
    }

    /// Whether the sheet of an element is flat, so that both of its sides have the drawn area.
    pub(super) fn is_flat(&self, e: usize) -> bool {
        self.sides().flat.get(e).copied().unwrap_or(true)
    }

    /// From a drawn point to the real side of element `e` that a load along the normal pushes on: at the top
    /// when it is below zero.
    pub(super) fn to_pushed_side(&self, e: usize, x: Point, normal: Point, along: f64) -> Point {
        let face = self.mesh.shells.face_of(e);
        add_scaled(
            x,
            face.map_or(0.0, |f| way_to(f, usize::from(along > 0.0))),
            normal,
        )
    }

    /// Adds a force per area to `f`, on the real side of element `e`. `shell`: the element below its CAD
    /// face, `drawn`: the side of it that this face is. `way`: the direction of the force if it has its own.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn real_side_load(
        &self,
        e: usize,
        shell: &Shell,
        drawn: Side,
        rule: &[([f64; 3], f64)],
        way: Option<Point>,
        force: Traction,
        f: &mut [f64],
    ) -> Result<Areas, SolveError> {
        let (own, mut areas) = shell.pushed_load(drawn, rule, way, force, on_real_side)?;
        let shells = &self.mesh.shells;
        let ids = shells.nodes_of(e);
        self.put(f, &ids, &own);
        let normals = shells.normals_of(e);
        for k in 0..TRI_EDGES.len() {
            for side in 0..2 {
                let Some(line) = self.sides().ends.get(&(e, k, side)) else {
                    continue;
                };
                let nodes: Vec<usize> = of_edge(k, ids.len()).collect();
                let on = |side: Side| {
                    let all = shell.nodes_on(side);
                    nodes.iter().map(|i| all[*i]).collect::<Vec<Point>>()
                };
                let (drawn, end) = (on(drawn), on([Side::Top, Side::Bottom][side]));
                let normals: Vec<Point> = nodes.iter().map(|i| normals[*i]).collect();
                for (s, w) in ALONG {
                    let (h, dh) = line_shape(s, nodes.len());
                    let sum = |h: &[f64], x: &[Point]| {
                        (h.iter().zip(x)).fold([0.0; 3], |sum, (h, x)| add_scaled(sum, *h, *x))
                    };
                    let normal = unit(sum(&h, &normals)).unwrap_or_default();
                    let along = |x: Point| force(x, normal).map(|t| dot(t, normal));
                    let finite = |x: Point| along(x).ok().filter(|v| v.is_finite());
                    // An equation may have no value just on an edge, as in `push`.
                    let value = finite(sum(&h, &drawn))
                        .or_else(|| finite(self.middle_of_corners(e)))
                        .unwrap_or(0.0);
                    if value == 0.0 || usize::from(value > 0.0) != side {
                        continue;
                    }
                    let (a, p) = (sum(&h, &end), sum(&h, line));
                    let (da, dp) = (sum(&dh, &end), sum(&dh, line));
                    for t in ACROSS {
                        let x = add_scaled(a, t, sub(p, a));
                        let by_s = add_scaled(da, t, sub(dp, da));
                        let area = cross(sub(p, a), by_s).map(|c| 0.5 * w * c);
                        let (real, square) = (on_real_side(value, along(x)), dot(area, normal));
                        let push = match way {
                            Some(d) => d.map(|c| real * dot(d, normal).signum() * square * c),
                            None => area.map(|c| real * c),
                        };
                        areas[side][1] += value.abs() * square;
                        // The force acts at x, not at the edge: with the moment of the way there.
                        let turn = cross(sub(x, a), push);
                        for (i, (h, at)) in h.iter().zip(&end).enumerate() {
                            let node = ids[nodes[i]];
                            self.put_force(f, node, *at, push.map(|c| h * c));
                            let m = turn.map(|c| h * c);
                            self.put(f, &[node], &[0.0, 0.0, 0.0, m[0], m[1], m[2]]);
                        }
                    }
                }
            }
        }
        Ok(areas)
    }

    /// Where a sheet stands on a face with a pressure, which counts below its end too although nothing can push there:
    /// a note where that is more than 1 % of the load of the part.
    pub(super) fn covered(&self, part: &ShellPart) -> Vec<CoveredLoad> {
        let (shells, nodes) = (&self.mesh.shells, &self.mesh.nodes);
        let mut load: BTreeMap<usize, [f64; 2]> = BTreeMap::new();
        for p in (self.pushes.iter()).filter(|p| part.elements.contains(&p.element)) {
            let to = load.entry(p.element).or_default();
            (0..2).for_each(|side| {
                to[side] += p.at[..3].iter().map(|v| v[side].abs()).sum::<f64>() / 3.0;
            });
        }
        let area = |e: usize| {
            let [a, b, c] = shells.tris[e].map(|n| nodes[n]);
            0.5 * norm(cross(sub(b, a), sub(c, a)))
        };
        let all: f64 = load.iter().map(|(e, v)| (v[0] + v[1]) * area(*e)).sum();
        let mut out = Vec::new();
        for s in &self.stands {
            let below: Vec<(usize, Point)> = (s.on.iter())
                .filter(|e| load.contains_key(e))
                .map(|e| (*e, self.middle_of_corners(*e)))
                .collect();
            let mut covered = 0.0;
            for (e, k) in &s.edges {
                let [a, b] = TRI_EDGES[*k].map(|i| nodes[shells.tris[*e][i]]);
                let middle: Point = std::array::from_fn(|c| 0.5 * (a[c] + b[c]));
                let far = |x: &Point| norm(sub(*x, middle));
                let near = (below.iter()).min_by(|x, y| far(&x.1).total_cmp(&far(&y.1)));
                let (Some((on, x)), Some(face)) = (near, shells.face_of(*e)) else {
                    continue;
                };
                // Not beside the loaded face.
                if far(x) > area(*on).sqrt() * 2.0 + face.thickness {
                    continue;
                }
                let inwards = Beside::new(shells, nodes, *e, *k).inwards;
                let side = usize::from(dot(inwards, shells.normals[*on][0]) < 0.0);
                covered += load[on][side] * face.thickness * norm(sub(b, a));
            }
            if covered > TOLD * all {
                let share = covered / all;
                let text = format!(
                    "Part '{}': the pressure on it also counts below the edge of the sheet that stands on it \
                     (joint '{}'). That is about {:.0} % of its load. Split the face there and leave that strip out if it \
                     matters.",
                    part.name,
                    s.joint,
                    100.0 * share
                );
                out.push(CoveredLoad {
                    part: part.id,
                    share,
                    text,
                });
            }
        }
        out
    }

    /// The middle of the corners of an element on the drawn surface.
    pub(super) fn middle_of_corners(&self, e: usize) -> Point {
        let corners = self.mesh.shells.tris[e].map(|n| self.mesh.nodes[n]);
        std::array::from_fn(|k| corners.iter().map(|x| x[k]).sum::<f64>() / 3.0)
    }

    /// Where the load of a pressure on a part differs from that on the drawn surface: which side it
    /// acts on, and by how much its area differs. One entry for less and one for more area, and the same for
    /// forces per area with a direction.
    pub(super) fn pushed_sides(&self, part: &ShellPart) -> Vec<PushedSide> {
        // By kind, face and side. A force with a direction is one sum over both sides.
        let mut sums: BTreeMap<(bool, usize, usize), [f64; 2]> = BTreeMap::new();
        let faces = &self.mesh.shells.faces;
        for p in (self.pushes.iter()).filter(|p| part.elements.contains(&p.element)) {
            let face = faces.partition_point(|f| f.elements.end <= p.element);
            for (side, own) in p.areas.iter().enumerate() {
                let side = if p.directed { 0 } else { side };
                let to = sums.entry((p.directed, face, side)).or_default();
                (0..2).for_each(|k| to[k] += own[k]);
            }
        }
        let mut out = Vec::new();
        for directed in [false, true] {
            let own = || sums.iter().filter(|x| x.0.0 == directed).map(|x| *x.1);
            let all: f64 = own().map(|s| s[0]).sum();
            for more in [false, true] {
                let [drawn, real] = own()
                    .filter(|[drawn, real]| {
                        (real - drawn).abs() > TOLD * drawn && (real > drawn) == more
                    })
                    .fold([0.0; 2], |a, b| [a[0] + b[0], a[1] + b[1]]);
                if (real - drawn).abs() <= TOLD * all {
                    continue;
                }
                let share = real / drawn - 1.0;
                let (side, much) = [("inside", "less"), ("outside", "more")][usize::from(more)];
                let percent = format!("{:.0} % {much}", 100.0 * share.abs());
                let text = if directed {
                    format!(
                        "Part '{}': where a force per area pushes on the sheet, it acts on the {side} of the \
                         real sheet, with its thickness. So the load is {percent} than the force per area times the \
                         drawn area.",
                        part.name
                    )
                } else {
                    format!(
                        "Part '{}': a pressure acts on the {side} of the real sheet, with its thickness. That \
                         has {percent} area than the drawn surface, so the load is {percent} than the pressure \
                         times the drawn area.",
                        part.name
                    )
                };
                out.push(PushedSide {
                    part: part.id,
                    share,
                    text,
                });
            }
        }
        out
    }
}

/// The shape functions of a line with two or three nodes (the ends, then the middle) and their derivatives, at
/// `s` from 0 to 1.
fn line_shape(s: f64, nodes: usize) -> (Vec<f64>, Vec<f64>) {
    if nodes == 2 {
        return (vec![1.0 - s, s], vec![-1.0, 1.0]);
    }
    (
        vec![
            (1.0 - s) * (1.0 - 2.0 * s),
            s * (2.0 * s - 1.0),
            4.0 * s * (1.0 - s),
        ],
        vec![4.0 * s - 3.0, 4.0 * s - 1.0, 4.0 - 8.0 * s],
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The grid finds the same edge as a look at all of them, to the last bit, also where several are as near.
    #[test]
    fn the_nearest_edge_by_the_grid() {
        // Edges of a ring, bent, and of a straight line; neighbours share their ends.
        let mut list: Vec<Line> = Vec::new();
        for i in 0..300 {
            let at = |t: f64| {
                let a = (i as f64 + t) * 0.02;
                if i < 200 {
                    [50.0 * a.cos(), 50.0 * a.sin(), 3.0 * a]
                } else {
                    [a, 7.0, 1.0]
                }
            };
            let line = if i % 3 == 0 {
                vec![at(0.0), at(1.0)]
            } else {
                vec![at(0.0), at(1.0), at(0.5)]
            };
            let normals = vec![[0.0, 0.0, 1.0]; line.len()];
            list.push(((i, i % 3), line, normals));
        }
        let lines = Lines::new(&list, 0.5);
        let mut found = 0;
        for i in 0..2000 {
            // Places near the edges, and just on their ends.
            let own = &list[(i * 7) % 300].1;
            let by = if i % 4 == 0 {
                0.0
            } else {
                0.01 * (i % 97) as f64
            };
            let x = [own[0][0] + by, own[0][1] - 0.7 * by, own[0][2] + 0.4 * by];
            let reach = 0.3 + 0.001 * i as f64;
            let all = list.iter().map(|(id, line, _)| {
                let (s, place) = nearest(line, x);
                (norm(sub(place, x)), s, place, *id)
            });
            let want = all
                .min_by(|a, b| a.0.total_cmp(&b.0))
                .filter(|x| x.0 <= reach);
            let got = lines
                .nearest(x, reach)
                .map(|g| (g.far, g.along, g.place, g.edge));
            assert_eq!(got, want);
            found += usize::from(got.is_some());
        }
        assert!(found > 1000 && found < 2000, "{found}");
    }
}

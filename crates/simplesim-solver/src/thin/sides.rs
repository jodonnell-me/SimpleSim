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
//! # What stays as it is drawn
//! * A flat sheet: a group of connected sheets whose normals are all the same way. Both sides have the drawn
//!   area, and the results are the same to the last bit as without this.
//! * The part along the sheet of a force per area with a direction, as nothing says on which side it is.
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
use simplesim_core::run::{Point, ShellFaceMesh, ShellMesh};
use simplesim_core::shell::SurfacePosition;
use simplesim_core::thin_results::PushedSide;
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
struct Beside {
    element: usize,
    edge: usize,
    /// Into the element, and its normal; both square to the edge.
    inwards: Point,
    normal: Point,
}

impl Beside {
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

impl Sides {
    fn new(shells: &ShellMesh, nodes: &[Point]) -> Self {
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
            let normals = shells.normals_of(e);
            for (k, [a, b]) in TRI_EDGES.into_iter().enumerate() {
                let along = unit(sub(nodes[t[b]], nodes[t[a]])).unwrap_or_default();
                let mean = add_scaled(normals[a], 1.0, normals[b]);
                let inwards = unit(cross(mean, along)).unwrap_or_default();
                let key = [t[a].min(t[b]), t[a].max(t[b])];
                edges.entry(key).or_default().push(Beside {
                    element: e,
                    edge: k,
                    inwards,
                    normal: cross(along, inwards),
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
        for all in edges.values().filter(|all| all.len() > 1) {
            for own in all {
                let ids = shells.nodes_of(own.element);
                for side in 0..2 {
                    let Some((j, there)) = own.next(side, all) else {
                        continue;
                    };
                    let other = all[j].element;
                    let theirs = shells.nodes_of(other);
                    let mut apart = false;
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
            .get_or_init(|| Sides::new(&self.mesh.shells, &self.mesh.nodes))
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
    /// face, `drawn`: the side of it that this face is.
    pub(super) fn real_side_load(
        &self,
        e: usize,
        shell: &Shell,
        drawn: Side,
        rule: &[([f64; 3], f64)],
        force: Traction,
        f: &mut [f64],
    ) -> Result<Areas, SolveError> {
        let (own, mut areas) = shell.pushed_load(drawn, rule, force, on_real_side)?;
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
                        let push = area.map(|c| on_real_side(value, along(x)) * c);
                        areas[side][1] += value.abs() * dot(area, normal);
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

    /// The middle of the corners of an element on the drawn surface.
    pub(super) fn middle_of_corners(&self, e: usize) -> Point {
        let corners = self.mesh.shells.tris[e].map(|n| self.mesh.nodes[n]);
        std::array::from_fn(|k| corners.iter().map(|x| x[k]).sum::<f64>() / 3.0)
    }

    /// Where the load of a pressure on a part differs from that on the drawn surface: which side it
    /// acts on, and by how much its area differs. One entry for less and one for more area.
    pub(super) fn pushed_sides(&self, part: &ShellPart) -> Vec<PushedSide> {
        // By face and side.
        let mut sums: BTreeMap<(usize, usize), [f64; 2]> = BTreeMap::new();
        let faces = &self.mesh.shells.faces;
        for p in self
            .pushes
            .iter()
            .filter(|p| part.elements.contains(&p.element))
        {
            let face = faces.partition_point(|f| f.elements.end <= p.element);
            for (side, own) in p.areas.iter().enumerate() {
                let to = sums.entry((face, side)).or_default();
                (0..2).for_each(|k| to[k] += own[k]);
            }
        }
        let all: f64 = sums.values().map(|s| s[0]).sum();
        let mut found = [[0.0; 2]; 2];
        for [drawn, real] in sums.into_values() {
            if (real - drawn).abs() > TOLD * drawn {
                let to = &mut found[usize::from(real > drawn)];
                *to = [to[0] + drawn, to[1] + real];
            }
        }
        (found.into_iter().enumerate())
            .filter(|(_, [drawn, real])| (real - drawn).abs() > TOLD * all)
            .map(|(k, [drawn, real])| {
                let share = real / drawn - 1.0;
                let (side, much) = [("inside", "less"), ("outside", "more")][k];
                let percent = 100.0 * share.abs();
                PushedSide {
                    part: part.id,
                    share,
                    text: format!(
                        "Part '{}': a pressure acts on the {side} of the real sheet, with its thickness. That \
                         has {percent:.0} % {much} area than the drawn surface, so the load is {percent:.0} % \
                         {much} than the pressure times the drawn area.",
                        part.name,
                    ),
                }
            })
            .collect()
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

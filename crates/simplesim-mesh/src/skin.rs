//! The skin of a solid as triangles, for sending very many lines through it quickly (0.9.6,
//! issue #363).
//!
//! The CAD kernel takes about 0.1 ms to say where a line meets one face, so a few thousand
//! lines through a part with hundreds of faces take minutes. Here the faces are divided into
//! triangles once, and a tree of boxes finds the triangles near a line in microseconds. Flat
//! faces are exact this way. On curved ones a triangle is a little off
//! ([`Triangle::slack`]), and whoever needs the exact place asks the kernel about that one face.

use std::collections::BTreeMap;

use crate::MeshError;
use crate::fit::{V, add, cross, dot, norm, scale, sub, unit};
use crate::session::Session;
use crate::sheet::normals_at;
use crate::sides::consistent;

/// Triangles of a drawing that are enough for any part.
pub(crate) const DRAWING: f64 = 400_000.0;
/// Triangles of a skin that are enough: places are worked out exactly afterwards.
const SKIN: f64 = 60_000.0;
/// Triangles in a box of the tree that is not divided further.
const LEAF: usize = 4;

pub(crate) struct Triangle {
    pub corners: [V; 3],
    /// Outward unit normal.
    pub normal: V,
    /// The Gmsh surface.
    pub face: i32,
    /// The most that the CAD face is away from the triangle (mm); 0 for a flat one.
    pub slack: f64,
    /// How much the face bulges out of the solid here: 1/radius, else 0.
    pub bulge: f64,
}

/// Where a line meets the skin.
#[derive(Clone, Copy)]
pub(crate) struct Hit {
    /// Distance along the line (mm).
    pub at: f64,
    pub triangle: usize,
    /// The line comes out of the solid.
    pub out: bool,
}

struct Node {
    lo: V,
    hi: V,
    /// A leaf: its triangles in `order`. Else its two children are `first` and `last`.
    leaf: bool,
    first: usize,
    last: usize,
}

pub(crate) struct Skin {
    pub triangles: Vec<Triangle>,
    /// The pieces of the border of each face.
    pub borders: BTreeMap<i32, Vec<[V; 2]>>,
    /// The largest slack.
    pub slack: f64,
    order: Vec<usize>,
    nodes: Vec<Node>,
}

/// Makes the lines on the edges, after the element sizes were set, and raises the smallest size
/// when they would lead to millions of triangles: a small rounding along the edges of a large
/// plate asks for tiny ones everywhere. Nothing changes otherwise.
pub(crate) fn limit_triangles(
    s: &mut Session,
    mut least: f64,
    largest: f64,
    enough: f64,
) -> Result<(), MeshError> {
    let faces = s.entities(2)?;
    let mut shapes = Vec::with_capacity(faces.len());
    let mut lengths: BTreeMap<i32, f64> = BTreeMap::new();
    for (_, f) in faces {
        let mut border = Vec::new();
        for (_, c) in s.boundary(2, f, false)? {
            let c = c.abs();
            if let std::collections::btree_map::Entry::Vacant(e) = lengths.entry(c) {
                e.insert(s.occ_mass(1, c)?);
            }
            border.push(c);
        }
        shapes.push((s.occ_mass(2, f)?, border));
    }
    for _ in 0..6 {
        s.generate(1, &mut Vec::new())?;
        let mut pieces: BTreeMap<i32, usize> = BTreeMap::new();
        for c in lengths.keys() {
            pieces.insert(*c, s.element_nodes(1, *c)?.len() / 2);
        }
        // The size inside a face follows that along its border.
        let all: f64 = (shapes.iter())
            .map(|(area, border)| {
                let length: f64 = border.iter().filter_map(|c| lengths.get(c)).sum();
                let count: usize = border.iter().filter_map(|c| pieces.get(c)).sum();
                let h = length / count.max(1) as f64;
                // An equilateral triangle with side h has the area √3/4 h².
                if h > 0.0 { area / (0.433 * h * h) } else { 0.0 }
            })
            .sum();
        if all <= enough || least >= largest {
            break;
        }
        least = (least * (all / enough).sqrt().max(1.5)).min(largest);
        s.set_number("Mesh.MeshSizeMin", least)?;
    }
    Ok(())
}

impl Skin {
    /// The skin of the solid `volume` with these faces.
    pub(crate) fn of(
        s: &mut Session,
        volume: i32,
        faces: &[i32],
        diagonal: f64,
    ) -> Result<Self, MeshError> {
        let size = diagonal / 30.0;
        let least = size / 60.0;
        s.set_number("Mesh.MeshSizeMax", size)?;
        s.set_number("Mesh.MeshSizeMin", least)?;
        s.set_number("Mesh.MeshSizeFactor", 1.0)?;
        s.set_number("Mesh.MeshSizeFromCurvature", 24.0)?;
        s.set_number("Mesh.MeshSizeExtendFromBoundary", 1.0)?;
        s.set_number("Mesh.ElementOrder", 1.0)?;
        limit_triangles(s, least, size, SKIN)?;
        s.generate(2, &mut Vec::new())?;
        let (tags, coords) = s.nodes()?;
        let xyz: BTreeMap<usize, V> = tags.into_iter().zip(coords).collect();
        let at = |n: usize| xyz.get(&n).copied().unwrap_or_default();
        let mut all: Vec<Vec<[usize; 3]>> = Vec::with_capacity(faces.len());
        for f in faces {
            all.push(s.element_nodes(2, *f)?.as_chunks::<3>().0.to_vec());
        }
        let turn = outside(s, volume, faces, &all, at, diagonal)?;

        let mut triangles = Vec::new();
        let mut borders = BTreeMap::new();
        for ((face, tris), turn) in faces.iter().zip(&mut all).zip(turn) {
            let mut once: BTreeMap<(usize, usize), usize> = BTreeMap::new();
            for t in tris.iter_mut() {
                if turn {
                    t.swap(1, 2);
                }
                for k in 0..3 {
                    let (a, b) = (t[k], t[(k + 1) % 3]);
                    *once.entry((a.min(b), a.max(b))).or_default() += 1;
                }
            }
            let border = once.iter().filter(|(_, n)| **n == 1);
            borders.insert(*face, border.map(|((a, b), _)| [at(*a), at(*b)]).collect());
            let normals = if s.entity_type(2, *face)? == "Plane" {
                BTreeMap::new()
            } else {
                let nodes: std::collections::BTreeSet<usize> =
                    tris.iter().flatten().copied().collect();
                let places: Vec<V> = nodes.iter().map(|n| at(*n)).collect();
                let found = normals_at(s, *face, &places)?;
                (nodes.into_iter().zip(found))
                    .filter_map(|(n, v)| Some((n, v?)))
                    .collect::<BTreeMap<usize, V>>()
            };
            for t in tris.iter() {
                let corners = t.map(at);
                let [a, b, c] = corners;
                let Some(normal) = unit(cross(sub(b, a), sub(c, a))) else {
                    continue;
                };
                let mut slack = 0.0_f64;
                let mut turns = Vec::with_capacity(3);
                for (i, j) in [(0, 1), (1, 2), (2, 0)] {
                    let (Some(m), Some(n)) = (normals.get(&t[i]), normals.get(&t[j])) else {
                        continue;
                    };
                    let along = sub(corners[j], corners[i]);
                    let turned = norm(cross(*m, *n)).atan2(dot(*m, *n));
                    // The rise of an arc over its chord is L angle / 8; twice that, as the
                    // middle of a triangle is farther off than its edges.
                    slack = slack.max(norm(along) * turned / 4.0);
                    let outward = dot(*m, normal).signum();
                    turns.push((along, outward * dot(sub(*n, *m), along)));
                }
                triangles.push(Triangle {
                    corners,
                    normal,
                    face: *face,
                    slack,
                    bulge: largest_bulge(normal, &turns).max(0.0),
                });
            }
        }
        let mut skin = Self {
            slack: triangles.iter().map(|t| t.slack).fold(0.0, f64::max),
            order: (0..triangles.len()).collect(),
            nodes: Vec::new(),
            triangles,
            borders,
        };
        let count = skin.order.len();
        if count == 0 {
            return Err(MeshError::Gmsh("the solid has no surface".into()));
        }
        skin.divide(0, count);
        Ok(skin)
    }

    fn divide(&mut self, first: usize, last: usize) -> usize {
        let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
        for i in &self.order[first..last] {
            for p in self.triangles[*i].corners {
                for k in 0..3 {
                    lo[k] = lo[k].min(p[k]);
                    hi[k] = hi[k].max(p[k]);
                }
            }
        }
        let own = self.nodes.len();
        let leaf = last - first <= LEAF;
        self.nodes.push(Node {
            lo,
            hi,
            leaf,
            first,
            last,
        });
        if !leaf {
            let size = sub(hi, lo);
            let k = (0..3)
                .max_by(|a, b| size[*a].total_cmp(&size[*b]))
                .unwrap_or(0);
            let middle = first.midpoint(last);
            let triangles = &self.triangles;
            let place = |i: &usize| triangles[*i].corners.iter().map(|p| p[k]).sum::<f64>();
            self.order[first..last]
                .select_nth_unstable_by(middle - first, |a, b| place(a).total_cmp(&place(b)));
            let one = self.divide(first, middle);
            let other = self.divide(middle, last);
            self.nodes[own].first = one;
            self.nodes[own].last = other;
        }
        own
    }

    /// Calls `f` with every place between `from` and `to` along a line where it meets the skin,
    /// in no order. `f` gives how far to look from then on.
    pub(crate) fn meet(&self, p: V, way: V, from: f64, mut to: f64, mut f: impl FnMut(Hit) -> f64) {
        let inverse = way.map(|x| 1.0 / x);
        let mut open = vec![0];
        while let Some(i) = open.pop() {
            let node = &self.nodes[i];
            let (mut a, mut b) = (from, to);
            for k in 0..3 {
                if way[k] == 0.0 {
                    if p[k] < node.lo[k] || p[k] > node.hi[k] {
                        b = f64::NEG_INFINITY;
                    }
                    continue;
                }
                let (x, y) = (
                    (node.lo[k] - p[k]) * inverse[k],
                    (node.hi[k] - p[k]) * inverse[k],
                );
                a = a.max(x.min(y));
                b = b.min(x.max(y));
            }
            // A flat box has no width: a little is allowed for round-off.
            if a > b + 1e-12 * (1.0 + a.abs()) {
                continue;
            }
            if !node.leaf {
                open.extend([node.last, node.first]);
                continue;
            }
            for i in &self.order[node.first..node.last] {
                if let Some(hit) = self.hit(p, way, *i)
                    && hit.at >= from
                    && hit.at <= to
                {
                    to = f(hit);
                }
            }
        }
    }

    /// Where a line meets a triangle (T. Möller and B. Trumbore, Fast, minimum storage
    /// ray/triangle intersection, 1997; to be checked).
    fn hit(&self, p: V, way: V, i: usize) -> Option<Hit> {
        let t = &self.triangles[i];
        let [a, b, c] = t.corners;
        let (e, f) = (sub(b, a), sub(c, a));
        let h = cross(way, f);
        let det = dot(e, h);
        if det.abs() < 1e-14 * norm(e) * norm(f) {
            return None;
        }
        let from = sub(p, a);
        let u = dot(from, h) / det;
        let q = cross(from, e);
        let v = dot(way, q) / det;
        // Slightly too large, so that no line slips through between two.
        let tiny = -1e-9;
        (u >= tiny && v >= tiny && u + v <= 1.0 - tiny).then(|| Hit {
            at: dot(f, q) / det,
            triangle: i,
            out: dot(way, t.normal) > 0.0,
        })
    }

    /// The nearest place where a line that starts inside comes out, up to `most`.
    pub(crate) fn way_out(&self, p: V, way: V, most: f64) -> Option<Hit> {
        let mut best: Option<Hit> = None;
        self.meet(p, way, 0.0, most, |h| {
            if h.out && best.is_none_or(|b| h.at < b.at) {
                best = Some(h);
            }
            best.map_or(most, |b| b.at)
        });
        best
    }

    /// The nearest place where a line meets the skin at all, up to `most`.
    pub(crate) fn first(&self, p: V, way: V, most: f64) -> Option<Hit> {
        let mut best: Option<Hit> = None;
        self.meet(p, way, 0.0, most, |h| {
            if best.is_none_or(|b| h.at < b.at) {
                best = Some(h);
            }
            best.map_or(most, |b| b.at)
        });
        best
    }

    /// The distance of a point from the border of a face.
    pub(crate) fn border_distance(&self, face: i32, p: V) -> f64 {
        let pieces = self.borders.get(&face).into_iter().flatten();
        pieces
            .map(|[a, b]| {
                let along = sub(*b, *a);
                let share = (dot(sub(p, *a), along) / dot(along, along)).clamp(0.0, 1.0);
                norm(sub(p, add(*a, scale(along, share))))
            })
            .fold(f64::INFINITY, f64::min)
    }
}

/// The largest curvature (1/mm) of a face over a triangle, positive where it bulges out. Along
/// an edge e of a triangle the normal turns by dn, and dn · e = e · B e with the curvature
/// matrix B. Three edges give its three numbers, and the larger eigenvalue is the answer.
fn largest_bulge(normal: V, turns: &[(V, f64)]) -> f64 {
    let [(e, p), (f, q), (g, r)] = turns else {
        return 0.0;
    };
    let Some(u) = unit(*e) else { return 0.0 };
    let v = cross(normal, u);
    let row = |x: &V| {
        let (a, b) = (dot(*x, u), dot(*x, v));
        [a * a, 2.0 * a * b, b * b]
    };
    let rows = [row(e), row(f), row(g)];
    let det = |m: [[f64; 3]; 3]| dot(m[0], cross(m[1], m[2]));
    let whole = det(rows);
    if whole == 0.0 {
        return 0.0;
    }
    // Cramer's rule.
    let [a, b, c] = std::array::from_fn(|k| {
        let mut m = rows;
        for (row, x) in m.iter_mut().zip([p, q, r]) {
            row[k] = *x;
        }
        det(m) / whole
    });
    (a + c) / 2.0 + ((a - c) / 2.0).hypot(b)
}

/// Which faces to turn over so that all look out of the solid.
fn outside(
    s: &mut Session,
    volume: i32,
    tags: &[i32],
    faces: &[Vec<[usize; 3]>],
    at: impl Fn(usize) -> V,
    diagonal: f64,
) -> Result<Vec<bool>, MeshError> {
    let sides = consistent(faces, &at);
    let mut turn = sides.turn;
    // One question to the kernel for each closed skin: a cavity has its outside inside.
    let mut asked: BTreeMap<usize, bool> = BTreeMap::new();
    for i in 0..faces.len() {
        let skin = if sides.one_sided || sides.unclear {
            i
        } else {
            sides.sheet[i]
        };
        let wrong = match asked.get(&skin) {
            Some(w) => *w,
            None => {
                let facet = |t: &[usize; 3]| {
                    let [a, b, c] = t.map(&at);
                    cross(sub(b, a), sub(c, a))
                };
                let largest = (faces[i].iter())
                    .max_by(|a, b| norm(facet(a)).total_cmp(&norm(facet(b))))
                    .copied();
                let Some(t) = largest else { continue };
                let n = unit(facet(&t)).unwrap_or_default();
                let n = if turn[i] { scale(n, -1.0) } else { n };
                let [a, b, c] = t.map(&at);
                let middle = scale(add(add(a, b), c), 1.0 / 3.0);
                // On the CAD face itself, as a sheet can be thinner than the triangles are off.
                let on = s.closest_on_surface(tags[i], &[middle])?;
                let middle = on.first().copied().unwrap_or(middle);
                let mut found = None;
                // The step must stay inside a thin sheet.
                for step in [1e-5, 1e-6, 1e-4, 1e-3].map(|x| x * diagonal) {
                    let ahead = s.is_inside(volume, add(middle, scale(n, step)))?;
                    let behind = s.is_inside(volume, sub(middle, scale(n, step)))?;
                    if ahead != behind {
                        found = Some(ahead);
                        break;
                    }
                }
                let w = found.ok_or_else(|| {
                    MeshError::Gmsh("the outside of a face could not be found".into())
                })?;
                asked.insert(skin, w);
                w
            }
        };
        turn[i] ^= wrong;
    }
    Ok(turn)
}

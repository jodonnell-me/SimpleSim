//! What of a real side is open, so that a pressure can push on it (0.9.6).
//!
//! A sheet that meets another one covers a band of it. Three bands can be too much for [`super::sides`], which takes
//! the strip between the end of an element and the place where the sides meet off at the edge:
//!
//! * A band that is wider than what is there: a lid that ends less than half the thickness of its wall
//!   beyond the middle of that, a narrow sheet between two thick ones, a face that ends beside a fold. Taken off
//!   as a whole it would leave less than nothing.
//! * Bands that lie on each other, as in a small corner. They would be taken off twice.
//! * The band below the edge of another part that stands on a face. No edge of the mesh is there.
//!
//! So here the bands are cut out of the elements themselves. What is left of an element are convex pieces in its own
//! coordinates (r, s), and the load is that on these pieces, where they are. It cannot be below zero, a place that is
//! covered twice counts once, and what is beyond the edge of the sheet does not count.
//!
//! # The bands
//! * At a fold: from the edge A of the element's side to the line P where the sides meet, if P is inwards.
//! * Below a sheet that stands on this one: between the lines where its two sides meet this one. So a leaning sheet
//!   covers more than its thickness.
//!
//! A band goes on over all elements of the same smooth sheet ([`Units`]), past folds and CAD faces, but
//! not on the other side of the sheet. Bent bands are cut in short straight ones, so that the area is within about
//! [`FINE`] of the band's own.
//!
//! # When
//! Bands of sheets that stand on others always. Those at folds only if it matters: if on any CAD face of the sheet the
//! open area by the strips and by the cut differ by more than [`DIFFER`] of the bands, or if a sheet that stands
//! there covers some of the same place. Else the strips stay, as they close the sides of a tank to the last digits, also
//! round ones. On a sheet that is bent a strip is flat but the cut follows the sheet; that alone is a difference of about
//! (κ w)² for a band of the width w and the curvature κ, which is allowed too.
//!
//! A strip that is added at a fold, where the side is longer than the drawn sheet, is cut by the bands too: a wall up at
//! one edge of a floor and a wall down at the next.

use super::Groups;
use super::shells::NEARLY_FLAT;
use super::sides::{ACROSS, ALONG, Beside, SideEdge, Standing, line_shape, of_edge, way_to};
use crate::coupling::cross;
use crate::element2d::{TRI_EDGES, tri_rule_degree4};
use crate::surface::{add_scaled, dot, norm, sub, unit};
use crate::ties::Grid;
use simplesim_core::patches::Patch;
use simplesim_core::run::{Point, ShellMesh};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

/// The area between a bent band and the straight pieces that it is cut in, as a share of the band.
const FINE: f64 = 2e-5;
/// Both ways to take bands off are the same up to this share of the bands.
const DIFFER: f64 = 2e-4;
/// Most pieces of a band along one edge.
const MOST: f64 = 64.0;
/// Pieces below this area in (r, s) are round-off.
const NOTHING: f64 = 1e-13;

/// A place (r, s) in an element, or in a plane.
type Flat = [f64; 2];

/// What is open of one side of an element, as triangles in (r, s).
#[derive(Debug, Default)]
pub(super) struct Open {
    /// Beside the bands at folds; nothing if none of them is taken off here.
    pub at_folds: Option<Vec<[Flat; 3]>>,
    /// Beside those below sheets that stand here too.
    pub all: Vec<[Flat; 3]>,
    /// Which sheets stand on it, by their place in the list of joints.
    pub below: BTreeSet<usize>,
}

/// What the sheets of a study cover of each other.
#[derive(Debug, Default)]
pub(super) struct Cover {
    /// By element and side (0 the top, 1 the bottom).
    pub on: HashMap<(usize, usize), Open>,
    /// The strips at folds whose bands are cut out of the elements, so they do not count.
    pub gone: HashSet<SideEdge>,
    /// What is open of strips that are added, in triangles.
    pub strips: HashMap<SideEdge, Vec<[Point; 3]>>,
}

/// A band, in triangles.
struct Band {
    pieces: Vec<[Point; 3]>,
    /// The place in the list of joints, if another part stands there.
    stands: Option<usize>,
}

/// An edge of an element as it is on its side, and the line where that meets the next one.
struct Strip {
    edge: SideEdge,
    from: Vec<Point>,
    to: Vec<Point>,
    /// The normal of the element at the edge.
    normal: Point,
    /// Its area, below zero where the side ends before the edge.
    area: f64,
    inwards: bool,
    /// By how much of its area the strip and the cut can differ; see "When".
    differ: f64,
}

/// The sides of the elements of one smooth sheet, also past folds of other sheets on it, belong together.
struct Units(Groups);

impl Units {
    fn new(shells: &ShellMesh, nodes: &[Point]) -> Self {
        let mut edges: BTreeMap<[usize; 2], Vec<(usize, usize)>> = BTreeMap::new();
        for (e, t) in shells.tris.iter().enumerate() {
            for (k, [a, b]) in TRI_EDGES.into_iter().enumerate() {
                let key = [t[a].min(t[b]), t[a].max(t[b])];
                edges.entry(key).or_default().push((e, k));
            }
        }
        let mut out = Groups::new(2 * shells.tris.len());
        // Two normals φ apart have the smaller eigenvalue 1 − |cos φ| and the larger 1 + |cos φ|.
        let level = (1.0 - NEARLY_FLAT) / (1.0 + NEARLY_FLAT);
        for list in edges.values() {
            let all: Vec<Beside> = (list.iter())
                .map(|(e, k)| Beside::new(shells, nodes, *e, *k))
                .collect();
            for (i, a) in all.iter().enumerate() {
                for b in &all[i + 1..] {
                    let same = dot(a.normal, b.normal);
                    if dot(a.inwards, b.inwards) < 0.0 && same.abs() > level {
                        for side in 0..2 {
                            let other = if same > 0.0 { side } else { 1 - side };
                            out.join(2 * a.element + side, 2 * b.element + other);
                        }
                    }
                }
            }
        }
        Self(out)
    }

    fn of(&mut self, element: usize, side: usize) -> usize {
        self.0.root(2 * element + side)
    }
}

/// Twice the area of a triangle, above zero if it turns to the left.
fn turn([a, b, c]: [Flat; 3]) -> f64 {
    (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
}

/// The triangles of a convex polygon.
fn fan(poly: &[Flat]) -> impl Iterator<Item = [Flat; 3]> + '_ {
    (2..poly.len()).map(|i| [poly[0], poly[i - 1], poly[i]])
}

/// The triangles of all.
fn pieces(all: &[Vec<Flat>]) -> Vec<[Flat; 3]> {
    all.iter().flat_map(|p| fan(p)).collect()
}

/// Twice the area of all.
fn size(all: &[Vec<Flat>]) -> f64 {
    all.iter().flat_map(|p| fan(p)).map(turn).sum()
}

/// What is left of convex polygons without a triangle, in convex polygons.
fn minus(all: Vec<Vec<Flat>>, mut less: [Flat; 3]) -> Vec<Vec<Flat>> {
    let size = turn(less);
    if size.is_nan() || size.abs() <= NOTHING {
        return all;
    }
    if size < 0.0 {
        less.reverse();
    }
    // The part of `poly` on one side of the line from a to b: `way` 1 its left, −1 its right.
    let part = |poly: &[Flat], a: Flat, b: Flat, way: f64| -> Vec<Flat> {
        let mut out = Vec::with_capacity(poly.len() + 1);
        for (i, p) in poly.iter().enumerate() {
            let q = poly[(i + 1) % poly.len()];
            let (f, g) = (way * turn([a, b, *p]), way * turn([a, b, q]));
            if f >= 0.0 {
                out.push(*p);
            }
            if (f > 0.0 && g < 0.0) || (f < 0.0 && g > 0.0) {
                let s = f / (f - g);
                out.push([p[0] + s * (q[0] - p[0]), p[1] + s * (q[1] - p[1])]);
            }
        }
        out
    };
    let some = |poly: &[Flat]| fan(poly).map(turn).sum::<f64>() > 2.0 * NOTHING;
    let mut out = Vec::with_capacity(all.len() + 2);
    for poly in all {
        let mut rest = poly.clone();
        let mut beside = Vec::new();
        for k in 0..3 {
            let (a, b) = (less[k], less[(k + 1) % 3]);
            beside.push(part(&rest, a, b, -1.0));
            rest = part(&rest, a, b, 1.0);
        }
        if some(&rest) {
            out.extend(beside.into_iter().filter(|p| some(p)));
        } else {
            // They do not meet: it stays in one piece.
            out.push(poly);
        }
    }
    out
}

/// Where a point is in the coordinates (r, s) of an element, also beside it.
fn place(on: &Patch, x: Point) -> Flat {
    let step = |origin: Point, [a, b]: [Point; 2]| -> Flat {
        let miss = sub(x, origin);
        let (aa, ab, bb) = (dot(a, a), dot(a, b), dot(b, b));
        let det = (aa * bb - ab * ab).max(f64::MIN_POSITIVE);
        let (u, v) = (dot(miss, a), dot(miss, b));
        [(bb * u - ab * v) / det, (aa * v - ab * u) / det]
    };
    let [a, b, c] = [on.at[0], on.at[1], on.at[2]];
    let first = step(a, [sub(b, a), sub(c, a)]);
    let mut rs = first;
    for _ in 0..10 {
        let (at, ways) = on.point(rs);
        let by = step(at, ways);
        rs = [rs[0] + by[0], rs[1] + by[1]];
        // A bent element is not a good ruler far beside itself; the straight one with its corners is.
        if (0..2).any(|k| (rs[k] - first[k]).abs() > 0.3) || !rs.iter().all(|v| v.is_finite()) {
            return first;
        }
        if by[0].abs() + by[1].abs() < 1e-14 {
            break;
        }
    }
    rs
}

/// The area of some pieces of an element (mm²).
fn area_of(on: &Patch, pieces: &[[Flat; 3]]) -> f64 {
    let points = rule_on(pieces, tri_rule_degree4());
    let each = points.iter().map(|(l, w)| {
        let (_, [a, b]) = on.point([l[1], l[2]]);
        w * norm(cross(a, b))
    });
    each.sum()
}

/// A rule for a triangle on pieces of it.
pub(super) fn rule_on(pieces: &[[Flat; 3]], rule: &[([f64; 3], f64)]) -> Vec<([f64; 3], f64)> {
    let mut out = Vec::with_capacity(pieces.len() * rule.len());
    for p in pieces {
        let size = turn(*p).abs();
        for (l, w) in rule {
            let [r, s] = [0, 1].map(|c| (0..3).map(|i| l[i] * p[i][c]).sum::<f64>());
            out.push(([1.0 - r - s, r, s], size * w));
        }
    }
    out
}

/// The place on a line of two or three nodes, at `s` from 0 to 1.
fn on_line(line: &[Point], s: f64) -> Point {
    let (h, _) = line_shape(s, line.len());
    (h.iter().zip(line)).fold([0.0; 3], |sum, (h, x)| add_scaled(sum, *h, *x))
}

/// What is between two lines of two or three nodes each, in triangles.
fn between(a: &[Point], b: &[Point]) -> Vec<[Point; 3]> {
    let bow = |line: &[Point]| match line {
        [p, q, m] => norm(std::array::from_fn(|c| m[c] - 0.5 * (p[c] + q[c]))),
        _ => 0.0,
    };
    let wide = norm(sub(on_line(a, 0.5), on_line(b, 0.5))).max(f64::MIN_POSITIVE);
    let count = (bow(a).max(bow(b)) / (1.5 * FINE * wide)).sqrt().ceil();
    // Not for the rounding of straight ones.
    let straight = bow(a).max(bow(b)) < 1e-9 * wide;
    let count = if straight {
        1.0
    } else {
        count.clamp(1.0, MOST)
    };
    let at = |i: usize| {
        let s = i as f64 / count;
        (on_line(a, s), on_line(b, s))
    };
    (0..count as usize)
        .flat_map(|i| {
            let ((p, q), (r, s)) = (at(i), at(i + 1));
            [[p, r, s], [p, s, q]]
        })
        .collect()
}

/// The box round some points.
fn box_of(points: &[Point], grow: f64) -> (Point, Point) {
    let least = |c: usize| points.iter().map(|x| x[c]).fold(f64::INFINITY, f64::min);
    let most = |c: usize| {
        points
            .iter()
            .map(|x| x[c])
            .fold(f64::NEG_INFINITY, f64::max)
    };
    (
        std::array::from_fn(|c| least(c) - grow),
        std::array::from_fn(|c| most(c) + grow),
    )
}

/// The bands of one unit, to find those near an element.
struct Bands<'b> {
    pieces: Vec<(&'b [Point; 3], Option<usize>)>,
    grid: Grid,
}

impl<'b> Bands<'b> {
    fn new(bands: &'b [Band]) -> Self {
        let pieces: Vec<_> = (bands.iter())
            .flat_map(|b| b.pieces.iter().map(|p| (p, b.stands)))
            .collect();
        let boxes: Vec<_> = pieces.iter().map(|(p, _)| box_of(&p[..], 0.0)).collect();
        let grid = Grid::new(&boxes, 0.0);
        Self { pieces, grid }
    }

    /// Those near some points: first the ones at folds, then the ones below sheets that stand there.
    fn near(&self, points: &[Point]) -> [Vec<(&'b [Point; 3], usize)>; 2] {
        let (lo, hi) = box_of(points, 0.0);
        let grown = box_of(points, 0.1 * norm(sub(hi, lo)));
        let mut out = [Vec::new(), Vec::new()];
        for i in self.grid.near(grown) {
            let (piece, stands) = self.pieces[i];
            out[usize::from(stands.is_some())].push((piece, stands.unwrap_or(0)));
        }
        out
    }
}

/// Takes bands off some polygons; says which ones took something. `flat`: from a point to the plane of the polygons.
fn take_off(
    mut left: Vec<Vec<Flat>>,
    bands: &[(&[Point; 3], usize)],
    flat: impl Fn(Point) -> Flat,
) -> (Vec<Vec<Flat>>, BTreeSet<usize>) {
    let mut own = BTreeSet::new();
    let mut before = size(&left);
    for (band, name) in bands {
        left = minus(left, band.map(&flat));
        let now = size(&left);
        if now < before - 1e-9 {
            own.insert(*name);
        }
        before = now;
    }
    (left, own)
}

/// What is left of a strip beside the bands, or nothing if none is on it.
/// `stands`: only those of sheets that stand there.
fn strip_beside(strip: &Strip, bands: &Bands, stands: bool) -> Option<Vec<[Point; 3]>> {
    let pieces = between(&strip.from, &strip.to);
    let mut out = Vec::new();
    let mut cut = false;
    for piece in pieces {
        let [folds, below] = bands.near(&piece);
        let folds = folds.into_iter().filter(|_| !stands);
        let near: Vec<_> = folds.chain(below).collect();
        let area = cross(sub(piece[1], piece[0]), sub(piece[2], piece[0]));
        let Some(n) = unit(area).filter(|_| !near.is_empty()) else {
            out.push(piece);
            continue;
        };
        let long = norm(sub(piece[1], piece[0])).max(norm(sub(piece[2], piece[0])));
        let u = unit(sub(piece[1], piece[0]))
            .or_else(|| unit(sub(piece[2], piece[0])))
            .unwrap_or_default();
        let v = cross(n, u);
        let flat = |x: Point| [u, v].map(|d| dot(sub(x, piece[0]), d) / long);
        let (left, own) = take_off(vec![piece.map(flat).to_vec()], &near, flat);
        if own.is_empty() {
            out.push(piece);
            continue;
        }
        cut = true;
        let back = |[a, b]: Flat| add_scaled(add_scaled(piece[0], a * long, u), b * long, v);
        out.extend(left.iter().flat_map(|p| fan(p)).map(|t| t.map(back)));
    }
    cut.then_some(out)
}

impl Cover {
    /// `ends`: where the sides end at folds and joints; `standing`: the edges that stand on other sheets.
    pub fn new(
        shells: &ShellMesh,
        nodes: &[Point],
        ends: &HashMap<SideEdge, Vec<Point>>,
        standing: &[Standing],
    ) -> Self {
        let side_of = |e: usize, side: usize| -> Vec<Point> {
            let by = shells.face_of(e).map_or(0.0, |f| way_to(f, side));
            (shells.nodes_of(e).iter().zip(shells.normals_of(e)))
                .map(|(n, v)| add_scaled(nodes[*n], by, v))
                .collect()
        };
        let edge_of = |(e, k, side): SideEdge| -> Vec<Point> {
            let all = side_of(e, side);
            of_edge(k, all.len()).map(|i| all[i]).collect()
        };
        let mut strips: Vec<Strip> = Vec::with_capacity(ends.len());
        for (edge, to) in ends {
            let (e, k, side) = *edge;
            let own = Beside::new(shells, nodes, e, k);
            let from = edge_of(*edge);
            let way = sub(on_line(to, 0.5), on_line(&from, 0.5));
            let all_normals = shells.normals_of(e);
            let normals: Vec<Point> = (of_edge(k, all_normals.len()))
                .map(|i| all_normals[i])
                .collect();
            let mut strip = Strip {
                edge: *edge,
                normal: own.normal,
                area: 0.0,
                // The strip at a fold is in the plane of the side; the step where a thickness changes is square to it and
                // stays, as a pressure pushes on it.
                inwards: dot(way, own.inwards) > dot(way, own.normal).abs().max(1e-9 * norm(way)),
                differ: DIFFER + (curvature(&side_of(e, side), &all_normals) * norm(way)).powi(2),
                from,
                to: to.clone(),
            };
            strip.area = strip_area(&strip, &normals);
            strips.push(strip);
        }
        strips.sort_by_key(|s| s.edge);
        if standing.is_empty() && !strips.iter().any(|s| s.inwards) {
            return Self::default();
        }
        let mut units = Units::new(shells, nodes);
        let mut bands: BTreeMap<usize, Vec<Band>> = BTreeMap::new();
        for s in strips.iter().filter(|s| s.inwards) {
            let unit = units.of(s.edge.0, s.edge.2);
            bands.entry(unit).or_default().push(Band {
                pieces: between(&s.from, &s.to),
                stands: None,
            });
        }
        for s in standing {
            let [a, b] = [0, 1].map(|side| {
                let edge = (s.edge.0, s.edge.1, side);
                ends.get(&edge).cloned().unwrap_or_else(|| edge_of(edge))
            });
            let unit = units.of(s.on, s.side);
            bands.entry(unit).or_default().push(Band {
                pieces: between(&a, &b),
                stands: Some(s.joint),
            });
        }
        let mut members: BTreeMap<usize, Vec<(usize, usize)>> = BTreeMap::new();
        for e in 0..shells.tris.len() {
            for side in 0..2 {
                let unit = units.of(e, side);
                if bands.contains_key(&unit) {
                    members.entry(unit).or_default().push((e, side));
                }
            }
        }
        let mut strips_of: BTreeMap<usize, Vec<&Strip>> = BTreeMap::new();
        for s in &strips {
            let unit = units.of(s.edge.0, s.edge.2);
            strips_of.entry(unit).or_default().push(s);
        }
        let mut out = Self::default();
        for (unit, own) in &bands {
            let near = Bands::new(own);
            // By CAD face: the open area by the strips, by the cut, how far these may differ, and the whole area.
            let mut areas: BTreeMap<usize, [f64; 4]> = BTreeMap::new();
            let face = |e: usize| shells.faces.partition_point(|f| f.elements.end <= e);
            // With the bands at folds, and with only those below sheets that stand here.
            let mut on: [Vec<((usize, usize), Open)>; 2] = [Vec::new(), Vec::new()];
            let mut twice = false;
            for &(e, side) in members.get(unit).into_iter().flatten() {
                let at = side_of(e, side);
                let Some(patch) = Patch::new(&at) else {
                    continue;
                };
                let whole = || vec![vec![[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]]];
                let full = area_of(&patch, &pieces(&whole()));
                let to = areas.entry(face(e)).or_default();
                (to[0], to[1], to[3]) = (to[0] + full, to[1] + full, to[3] + full);
                let [folds, stands] = near.near(&at);
                if folds.is_empty() && stands.is_empty() {
                    continue;
                }
                let flat = |x: Point| place(&patch, x);
                let (left, cut) = take_off(whole(), &folds, flat);
                let at_folds = (!cut.is_empty()).then(|| pieces(&left));
                if let Some(open) = &at_folds {
                    to[1] += area_of(&patch, open) - full;
                }
                let before = size(&left);
                let (left, below) = take_off(left, &stands, flat);
                let (alone, stand) = take_off(whole(), &stands, flat);
                twice |= (1.0 - size(&alone)) - (before - size(&left)) > 1e-9;
                if !stand.is_empty() {
                    let all = pieces(&alone);
                    on[1].push((
                        (e, side),
                        Open {
                            at_folds: None,
                            all,
                            below: stand,
                        },
                    ));
                }
                if at_folds.is_some() || !below.is_empty() {
                    let all = pieces(&left);
                    on[0].push((
                        (e, side),
                        Open {
                            at_folds,
                            all,
                            below,
                        },
                    ));
                }
            }
            let mut added = [Vec::new(), Vec::new()];
            for s in strips_of.get(unit).into_iter().flatten() {
                let to = areas.entry(face(s.edge.0)).or_default();
                to[0] += s.area;
                if s.inwards {
                    to[2] += s.area.abs() * s.differ;
                    continue;
                }
                to[1] += s.area;
                // One that is turned over in a tight corner is made up for by its neighbours.
                if s.area <= 0.0 {
                    continue;
                }
                let square =
                    |[a, b, c]: &[Point; 3]| dot(cross(sub(*b, *a), sub(*c, *a)), s.normal);
                if let Some(open) = strip_beside(s, &near, false) {
                    to[1] += 0.5 * open.iter().map(square).sum::<f64>().abs() - s.area;
                    added[0].push((s.edge, open));
                }
                added[1].extend(strip_beside(s, &near, true).map(|open| (s.edge, open)));
            }
            let differ = areas.values().any(|[strips, cut, allowed, all]| {
                (strips - cut).abs() > allowed + 1e-9 * all || *cut < 0.01 * all && *allowed > 0.0
            });
            let by_cut = differ || twice;
            let [all, alone] = on;
            out.on.extend(if by_cut { all } else { alone });
            let [all, alone] = added;
            out.strips.extend(if by_cut { all } else { alone });
            if by_cut {
                let inwards = strips_of.get(unit).into_iter().flatten();
                out.gone
                    .extend(inwards.filter(|s| s.inwards).map(|s| s.edge));
            }
        }
        out
    }
}

/// The largest curvature between two corners of an element (1/mm).
fn curvature(at: &[Point], normals: &[Point]) -> f64 {
    let between = |[a, b]: [usize; 2]| {
        let far = norm(sub(at[a], at[b])).max(f64::MIN_POSITIVE);
        norm(sub(normals[a], normals[b])) / far
    };
    TRI_EDGES.into_iter().map(between).fold(0.0, f64::max)
}

/// The area of a strip along the normal of its sheet, as [`super::sides`] adds it.
fn strip_area(strip: &Strip, normals: &[Point]) -> f64 {
    let mut out = 0.0;
    for (s, w) in ALONG {
        let (h, dh) = line_shape(s, normals.len());
        let sum = |h: &[f64], x: &[Point]| {
            (h.iter().zip(x)).fold([0.0; 3], |sum, (h, x)| add_scaled(sum, *h, *x))
        };
        let normal = unit(sum(&h, normals)).unwrap_or_default();
        let way = sub(sum(&h, &strip.to), sum(&h, &strip.from));
        let (da, dp) = (sum(&dh, &strip.from), sum(&dh, &strip.to));
        for t in ACROSS {
            let along = add_scaled(da, t, sub(dp, da));
            out += 0.5 * w * dot(cross(way, along), normal);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn size(all: &[Vec<Flat>]) -> f64 {
        0.5 * super::size(all)
    }

    /// What is left of a square without triangles inside it, over its edge, on each other, beside it, and with nothing.
    #[test]
    fn polygons_without_triangles() {
        let square = || vec![vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]]];
        let inside = [[0.2, 0.2], [0.6, 0.2], [0.2, 0.6]];
        let left = minus(square(), inside);
        assert!((size(&left) - 0.92).abs() < 1e-14);
        // The same again takes nothing, whichever way round it is.
        let left = minus(left, [inside[0], inside[2], inside[1]]);
        assert!((size(&left) - 0.92).abs() < 1e-14);
        // Half of this one is on the first: the square from 0.2 to 0.6.
        let left = minus(left, [[0.6, 0.2], [0.6, 0.6], [0.2, 0.6]]);
        assert!((size(&left) - 0.84).abs() < 1e-14);
        let over = minus(square(), [[-1.0, 0.5], [2.0, 0.5], [0.5, 3.5]]);
        assert!((size(&over) - 0.5).abs() < 1e-14);
        let beside = minus(square(), [[1.0, 0.0], [2.0, 0.0], [1.0, 1.0]]);
        assert_eq!(beside, square());
        let line = minus(square(), [[0.0, 0.0], [0.5, 0.5], [1.0, 1.0]]);
        assert_eq!(line, square());
        assert!(minus(square(), [[-3.0, -3.0], [9.0, -3.0], [-3.0, 9.0]]).is_empty());
    }

    /// Places in a bent element, and beside it.
    #[test]
    fn places_in_an_element() {
        let corners = [[0.0; 3], [10.0, 0.0, 0.0], [0.0, 8.0, 0.0]];
        let Some(mut on) = Patch::new(&corners) else {
            panic!("three corners make an element");
        };
        for rs in [[0.2, 0.3], [2.0, -1.5]] {
            let got = place(&on, on.point(rs).0);
            assert!((0..2).all(|k| (got[k] - rs[k]).abs() < 1e-13));
        }
        on.at[4] = [5.2, 4.3, 0.1];
        let got = place(&on, on.point([0.2, 0.3]).0);
        assert!((got[0] - 0.2).abs() < 1e-13 && (got[1] - 0.3).abs() < 1e-13);
    }

    /// A band between two arcs has the area of a piece of a ring.
    #[test]
    fn bent_bands() {
        let arc = |r: f64| [0.0_f64, 0.2, 0.1].map(|a| [r * a.cos(), r * a.sin(), 0.0]);
        let all = between(&arc(100.0), &arc(95.0));
        let area = |[a, b, c]: &[Point; 3]| 0.5 * norm(cross(sub(*b, *a), sub(*c, *a)));
        let got: f64 = all.iter().map(area).sum();
        let want = 0.1 * (100.0_f64.powi(2) - 95.0_f64.powi(2));
        assert!((got / want - 1.0).abs() < 2.0 * FINE, "{got}, {want}");
        assert_eq!(between(&arc(100.0)[..2], &arc(95.0)[..2]).len(), 2);
    }
}

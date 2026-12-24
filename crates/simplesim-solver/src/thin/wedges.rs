//! Gentle folds between two sheets of different thickness, made of the faces of a solid (issue #368).
//!
//! The middles of two sheets of thicknesses t₁ and t₂ that turn by β meet at
//! `(t₂ − t₁)/(4 sin(β/2))` from the picked fold line, along the sheets ([`super::middles`]). At 90° that is a
//! fraction of the thickness, and a sheet can be made shorter or longer by it. At 10° with 6 and 3 mm it
//! is 8.6 mm, and it grows without a limit towards 180° between the legs. There the sheets do not end
//! at a point: the solid is a **wedge** from the thickness of one to that of the other.
//!
//! So below [`WEDGE`] the sheets stay where the picked faces are and get the thickness that the solid has there.
//! At the distance s from the fold line in sheet A, with the unit vector a into it, the normals n (out of the
//! material) and the angle β between the normals, the line x − δ n_A meets the back of sheet B, the plane
//! n_B·(x − x₀) = −t_B, at the depth
//!
//! ```text
//!   δ(s) = (t_B − σ s)/cos β ,     σ = −n_B·a
//! ```
//!
//! With the outside of the fold picked (σ > 0) the material goes down to the back that is farther away, with
//! the inside picked (σ < 0) to the nearer one:
//!
//! ```text
//!   t(s) = max(t_A, δ)   outside ,     t(s) = min(t_A, δ)   inside
//! ```
//!
//! That is geometry only. The middle is half of t(s) below the face, and an element has the mean of t(s)
//! over it. Between [`WEDGE`] and [`CORNER`] the two ways are mixed, so that the result does not jump.
//!
//! **Whether there is a wedge** the CAD solid tells: its two backs meet in an edge. If each back has an edge of
//! its own right below the fold instead, the thickness changes in a **step** there. Then the sheets end at the fold,
//! at any angle, with their middles apart. If neither is seen (a surface with a typed thickness, or a typed
//! thickness that is not that of the solid) the sheets end at the fold up to 20°, and where the middles meet above
//! that, with a note.

use super::Thin;
use super::shells::{NEARLY_FLAT, middle_point};
use crate::coupling::cross;
use crate::element2d::TRI_EDGES;
use crate::surface::{add_scaled, dot, norm, sub, unit};
use simplesim_core::run::Point;
use simplesim_core::shell::SurfacePosition;
use simplesim_core::{EdgeKind, FaceId, Part, PartEdge, Project};
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// Up to this angle between the normals (degrees) the sheets have a wedge between them, and from
/// [`CORNER`] on they meet in a corner.
const WEDGE: f64 = 20.0;
const CORNER: f64 = 45.0;
/// Up to this angle a step is looked for: at a sharper fold the backs have no edges right below it.
const STEPS: f64 = 60.0;
/// How far an edge of the solid may be from the back of a sheet, as a share of the thickness.
const ON_BACK: f64 = 0.02;
/// Leaves out the way along the sheets in [`middle_point`], up to [`STEPS`].
const ALL: f64 = 0.5;
/// Middles that meet farther than this share of the thinner sheet from the fold get a note if the solid does not
/// show how the thickness changes.
const FAR: f64 = 0.5;
/// Thicknesses that differ by less than this share need no note.
const MATTERS: f64 = 0.1;

/// What is known of the folds between sheets of different thickness.
#[derive(Default)]
pub(super) struct Wedges {
    /// Where the middle at a node of such a fold is, in place of [`middle_point`].
    pub points: BTreeMap<usize, Point>,
    /// By element: its thickness, and how much more than the thickness of its face it has at its corners.
    pub thick: BTreeMap<usize, (f64, [f64; 3])>,
    /// How much more the thickness is at the nodes of an element.
    more: BTreeMap<usize, Vec<f64>>,
    /// The elements of the other sheet beside each sheet (places in the list of faces).
    pub beside: BTreeMap<usize, BTreeSet<usize>>,
    /// Folds (keys of the two faces) whose shape is not known, with the angle between the normals (degrees)
    /// and whether the faces are the middles of the sheets.
    pub unknown: BTreeMap<[FaceId; 2], (f64, bool)>,
}

/// A piece of a fold, seen from one of its sheets.
struct Line {
    ends: [Point; 2],
    normal: Point,
    /// From the fold into the sheet.
    into: Point,
    /// The thickness of the other sheet, σ and cos β.
    other: f64,
    sigma: f64,
    cos: f64,
    /// 1: a wedge, 0: a corner.
    share: f64,
}

impl Line {
    /// How much more than `own` the thickness is at `x`.
    fn more(&self, x: Point, own: f64) -> f64 {
        let [a, b] = self.ends;
        let way = sub(b, a);
        let along = dot(sub(x, a), way) / dot(way, way);
        let s = dot(sub(x, a), self.into);
        let off = dot(sub(x, a), self.normal).abs();
        // The pieces of a curved fold leave little gaps between them.
        if !(-0.05..=1.05).contains(&along) || s < -1e-6 * own || off > 0.5 * own {
            return 0.0;
        }
        let depth = (self.other - self.sigma * s) / self.cos;
        let all = if self.sigma > 0.0 {
            own.max(depth)
        } else {
            own.min(depth)
        };
        self.share * (all - own)
    }
}

/// What the solid shows at a fold.
#[derive(Clone, Copy, PartialEq)]
enum Seen {
    Wedge,
    Step,
    Nothing,
}

/// The place of an edge of the solid nearest to `x`, not farther than its ends.
fn nearest_on(e: &PartEdge, x: Point) -> Option<Point> {
    let (a, b) = (e.start.to_array(), e.end.to_array());
    if let Some(c) = &e.circle {
        let (m, n) = (c.centre.to_array(), c.normal.to_array());
        let d = sub(x, m);
        let flat = unit(add_scaled(d, -dot(d, n), n))?;
        return Some(add_scaled(m, c.radius, flat));
    }
    let way = sub(b, a);
    let l = dot(way, way);
    if e.kind != EdgeKind::Line || l <= 0.0 {
        return None;
    }
    let t = (dot(sub(x, a), way) / l).clamp(0.0, 1.0);
    Some(add_scaled(a, t, way))
}

/// `x`: the middle of a piece of the fold; `sheets`: normals and thicknesses.
fn seen(part: Option<&Part>, x: Point, [(n, t), (m, s)]: [(Point, f64); 2]) -> Seen {
    let Some(part) = part.filter(|p| !p.edges.is_empty()) else {
        return Seen::Nothing;
    };
    let near = ON_BACK * t.min(s);
    let on = |n: Point, t: f64, y: Point| (dot(sub(y, x), n) + t).abs() < near;
    let edges = |from: Point| {
        (part.edges.iter())
            .filter_map(move |e| nearest_on(e, from).map(|y| (y, norm(sub(y, from)))))
    };
    // Where both backs meet: x + a n + b m with n·y = −t and m·y = −s.
    let c = dot(n, m);
    let [a, b] = [(s * c - t), (t * c - s)].map(|v| v / (1.0 - c * c));
    let both = add_scaled(add_scaled(x, a, n), b, m);
    // Along the fold the edge must be there too; across it the angle makes it uncertain.
    let run = unit(cross(n, m)).unwrap_or_default();
    let level = |y: Point| dot(sub(y, x), run).abs() < near.max(1e-6);
    if edges(both).any(|(y, _)| on(n, t, y) && on(m, s, y) && level(y)) {
        return Seen::Wedge;
    }
    let tilt = 1.1 * (1.0 - c * c).sqrt() * t.max(s) + near;
    let below = |n: Point, t: f64| {
        let foot = add_scaled(x, -t, n);
        edges(foot).any(|(y, far)| on(n, t, y) && level(y) && far < tilt)
    };
    if below(n, t) && below(m, s) {
        return Seen::Step;
    }
    Seen::Nothing
}

/// `round`: the sheets round every node, as for [`super::middles::middles`].
pub(super) fn wedges(
    thin: &Thin,
    project: &Project,
    round: &HashMap<usize, Vec<(Point, f64)>>,
) -> Wedges {
    let mesh = thin.mesh;
    let shells = &mesh.shells;
    let mut out = Wedges::default();
    let first = shells.faces.first().map(|f| f.thickness);
    if (shells.faces.iter()).all(|f| Some(f.thickness) == first) {
        return out;
    }
    let face = |e: usize| shells.faces.partition_point(|f| f.elements.end <= e);
    let mut edges: BTreeMap<[usize; 2], Vec<(usize, usize)>> = BTreeMap::new();
    for (e, t) in shells.tris.iter().enumerate() {
        for (k, [a, b]) in TRI_EDGES.into_iter().enumerate() {
            let key = [t[a].min(t[b]), t[a].max(t[b])];
            edges.entry(key).or_default().push((e, k));
        }
    }
    let mut lines: BTreeMap<usize, Vec<Line>> = BTreeMap::new();
    // For every node of a fold the sum and the number of its places.
    let mut places: BTreeMap<usize, (Point, f64)> = BTreeMap::new();
    for (ends, there) in &edges {
        let &[(e, k), (g, _)] = there.as_slice() else {
            continue;
        };
        let (i, j) = (face(e), face(g));
        let (Some(p), Some(q)) = (shells.faces.get(i), shells.faces.get(j)) else {
            continue;
        };
        let (t, s) = (p.thickness, q.thickness);
        if i == j || (t - s).abs() <= 1e-9 * t {
            continue;
        }
        let ends = ends.map(|n| mesh.nodes[n]);
        let mean = |e: usize| {
            let of = |n: usize| shells.tris[e].iter().position(|m| *m == n);
            let nodes = TRI_EDGES[k].map(|c| shells.tris[there[0].0][c]);
            let [a, b] = nodes.map(|n| of(n).map_or([0.0; 3], |c| shells.normals[e][c]));
            unit(add_scaled(a, 1.0, b))
        };
        let (Some(n), Some(m)) = (mean(e), mean(g)) else {
            continue;
        };
        let cos = dot(n, m);
        let turn = cos.clamp(-1.0, 1.0).acos().to_degrees();
        if cos > 1.0 - 1e-6 || turn > STEPS {
            continue;
        }
        let mut unknown = |drawn: bool| {
            let far = (t - s).abs() / (4.0 * (0.5 * turn).to_radians().sin());
            if far > FAR * t.min(s) && (t - s).abs() > MATTERS * t.min(s) {
                let key = [p.face.min(q.face), p.face.max(q.face)];
                let known = out.unknown.entry(key).or_insert((turn, drawn));
                known.0 = known.0.max(turn);
            }
        };
        let top = SurfacePosition::Top;
        if p.position != top || q.position != top {
            if turn < CORNER {
                unknown(true);
            }
            continue;
        }
        let half: Point = std::array::from_fn(|c| 0.5 * (ends[0][c] + ends[1][c]));
        let part = mesh.cad_face(p.face).0.and_then(|id| project.part(id));
        let seen = seen(part, half, [(n, t), (m, s)]);
        let nodes = |to: &mut BTreeMap<usize, (Point, f64)>, way: &dyn Fn(usize) -> Point| {
            let on = shells.nodes_of(e);
            let [a, b] = TRI_EDGES[k];
            let mids = on.get(3 + k).copied();
            let two = |n: &usize| round.get(n).is_some_and(|r| r.len() == 2);
            for n in [Some(on[a]), Some(on[b]), mids]
                .into_iter()
                .flatten()
                .filter(two)
            {
                let to = to.entry(n).or_insert(([0.0; 3], 0.0));
                *to = (add_scaled(to.0, 1.0, way(n)), to.1 + 1.0);
            }
        };
        let own = |n: usize| round.get(&n).map_or(&[][..], Vec::as_slice);
        let x = |n: usize| mesh.nodes[n];
        let share = ((CORNER - turn) / (CORNER - WEDGE)).clamp(0.0, 1.0);
        let share = share * share * (3.0 - 2.0 * share);
        match seen {
            Seen::Step => nodes(&mut places, &|n| middle_point(x(n), own(n), ALL)),
            Seen::Nothing => unknown(false),
            Seen::Wedge if share <= 0.0 => {}
            Seen::Wedge => {
                let mut sigma = 0.0;
                for (a, n, (m, other)) in [(e, n, (m, s)), (g, m, (n, t))] {
                    let i = face(a);
                    let Some(run) = unit(sub(ends[1], ends[0])) else {
                        continue;
                    };
                    let Some(into) = unit(cross(n, run)) else {
                        continue;
                    };
                    let c = shells.tris[a].map(|n| mesh.nodes[n]);
                    let middle: Point =
                        std::array::from_fn(|k| (c[0][k] + c[1][k] + c[2][k]) / 3.0);
                    let way = dot(sub(middle, half), into).signum();
                    let into = into.map(|v| v * way);
                    sigma = -dot(m, into);
                    let line = Line {
                        ends,
                        normal: n,
                        into,
                        other,
                        sigma,
                        cos,
                        share,
                    };
                    lines.entry(i).or_default().push(line);
                }
                out.beside.entry(i).or_default().insert(j);
                out.beside.entry(j).or_default().insert(i);
                // At the fold both have the thickness of the thicker one, or both that of the thinner one.
                let both = if sigma > 0.0 { t.max(s) } else { t.min(s) };
                nodes(&mut places, &|n| {
                    let corner = middle_point(x(n), own(n), 1e-9);
                    let same: Vec<(Point, f64)> =
                        (own(n).iter()).map(|v| (v.0, -0.5 * both)).collect();
                    let wedge = middle_point(x(n), &same, ALL);
                    std::array::from_fn(|c| (1.0 - share) * corner[c] + share * wedge[c])
                });
            }
        }
    }
    out.points = (places.into_iter())
        .map(|(n, (sum, count))| (n, sum.map(|v| v / count)))
        .collect();
    // A wedge goes on into the next piece of the same flat sheet.
    let count = shells.faces.len();
    for (i, f) in shells.faces.iter().enumerate().take(count) {
        let part = mesh.cad_face(f.face).0;
        for e in f.elements.clone() {
            let nodes = shells.nodes_of(e);
            let normals = shells.normals_of(e);
            let more: Vec<f64> = (nodes.iter().zip(&normals))
                .map(|(n, v)| {
                    let x = mesh.nodes[*n];
                    let flat = |l: &&Line| {
                        norm(sub(l.normal, *v)) < 1e-6
                            && dot(sub(x, l.ends[0]), l.normal).abs() < 1e-6 * f.thickness.max(1.0)
                    };
                    let mut most = 0.0_f64;
                    for (k, list) in &lines {
                        let g = &shells.faces[*k];
                        let next = g.thickness == f.thickness
                            && g.position == f.position
                            && mesh.cad_face(g.face).0 == part;
                        for l in list.iter().filter(|l| *k == i || next && flat(l)) {
                            let more = l.more(x, f.thickness);
                            if more.abs() > most.abs() {
                                most = more;
                            }
                        }
                    }
                    most
                })
                .collect();
            if more.iter().all(|v| *v == 0.0) {
                continue;
            }
            // The mean over the element: exact for a parabola with 6 nodes, whose corners do not count.
            let mean = match more.get(3..6) {
                Some(mids) => mids.iter().sum::<f64>() / 3.0,
                None => more.iter().sum::<f64>() / 3.0,
            };
            out.thick
                .insert(e, (f.thickness + mean, [more[0], more[1], more[2]]));
            out.more.insert(e, more);
        }
    }
    out
}

impl Thin<'_> {
    /// Puts the middles of the elements in wedges half their thickness below the face.
    pub(super) fn lower_middles(&mut self) {
        let list: Vec<usize> = self.wedges.more.keys().copied().collect();
        for e in list {
            let Some((mut places, normals)) = self.middle_of(e) else {
                continue;
            };
            let more = self.wedges.more.get(&e).into_iter().flatten();
            for ((p, n), more) in places.iter_mut().zip(&normals).zip(more) {
                *p = add_scaled(*p, -0.5 * more, *n);
            }
            self.middles.moved.insert(e, (places, normals));
        }
    }

    pub(super) fn in_wedge(&self, e: usize) -> bool {
        self.wedges.thick.contains_key(&e)
    }

    /// Half the thickness at a place of an element.
    pub(super) fn half_at(&self, e: usize, [r, s]: [f64; 2]) -> Option<f64> {
        let face = self.mesh.shells.face_of(e)?;
        let [a, b, c] = self.wedges.thick.get(&e).map_or([0.0; 3], |x| x.1);
        Some(0.5 * (face.thickness + (1.0 - r - s) * a + r * b + s * c))
    }

    /// The elements in wedges of the sheets that are beside those of `list` at a gentle fold, and not in it.
    pub(super) fn beside_in_wedges(&self, list: &[usize]) -> Vec<usize> {
        let shells = &self.mesh.shells;
        if self.wedges.beside.is_empty() {
            return Vec::new();
        }
        let have: BTreeSet<usize> = list.iter().copied().collect();
        let face = |e: usize| shells.faces.partition_point(|f| f.elements.end <= e);
        let on: BTreeSet<usize> = list.iter().map(|e| face(*e)).collect();
        let next: BTreeSet<usize> = (on.iter().filter_map(|i| self.wedges.beside.get(i)))
            .flatten()
            .copied()
            .collect();
        (next.into_iter().filter_map(|i| shells.faces.get(i)))
            .flat_map(|f| f.elements.clone())
            .filter(|e| self.in_wedge(*e) && !have.contains(e))
            .collect()
    }

    /// The thickness that an element is calculated with (mm).
    pub(super) fn thickness_of(&self, e: usize) -> Option<f64> {
        let face = self.mesh.shells.face_of(e)?;
        Some((self.wedges.thick.get(&e)).map_or(face.thickness, |x| x.0))
    }

    /// Notes on folds between sheets of different thickness whose shape is not known.
    pub(super) fn unknown_folds(&self, project: &Project) -> Vec<String> {
        (self.wedges.unknown.iter())
            .map(|(faces, (turn, drawn))| {
                let [a, b] = faces.map(|f| self.mesh.cad_face(f));
                let who = a.0.map_or_else(String::new, |p| {
                    format!("Part '{}': ", project.part_name(p))
                });
                let fold = format!(
                    "{who}faces {} and {} have different thicknesses and meet at a gentle fold ({:.0}\u{b0} between \
                     them).",
                    a.1.0,
                    b.1.0,
                    180.0 - turn
                );
                if *drawn {
                    return format!(
                        "{fold} Each is calculated with its own thickness up to the drawn fold. In a bent sheet \
                         the thickness changes slowly there, and the movement can be a quarter to a third too \
                         large or too small. For such a part pick the faces of a solid, or calculate it as a \
                         solid."
                    );
                }
                let how = if (0.5 * turn).to_radians().tan().powi(2) > NEARLY_FLAT {
                    "as if the thicker sheet went on, or ended before the fold, until both middles meet"
                } else {
                    "as if the thickness changed in a step right at the fold"
                };
                format!(
                    "{fold} The CAD part does not show how the thickness changes there, so it is calculated {how}. \
                     If that is not so, the movement can be wrong by a lot, even by half. Check the two \
                     thicknesses, or calculate the part as a solid."
                )
            })
            .collect()
    }
}

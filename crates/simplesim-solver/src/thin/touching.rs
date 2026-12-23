//! Sheets, beams and solids that touch but are not joined ([`super::joints`]). The run gives a note
//! on each, as nobody should take them for joined; one that nothing holds stops the run as a loose
//! part. Beams cannot be joined to a solid, so a run is refused where they touch.
//!
//! # What counts as touching
//! Each piece that is connected in the mesh is compared with every other one, also with another
//! piece of the same part. A sheet stands for a layer: at a direction d from the middle of the
//! sheet it reaches t/2 |n·d|, so a plate touches another one that lies on it, and an edge that
//! stands on it, but not one beside it. A beam stands for its line. Two pieces touch if the
//! distance between them along d is at most what both reach, plus the gap limit of the joints
//! ([`default_gap_limit`]). A beam whose section reaches a sheet or solid that its line does not
//! touch gives a note only: it may well be meant to pass there.
//!
//! The elements count as flat pieces between their nodes (four for a sheet with six nodes). On
//! curved sheets that is off by up to 0.5 % of the radius with 4 elements in 90°, so a contact of
//! two curved sheets can be missed or seen where there is a small gap. The note that nothing
//! is joined is there for every study with several pieces.

use super::Thin;
use crate::coupling::cross;
use crate::solve::SolveError;
use crate::surface::{add_scaled, dot, norm, sub};
use simplesim_core::Project;
use simplesim_core::assembly::default_gap_limit;
use simplesim_core::run::{Point, bounds_of};
use std::collections::{BTreeSet, HashMap};

/// A flat piece of a sheet or of the skin of a solid, or a stretch of a beam.
struct Patch {
    /// Three corners; the last two are the same for a beam.
    at: [Point; 3],
    /// Half the thickness; 0 for solids and beams.
    half: f64,
    /// Which piece it belongs to.
    piece: usize,
    /// How far the section of a beam reaches from its line; 0 for the others.
    around: f64,
}

impl Patch {
    fn normal(&self) -> Point {
        let [a, b, c] = self.at;
        let n = cross(sub(b, a), sub(c, a));
        let l = norm(n);
        if l > 0.0 { n.map(|v| v / l) } else { [0.0; 3] }
    }

    /// How far it reaches along the unit direction d.
    fn reach(&self, d: Point) -> f64 {
        self.half * dot(self.normal(), d).abs()
    }

    fn bounds(&self, by: f64) -> (Point, Point) {
        let (lo, hi) = bounds_of(&self.at).unwrap_or(([0.0; 3], [0.0; 3]));
        (lo.map(|v| v - by), hi.map(|v| v + by))
    }
}

/// The nearest point of a stretch to `p`.
fn on_line(p: Point, [a, b]: [Point; 2]) -> Point {
    let d = sub(b, a);
    let l = dot(d, d);
    let t = if l > 0.0 {
        (dot(sub(p, a), d) / l).clamp(0.0, 1.0)
    } else {
        0.0
    };
    add_scaled(a, t, d)
}

/// The nearest point of a triangle to `p`: its foot, or the nearest on the sides.
fn on_triangle(p: Point, t: &[Point; 3]) -> Point {
    let [a, b, c] = *t;
    let n = cross(sub(b, a), sub(c, a));
    let l = dot(n, n);
    if l > 0.0 {
        let foot = add_scaled(p, -dot(sub(p, a), n) / l, n);
        let inside = |p: Point, q: Point| dot(cross(sub(q, p), sub(foot, p)), n) >= 0.0;
        if inside(a, b) && inside(b, c) && inside(c, a) {
            return foot;
        }
    }
    nearest([[a, b], [b, c], [c, a]].map(|s| on_line(p, s)), p)
}

fn nearest<const N: usize>(list: [Point; N], p: Point) -> Point {
    let far = |q: &Point| dot(sub(*q, p), sub(*q, p));
    (list.into_iter()).fold(list[0], |m, q| if far(&q) < far(&m) { q } else { m })
}

/// The nearest points of two stretches, by going back and forth between them; the distance falls
/// with every step, and it is a convex problem.
fn between_lines(p: [Point; 2], q: [Point; 2]) -> [Point; 2] {
    let (d, e, r) = (sub(p[1], p[0]), sub(q[1], q[0]), sub(p[0], q[0]));
    let (a, b, c) = (dot(d, d), dot(d, e), dot(e, e));
    let det = a * c - b * b;
    let s = if det > 1e-12 * a * c {
        ((b * dot(e, r) - c * dot(d, r)) / det).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let x = add_scaled(p[0], s, d);
    let y = on_line(x, q);
    let x = on_line(y, p);
    [x, on_line(x, q)]
}

/// The nearest points of two patches.
fn between(p: &Patch, q: &Patch) -> [Point; 2] {
    let sides = |t: &[Point; 3]| [[t[0], t[1]], [t[1], t[2]], [t[2], t[0]]];
    let mut best = [p.at[0], q.at[0]];
    let mut far = f64::INFINITY;
    let mut offer = |pair: [Point; 2]| {
        let l = norm(sub(pair[0], pair[1]));
        if l < far {
            (best, far) = (pair, l);
        }
    };
    p.at.iter()
        .for_each(|x| offer([*x, on_triangle(*x, &q.at)]));
    q.at.iter()
        .for_each(|x| offer([on_triangle(*x, &p.at), *x]));
    for a in sides(&p.at) {
        for b in sides(&q.at) {
            offer(between_lines(a, b));
        }
    }
    // A side that goes through the other patch.
    for (t, s) in [(p, q), (q, p)] {
        let n = t.normal();
        for [a, b] in sides(&s.at) {
            let (u, v) = (dot(sub(a, t.at[0]), n), dot(sub(b, t.at[0]), n));
            if u * v < 0.0 {
                let x = add_scaled(a, u / (u - v), sub(b, a));
                let y = on_triangle(x, &t.at);
                offer([x, y]);
            }
        }
    }
    best
}

/// All patches: the sheets at their middles, the skins of solids, the beams.
fn patches(thin: &Thin, of: &[usize]) -> Vec<Patch> {
    let mesh = thin.mesh;
    let piece = |n: usize| of[n];
    let mut out = Vec::new();
    for f in &mesh.shells.faces {
        for e in f.elements.clone() {
            let Some(at) = mesh.shells.middle_of(e, &mesh.nodes) else {
                continue;
            };
            let own = piece(mesh.shells.tris[e][0]);
            let parts: &[[usize; 3]] = if at.len() == 6 {
                &[[0, 3, 5], [3, 1, 4], [5, 4, 2], [3, 4, 5]]
            } else {
                &[[0, 1, 2]]
            };
            out.extend(parts.iter().map(|t| Patch {
                at: t.map(|i| at[i]),
                half: f.thickness / 2.0,
                piece: own,
                around: 0.0,
            }));
        }
    }
    let sheets: Vec<_> = mesh.shells.faces.iter().map(|f| f.face).collect();
    let solid = mesh.face_tris.iter().filter(|(k, _)| !sheets.contains(k));
    out.extend(solid.flat_map(|(_, tris)| tris).map(|t| Patch {
        at: t.map(|n| mesh.nodes[n]),
        half: 0.0,
        piece: piece(t[0]),
        around: 0.0,
    }));
    for f in &thin.frames {
        for r in &thin.rods[f.rods.clone()] {
            let [a, b] = r.nodes.map(|n| mesh.nodes[n]);
            out.push(Patch {
                at: [a, b, b],
                half: 0.0,
                piece: piece(r.nodes[0]),
                around: f.sections[r.section].reach(),
            });
        }
    }
    out
}

/// What was found between two pieces.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Contact {
    /// The section of a beam reaches the other piece.
    Close,
    /// They touch.
    Touching,
}

fn contacts(thin: &Thin, of: &[usize]) -> Vec<(usize, usize, Contact)> {
    let all = patches(thin, of);
    let Some((lo, hi)) = bounds_of(&thin.mesh.nodes) else {
        return Vec::new();
    };
    let limit = default_gap_limit(norm(sub(hi, lo)));
    // A grid as wide as the average patch, with every patch in all cells it is in.
    let size = |p: &Patch| {
        let (a, b) = p.bounds(p.half + p.around + limit);
        (0..3).map(|k| b[k] - a[k]).fold(0.0, f64::max)
    };
    let mean = all.iter().map(size).sum::<f64>() / all.len().max(1) as f64;
    // Not much smaller than the largest one, which would be in very many cells.
    let largest = all.iter().map(size).fold(0.0, f64::max);
    let cell = mean.max(largest / 20.0).max(limit);
    let mut grid: HashMap<[i64; 3], Vec<usize>> = HashMap::new();
    let mut found: HashMap<(usize, usize), Contact> = HashMap::new();
    for (i, p) in all.iter().enumerate() {
        let (a, b) = p.bounds(p.half + p.around + limit);
        let at = |x: Point| x.map(|v| (v / cell).floor() as i64);
        let (a, b) = (at(a), at(b));
        let mut near = Vec::new();
        for x in a[0]..=b[0] {
            for y in a[1]..=b[1] {
                for z in a[2]..=b[2] {
                    let list = grid.entry([x, y, z]).or_default();
                    near.extend(list.iter().copied().filter(|j| all[*j].piece != p.piece));
                    list.push(i);
                }
            }
        }
        near.sort_unstable();
        near.dedup();
        for j in near {
            let q = &all[j];
            let key = (p.piece.min(q.piece), p.piece.max(q.piece));
            // Beams on beams share a point if they are joined; crossing ones are free to pass.
            let beams = p.at[1] == p.at[2] && q.at[1] == q.at[2];
            if beams || found.get(&key) == Some(&Contact::Touching) {
                continue;
            }
            let [x, y] = between(p, q);
            let d = sub(y, x);
            let l = norm(d);
            let reach = if l > 0.0 {
                let d = d.map(|v| v / l);
                p.reach(d) + q.reach(d)
            } else {
                0.0
            };
            let contact = if l <= reach + limit {
                Contact::Touching
            } else if l <= reach + limit + p.around + q.around {
                Contact::Close
            } else {
                continue;
            };
            let to = found.entry(key).or_insert(contact);
            *to = (*to).max(contact);
        }
    }
    let mut out: Vec<_> = found.into_iter().map(|((a, b), c)| (a, b, c)).collect();
    out.sort_unstable();
    out
}

impl Thin<'_> {
    /// Refuses a study in which beams touch a solid, and keeps the notes on what is not joined.
    /// `of`: the piece of every node; `joined`: the pairs of pieces that joints with sheets or beams connect.
    pub fn look(
        &mut self,
        project: &Project,
        of: &[usize],
        joined: BTreeSet<(usize, usize)>,
    ) -> Result<(), SolveError> {
        let names = &self.pieces.names;
        if names.len() < 2 {
            return Ok(());
        }
        // Two solids that touch have a joint, or are told apart by the search for joints.
        let solid = |a: usize| {
            let part = self.mesh.parts.get(a).map(|p| p.keys.part);
            part.is_some_and(|id| !project.is_shell(id))
        };
        let frame = |a: usize| a >= self.pieces.first_frame;
        let mut found = Vec::new();
        for (a, b, contact) in contacts(self, of) {
            if solid(a) && solid(b) || joined.contains(&(a, b)) {
                continue;
            }
            match contact {
                Contact::Touching if solid(a) && frame(b) => {
                    return Err(SolveError::NotSupported(format!(
                        "'{}' and '{}' touch, but they are not joined: beams cannot be joined to a \
                         solid yet. Calculate the part as a shell, take one of them out of the \
                         study, or move them apart.",
                        names[a], names[b]
                    )));
                }
                Contact::Touching => found.push(format!(
                    "'{}' and '{}' touch, but no joint holds them together. They are calculated as \
                     not joined.",
                    names[a], names[b]
                )),
                Contact::Close => found.push(format!(
                    "'{}' and '{}' are closer to each other than half the size of the beam. They \
                     are calculated as not joined.",
                    names[a], names[b]
                )),
            }
        }
        let alone: Vec<String> = (0..names.len())
            .filter(|p| !solid(*p) && !joined.iter().any(|(a, b)| a != b && (a == p || b == p)))
            .map(|p| names[p].clone())
            .collect();
        if !alone.is_empty() {
            found.insert(
                0,
                match alone.as_slice() {
                    [one] => format!(
                        "Nothing joins {} to anything else: it is calculated by itself, with its own \
                         fixtures and loads.",
                        listed(std::slice::from_ref(one))
                    ),
                    all => format!(
                        "Nothing joins {} to each other or to anything else: they are calculated side \
                         by side, each with its own fixtures and loads.",
                        listed(all)
                    ),
                },
            );
        }
        self.side_by_side = found;
        Ok(())
    }
}

fn listed(names: &[String]) -> String {
    let quoted: Vec<String> = names.iter().map(|n| format!("'{n}'")).collect();
    match quoted.as_slice() {
        [rest @ .., last] if !rest.is_empty() => format!("{} and {last}", rest.join(", ")),
        all => all.concat(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn patch(at: [Point; 3], half: f64) -> Patch {
        Patch {
            at,
            half,
            piece: 0,
            around: 0.0,
        }
    }

    fn gap(p: &Patch, q: &Patch) -> f64 {
        let [x, y] = between(p, q);
        norm(sub(x, y))
    }

    #[test]
    fn distances_of_triangles() {
        let base = patch([[0.0; 3], [4.0, 0.0, 0.0], [0.0, 4.0, 0.0]], 1.0);
        // A corner over the inside, over a side, past a corner.
        for (tip, want) in [
            ([1.0, 1.0, 3.0], 3.0),
            ([2.0, -3.0, 0.0], 3.0),
            ([-3.0, 0.0, 4.0], 5.0),
        ] {
            let up = |d: Point| add_scaled(tip, 1.0, d);
            let other = patch([tip, up([-0.5, -0.2, 7.0]), up([0.3, -0.1, 8.0])], 1.0);
            assert!((gap(&base, &other) - want).abs() < 1e-12);
            assert!((gap(&other, &base) - want).abs() < 1e-12);
        }
        // Two sides that cross at a distance, and a triangle that goes through.
        let bridge = patch([[2.0, 3.0, 1.0], [3.0, 2.0, 1.0], [9.0, 9.0, 9.0]], 1.0);
        assert!((gap(&base, &bridge) - 1.5_f64.sqrt()).abs() < 1e-12);
        let through = patch([[1.0, 1.0, -1.0], [1.0, 1.0, 1.0], [9.0, 9.0, 1.0]], 1.0);
        assert!(gap(&base, &through) < 1e-12);
        // A beam: a triangle without area.
        let beam = patch([[1.0, 1.0, 2.0], [9.0, 1.0, 2.0], [9.0, 1.0, 2.0]], 0.0);
        assert!((gap(&base, &beam) - 2.0).abs() < 1e-12);
    }

    #[test]
    fn a_sheet_reaches_across_and_not_along() {
        let base = patch([[0.0; 3], [4.0, 0.0, 0.0], [0.0, 4.0, 0.0]], 1.0);
        assert!((base.reach([0.0, 0.0, 1.0]) - 1.0).abs() < 1e-15);
        assert!(base.reach([1.0, 0.0, 0.0]) < 1e-15);
    }
}

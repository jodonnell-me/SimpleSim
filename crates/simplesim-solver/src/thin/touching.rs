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
//! ([`default_gap_limit`]). Along a fold the corner of the material counts, which reaches out farther.
//! Places of one connected sheet count too, unless the way between them along the sheet is short
//! ([`NEIGHBOURS`]). Every place is looked at by itself: a joint between two parts says nothing about
//! another place where they touch. A beam whose section reaches a sheet or solid that its line does not
//! touch gives a note only: it may well be meant to pass there.
//!
//! The elements count as flat pieces between their nodes (four for a sheet with six nodes). On
//! curved sheets that is off by up to 0.5 % of the radius with 4 elements in 90°, so a contact of
//! two curved sheets can be missed or seen where there is a small gap. The note that nothing
//! is joined is there for every study with several pieces.

use super::{SheetTie, Thin};
use crate::coupling::cross;
use crate::solve::SolveError;
use crate::surface::{add_scaled, dot, norm, sub};
use simplesim_core::assembly::default_gap_limit;
use simplesim_core::run::{Point, bounds_of};
use simplesim_core::units::Quantity;
use simplesim_core::{FaceId, Project};
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// What a patch is of.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
enum What {
    /// An element of a shell.
    Sheet(usize),
    /// A triangle of the skin of a solid, by its face and place in the list.
    Solid(FaceId, usize),
    /// An element of a beam.
    Rod(usize),
}

/// A flat piece of a sheet or of the skin of a solid, or a stretch of a beam.
struct Patch {
    /// Three corners; the last two are the same for a beam.
    at: [Point; 3],
    /// Half the thickness; 0 for solids and beams.
    half: f64,
    /// The outer corner of a fold from its line; zero for all others.
    tip: Point,
    /// Which piece it belongs to.
    piece: usize,
    /// What it is.
    what: What,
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
        (self.half * dot(self.normal(), d).abs()).max(dot(self.tip, d).abs())
    }

    fn bounds(&self, by: f64) -> (Point, Point) {
        let (lo, hi) = bounds_of(&self.at).unwrap_or(([0.0; 3], [0.0; 3]));
        let by = by + (norm(self.tip) - self.half).max(0.0);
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
                tip: [0.0; 3],
                piece: own,
                what: What::Sheet(e),
                around: 0.0,
            }));
        }
    }
    // The lines of folds: the material reaches out farther there than on both sheets.
    let mut edges: BTreeMap<[usize; 2], Vec<(usize, usize)>> = BTreeMap::new();
    for (e, t) in mesh.shells.tris.iter().enumerate() {
        for k in 0..3 {
            let (a, b) = (t[k], t[(k + 1) % 3]);
            edges.entry([a.min(b), a.max(b)]).or_default().push((e, k));
        }
    }
    let least = FOLDS.to_radians().cos();
    for (ends, there) in &edges {
        let [(e, k), (f, l)] = there.as_slice() else {
            continue;
        };
        let normal = |e: usize, k: usize| mesh.shells.normals_of(e)[k];
        let half = |e: usize| mesh.shells.face_of(e).map_or(0.0, |f| f.thickness / 2.0);
        let (n, m) = (normal(*e, *k), normal(*f, *l));
        // The other sheet can have its top on the other side.
        let m = if dot(n, m) < 0.0 { m.map(|v| -v) } else { m };
        let c = dot(n, m);
        if c > least {
            continue;
        }
        // Where both outer sides meet: t with n·t = m·t = half. Up to twice that for a sharp fold.
        let t = half(*e).min(half(*f)) / (1.0 + c);
        let at = ends.map(|n| thin.points[n]);
        out.push(Patch {
            at: [at[0], at[1], at[1]],
            half: 0.0,
            tip: std::array::from_fn(|i| t * (n[i] + m[i])),
            piece: piece(ends[0]),
            what: What::Sheet(*e),
            around: 0.0,
        });
    }
    let sheets: Vec<_> = mesh.shells.faces.iter().map(|f| f.face).collect();
    let solid = mesh.face_tris.iter().filter(|(k, _)| !sheets.contains(k));
    for (face, tris) in solid {
        out.extend(tris.iter().enumerate().map(|(i, t)| Patch {
            at: t.map(|n| mesh.nodes[n]),
            half: 0.0,
            tip: [0.0; 3],
            piece: piece(t[0]),
            what: What::Solid(*face, i),
            around: 0.0,
        }));
    }
    for f in &thin.frames {
        for i in f.rods.clone() {
            let r = &thin.rods[i];
            let [a, b] = r.nodes.map(|n| mesh.nodes[n]);
            out.push(Patch {
                at: [a, b, b],
                half: 0.0,
                tip: [0.0; 3],
                piece: piece(r.nodes[0]),
                what: What::Rod(i),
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

/// Two patches that touch or are close.
struct Pair {
    pieces: [usize; 2],
    what: [What; 2],
    contact: Contact,
    /// Where (mm).
    at: Point,
}

/// Which joints hold what: for every element of a sheet, element of a beam and node of a solid the
/// joints there, with one ring of elements round them.
struct Joined {
    sheets: HashMap<usize, BTreeSet<usize>>,
    rods: HashMap<usize, BTreeSet<usize>>,
    solids: HashMap<usize, BTreeSet<usize>>,
}

impl Joined {
    fn new(thin: &Thin, ties: &[&SheetTie], at_node: &HashMap<usize, Vec<usize>>) -> Self {
        let mut out = Self {
            sheets: HashMap::new(),
            rods: HashMap::new(),
            solids: HashMap::new(),
        };
        for (i, tie) in ties.iter().enumerate() {
            for e in &tie.shells {
                for n in thin.mesh.shells.nodes_of(*e) {
                    for f in at_node.get(&n).into_iter().flatten() {
                        out.sheets.entry(*f).or_default().insert(i);
                    }
                }
            }
            for r in &tie.rods {
                out.rods.entry(*r).or_default().insert(i);
            }
            for n in &tie.solids {
                out.solids.entry(*n).or_default().insert(i);
            }
        }
        out
    }

    fn of(&self, thin: &Thin, what: What) -> BTreeSet<usize> {
        match what {
            What::Sheet(e) => self.sheets.get(&e).cloned().unwrap_or_default(),
            What::Rod(r) => self.rods.get(&r).cloned().unwrap_or_default(),
            What::Solid(face, i) => {
                let tris = thin.mesh.face_tris.get(&face);
                let nodes = tris.and_then(|t| t.get(i)).copied().unwrap_or_default();
                let there = nodes.iter().filter_map(|n| self.solids.get(n));
                there.flatten().copied().collect()
            }
        }
    }

    /// Whether one joint holds both.
    fn holds(&self, thin: &Thin, [a, b]: [What; 2]) -> bool {
        !(self.of(thin, a)).is_disjoint(&self.of(thin, b))
    }
}

/// The elements of every node of the sheets.
fn elements_at_nodes(thin: &Thin) -> HashMap<usize, Vec<usize>> {
    let mut out: HashMap<usize, Vec<usize>> = HashMap::new();
    for e in 0..thin.mesh.shells.tris.len() {
        for n in thin.mesh.shells.nodes_of(e) {
            out.entry(n).or_default().push(e);
        }
    }
    out
}

/// Whether one element of a sheet leads to another through elements that all are within `far` of it.
fn leads_to(
    thin: &Thin,
    at_node: &HashMap<usize, Vec<usize>>,
    (from, to): (usize, usize),
    far: f64,
) -> bool {
    let shells = &thin.mesh.shells;
    let place = |n: usize| thin.points[n];
    let start = shells.tris[from].map(place);
    let mut seen = BTreeSet::from([from]);
    let mut open = vec![from];
    while let Some(e) = open.pop() {
        for n in shells.nodes_of(e) {
            let near = start.iter().any(|x| norm(sub(place(n), *x)) <= far);
            for f in (at_node.get(&n).into_iter().flatten()).filter(|_| near) {
                if *f == to {
                    return true;
                }
                if seen.insert(*f) {
                    open.push(*f);
                }
            }
        }
    }
    false
}

/// All pairs of patches that touch or are close, but for those that `joined` holds together, those of
/// one beam frame, and neighbours in one sheet.
fn contacts(
    thin: &Thin,
    of: &[usize],
    at_node: &HashMap<usize, Vec<usize>>,
    joined: &Joined,
) -> Vec<Pair> {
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
    // By the two elements, as a sheet has several patches per element.
    let mut found: HashMap<[What; 2], Pair> = HashMap::new();
    let mut known: HashMap<[usize; 2], bool> = HashMap::new();
    let mut next_to = |e: usize, f: usize, far: f64| {
        let key = [e.min(f), e.max(f)];
        *(known.entry(key)).or_insert_with(|| leads_to(thin, at_node, (e, f), far))
    };
    for (i, p) in all.iter().enumerate() {
        let (a, b) = p.bounds(p.half + p.around + limit);
        let at = |x: Point| x.map(|v| (v / cell).floor() as i64);
        let (ca, cb) = (at(a), at(b));
        let mut near = Vec::new();
        for x in ca[0]..=cb[0] {
            for y in ca[1]..=cb[1] {
                for z in ca[2]..=cb[2] {
                    let list = grid.entry([x, y, z]).or_default();
                    near.extend(list.iter().copied());
                    list.push(i);
                }
            }
        }
        near.sort_unstable();
        near.dedup();
        for j in near {
            let q = &all[j];
            let one_sheet = p.piece == q.piece;
            // Beams on beams share a point if they are joined; crossing ones are free to pass.
            // Solids that touch are the matter of the search for joints.
            let pass = match (p.what, q.what) {
                (What::Rod(_), What::Rod(_)) | (What::Solid(..), What::Solid(..)) => true,
                (What::Sheet(e), What::Sheet(f)) => {
                    e == f
                        || one_sheet && {
                            let own = thin.mesh.shells.tris[e];
                            own.iter().any(|n| thin.mesh.shells.tris[f].contains(n))
                        }
                }
                _ => false,
            };
            if pass {
                continue;
            }
            let (c, d) = q.bounds(q.half + q.around);
            if (0..3).any(|k| c[k] > b[k] || d[k] < a[k]) {
                continue;
            }
            let key = [p.what.min(q.what), p.what.max(q.what)];
            if found
                .get(&key)
                .is_some_and(|f| f.contact == Contact::Touching)
            {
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
            if let ([What::Sheet(e), What::Sheet(f)], true) = (key, one_sheet) {
                // How far round the two may be from each other and still be neighbours.
                let both = p.half.max(norm(p.tip)) + q.half.max(norm(q.tip));
                // The two sides of a sharp fold lie in each other up to t/(2 tan(α/2)), about t/α, from
                // it. Below 8° they are two layers that lie on each other.
                let turn = norm(cross(p.normal(), q.normal()));
                let fold = if turn > 0.139 { 1.3 / turn } else { 0.0 };
                let far = both * NEIGHBOURS.max(fold) + limit;
                if next_to(e, f, far) {
                    continue;
                }
            }
            if joined.holds(thin, key) {
                continue;
            }
            let swap = key[0] != p.what;
            let pieces = if swap {
                [q.piece, p.piece]
            } else {
                [p.piece, q.piece]
            };
            found.insert(
                key,
                Pair {
                    pieces,
                    what: key,
                    contact,
                    at: std::array::from_fn(|k| 0.5 * (x[k] + y[k])),
                },
            );
        }
    }
    let mut out: Vec<Pair> = found.into_values().collect();
    out.sort_unstable_by_key(|p| p.what);
    out
}

/// Sheets whose normals differ by more than this (degrees) where they meet are folded.
const FOLDS: f64 = 10.0;
/// Two places of one sheet are neighbours, and do not touch each other, if the way between them along
/// the sheet stays within this many times the sum of half their thicknesses.
const NEIGHBOURS: f64 = 3.0;

impl Thin<'_> {
    /// Refuses a study in which beams touch a solid, and keeps the notes on what is not joined.
    /// `of`: the piece of every node; `joined`: the pairs of pieces that joints with sheets or beams
    /// connect; `ties`: these joints.
    pub fn look(
        &mut self,
        project: &Project,
        of: &[usize],
        joined: BTreeSet<(usize, usize)>,
        ties: &[&SheetTie],
    ) -> Result<(), SolveError> {
        if self.is_empty() {
            return Ok(());
        }
        let names = &self.pieces.names;
        let solid = |a: usize| {
            let part = self.mesh.parts.get(a).map(|p| p.keys.part);
            part.is_some_and(|id| !project.is_shell(id))
        };
        let at_node = elements_at_nodes(self);
        let held = Joined::new(self, ties, &at_node);
        // One note for each two faces or beams that touch.
        let mut places: BTreeMap<[(String, String); 2], (Contact, Point, usize)> = BTreeMap::new();
        for pair in contacts(self, of, &at_node, &held) {
            if pair.contact == Contact::Touching
                && matches!(
                    pair.what,
                    [What::Solid(..), What::Rod(_)] | [What::Rod(_), What::Solid(..)]
                )
            {
                let [a, b] = pair.pieces;
                return Err(SolveError::NotSupported(format!(
                    "'{}' and '{}' touch, but they are not joined: beams cannot be joined to a \
                     solid yet. Calculate the part as a shell, take one of them out of the study, \
                     or move them apart.",
                    names[a], names[b]
                )));
            }
            let mut sides = [0, 1].map(|k| self.name_of(project, pair.what[k]));
            sides.sort();
            let to = places.entry(sides).or_insert((pair.contact, pair.at, 0));
            if pair.contact > to.0 {
                (to.0, to.1) = (pair.contact, pair.at);
            }
            to.2 += 1;
        }
        let units = project.display_units;
        let mut found: Vec<String> = Vec::new();
        for ([(one, a), (two, b)], (contact, at, _)) in &places {
            // Without −0.
            let near =
                at.map(|v| units.value_text(Quantity::Length, (1e3 * v).round() / 1e3 + 0.0));
            let near = format!("near ({})", near.join(", "));
            found.push(match contact {
                Contact::Touching if one == two => format!(
                    "In '{one}', {} touch {near}, but no joint holds them together there. They are \
                     calculated as not joined, and can move through each other.",
                    if a == b {
                        format!("two places of {a}")
                    } else {
                        format!("{a} and {b}")
                    }
                ),
                Contact::Touching => format!(
                    "'{one}' ({a}) and '{two}' ({b}) touch {near}, but no joint holds them together \
                     there. They are calculated as not joined."
                ),
                Contact::Close => format!(
                    "'{one}' ({a}) and '{two}' ({b}) are closer to each other than half the size of \
                     the beam {near}. They are calculated as not joined there."
                ),
            });
        }
        if found.len() > MOST_NOTES {
            let more = found.len() - MOST_NOTES;
            found.truncate(MOST_NOTES);
            found.push(format!(
                "{more} more places touch or are close, but no joint holds them together."
            ));
        }
        let alone: Vec<String> = (0..names.len())
            .filter(|p| {
                names.len() > 1
                    && !solid(*p)
                    && !joined.iter().any(|(a, b)| a != b && (a == p || b == p))
            })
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

    /// The part or frame of a patch, and its face or beam.
    fn name_of(&self, project: &Project, what: What) -> (String, String) {
        let face = |key: FaceId| {
            let (part, face) = self.mesh.cad_face(key);
            let part = part.map_or_else(
                || self.shells.first().map_or("", |s| s.name).to_string(),
                |p| project.part_name(p),
            );
            (part, format!("face {}", face.0))
        };
        match what {
            What::Sheet(e) => face(self.mesh.shells.face_of(e).map_or(FaceId(0), |f| f.face)),
            What::Solid(key, _) => face(key),
            What::Rod(r) => {
                let frame = self.frames.iter().find(|f| f.rods.contains(&r));
                let name = frame.map_or_else(String::new, |f| f.frame.name.clone());
                (name, format!("beam {}", self.rods[r].id.0))
            }
        }
    }
}

/// The most notes on places that touch.
const MOST_NOTES: usize = 8;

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
            tip: [0.0; 3],
            piece: 0,
            what: What::Rod(0),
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

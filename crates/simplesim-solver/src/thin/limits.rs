//! How thin a sheet and how long a beam must be, and how stiff the corners of thin-walled frames are
//! (0.9.6, issue #367; the limits are the owner's decision of 2026-12-23, `docs/UI.md`). All of it only
//! warns or refuses; no result depends on it. The measurements against solids are in
//! docs/BENCHMARKS.md, section 19.
//!
//! # Sheets
//! The ratio is **length against thickness** of every smooth sheet of one thickness: faces that go on into
//! each other without a fold, up to a fold, a free edge, a line where three sheets meet, or another
//! thickness. Its length is the long side of the smallest rectangle round it, seen square to it, or how
//! far it rises if that is more. A sheet that closes round, like a tube or a ball, has its middle
//! diameter instead.
//!
//! The **width** does not count for a flat strip: one that is only as wide as it is thick bends and twists as
//! the solid does, if it is long (measured: 0.1 and 1 %). It counts for a sheet that has a fold or a
//! joint along at least half its length. Then the sheet moves too much when something pushes it sideways,
//! because the calculation bends it up to the middle of the other sheet. Below [`ACROSS`] times the
//! thickness that is 7 % and more of the movement for an angle and 20 % and more for a T, and there is a
//! warning, never a stop. A lip with less than [`DETAIL`] of the part has none.
//!
//! # Beams
//! Length against height, the larger side of the section, of every **member**: beams that go on into each
//! other in one line or a smooth curve (up to [`CURVE`] from one to the next), also with another
//! cross-section and through points where others join them. A cross-bar near the end of a post does not
//! make a short beam out of the post's end, nor does a step in a shaft. Only a piece that is shorter than its
//! own cross-section is high does not go on into its neighbours: the stress cannot spread over it (a
//! row of such collars is 17 % too stiff). At a true corner a member ends.
//!
//! Supports do not end a member. Against solids short spans between supports were no worse than long
//! ones: what counts there is how a real support holds the beam.
//!
//! # Details
//! A sheet or member with less than [`DETAIL`] of the area or length of its part or frame, most of which
//! is above the same limit, is a detail: a tab, a pad, a lug. It changes the movement of the whole
//! little, so it does not stop the run and has no warning of its own (owner decision 2026-12-23). One
//! note per part tells that its own stress is less exact.
//!
//! # Warnings
//! One sentence for a part or frame, with the number of its sheets or members that are below the limit and
//! the worst of them. All numbers are in the results.
//!
//! # Curved sheets at an edge
//! See [`Thin::coarse_edges`]: a note where the mesh is too coarse for the bending at such an edge.
//!
//! # What this judges wrongly
//! * A plate with a web across it counts as one sheet when the web is joined to it by a joint, and as
//!   two when both are picked on one solid.
//! * A sheet 5 to 10 times as wide as thick, with two others at one line, moves up to 20 % too much if it is
//!   pushed sideways, without a warning if it is long: a warning would be wrong for ribs that carry along
//!   their length, which are within 1 %.

use super::Thin;
use super::frames::{Frame, SectionUse};
use super::push::Takes;
use super::report::{Sheets, end_forces};
use crate::beam::Forces;
use crate::coupling::cross;
use crate::element2d::TRI_EDGES;
use crate::solve::SolveError;
use crate::surface::{add_scaled, dot, norm, sub, unit};
use simplesim_core::beams::BeamFrame;
use simplesim_core::cross_section::SectionShape;
use simplesim_core::run::Point;
use simplesim_core::thin_results::{
    DrawnSurface, STOP_BELOW, SlenderOn, Slenderness, SoftCorners, WARN_BELOW,
};
use simplesim_core::units::Quantity;
use simplesim_core::{BeamId, BeamPointId, CrossSectionId, FaceId, Project};
use std::collections::{BTreeMap, BTreeSet};

/// Below this share of its part or frame a sheet or member is a detail.
const DETAIL: f64 = 0.1;
/// A sheet closes round if the sum of its normals is below this share of its area: 0 for a tube, 0.64
/// for half of one.
const CLOSES: f64 = 0.2;
/// Beams that meet at less than this angle (degrees) go on in a line; there is no corner.
const CORNER: f64 = 15.0;
/// Up to this turn (degrees) of the way there is a number for the corner of two equal members.
const SHARP: f64 = 115.0;
/// Beyond it a corner gives way about this share of what the rule for the others says, or less (measured at
/// 135°: 0 to 0.6 times).
const BACK: f64 = 0.6;
/// Up to this angle (degrees) from one beam to the next they are one curved member: a circle drawn with 12
/// beams or more.
const CURVE: f64 = 30.0;
/// Sheets that meet at more than this angle (degrees) have a fold there.
const FOLD: f64 = 20.0;
/// Below this many times as wide as thick a sheet along a fold has a warning.
const ACROSS: f64 = 5.0;
/// A member that takes over less than this share of the largest moment at a point does not count there.
const IDLE: f64 = 0.05;
/// Extra movement below this share is not told.
const SOFT: f64 = 0.05;

/// What [`Thin::limits`] finds.
pub(crate) struct Limits {
    pub slenderness: Vec<Slenderness>,
    pub notes: Vec<String>,
    /// Where the drawn surface is not the side that a pressure pushes on.
    pub drawn_surfaces: Vec<DrawnSurface>,
    /// See [`simplesim_core::thin_results::ThinResults::coarse_edges`].
    pub coarse_edges: bool,
}

/// A smooth sheet of one thickness.
struct Region {
    faces: Vec<FaceId>,
    thickness: f64,
    area: f64,
    /// Σ normal × area, Σ place × area.
    normals: Point,
    places: Point,
    elements: Vec<usize>,
    /// The sides of its elements (as vectors) at a fold or a joint.
    folds: Vec<Point>,
}

/// The size of a sheet (mm).
struct Size {
    /// Its length, or its diameter if it closes round.
    long: f64,
    round: bool,
    /// Its width, square to the folds and joints along it, if it has any along its length.
    across: Option<f64>,
}

impl Region {
    fn size(&self, thin: &Thin) -> Size {
        let shells = &thin.mesh.shells;
        let corners = |e: usize| shells.tris[e].map(|n| thin.mesh.nodes[n]);
        let out = norm(self.normals);
        if out < CLOSES * self.area {
            // In the middle of the sheet, whichever side was picked.
            let c = self.places.map(|v| v / self.area);
            let across: f64 = (self.elements.iter())
                .map(|e| {
                    let at = corners(*e);
                    let area = 0.5 * norm(cross(sub(at[1], at[0]), sub(at[2], at[0])));
                    let normals = shells.normals_of(*e);
                    let middle = shells.tris[*e].map(|n| thin.points[n]);
                    let far = (0..3).map(|k| dot(sub(middle[k], c), normals[k]).abs());
                    area * far.sum::<f64>() / 3.0
                })
                .sum();
            return Size {
                long: 2.0 * across / self.area,
                round: true,
                across: None,
            };
        }
        let n = self.normals.map(|v| v / out);
        let least = (0..3).min_by(|a, b| n[*a].abs().total_cmp(&n[*b].abs()));
        let mut u = [0.0; 3];
        u[least.unwrap_or(0)] = 1.0;
        let u = unit(cross(n, u)).unwrap_or([1.0, 0.0, 0.0]);
        let v = cross(n, u);
        let places: Vec<Point> = (self.elements.iter()).flat_map(|e| corners(*e)).collect();
        let extent = |d: Point| {
            let all = places.iter().map(|p| dot(*p, d));
            let (lo, hi) = all.fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), x| {
                (a.min(x), b.max(x))
            });
            hi - lo
        };
        // The smallest rectangle, among those turned by 3° from each other: its length, its width and
        // the direction of its length.
        let turned = (0..30).map(|i| {
            let (s, c) = (3.0 * f64::from(i)).to_radians().sin_cos();
            let (p, q) = (
                add_scaled(u.map(|x| c * x), s, v),
                add_scaled(v.map(|x| c * x), -s, u),
            );
            let (a, b) = (extent(p), extent(q));
            if a >= b { (a, b, p) } else { (b, a, q) }
        });
        let least = turned.min_by(|a, b| (a.0 * a.1).total_cmp(&(b.0 * b.1)));
        let (long, wide, way) = least.unwrap_or((0.0, 0.0, u));
        // How much of its length has a fold.
        let along: f64 = self.folds.iter().map(|d| dot(*d, way).abs()).sum();
        Size {
            long: long.max(extent(n)),
            round: false,
            across: (along > 0.5 * long).then_some(wide.max(extent(n))),
        }
    }
}

fn as_solid(count: usize) -> &'static str {
    match count {
        1 => "it as a solid",
        _ => "them as solids",
    }
}

/// "face 3" or "faces 1, 2, 3".
fn named(one: &str, numbers: impl Iterator<Item = u32>) -> String {
    let all: Vec<String> = numbers.map(|n| n.to_string()).collect();
    match all.len() {
        1 => format!("{one} {}", all[0]),
        0..=5 => format!("{one}s {}", all.join(", ")),
        n => format!("{one}s {} and {} more", all[..5].join(", "), n - 5),
    }
}

/// Beams with one cross-section in one member of a frame.
struct Member {
    beams: Vec<BeamId>,
    section: CrossSectionId,
    /// The length of these beams (mm).
    own: f64,
    /// The length over which they can bend (mm).
    length: f64,
}

/// The end of a beam: its place in the frame, and whether it is its end `b`.
type End = (usize, bool);

/// Which end of a beam goes on into which other one, turning by at most `most` degrees: at every point the
/// straightest two first, then the next. No end goes on through a hinge.
fn goes_on(frame: &BeamFrame, most: f64) -> BTreeMap<End, End> {
    let mut at: BTreeMap<BeamPointId, Vec<(End, Point)>> = BTreeMap::new();
    for (i, b) in frame.beams.iter().enumerate() {
        let Some([x, ..]) = frame.axes(b).map(|a| a.map(|v| v.to_array())) else {
            continue;
        };
        for (p, end, hinge) in [(b.a, false, b.hinge_a), (b.b, true, b.hinge_b)] {
            if !hinge {
                let out = if end { x.map(|v| -v) } else { x };
                at.entry(p).or_default().push(((i, end), out));
            }
        }
    }
    let most = most.to_radians().cos() - 1e-9;
    let mut out = BTreeMap::new();
    for there in at.values() {
        let mut pairs: Vec<(i64, bool, End, End)> = Vec::new();
        for (i, (a, x)) in there.iter().enumerate() {
            for (b, y) in &there[i + 1..] {
                let straight = -dot(*x, *y);
                if straight >= most {
                    let other = frame.beams[a.0].section != frame.beams[b.0].section;
                    // Of two as straight as each other the one with the same section.
                    pairs.push((-(1e6 * straight).round() as i64, other, *a, *b));
                }
            }
        }
        pairs.sort_unstable();
        for (_, _, a, b) in pairs {
            if !out.contains_key(&a) && !out.contains_key(&b) {
                out.insert(a, b);
                out.insert(b, a);
            }
        }
    }
    out
}

/// The members of a frame: beams that go on into each other in a line or a smooth curve ([`CURVE`]), also
/// with another cross-section and past other beams. They bend as one, so each has the length of all. Only a
/// piece that is shorter than its own cross-section is high, between others, does not: it has its own
/// length. One entry for every cross-section in a member. `height`: of a cross-section.
fn members(frame: &BeamFrame, height: impl Fn(CrossSectionId) -> f64) -> Vec<Member> {
    let next = goes_on(frame, CURVE);
    let mut done = vec![false; frame.beams.len()];
    let mut out: Vec<Member> = Vec::new();
    // From the ends first; what is left then are rings.
    let starts = (0..frame.beams.len()).flat_map(|i| [(i, false), (i, true)]);
    let ends = starts.clone().filter(|e| !next.contains_key(e));
    for start in ends.chain(starts.clone()) {
        if done[start.0] {
            continue;
        }
        let mut own: Vec<usize> = Vec::new();
        let mut enter = Some(start);
        while let Some((i, end)) = enter.filter(|e| !done[e.0]) {
            done[i] = true;
            own.push(i);
            enter = next.get(&(i, !end)).copied();
        }
        let long = |i: usize| frame.length(&frame.beams[i]).unwrap_or(0.0);
        let whole: f64 = own.iter().map(|i| long(*i)).sum();
        let first = out.len();
        let same = |a: &usize, b: &usize| frame.beams[*a].section == frame.beams[*b].section;
        let pieces = own.chunk_by(same).map(|piece| {
            let length: f64 = piece.iter().map(|i| long(*i)).sum();
            (piece, length)
        });
        for (piece, length) in pieces {
            let Some(section) = frame.beams[piece[0]].section else {
                continue;
            };
            // Too short for the stress to spread over a cross-section that is not that of its neighbours.
            let goes_on = length >= height(section);
            let at = (out[first..].iter()).position(|m| m.section == section);
            let at = at.map_or(out.len(), |k| first + k);
            if at == out.len() {
                out.push(Member {
                    beams: Vec::new(),
                    section,
                    own: 0.0,
                    length: 0.0,
                });
            }
            let m = &mut out[at];
            m.beams.extend(piece.iter().map(|i| frame.beams[*i].id));
            m.own += length;
            m.length = m.length.max(if goes_on { whole } else { length });
        }
    }
    out
}

impl Thin<'_> {
    /// The ratios of all sheets and members, with the warnings; refuses what is too thick or too short.
    /// Needs nothing but the mesh, so it runs before the solution. `joined`: the edges of shell elements
    /// (element, edge) that a joint holds.
    pub fn limits(
        &self,
        project: &Project,
        sheets: &Sheets,
        joined: &[(usize, usize)],
    ) -> Result<Limits, SolveError> {
        let mut out = Vec::new();
        let mut details = Vec::new();
        let mut coarse_edges = false;
        let mut drawn_surfaces = Vec::new();
        let mut stop = Vec::new();
        let folds = self.folds(joined);
        let at_joints: BTreeSet<(usize, usize)> = joined.iter().copied().collect();
        let units = project.display_units;
        let mm = |v: f64| units.value_text(Quantity::Length, v);
        for s in &self.shells {
            let mut own: Vec<(Slenderness, f64)> = Vec::new();
            let regions = self.regions(s.elements.clone(), sheets, &folds);
            let whole: f64 = regions.iter().map(|r| r.area).sum();
            for r in regions {
                let size = r.size(self);
                // The width of a small lip changes little of the whole.
                let across = size.long >= WARN_BELOW * r.thickness
                    && r.area >= DETAIL * whole
                    && size.across.is_some_and(|w| w < ACROSS * r.thickness);
                let one = Slenderness {
                    on: SlenderOn::Sheet {
                        part: s.id,
                        faces: r.faces,
                    },
                    size: size.across.filter(|_| across).unwrap_or(size.long),
                    thickness: r.thickness,
                    round: size.round,
                    across,
                    detail: false,
                    warning: None,
                };
                own.push((one, r.area / whole));
            }
            let found = judge(&mut own);
            let which = |x: &Slenderness| match &x.on {
                SlenderOn::Sheet { faces, .. } => named("face", faces.iter().map(|f| f.0)),
                SlenderOn::Member { .. } => String::new(),
            };
            let sizes = |x: &Slenderness| format!("({} against {})", mm(x.size), mm(x.thickness));
            let long = |x: &Slenderness| if x.round || x.across { "wide" } else { "long" };
            let what = |list: &[usize], limit: f64| {
                let x = &own[worst(&own, list)].0;
                if list.len() == 1 {
                    return format!(
                        "Part '{}' ({}): the sheet is only {} times as {} as it is thick {}.",
                        s.name,
                        which(x),
                        ratio_text(x.ratio()),
                        long(x),
                        sizes(x)
                    );
                }
                let wide = list.iter().any(|i| long(&own[*i].0) == "wide");
                format!(
                    "Part '{}': {} sheets are less than {limit} times as long{} as they are thick. The \
                     worst is {}: only {} times {}.",
                    s.name,
                    list.len(),
                    if wide { " or wide" } else { "" },
                    which(x),
                    ratio_text(x.ratio()),
                    sizes(x)
                )
            };
            if !found.stopped.is_empty() {
                stop.push(format!(
                    "{} That is too thick for a shell. Calculate the part as a solid.",
                    what(&found.stopped, STOP_BELOW)
                ));
            }
            if !found.warned.is_empty() {
                let any =
                    |is: fn(&Slenderness) -> bool| found.warned.iter().any(|i| is(&own[*i].0));
                let across = if any(|x| x.across) {
                    " Short sides at a fold or a joint move more in the calculation than in the real \
                     part when something pushes them sideways."
                } else {
                    ""
                };
                let text = format!(
                    "{} Below {WARN_BELOW} times a shell is less exact, most of all near its corners \
                     and joints.{across} Calculate the part as a solid if the result matters.",
                    what(&found.warned, WARN_BELOW)
                );
                let at = worst(&own, &found.warned);
                own[at].0.warning = Some(text);
            }
            let small = found.small;
            if small > 0 {
                details.push(format!(
                    "Part '{}': {small} small {} less than {WARN_BELOW} times as long as thick. The stress \
                     in {} is less exact.",
                    s.name,
                    if small == 1 { "sheet is" } else { "sheets are" },
                    if small == 1 { "it" } else { "them" }
                ));
            }
            out.extend(own.into_iter().map(|x| x.0));
            drawn_surfaces.extend(self.drawn_surfaces(s));
            let coarse = self.coarse_edges(s, sheets, &at_joints);
            coarse_edges |= coarse.is_some();
            details.extend(coarse.map(|(is, wanted)| {
                format!(
                    "Part '{}': where a curved sheet is held, pushed or meets another one, it bends within a short \
                     distance, and the elements there ({}) are too large for that. The stress at these \
                     edges is lower than it really is. Use elements of about {} there.",
                    s.name,
                    mm(is),
                    mm(wanted)
                )
            }));
        }
        for f in &self.frames {
            let mut own: Vec<(Slenderness, f64)> = Vec::new();
            let height = |id: CrossSectionId| {
                let section = f.sections.iter().find(|s| s.section.id == id);
                section.map_or(f64::NAN, |s| s.height())
            };
            for m in members(f.frame, height) {
                let one = Slenderness {
                    on: SlenderOn::Member {
                        frame: f.frame.id,
                        beams: m.beams,
                    },
                    size: m.length,
                    thickness: height(m.section),
                    round: false,
                    across: false,
                    detail: false,
                    warning: None,
                };
                own.push((one, m.own));
            }
            let whole: f64 = own.iter().map(|x| x.1).sum();
            own.iter_mut().for_each(|x| x.1 /= whole);
            let found = judge(&mut own);
            let name = &f.frame.name;
            let ids = |x: &Slenderness| -> Vec<u32> {
                match &x.on {
                    SlenderOn::Member { beams, .. } => beams.iter().map(|b| b.0).collect(),
                    SlenderOn::Sheet { .. } => Vec::new(),
                }
            };
            let sizes = |x: &Slenderness| format!("({} against {})", mm(x.size), mm(x.thickness));
            let what = |list: &[usize], limit: f64| {
                let x = &own[worst(&own, list)].0;
                // Those that are as short as each other in one list.
                let all = || list.iter().map(|i| &own[*i].0);
                if all().all(|y| y.ratio() < 1.01 * x.ratio()) {
                    let ids: BTreeSet<u32> = all().flat_map(ids).collect();
                    return format!(
                        "'{name}', {}: only {} times as long as the cross-section is high {}.",
                        named("beam", ids.into_iter()),
                        ratio_text(x.ratio()),
                        sizes(x)
                    );
                }
                format!(
                    "'{name}': {} beams are less than {limit} times as long as their \
                     cross-section is high. The worst is {}: only {} times {}.",
                    list.len(),
                    named("beam", ids(x).into_iter()),
                    ratio_text(x.ratio()),
                    sizes(x)
                )
            };
            if !found.stopped.is_empty() {
                stop.push(format!(
                    "{} That is too short for a beam. Calculate {}.",
                    what(&found.stopped, STOP_BELOW),
                    as_solid(found.stopped.len())
                ));
            }
            if !found.warned.is_empty() {
                let text = format!(
                    "{} Below {WARN_BELOW} times a beam is less exact, most of all near its ends \
                     and corners. Calculate {} if the result matters.",
                    what(&found.warned, WARN_BELOW),
                    as_solid(found.warned.len())
                );
                let at = worst(&own, &found.warned);
                own[at].0.warning = Some(text);
            }
            let small = found.small;
            if small > 0 {
                details.push(format!(
                    "'{}': {small} short {} less than {WARN_BELOW} times as long as high. The stress \
                     in {} is less exact.",
                    f.frame.name,
                    if small == 1 { "beam is" } else { "beams are" },
                    if small == 1 { "it" } else { "them" }
                ));
            }
            out.extend(own.into_iter().map(|x| x.0));
        }
        if !stop.is_empty() {
            return Err(SolveError::NotSupported(stop.join(" ")));
        }
        Ok(Limits {
            slenderness: out,
            notes: details,
            coarse_edges,
            drawn_surfaces,
        })
    }

    /// The bending of a curved sheet at an edge that is held falls to nothing within about √(R t) (S. P.
    /// Timoshenko, S. Woinowsky-Krieger, *Theory of Plates and Shells*, 2nd ed., §114–115 — to be
    /// checked). Gives the size of the elements at the worst edge of a part and a better one, where
    /// they are larger than that: then more than 5 % of the stress there is lost, and with 2.7 times
    /// the length more than a quarter (docs/BENCHMARKS.md, section 19).
    ///
    /// R is the radius that the sheet has **along** the edge, as the end of a tube. At a straight edge, as
    /// the long sides of half a tube, nothing holds the sheet that way, and the bending falls off over
    /// a far longer way. The edge can be held by a fixture on it or on the face beside it, by another
    /// sheet, or by a joint (`joined`).
    fn coarse_edges(
        &self,
        s: &super::ShellPart,
        sheets: &Sheets,
        joined: &BTreeSet<(usize, usize)>,
    ) -> Option<(f64, f64)> {
        let mesh = self.mesh;
        let shells = &mesh.shells;
        // The smooth sheets at every node.
        let mut at: BTreeMap<usize, BTreeSet<usize>> = BTreeMap::new();
        for e in s.elements.clone() {
            for n in shells.tris[e] {
                at.entry(n).or_default().insert(sheets.region[e]);
            }
        }
        // The nodes on faces with a fixture, with the directions it holds; none: all.
        let mut faces: BTreeMap<usize, Vec<&[Point]>> = BTreeMap::new();
        for (elements, takes) in &self.face_supports {
            let along: &[Point] = match takes {
                Takes::Along(d) => d,
                Takes::All => &[],
                Takes::Springs(_) => continue,
            };
            for n in elements.iter().flat_map(|e| shells.tris[*e]) {
                faces.entry(n).or_default().push(along);
            }
        }
        let mut worst: Option<(f64, f64, f64)> = None;
        for e in s.elements.clone() {
            let (tri, normals) = (shells.tris[e], shells.normals_of(e));
            let held = |k: usize| {
                let across = |d: &Point| dot(*d, normals[k]).abs() > 0.3;
                let by_face = |list: &&[Point]| list.is_empty() || list.iter().any(across);
                at.get(&tri[k]).is_some_and(|r| r.len() > 1)
                    || (self.edges_held.get(&tri[k])).is_some_and(|list| list.iter().any(across))
                    || (faces.get(&tri[k])).is_some_and(|list| list.iter().any(by_face))
            };
            let held = [0, 1, 2].map(held);
            if held == [true; 3] {
                continue; // on a face with a fixture: it does not bend
            }
            let sides = TRI_EDGES.map(|[a, b]| {
                let way = sub(mesh.nodes[tri[a]], mesh.nodes[tri[b]]);
                let long = norm(way);
                // How much the sheet turns along the edge: the band is only there if it does. Beside the
                // straight edge of a half tube the sheet bends over a longer way.
                (
                    long,
                    dot(sub(normals[a], normals[b]), way).abs() / (long * long),
                )
            });
            let size = sides.iter().map(|x| x.0).sum::<f64>() / 3.0;
            // Along the sides of the element that lie on the edge.
            let on_edge =
                |k: &usize| TRI_EDGES[*k].iter().all(|i| held[*i]) || joined.contains(&(e, *k));
            let bend = (0..3).filter(on_edge).map(|k| sides[k].1);
            let bend = bend.fold(0.0, f64::max);
            let t = shells.face_of(e).map_or(0.0, |f| f.thickness);
            if bend * t < 1e-6 || bend * t > 1.0 / 3.0 {
                continue; // flat, or a tight bend
            }
            let reach = (t / bend).sqrt();
            if size > reach && worst.is_none_or(|w| size / reach > w.0) {
                worst = Some((size / reach, size, 0.5 * reach));
            }
        }
        worst.map(|w| (w.1, w.2))
    }

    /// The sides of the elements where a sheet meets another one at an angle, or where a joint holds its
    /// edge: (element, edge).
    fn folds(&self, joined: &[(usize, usize)]) -> BTreeSet<(usize, usize)> {
        let shells = &self.mesh.shells;
        let mut at: BTreeMap<[usize; 2], Vec<(usize, usize)>> = BTreeMap::new();
        for (e, t) in shells.tris.iter().enumerate() {
            for (k, [a, b]) in TRI_EDGES.into_iter().enumerate() {
                let key = [t[a].min(t[b]), t[a].max(t[b])];
                at.entry(key).or_default().push((e, k));
            }
        }
        let normal = |(e, k): (usize, usize)| {
            let n = shells.normals_of(e);
            let [a, b] = TRI_EDGES[k];
            unit(add_scaled(n[a], 1.0, n[b])).unwrap_or_default()
        };
        let mut out: BTreeSet<(usize, usize)> = joined.iter().copied().collect();
        for there in at.values() {
            let fold = match there.as_slice() {
                [_] => false,
                [a, b] => dot(normal(*a), normal(*b)).abs() < FOLD.to_radians().cos(),
                _ => true,
            };
            if fold {
                out.extend(there);
            }
        }
        out
    }

    fn regions(
        &self,
        elements: std::ops::Range<usize>,
        sheets: &Sheets,
        folds: &BTreeSet<(usize, usize)>,
    ) -> Vec<Region> {
        let mesh = self.mesh;
        let mut place: BTreeMap<usize, usize> = BTreeMap::new();
        let mut out: Vec<Region> = Vec::new();
        for e in elements {
            let face = mesh.shells.face_of(e);
            let at = *place.entry(sheets.region[e]).or_insert_with(|| {
                out.push(Region {
                    faces: Vec::new(),
                    thickness: face.map_or(0.0, |f| f.thickness),
                    area: 0.0,
                    normals: [0.0; 3],
                    places: [0.0; 3],
                    elements: Vec::new(),
                    folds: Vec::new(),
                });
                out.len() - 1
            });
            let r = &mut out[at];
            let [p, q, s] = mesh.shells.tris[e].map(|n| mesh.nodes[n]);
            // The corners go round so that this points to the top.
            let n = cross(sub(q, p), sub(s, p)).map(|v| 0.5 * v);
            let area = norm(n);
            r.area += area;
            r.normals = add_scaled(r.normals, 1.0, n);
            for x in [p, q, s] {
                r.places = add_scaled(r.places, area / 3.0, x);
            }
            r.elements.push(e);
            for (_, k) in folds.range((e, 0)..(e, 3)) {
                let [a, b] = TRI_EDGES[*k].map(|i| mesh.nodes[mesh.shells.tris[e][i]]);
                r.folds.push(sub(b, a));
            }
            if let Some(f) = face.map(|f| mesh.cad_face(f.face).1)
                && r.faces.last() != Some(&f)
                && !r.faces.contains(&f)
            {
                r.faces.push(f);
            }
        }
        out
    }

    /// How much farther a frame would move if its corners gave way as real thin walls do; `None` if that
    /// is little.
    ///
    /// # Which moment
    /// Only a moment that one member **hands to another one** makes a corner give way. Beams that go
    /// straight on through a point are one member there: what goes along them bends no wall, whatever
    /// else ends at the point. Such a member takes over the difference of the moments on its two sides.
    ///
    /// # With a number
    /// Two equal members that end at a point, where the way turns by up to [`SHARP`], give way there like
    /// some more length k h of the members, h the height of the section. k was measured on solids at a
    /// right angle, once cut at 45° and once standing on each other, without stiffening plates
    /// (docs/BENCHMARKS.md, section 19; the softer of the two counts). At other angles it goes with the
    /// square of the sine: measured at 20° to 110°. Then
    ///
    /// ```text
    ///   extra work = Σ over the ends  ¼ h/(E I) (k M_f² + ½ (M_f² − M²)),
    ///   share = extra work / work of the frame
    /// ```
    ///
    /// M is the moment in the middle of the corner and M_f that at the face of the other member, half a height
    /// away, in the plane of the two members or out of it. The walls get M_f only; the second term is what the
    /// beams bend on the way through the corner, which k does not have in it. (Without it a rail with a
    /// load along it, whose moment falls off fast, had twice the number.) For one load the share is that of
    /// the movement at the load. Each of the two ends counts for half a corner.
    ///
    /// # Without a number
    /// Every other joint at a thin-walled member: more than two members, two that are not equal, or a way that
    /// turns back sharply. The wall of a member can give way much more than a corner does (up to 3.7
    /// times the whole movement on the solids), and how much depends on all sizes. [`wall_gives`] is a
    /// rough estimate, only to leave out joints where it matters little. The text then says that there
    /// is no number.
    pub(super) fn soft_corners(&self, f: &Frame, u: &[f64]) -> Option<SoftCorners> {
        /// The end of a beam at a point: where it goes from there, the moment that the point puts on
        /// it, the same half a height outside the point, and its section.
        struct Meets<'s> {
            end: End,
            out: Point,
            moment: Point,
            outside: Point,
            section: &'s SectionUse<'s>,
        }
        let beams = &f.frame.beams;
        let place: BTreeMap<BeamId, usize> =
            beams.iter().enumerate().map(|(i, b)| (b.id, i)).collect();
        let ends: BTreeMap<usize, BeamPointId> =
            f.mesh.points.iter().map(|(p, n)| (*n, *p)).collect();
        let mut at: BTreeMap<BeamPointId, Vec<Meets>> = BTreeMap::new();
        let mut work = 0.0;
        for r in &self.rods[f.rods.clone()] {
            let section = &f.sections[r.section];
            let values = &section.values;
            let (e, g) = (f.elastic.youngs_modulus, f.elastic.shear_modulus);
            let both = end_forces(self, r, u);
            let mean = |a: f64, b: f64| (a * a + a * b + b * b) / 3.0;
            let [p, q] = both;
            let i = [values.second_moment_y, values.second_moment_z];
            work += 0.5
                * r.beam.length
                * (mean(p.moment_y, q.moment_y) / (e * i[0])
                    + mean(p.moment_z, q.moment_z) / (e * i[1])
                    + mean(p.torque, q.torque) / (g * values.torsion_constant)
                    + mean(p.axial, q.axial) / (e * values.area));
            let Some(beam) = place.get(&r.id) else {
                continue;
            };
            for k in 0..2 {
                let Some(point) = ends.get(&r.nodes[k]).filter(|_| !r.hinges[k]) else {
                    continue;
                };
                // The forces inside are what the rest puts on the part before a cut.
                let sign = if k == 0 { -1.0 } else { 1.0 };
                let [x, y, z] = r.beam.axes;
                let moment = |m: &Forces| -> Point {
                    std::array::from_fn(|c| {
                        sign * (m.torque * x[c] + m.moment_y * y[c] + m.moment_z * z[c])
                    })
                };
                let far = (0.5 * section.height()).min(r.beam.length);
                let far = if k == 0 { far } else { r.beam.length - far };
                at.entry(*point).or_default().push(Meets {
                    end: (*beam, k == 1),
                    out: if k == 0 { x } else { x.map(|v| -v) },
                    moment: moment(&both[k]),
                    outside: moment(&r.beam.forces_at(&both[0], r.line, far)),
                    section,
                });
            }
        }
        let next = goes_on(f.frame, CORNER);
        let young = f.elastic.youngs_modulus;
        let (mut extra, mut rough) = (0.0, 0.0);
        let mut unknown: Vec<(f64, BeamPointId)> = Vec::new();
        for (point, list) in &at {
            // The members, each with the moment it takes over.
            let mut members: Vec<(Vec<&Meets>, Point)> = Vec::new();
            for m in list {
                let with = next.get(&m.end);
                match members.iter_mut().find(|x| Some(&x.0[0].end) == with) {
                    Some((own, sum)) => {
                        own.push(m);
                        *sum = add_scaled(*sum, 1.0, m.moment);
                    }
                    None => members.push((vec![m], m.moment)),
                }
            }
            // One that hands over next to nothing, as a rail without a load, bends no wall.
            let most = members.iter().map(|x| norm(x.1)).fold(0.0, f64::max);
            members.retain(|x| norm(x.1) > IDLE * most);
            if members.len() < 2 {
                continue;
            }
            // What the moment `m` does with softness `c` in the plane with the normal n and out of it.
            let gives = |m: Point, n: Point, c: [f64; 2]| {
                let inside = dot(m, n).powi(2);
                0.5 * (c[0] * inside + c[1] * (dot(m, m) - inside).max(0.0)) / young
            };
            let mut here = 0.0;
            if let [(a, ma), (b, mb)] = members.as_slice()
                && let ([a], [b]) = (a.as_slice(), b.as_slice())
                && a.section.section.shape == b.section.section.shape
                && let Some(n) = unit(cross(a.out, b.out))
            {
                let i = &a.section.values;
                let k = a.section.height() / i.second_moment_y.max(i.second_moment_z);
                let turn = turn(a.out, b.out);
                let own = give(&a.section.section.shape, turn).map(|v| v * k * turn.sin().powi(2));
                // The way through the corner itself is in the beams already, with the moment there.
                let less = |m: Point, far: Point| 0.25 * k / young * (dot(m, m) - dot(far, far));
                let both = 0.5
                    * (gives(a.outside, n, own) + gives(b.outside, n, own)
                        - less(*ma, a.outside)
                        - less(*mb, b.outside));
                let shape = &a.section.section.shape;
                // I sections were measured at a right angle only.
                let measured = !matches!(shape, SectionShape::ISection { .. }) || square(turn);
                if measured && turn <= SHARP.to_radians() {
                    extra += both;
                    continue;
                }
                here += BACK * both;
            } else {
                // Every member that ends here presses on the walls of the others.
                for (i, (own, moment)) in members.iter().enumerate().filter(|(_, m)| m.0.len() == 1)
                {
                    let own = own[0];
                    let others = members.iter().enumerate().filter(|(j, _)| *j != i);
                    let softest = others.flat_map(|(_, (other, _))| other).map(|other| {
                        let n = cross(own.out, other.out);
                        let Some(way) = unit(n) else { return 0.0 };
                        let wall = wall_gives(own.section.height(), &other.section.section.shape);
                        gives(*moment, way, wall.map(|c| c * dot(n, n)))
                    });
                    here += softest.fold(0.0, f64::max);
                }
            }
            rough += here;
            unknown.push((here, *point));
        }
        let share = f64::max(extra, 0.0) / work;
        let measured = share > SOFT;
        // Those that make up most of it.
        let mut points: Vec<BeamPointId> = (unknown.into_iter())
            .filter(|(own, _)| rough > SOFT * work && *own > 0.1 * rough)
            .map(|x| x.1)
            .collect();
        points.sort_unstable();
        if !measured && points.is_empty() {
            return None;
        }
        let name = &f.frame.name;
        let mut text = Vec::new();
        if measured {
            text.push(format!(
                "'{name}': its corners are calculated as stiff, but the walls of its cross-sections are \
                 thin and give way there. The real movement can be about {:.0} % larger, if the corners \
                 have no stiffening plates. This is an estimate, and not in the results.",
                100.0 * share
            ));
        }
        if !points.is_empty() {
            text.push(format!(
                "'{name}': thin walls meet at {}. The joint there is calculated as stiff, but it can be \
                 softer than calculated, and then the beams move more. SimpleSim has no number for this \
                 kind of joint. Calculate the joint as a solid if the movement matters.",
                named("point", points.iter().map(|p| p.0))
            ));
        }
        Some(SoftCorners {
            frame: f.frame.id,
            share: if measured { share } else { 0.0 },
            without_number: points,
            text: text.join(" "),
        })
    }
}

/// By how much the way from one beam to the next turns (rad): 0 when it goes straight on. Both directions
/// point away from the corner.
fn turn(a: Point, b: Point) -> f64 {
    norm(cross(a, b)).atan2(-dot(a, b))
}

/// About a right angle.
fn square(turn: f64) -> bool {
    (turn.to_degrees() - 90.0).abs() <= 15.0
}

/// C of the wall of a member (mm⁻³) for a moment M of another member of height `own` that stands on it: it turns
/// there by C M/E. In the plane of the two and out of it.
///
/// Rough, from 12 T joints of round and square tubes (docs/BENCHMARKS.md, section 19), where C t³ was 0.02
/// to 0.06 in the plane of round tubes and 0.02 to 0.27 otherwise, the more the thinner the member that
/// stands on it. Nothing gave way with a wall of a fifth of the height.
fn wall_gives(own: f64, shape: &SectionShape) -> [f64; 2] {
    use SectionShape::*;
    let (height, wall, round) = match *shape {
        RoundTube { diameter, wall } => (diameter, wall, true),
        RectangularTube {
            height,
            width,
            wall,
        } => (height.max(width), wall, false),
        ISection {
            height,
            web,
            flange,
            ..
        } => (height, web.min(flange), false),
        _ => return [0.0; 2],
    };
    let thin = ((height / wall - 5.0) / 5.0).clamp(0.0, 1.0);
    let narrow = (1.0 - own / height).max(0.0);
    let of = |more: f64| thin * (0.03 + more * narrow) / wall.powi(3);
    [of(if round { 0.04 } else { 0.3 }), of(0.3)]
}

/// k in the plane of a corner and out of it, by the height h over the wall t; see
/// [`Thin::soft_corners`]. Measured at h/t = 5, 10 and 20, and nothing at 5; larger ones follow the same
/// curve. An I section gives way in its own plane only: out of it, the beam model is too soft already.
///
/// `turn` (rad): members that stand on each other were measured at a right angle only. That matters for a
/// rectangular tube out of the plane, which then gives way twice as much as when both are cut.
fn give(shape: &SectionShape, turn: f64) -> [f64; 2] {
    use SectionShape::*;
    let of = |thin: f64, [a, p, b, q]: [f64; 4]| {
        let x = ((thin - 5.0) / 5.0).max(0.0);
        [a * x.powf(p), b * x.powf(q)]
    };
    match *shape {
        RoundTube { diameter, wall } => of(diameter / wall, [1.6, 1.0, 1.0, 1.24]),
        RectangularTube {
            height,
            width,
            wall,
        } => {
            let across = if square(turn) { 3.5 } else { 1.75 };
            of(height.max(width) / wall, [0.9, 0.4, across, 1.35])
        }
        ISection {
            height,
            web,
            flange,
            ..
        } => of(height / web.min(flange), [1.3, 0.3, 0.0, 1.0]),
        _ => [0.0; 2],
    }
}

/// What [`judge`] found, by the place in the list.
struct Judged {
    /// How many details are below the limit for a warning.
    small: usize,
    warned: Vec<usize>,
    stopped: Vec<usize>,
}

/// Marks the details, and finds the others that are below the limits. The numbers with the sheets or
/// members: their share of the part or frame.
fn judge(list: &mut [(Slenderness, f64)]) -> Judged {
    // Most of the part or frame is above a limit.
    let most = |limit: f64| {
        let above = list.iter().filter(|(x, _)| x.ratio() >= limit);
        above.map(|x| x.1).sum::<f64>() > 0.5
    };
    let (no_stop, no_warning) = (most(STOP_BELOW), most(WARN_BELOW));
    let mut out = Judged {
        small: 0,
        warned: Vec::new(),
        stopped: Vec::new(),
    };
    for (i, (x, share)) in list.iter_mut().enumerate() {
        if x.ratio().is_nan() || x.ratio() >= WARN_BELOW {
            continue;
        }
        // The width of a sheet that is long enough only warns.
        let stops = x.ratio() < STOP_BELOW && !x.across;
        if *share < DETAIL && if stops { no_stop } else { no_warning } {
            x.detail = true;
            out.small += 1;
        } else if stops {
            out.stopped.push(i);
        } else {
            out.warned.push(i);
        }
    }
    out
}

/// The one with the smallest ratio.
fn worst(own: &[(Slenderness, f64)], list: &[usize]) -> usize {
    let ratio = |i: &usize| own[*i].0.ratio();
    (list.iter().copied())
        .min_by(|a, b| ratio(a).total_cmp(&ratio(b)))
        .unwrap_or(0)
}

/// Rounded down but for the last digits, so that 9.96 is not "10 times".
fn ratio_text(ratio: f64) -> String {
    let r = (10.0 * ratio + 0.01).floor() / 10.0;
    let below = |limit: f64| {
        if ratio < limit {
            limit - 0.1
        } else {
            f64::INFINITY
        }
    };
    format!("{:.1}", r.min(below(WARN_BELOW)).min(below(STOP_BELOW))).replace(".0", "")
}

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
//! because the calculation bends it up to the middle of the other sheet. The width goes up to there too,
//! whichever side of a solid was picked. Below [`ACROSS`] times the thickness there is a warning, never a stop. A
//! lip with less than [`DETAIL`] of the part has none. For wider ones the results decide: how much too soft
//! the corners are goes by the moment that they pass on, and [`super::sheet_corners`] tells it from about 10 % on. A
//! rib that carries along its length has no such moment, and no note.
//!
//! # Beams
//! Length against height, the larger side of the section, of every **member**: beams that go on into each
//! other in one line or a smooth curve (up to [`CURVE`] from one to the next), also with another
//! cross-section and through points where others join them. A cross-bar near the end of a post does not
//! make a short beam out of the post's end, nor does a step in a shaft. Only a piece that is shorter than its
//! own cross-section is high does not go on into its neighbours: the stress cannot spread over it (a
//! row of such collars is 17 % too stiff). At a true corner a member ends.
//!
//! **Between two supports** a member counts by the length from one to the other, as it would without the rest:
//! a free end beyond a support does not make the span more slender. Against solids spans of 1.5, 2, 2.5 and 5 times
//! the height move 32, 22, 16 and 6 % too much. The rest of the member has the length of all. A support is a
//! point where a fixture stops the movement across the beam; other beams and joints are none.
//! A short span is a detail (below) only if it also does less than [`DETAIL`] of the work of the frame. That is
//! known after the solution, so such a one is refused then.
//!
//! **A step to a much thicker beam** has nothing to do with the length: a thin neck in a long shaft bends
//! as a beam does, but the thick beam gives way round its end. [`Thin::soft_corners`] estimates that.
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

use super::Thin;
use super::frames::{Frame, SectionUse};
use super::push::Takes;
use super::report::{Sheets, end_forces};
use super::sheet_corners::GIVES;
use crate::beam::{Forces, Material};
use crate::coupling::cross;
use crate::element2d::TRI_EDGES;
use crate::solve::SolveError;
use crate::surface::{add_scaled, dot, norm, sub, unit};
use simplesim_core::beams::BeamFrame;
use simplesim_core::cross_section::SectionShape;
use simplesim_core::run::Point;
use simplesim_core::thin_results::{
    CoveredLoad, PushedSide, STOP_BELOW, SlenderOn, Slenderness, SoftCorners, WARN_BELOW,
    WORTH_TELLING,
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
/// Beams that meet at less than this sine go on into each other.
const LEAST_SINE: f64 = 0.35;
/// How much too much a span that is pushed in its middle moves, times (length/height)^1.5: fits the spans of 1.5 to
/// 5 heights between two fixtures in docs/BENCHMARKS.md, section 19, within 2 %.
const SHORT_SPAN: f64 = 0.614;
/// Tubes up to this many times as high as their wall is thick meet in a block too, but one that gives way more:
/// [`GIVES`] for these.
const THICK_TUBE: f64 = 5.0 + 1e-9;
const TUBES_GIVE: f64 = 0.33;
/// See [`Lands::dents`].
const DENT: f64 = 0.12;
/// A step to an open section that is larger by less than this is none.
const SMALL_STEP: f64 = 0.9;
/// How much more an open section gives way than a block, and a block below an open section than below a stamp as large
/// as that. Rough and only to leave out what matters little (docs/BENCHMARKS.md, section 19).
const ON_OPEN: f64 = 5.0;
const OF_OPEN: f64 = 2.0;
/// Extra movement below this share is not told.
const SOFT: f64 = 0.05;

/// What [`Thin::limits`] finds.
pub(crate) struct Limits {
    pub slenderness: Vec<Slenderness>,
    pub notes: Vec<String>,
    /// Where a pressure pushes on a side with another area than the drawn surface.
    pub pushed_sides: Vec<PushedSide>,
    /// Where a pressure does not count below the edges of sheets that stand on the face.
    pub covered: Vec<CoveredLoad>,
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
        let over = |places: &[Point], d: Point| {
            let all = places.iter().map(|p| dot(*p, d));
            let (lo, hi) = all.fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), x| {
                (a.min(x), b.max(x))
            });
            hi - lo
        };
        let extent = |d: Point| over(&places, d);
        // Its width only goes to where its middle ends: at a fold that is where it meets the middle of the
        // other sheet, half a thickness before the edge of a face picked on the outside.
        let wide = |d: Point| {
            let middles = (self.elements.iter()).filter_map(|e| thin.middle_of(*e));
            let middles: Vec<Point> = middles.flat_map(|(m, _)| m.into_iter().take(3)).collect();
            over(&middles, d)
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
            if a >= b { (a, b, p, q) } else { (b, a, q, p) }
        });
        let least = turned.min_by(|a, b| (a.0 * a.1).total_cmp(&(b.0 * b.1)));
        let (long, _, way, side) = least.unwrap_or((0.0, 0.0, u, v));
        // How much of its length has a fold.
        let along: f64 = self.folds.iter().map(|d| dot(*d, way).abs()).sum();
        Size {
            long: long.max(extent(n)),
            round: false,
            across: (along > 0.5 * long).then(|| wide(side).max(wide(n))),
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
    /// They are between two supports, and the member goes on beyond one of them.
    between: bool,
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
/// with another cross-section and past other beams. They bend as one, so each has the length of all, but
/// for two kinds:
/// * beams between two supports have the length between these two;
/// * a piece that is shorter than its own cross-section is high, between others, has its own length.
///
/// One entry for every cross-section in a member or between two supports. `height`: of a cross-section;
/// `held`: the directions in which a support stops a point; `rests`: whether one holds a beam along its
/// length, so that it does not bend.
fn members<'h>(
    frame: &BeamFrame,
    height: impl Fn(CrossSectionId) -> f64,
    held: impl Fn(BeamPointId) -> &'h [Point],
    rests: impl Fn(BeamId) -> bool,
) -> Vec<Member> {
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
        // The points along it, one more than beams.
        let mut along: Vec<BeamPointId> = Vec::new();
        let mut enter = Some(start);
        while let Some((i, end)) = enter.filter(|e| !done[e.0]) {
            done[i] = true;
            own.push(i);
            let b = &frame.beams[i];
            let (first, last) = if end { (b.b, b.a) } else { (b.a, b.b) };
            if along.is_empty() {
                along.push(first);
            }
            along.push(last);
            enter = next.get(&(i, !end)).copied();
        }
        let long = |i: usize| frame.length(&frame.beams[i]).unwrap_or(0.0);
        let sum = |list: &[usize]| list.iter().map(|i| long(*i)).sum::<f64>();
        let whole = sum(&own);
        // For every beam the length that it bends over, and between which supports it is.
        let mut bends = vec![(whole, None); own.len()];
        let stops: Vec<Vec<Point>> = (0..along.len())
            .map(|k| {
                let beam = &frame.beams[own[k.min(own.len() - 1)]];
                let x = frame.axes(beam).map(|a| a[0].to_array());
                x.map_or_else(Vec::new, |x| across(held(along[k]), x))
            })
            .collect();
        for (k, here) in stops.iter().enumerate() {
            // The last support before it that stops the same way.
            let same = |j: &usize| {
                (stops[*j].iter()).any(|a| here.iter().any(|b| dot(*a, *b).abs() > 0.9))
            };
            let Some(j) = (0..k).rev().find(same) else {
                continue;
            };
            let over = sum(&own[j..k]);
            if own[j..k].iter().all(|i| rests(frame.beams[*i].id)) {
                continue;
            }
            for to in bends[j..k].iter_mut().filter(|to| over < to.0) {
                *to = (over, Some(j));
            }
        }
        let first = out.len();
        let mut spans: Vec<Option<usize>> = Vec::new();
        let same = |a: &usize, b: &usize| frame.beams[*a].section == frame.beams[*b].section;
        let mut k = 0;
        for piece in own.chunk_by(same) {
            let length = sum(piece);
            for i in piece {
                let (over, span) = bends[k];
                k += 1;
                let Some(section) = frame.beams[*i].section else {
                    continue;
                };
                // Too short for the stress to spread over a cross-section that is not that of its neighbours.
                let goes_on = length >= height(section);
                let at = (first..out.len())
                    .find(|n| out[*n].section == section && spans[*n - first] == span);
                let at = at.unwrap_or_else(|| {
                    out.push(Member {
                        beams: Vec::new(),
                        section,
                        own: 0.0,
                        length: 0.0,
                        between: over < whole,
                    });
                    spans.push(span);
                    out.len() - 1
                });
                let m = &mut out[at];
                m.beams.push(frame.beams[*i].id);
                m.own += long(*i);
                m.length = m.length.max(if goes_on { over } else { length });
            }
        }
    }
    out
}

/// The parts of some directions square to a beam along `x`, for those that are mostly so (length 1).
fn across(directions: &[Point], x: Point) -> Vec<Point> {
    (directions.iter())
        .map(|d| add_scaled(*d, -dot(*d, x), x))
        .filter(|d| norm(*d) > 0.5)
        .filter_map(unit)
        .collect()
}

impl Thin<'_> {
    /// The ratios of all sheets and members, with the warnings; refuses what is too thick or too short.
    /// Needs nothing but the mesh, so it runs before the solution. The numbers of the members come with
    /// [`Thin::add_members`] after it. `joined`: the edges of shell elements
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
        let mut pushed_sides = Vec::new();
        let mut covered = Vec::new();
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
            let small = found.small.len();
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
            pushed_sides.extend(self.pushed_sides(s));
            covered.extend(self.covered(s));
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
        if let Err(SolveError::NotSupported(why)) = self.members_of_frames(project, None) {
            stop.push(why);
        }
        if !stop.is_empty() {
            return Err(SolveError::NotSupported(stop.join(" ")));
        }
        Ok(Limits {
            slenderness: out,
            notes: details,
            coarse_edges,
            pushed_sides,
            covered,
        })
    }

    /// The same for the members of the frames, with their notes on details. `u`: the movements, after the solution; then
    /// a span between two supports counts by the work that it does too.
    fn members_of_frames(
        &self,
        project: &Project,
        u: Option<&[f64]>,
    ) -> Result<(Vec<Slenderness>, Vec<String>), SolveError> {
        let units = project.display_units;
        let mm = |v: f64| units.value_text(Quantity::Length, v);
        let (mut out, mut details, mut stop) = (Vec::new(), Vec::new(), Vec::new());
        for f in &self.frames {
            let mut own: Vec<(Slenderness, f64)> = Vec::new();
            let height = |id: CrossSectionId| {
                let section = f.sections.iter().find(|s| s.section.id == id);
                section.map_or(f64::NAN, |s| s.height())
            };
            let held = |p: BeamPointId| {
                let node = f.mesh.points.get(&p);
                (node.and_then(|n| self.beams_held.get(n))).map_or(&[][..], Vec::as_slice)
            };
            let rests = |b: BeamId| self.held_along.contains(&(f.frame.id, b));
            // Those between two supports of a longer member.
            let mut between: BTreeSet<usize> = BTreeSet::new();
            for m in members(f.frame, height, held, rests) {
                if m.between {
                    between.insert(own.len());
                }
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
            if let Some(u) = u {
                // A short span is no detail if the loads act on it and not on the long rest: a free end that
                // only hangs on it does nothing.
                let mut work: BTreeMap<BeamId, f64> = BTreeMap::new();
                for rod in &self.rods[f.rods.clone()] {
                    *work.entry(rod.id).or_default() += f.work(rod, &end_forces(self, rod, u));
                }
                let all = work.values().sum::<f64>().max(f64::MIN_POSITIVE);
                for (_, x) in own
                    .iter_mut()
                    .enumerate()
                    .filter(|(i, _)| between.contains(i))
                {
                    if let SlenderOn::Member { beams, .. } = &x.0.on {
                        let own: f64 = beams.iter().filter_map(|b| work.get(b)).sum();
                        x.1 = x.1.max(own / all);
                    }
                }
            }
            let found = judge(&mut own);
            let name = &f.frame.name;
            let ids = |x: &Slenderness| -> Vec<u32> {
                match &x.on {
                    SlenderOn::Member { beams, .. } => beams.iter().map(|b| b.0).collect(),
                    SlenderOn::Sheet { .. } => Vec::new(),
                }
            };
            // A member can be of several beams.
            let count = |list: &[usize]| list.iter().map(|i| ids(&own[*i].0).len()).sum::<usize>();
            let small = count(&found.small);
            let supports = |list: &[usize]| {
                if list.iter().any(|i| between.contains(i)) {
                    " Between two supports only the length from one to the other counts."
                } else {
                    ""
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
                    count(list),
                    named("beam", ids(x).into_iter()),
                    ratio_text(x.ratio()),
                    sizes(x)
                )
            };
            if !found.stopped.is_empty() {
                stop.push(format!(
                    "{}{} That is too short for a beam. Calculate {}.",
                    what(&found.stopped, STOP_BELOW),
                    supports(&found.stopped),
                    as_solid(count(&found.stopped))
                ));
            }
            if !found.warned.is_empty() {
                let text = format!(
                    "{}{} Below {WARN_BELOW} times a beam is less exact, most of all near its ends \
                     and corners. Calculate {} if the result matters.",
                    what(&found.warned, WARN_BELOW),
                    supports(&found.warned),
                    as_solid(count(&found.warned))
                );
                let at = worst(&own, &found.warned);
                own[at].0.warning = Some(text);
            }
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
        Ok((out, details))
    }

    /// Adds the members of the frames to `limits`, when the movements `u` are known.
    pub fn add_members(
        &self,
        project: &Project,
        limits: &mut Limits,
        u: &[f64],
    ) -> Result<(), SolveError> {
        let (all, notes) = self.members_of_frames(project, Some(u))?;
        limits.slenderness.extend(all);
        limits.notes.extend(notes);
        Ok(())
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

    /// The work of bending, twisting and shearing a beam from its end (`true`: its end b) over the length `over`; below zero if
    /// that is.
    fn work_beside(&self, f: &Frame, u: &[f64], (beam, back): (BeamId, bool), over: f64) -> f64 {
        let own = self.rods[f.rods.clone()].iter().filter(|r| r.id == beam);
        let mut own: Vec<&super::frames::Rod> = own.collect();
        if back {
            own.reverse();
        }
        // Not over the middle: the other end has its own.
        let long: f64 = own.iter().map(|r| r.beam.length).sum();
        let mut left = over.abs().min(0.5 * long);
        let mut work = 0.0;
        for r in own {
            if left <= 0.0 {
                break;
            }
            let part = left.min(r.beam.length);
            let both = end_forces(self, r, u);
            let [from, to] = match back {
                false => [0.0, part],
                true => [r.beam.length - part, r.beam.length],
            };
            let ends = [from, to].map(|x| Forces {
                axial: 0.0,
                ..r.beam.forces_at(&both[0], r.line, x)
            });
            work += (f.work(r, &ends) + f.shear_work(r, &ends)) * part / r.beam.length;
            left -= part;
        }
        work * over.signum()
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
    ///
    /// # Steps
    /// Where a beam goes on as a thicker one, see [`Step`].
    ///
    /// # Blocks
    /// Where solid bars meet, the material is a block as thick as all of them, which hardly bends, but every beam bends in
    /// the calculation up to the point. That is the same as at the corners of sheets
    /// ([`super::sheet_corners`]), with the same numbers for how much the block gives way. Thin walls give way
    /// about as much as this or more, so thinner tubes than [`THICK_TUBE`] and open sections are left out.
    pub(super) fn soft_corners(&self, f: &Frame, u: &[f64], moved: bool) -> Option<SoftCorners> {
        /// The end of a beam at a point: where it goes from there, the moment that the point puts on
        /// it, the same half a height outside the point, and its section.
        struct Meets<'s> {
            end: End,
            out: Point,
            moment: Point,
            outside: Point,
            section: &'s SectionUse<'s>,
            axes: [Point; 3],
            /// The pull along the beam there.
            axial: f64,
            /// The force square to the beam that the point puts on it.
            push: Point,
        }
        impl Meets<'_> {
            /// Half of the section in a direction square to the beam.
            fn half(&self, way: Point) -> f64 {
                match (self.section.section.shape, self.axes) {
                    (SectionShape::Rectangle { height, width }, [_, y, z]) => {
                        0.5 * (height * dot(way, y).abs() + width * dot(way, z).abs())
                    }
                    _ => 0.5 * self.section.height(),
                }
            }
        }
        let beams = &f.frame.beams;
        let place: BTreeMap<BeamId, usize> =
            beams.iter().enumerate().map(|(i, b)| (b.id, i)).collect();
        let ends: BTreeMap<usize, BeamPointId> =
            f.mesh.points.iter().map(|(p, n)| (*n, *p)).collect();
        let mut at: BTreeMap<BeamPointId, Vec<Meets>> = BTreeMap::new();
        let mut landing: BTreeMap<BeamPointId, Vec<Lands>> = BTreeMap::new();
        let mut work = 0.0;
        for r in &self.rods[f.rods.clone()] {
            let section = &f.sections[r.section];
            let both = end_forces(self, r, u);
            work += f.work(r, &both);
            let Some(beam) = place.get(&r.id) else {
                continue;
            };
            for k in 0..2 {
                let Some(point) = ends.get(&r.nodes[k]) else {
                    continue;
                };
                // The forces inside are what the rest puts on the part before a cut.
                let sign = if k == 0 { -1.0 } else { 1.0 };
                let [x, y, z] = r.beam.axes;
                let force = [both[k].axial, both[k].shear_y, both[k].shear_z];
                landing.entry(*point).or_default().push(Lands {
                    end: (*beam, k == 1),
                    axes: r.beam.axes,
                    force: std::array::from_fn(|c| {
                        force[0] * x[c] + force[1] * y[c] + force[2] * z[c]
                    }),
                    shape: section.section.shape,
                });
                if r.hinges[k] {
                    continue;
                }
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
                    axes: r.beam.axes,
                    axial: both[k].axial,
                    push: std::array::from_fn(|c| {
                        sign * (both[k].shear_y * y[c] + both[k].shear_z * z[c])
                    }),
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
        // Steps from one beam to a thicker one that goes on in the same line.
        let mut stepped: Vec<(f64, BeamPointId)> = Vec::new();
        for (point, list) in &at {
            for a in list {
                let on = next.get(&a.end);
                let Some(b) = on.and_then(|e| list.iter().find(|b| b.end == *e)) else {
                    continue;
                };
                let (thin, thick) = (&a.section.section.shape, &b.section.section.shape);
                let Some(step) = Step::of(thin, thick) else {
                    continue;
                };
                let along = a.axes.map(|x| dot(a.moment, x));
                if open(thin) || open(thick) {
                    // On an open section the thin one presses on a web or a flange, which bends far more than a
                    // block. One that is open itself holds a block with thin walls only.
                    if step.mean() < SMALL_STEP {
                        let more = if open(thick) { ON_OPEN } else { OF_OPEN };
                        let own = more * step.whole(along, a.axial, &f.elastic);
                        rough += own;
                        unknown.push((own, *point));
                    }
                    continue;
                }
                let own = step.work(along, a.axial, &f.elastic);
                if own <= 0.0 {
                    continue;
                }
                if hollow(thick) {
                    // How the thin one is joined to a wall is not known, but it is not stiffer than on a
                    // solid bar.
                    rough += own;
                    unknown.push((own, *point));
                } else {
                    stepped.push((own, *point));
                }
            }
        }
        let steps = stepped.iter().map(|x| x.0).sum::<f64>() / work;
        // Joints of solid bars: each beam is a block there, but bends in the calculation.
        let mut blocks: Vec<f64> = Vec::new();
        for list in at.values() {
            let kinds: Option<Vec<bool>> = (list.iter())
                .map(|m| thick_tube(&m.section.section.shape))
                .collect();
            let Some(kinds) = kinds else {
                continue;
            };
            let gives = if kinds.contains(&true) {
                TUBES_GIVE
            } else {
                GIVES[usize::from(list.len() > 2)]
            };
            for m in list {
                let deepest = (list.iter())
                    .filter_map(|o| {
                        let along = dot(m.out, o.out);
                        let across = add_scaled(m.out, -along, o.out);
                        let sine = norm(across);
                        let way = unit(across).filter(|_| sine > LEAST_SINE)?;
                        // Half of the other one, and of this one in the same plane.
                        let half = o.half(way) / sine;
                        let own = m.half(unit(add_scaled(o.out, -along, m.out))?);
                        Some((half, own))
                    })
                    .max_by(|a, b| a.0.total_cmp(&b.0));
                if let Some((half, own)) = deepest {
                    let give = gives * (half + own);
                    let end = (beams[m.end.0].id, m.end.1);
                    blocks.push(self.work_beside(f, u, end, half - give));
                }
            }
        }
        // Short spans that are pushed between two of these joints: as between fixtures.
        let whole = |beam: usize| -> f64 {
            let own = self.rods[f.rods.clone()].iter();
            own.filter(|r| r.id == beams[beam].id)
                .map(|r| {
                    let ends = end_forces(self, r, u);
                    f.work(r, &ends) + f.shear_work(r, &ends)
                })
                .sum()
        };
        let find = |e: End| at.values().flatten().find(|m| m.end == e);
        let mut done = vec![false; beams.len()];
        let starts = (0..beams.len()).flat_map(|i| [(i, false), (i, true)]);
        for start in starts.filter(|e| !next.contains_key(e)) {
            // The beams of a member in one line, and at every point what is put on it there.
            let mut own: Vec<usize> = Vec::new();
            let mut pushes: Vec<(BeamPointId, Point, bool)> = Vec::new();
            let mut enter = Some(start);
            while let Some(end) = enter.filter(|e| !done[e.0]) {
                done[end.0] = true;
                own.push(end.0);
                for (e, first) in [(end, true), ((end.0, !end.1), false)] {
                    let b = &beams[e.0];
                    let point = if e.1 { b.b } else { b.a };
                    let push = find(e).map_or([0.0; 3], |m| m.push);
                    match pushes.last_mut().filter(|_| first) {
                        Some(last) => last.1 = add_scaled(last.1, 1.0, push),
                        None => pushes.push((point, push, false)),
                    }
                }
                enter = next.get(&(end.0, !end.1)).copied();
            }
            for (k, p) in pushes.iter_mut().enumerate() {
                let ends = usize::from(k > 0) + usize::from(k < own.len());
                p.2 = at.get(&p.0).is_some_and(|l| l.len() > ends);
            }
            let mut spans: BTreeSet<(usize, usize)> = BTreeSet::new();
            for (k, (_, push, _)) in pushes.iter().enumerate() {
                let against =
                    |p: &(BeamPointId, Point, bool)| dot(p.1, *push) < -IDLE * dot(*push, *push);
                let before = (0..k).rev().find(|j| against(&pushes[*j]));
                let behind = (k + 1..pushes.len()).find(|j| against(&pushes[*j]));
                if let (Some(a), Some(b)) = (before, behind)
                    && pushes[a].2
                    && pushes[b].2
                    && own[a..b].iter().all(|i| {
                        find((*i, false))
                            .is_some_and(|m| thick_tube(&m.section.section.shape).is_some())
                    })
                {
                    spans.insert((a, b));
                }
            }
            for (a, b) in spans {
                let long: f64 = (own[a..b].iter())
                    .filter_map(|i| f.frame.length(&beams[*i]))
                    .sum();
                let Some(m) = find((own[a], false)) else {
                    continue;
                };
                let Some(way) = unit(pushes[a].1) else {
                    continue;
                };
                let more = SHORT_SPAN * (2.0 * m.half(way) / long).powf(1.5);
                let all: f64 = own[a..b].iter().map(|i| whole(*i)).sum();
                blocks.push(all * more / (1.0 + more));
            }
        }
        let shear: f64 = (self.rods[f.rods.clone()].iter())
            .map(|r| f.shear_work(r, &end_forces(self, r, u)))
            .sum();
        // Beams that press on the wall of a wider tube or on a web.
        let mut dents: Vec<(f64, BeamPointId)> = Vec::new();
        for (point, list) in &landing {
            let held = (f.mesh.points.get(point)).is_some_and(|n| self.beams_held.contains_key(n));
            if held {
                continue;
            }
            for own in list.iter().filter(|m| !next.contains_key(&m.end)) {
                // It stands on what goes on through the point, or else on the widest that ends there.
                let through = || list.iter().filter(|m| next.contains_key(&m.end));
                let widest = (list.iter().filter(|m| m.end != own.end))
                    .max_by(|a, b| a.size().total_cmp(&b.size()));
                let on: Vec<&Lands> = match through().next() {
                    Some(_) => through().collect(),
                    None => widest.into_iter().collect(),
                };
                let below = on.iter().filter_map(|o| own.dents(o));
                let least = below.fold(f64::INFINITY, f64::min);
                if least.is_finite() {
                    dents.push((least / young, *point));
                }
            }
        }
        let dent = dents.iter().map(|d| d.0).sum::<f64>();
        let mut pressed: Vec<BeamPointId> = (dents.iter())
            .filter(|d| dent > WORTH_TELLING * (work + shear) && d.0 > 0.1 * dent)
            .map(|d| d.1)
            .collect();
        pressed.sort_unstable();
        pressed.dedup();
        let block = blocks.iter().sum::<f64>().max(0.0);
        // Of the movement without it.
        let block = block / (work + shear - block).max(f64::MIN_POSITIVE);
        let block_counts = block > WORTH_TELLING;
        let share = f64::max(extra, 0.0) / work;
        let steps_count = steps > WORTH_TELLING || steps > SOFT && steps + share > WORTH_TELLING;
        let measured = share > SOFT;
        // Those that make up most of it.
        let mut points: Vec<BeamPointId> = (unknown.into_iter())
            .filter(|(own, _)| rough > SOFT * work && *own > 0.1 * rough)
            .map(|x| x.1)
            .collect();
        points.sort_unstable();
        points.dedup();
        // The sentence on the wall says more.
        points.retain(|p| !pressed.contains(p));
        if !measured && points.is_empty() && !steps_count && !block_counts && pressed.is_empty() {
            return None;
        }
        let name = &f.frame.name;
        let mut text = Vec::new();
        // A movement that a fixture gives does not change, but the forces do (`super::linked`).
        const GIVEN: &str = "A fixture gives a movement here, so SimpleSim has no number for this.";
        let matters = if moved { "that" } else { "the movement" };
        let softer = |by: f64| {
            if moved {
                "The real forces that a movement given by a fixture needs can be smaller, and what the loads move larger"
                    .to_owned()
            } else {
                format!("The real movement can be about {by:.0} % larger")
            }
        };
        let told = if moved {
            "SimpleSim has no number for this, and it is not in the results."
        } else {
            "This is an estimate, and not in the results."
        };
        if measured {
            text.push(format!(
                "'{name}': its corners are calculated as stiff, but the walls of its cross-sections are \
                 thin and give way there. {}, if the corners have no stiffening plates. {}",
                softer(100.0 * share),
                told
            ));
        }
        if steps_count {
            let mut at: Vec<u32> = (stepped.iter())
                .filter(|x| x.0 > 0.1 * steps * work)
                .map(|x| x.1.0)
                .collect();
            at.sort_unstable();
            at.dedup();
            text.push(format!(
                "'{name}': a beam goes on as a much thicker one at {}. The thicker one is calculated as stiff \
                 right from there, but its material gives way a little. {}. {told}",
                named("point", at.into_iter()),
                softer(in_fives(100.0 * steps))
            ));
        }
        if block_counts {
            text.push(format!(
                "'{name}': where its beams meet, each is calculated up to the middle of the other one, but the \
                 real joint is stiffer. {} Calculate these beams as a solid part if {matters} matters.",
                if moved {
                    format!(
                        "{GIVEN} The forces that the fixture needs are usually too small, and what the loads move is too \
                         large. This is not in the results."
                    )
                } else {
                    format!(
                        "For these loads the calculated movement is probably about {:.0} % too large. This is a rough \
                         estimate, and not in the results.",
                        10.0 * (10.0 * block.min(1.0)).round().max(1.0)
                    )
                }
            ));
        }
        if !pressed.is_empty() {
            text.push(format!(
                "'{name}': at {} a narrow beam presses on the thin wall of a wider one. The wall can bend in below \
                 the narrow beam, and the calculation does not include that. {} SimpleSim has no number for it. Calculate the joint as a solid or with \
                 sheets.",
                named("point", pressed.iter().map(|p| p.0)),
                if moved {
                    "The real joint is softer, so the forces are not exact, also where a fixture gives the movement."
                } else {
                    "The real movement and the stress there are higher than shown."
                }
            ));
        }
        if !points.is_empty() {
            text.push(format!(
                "'{name}': thin walls meet at {}. The joint there is calculated as stiff, but it can be \
                 softer than calculated, and then {}. SimpleSim has no number for this \
                 kind of joint. Calculate the joint as a solid if {matters} matters.",
                named("point", points.iter().map(|p| p.0)),
                if moved {
                    "the forces that a movement given by a fixture needs are smaller"
                } else {
                    "the beams move more"
                }
            ));
        }
        Some(SoftCorners {
            frame: f.frame.id,
            share: if measured { share } else { 0.0 },
            steps: if steps_count { steps } else { 0.0 },
            blocks: if block_counts { block } else { 0.0 },
            without_number: points,
            pressed,
            text: text.join(" "),
        })
    }
}

/// Rounded to 5, as an estimate should not look more exact than it is.
pub(super) fn in_fives(percent: f64) -> f64 {
    5.0 * (percent / 5.0).round()
}

fn hollow(shape: &SectionShape) -> bool {
    use SectionShape::*;
    !matches!(shape, RoundBar { .. } | Rectangle { .. })
}

/// Whether a section is a tube and not a bar; `None` for thin walls and open sections, whose joints are no blocks.
fn thick_tube(shape: &SectionShape) -> Option<bool> {
    use SectionShape::*;
    let thick = |side: f64, wall: f64| (side <= THICK_TUBE * wall).then_some(true);
    match *shape {
        RoundBar { .. } | Rectangle { .. } => Some(false),
        RoundTube { diameter, wall } => thick(diameter, wall),
        RectangularTube {
            height,
            width,
            wall,
        } => thick(height.max(width), wall),
        _ => None,
    }
}

/// Sections without a closed wall.
fn open(shape: &SectionShape) -> bool {
    use SectionShape::*;
    matches!(
        shape,
        ISection { .. } | Channel { .. } | Angle { .. } | TSection { .. }
    )
}

/// Where a beam goes on as a thicker one. The beams calculate with the whole thicker section right from the
/// step, but its material round the thin one gives way: the end of the thin one turns, twists and moves in it
/// as a stiff round stamp with radius a does on a large block (K. L. Johnson, *Contact Mechanics*, 1985,
/// chapters 3 and 5 — to be checked),
///
/// ```text
///   turn 3 (1 − ν²) M/(4 E a³),   twist 3 T/(16 G a³),   way (1 − ν²) N/(2 E a),
/// ```
///
/// which is about 0.27, 0.15 and 0.71 diameters more of the thin beam. For a rectangle a is that of the circle
/// with the same second moment of the area, and for a tube that of its outside.
///
/// A block that is not much larger than the thin beam gives way less. The shares are fitted to solids
/// (docs/BENCHMARKS.md, section 19), by how large the thin section is against the other one. If both are equally
/// wide the block can only spread the stress in the height, and gives way more ([`Step::bent`]). The way
/// sideways is little and left out.
struct Step {
    /// Height along y and width along z of the thin section, and their shares of those of the other one.
    size: [f64; 2],
    share: [f64; 2],
}

impl Step {
    /// `None` if the first one is not the smaller one, or its shape was not measured.
    fn of(thin: &SectionShape, thick: &SectionShape) -> Option<Self> {
        let (own, other) = (box_of(thin)?, box_of(thick)?);
        let share = [own[0] / other[0], own[1] / other[1]];
        let smaller =
            share.iter().all(|s| *s < 1.0 + 1e-9) && share.iter().any(|s| *s < 1.0 - 1e-9);
        let round = matches!(
            thin,
            SectionShape::RoundBar { .. } | SectionShape::RoundTube { .. }
        );
        // The square with the second moment of the circle.
        let size = if round {
            own.map(|d| d * (3.0 * std::f64::consts::PI / 16.0).powf(0.25))
        } else {
            own
        };
        smaller.then_some(Self { size, share })
    }

    /// The radius of the stamp for bending that pulls along the side `k` of the section: b h³/12 = π a⁴/4.
    fn radius(&self, k: usize) -> f64 {
        let (h, b) = (self.size[k], self.size[1 - k]);
        (b * h.powi(3) / (3.0 * std::f64::consts::PI)).powf(0.25)
    }

    /// How much less a block gives way that is only 1/x times as large.
    fn turning(x: f64) -> f64 {
        (1.0 - x.min(1.0).powf(2.2)).powf(1.4)
    }

    fn mean(&self) -> f64 {
        (self.share[0] * self.share[1]).sqrt()
    }

    /// The share for bending that pulls along the side `k`.
    fn bent(&self, k: usize) -> f64 {
        let (high, wide) = (self.share[k], self.share[1 - k].min(1.0));
        let equal = wide.powi(6);
        0.86 * ((1.0 - equal) * Self::turning(self.mean()) + equal * 1.34 * Self::turning(high))
    }

    /// The work that is missing on a block without an end; `moment` as in [`Step::work`].
    fn whole(&self, moment: Point, axial: f64, m: &Material) -> f64 {
        let small = Self {
            share: [0.0; 2],
            ..*self
        };
        small.work(moment, axial, m)
    }

    /// The work that is missing; `moment`: the torque, and the moments about y and z.
    fn work(&self, moment: Point, axial: f64, m: &Material) -> f64 {
        let (e, g) = (m.youngs_modulus, m.shear_modulus);
        let nu = e / (2.0 * g) - 1.0;
        // A moment about y pulls along z.
        let turn = |m: f64, k: usize| {
            self.bent(k) * 3.0 * (1.0 - nu * nu) * m * m / (4.0 * e * self.radius(k).powi(3))
        };
        let a = (self.radius(0) * self.radius(1)).sqrt();
        let x = self.mean();
        let twist = 1.07 * Self::turning(x) * 3.0 * moment[0].powi(2) / (16.0 * g * a.powi(3));
        let way = 1.07 * (1.0 - x).powi(2) * (1.0 - nu * nu) * axial * axial / (2.0 * e * a);
        0.5 * (turn(moment[1], 1) + turn(moment[2], 0) + twist + way)
    }
}

/// The height along y and the width along z of a shape.
fn box_of(shape: &SectionShape) -> Option<[f64; 2]> {
    use SectionShape::*;
    match *shape {
        RoundBar { diameter } | RoundTube { diameter, .. } => Some([diameter; 2]),
        Rectangle { height, width }
        | RectangularTube { height, width, .. }
        | ISection { height, width, .. }
        | TSection { height, width, .. }
        | Channel { height, width, .. }
        | Angle { height, width, .. } => Some([height, width]),
    }
}

/// By how much the way from one beam to the next turns (rad): 0 when it goes straight on. Both directions
/// point away from the corner.
fn turn(a: Point, b: Point) -> f64 {
    norm(cross(a, b)).atan2(-dot(a, b))
}

/// The end of a beam at a point, hinged or not, with the force inside it there.
struct Lands {
    end: End,
    axes: [Point; 3],
    force: Point,
    shape: SectionShape,
}

impl Lands {
    /// The larger side of the section.
    fn size(&self) -> f64 {
        box_of(&self.shape).map_or(0.0, |[a, b]| a.max(b))
    }

    /// How much work, times E, the wall of a wider tube does, or the web of an I or a channel, that this beam presses on or pulls at. 0 on anything
    /// else; `None` if `tube` goes the same way.
    ///
    /// A wall of the width W and the thickness t bends in by about
    ///
    /// ```text
    ///   DENT (1 − b/W)^2.7 W²/(E t³) N
    /// ```
    ///
    /// below a beam of the width b, and half as much if the tube is round. The web of an I or a channel does the same
    /// between its flanges. Fitted to eleven solids of tubes, and right for three of webs
    /// (docs/BENCHMARKS.md, section 19); only to know where it matters.
    fn dents(&self, tube: &Self) -> Option<f64> {
        let [x, y, z] = tube.axes;
        let out = self.axes[0];
        let across = add_scaled(out, -dot(out, x), x);
        let way = unit(across).filter(|_| norm(across) > LEAST_SINE)?;
        // The side that it stands on, its width and the direction along that.
        let (normal, wide, wall, along, less) = match tube.shape {
            SectionShape::RoundTube { diameter, wall } => (way, diameter, wall, cross(x, way), 0.5),
            SectionShape::RectangularTube { width, wall, .. }
                if dot(way, y).abs() >= dot(way, z).abs() =>
            {
                (y, width, wall, z, 1.0)
            }
            SectionShape::RectangularTube { height, wall, .. } => (z, height, wall, y, 1.0),
            // On the web. A flange is held by the web below it: no more than the beams show.
            SectionShape::ISection {
                height,
                web,
                flange,
                ..
            }
            | SectionShape::Channel {
                height,
                web,
                flange,
                ..
            } if dot(way, z).abs() > dot(way, y).abs() => (z, height - 2.0 * flange, web, y, 1.0),
            _ => return Some(0.0),
        };
        let [height, width] = box_of(&self.shape)?;
        let own = match self.shape {
            SectionShape::RoundBar { diameter } | SectionShape::RoundTube { diameter, .. } => {
                diameter
            }
            _ => height * dot(along, self.axes[1]).abs() + width * dot(along, self.axes[2]).abs(),
        };
        let narrow = (1.0 - own / wide).max(0.0);
        let push = dot(self.force, normal);
        Some(0.5 * push * push * less * DENT * narrow.powf(2.7) * wide * wide / wall.powi(3))
    }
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
    /// Details below the limit for a warning.
    small: Vec<usize>,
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
        small: Vec::new(),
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
            out.small.push(i);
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

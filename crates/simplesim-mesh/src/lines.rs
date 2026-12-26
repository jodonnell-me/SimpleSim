//! Beams from the lines of a CAD file (0.9.6, issue #363).
//!
//! # From lines to beams
//! A straight line becomes one beam. A curve becomes a chain of straight beams with their ends
//! on the curve, each turning by at most [`MOST_TURN_DEG`]: on an arc of radius R the chain is
//! at most 0.0022 R away from it (R (1 − cos 3.75°)). [`CadLines::deviation`] is the largest
//! distance measured in this file.
//!
//! Ends of lines that are within `TOUCHING_LINES` of each other become one point, so the beams
//! there are joined.
//!
//! Where a line **ends on the middle of another line**, that one is divided there and the beams
//! are joined (owner decision 2026-12-23). A curve is measured itself, not its straight pieces,
//! and gets a point exactly there. A note says how many places were joined.
//!
//! Lines that only **cross**, with no end there, are not joined: braces often pass each other. A
//! note says how many places there are.
//!
//! Where joints on a line are nearer to each other than [`SHORTEST_BEAM`], they are made one
//! point, or a tiny beam would be left between them. A line that is shorter than that is left out.
//! Notes tell both. Ends that miss a line by up to 1 mm are not joined, and a note tells their
//! number and the largest gap.
//!
//! Where two lines **lie on each other**, the beam would be there twice and twice as stiff. One is
//! kept, and a note says so.
//!
//! # Which way the sections point
//! Without a direction, the first axis of a section points up (Z), or along X on an upright
//! beam. On a curve that is upright somewhere, that rule makes the section jump from one beam
//! to the next. There, every beam of the chain gets a direction of its own: the one of the
//! first beam, carried along the curve without twisting.

use std::collections::{BTreeMap, BTreeSet};

use simplesim_core::assembly::GAP_LIMIT_MIN;
use simplesim_core::orthotropic::PARALLEL_LIMIT_DEG;
use simplesim_core::{
    Beam, BeamId, BeamPoint, BeamPointId, Command, FrameSource, NewFrameFile, PartEdge, StepFile,
    StudyId, Vec3,
};

use crate::MeshError;
use crate::fit::{V, add, cross, dot, norm, scale, sub, unit};
use crate::import::part_edge_facts_as;
use crate::loose::{box_of, touching};
use crate::session::Session;

/// The most that a curve turns along one beam (degrees): 12 beams in 90°.
pub const MOST_TURN_DEG: f64 = 7.5;
/// The shortest beam (mm) that is made, in a frame of 50 mm or more; in a smaller one 1/500 of its
/// size. Joints on a line that are nearer to each other become one point. It moves by less than a
/// drawing says.
pub const SHORTEST_BEAM: f64 = 0.1;
const SHORTEST_SHARE: f64 = 0.002;
/// Gaps between the end of a line and another line that a note tells (mm), and as a share of the
/// size of all lines.
const NEARLY: f64 = 1.0;
const NEARLY_SHARE: f64 = 0.05;
/// Points at which a curve is looked at.
const SAMPLES: usize = 720;
/// Largest jump (degrees) of the section from one beam of a chain to the next that the
/// automatic rule may make.
const MOST_JUMP_DEG: f64 = 2.0;

/// The lines of a CAD file as beams, without cross-sections.
#[derive(Debug, Clone, PartialEq)]
pub struct CadLines {
    /// The lines, numbered 1, 2, … in the order of the file.
    pub lines: Vec<PartEdge>,
    /// The points of the beams.
    pub points: Vec<BeamPoint>,
    /// The beams, those of one line in order along it.
    pub beams: Vec<Beam>,
    /// The largest distance between a curve and its beams (mm); 0 with straight lines only.
    pub deviation: f64,
    /// In how many places the end of a line was joined to the middle of another.
    pub joined: usize,
    /// What the user should know, in plain sentences.
    pub notes: Vec<String>,
}

impl CadLines {
    /// The command that adds them as a frame and puts it in the 3D studies `studies`.
    pub fn add_frame(&self, name: &str, step: StepFile, studies: Vec<StudyId>) -> Command {
        Command::AddFrame {
            name: name.to_string(),
            points: self.points.clone(),
            beams: self.beams.clone(),
            source: Some(FrameSource {
                step,
                lines: self.lines.clone().into(),
            }),
            studies,
        }
    }

    /// The new version of a frame's file, for `Command::ReplaceFrameFile`.
    pub fn new_file(&self, step: StepFile) -> NewFrameFile {
        NewFrameFile {
            step,
            lines: self.lines.clone(),
            points: self.points.clone(),
            beams: self.beams.clone(),
        }
    }
}

fn v3(v: V) -> Vec3 {
    Vec3::new(v[0], v[1], v[2])
}

/// A curve of the file.
struct Curve {
    tag: i32,
    straight: bool,
    /// The range of its parameter.
    from: f64,
    to: f64,
    start: V,
    end: V,
    /// Its box.
    lo: V,
    hi: V,
    length: f64,
}

impl Curve {
    fn read(s: &mut Session, tag: i32) -> Result<Self, MeshError> {
        let (from, to) = s.curve_bounds(tag)?;
        let ends = s.curve_points(tag, &[from, to])?;
        let &[start, end] = ends.as_slice() else {
            return Err(MeshError::Gmsh("a curve could not be read".into()));
        };
        let (lo, hi) = s.bounding_box(1, tag)?;
        Ok(Self {
            tag,
            straight: s.entity_type(1, tag)? == "Line",
            from,
            to,
            start,
            end,
            lo,
            hi,
            length: s.occ_mass(1, tag)?,
        })
    }

    /// The parameter of the nearest place on the curve, and that place.
    fn nearest(&self, s: &mut Session, p: V) -> Result<(f64, V), MeshError> {
        let t = if self.straight {
            let along = sub(self.end, self.start);
            let share = dot(sub(p, self.start), along) / dot(along, along);
            self.from + share * (self.to - self.from)
        } else {
            let found = s.closest_on_curve(self.tag, &[p])?;
            found.first().map_or(self.from, |x| x.0)
        };
        let t = t.clamp(self.from.min(self.to), self.from.max(self.to));
        let on = s.curve_points(self.tag, &[t])?;
        Ok((t, on.first().copied().unwrap_or(self.start)))
    }

    /// The length between two parameters, as if it were spread evenly.
    fn length_of(&self, from: f64, to: f64) -> f64 {
        self.length * ((to - from) / (self.to - self.from)).abs()
    }

    /// How far a point is from the curve.
    fn distance(&self, s: &mut Session, p: V) -> Result<f64, MeshError> {
        let on = norm(sub(self.nearest(s, p)?.1, p));
        Ok(on.min(norm(sub(p, self.start))).min(norm(sub(p, self.end))))
    }

    /// The parameter of the nearest place on the curve when `p` is within `near` of it.
    fn touches(&self, s: &mut Session, p: V, near: f64) -> Result<Option<f64>, MeshError> {
        if (0..3).any(|k| p[k] < self.lo[k] - near || p[k] > self.hi[k] + near) {
            return Ok(None);
        }
        let (t, on) = self.nearest(s, p)?;
        Ok((norm(sub(p, on)) <= near).then_some(t))
    }

    /// Whether the boxes of two curves are within `near`.
    fn is_near(&self, other: &Curve, near: f64) -> bool {
        (0..3).all(|k| self.lo[k] <= other.hi[k] + near && other.lo[k] <= self.hi[k] + near)
    }
}

/// A piece of a curve between two points where beams are joined.
struct Piece {
    /// Its range of the parameter.
    from: f64,
    to: f64,
    /// The points at its ends.
    a: BeamPointId,
    b: BeamPointId,
}

/// The parameters inside a piece of a curve that divide it so that it turns by at most
/// [`MOST_TURN_DEG`] between two, but in no less than `least` pieces; and the largest distance
/// of the curve from the straight pieces.
fn chain(
    s: &mut Session,
    tag: i32,
    (a, b): (f64, f64),
    least: usize,
) -> Result<(Vec<f64>, f64), MeshError> {
    let t: Vec<f64> = (0..=SAMPLES)
        .map(|i| a + (b - a) * i as f64 / SAMPLES as f64)
        .collect();
    let on = s.curve_points(tag, &t)?;
    let along = s.curve_directions(tag, &t)?;
    if on.len() != t.len() || along.len() != t.len() {
        return Err(MeshError::Gmsh("a curve could not be read".into()));
    }
    // How far the curve has turned at each sample.
    let mut turned = vec![0.0; t.len()];
    for i in 1..t.len() {
        let step = match (unit(along[i - 1]), unit(along[i])) {
            (Some(m), Some(n)) => norm(cross(m, n)).atan2(dot(m, n)).to_degrees(),
            _ => 0.0,
        };
        turned[i] = turned[i - 1] + step;
    }
    let total = turned[SAMPLES];
    let pieces = ((total / MOST_TURN_DEG - 1e-6).ceil() as usize).max(least);
    // No beam of a tiny circle is shorter than a frame takes.
    let length: f64 = on.windows(2).map(|w| norm(sub(w[1], w[0]))).sum();
    let pieces = pieces.min(((length / (2.0 * GAP_LIMIT_MIN)) as usize).max(least));
    let mut at = vec![t[0]];
    let mut i = 0;
    for k in 1..pieces {
        let wanted = total * k as f64 / pieces as f64;
        while i + 1 < SAMPLES && turned[i + 1] < wanted {
            i += 1;
        }
        let step = turned[i + 1] - turned[i];
        let share = if step > 0.0 {
            (wanted - turned[i]) / step
        } else {
            0.0
        };
        at.push(t[i] + share.clamp(0.0, 1.0) * (t[i + 1] - t[i]));
    }
    at.push(t[SAMPLES]);
    let points = s.curve_points(tag, &at)?;
    let mut off = 0.0_f64;
    for (k, p) in on.iter().enumerate() {
        let i = at.partition_point(|x| *x <= t[k]).clamp(1, pieces);
        let (a, b) = (points[i - 1], points[i]);
        let chord = sub(b, a);
        let share = dot(sub(*p, a), chord) / dot(chord, chord);
        off = off.max(norm(sub(*p, add(a, scale(chord, share.clamp(0.0, 1.0))))));
    }
    at.pop();
    at.remove(0);
    Ok((at, off))
}

/// The directions of the sections along a chain, where the automatic rule would make them
/// jump; `None` where it does not.
fn directions(points: &[V]) -> Option<Vec<V>> {
    let along: Vec<V> = (points.windows(2))
        .map(|w| unit(sub(w[1], w[0])))
        .collect::<Option<_>>()?;
    let automatic = |x: V| -> Option<V> {
        let square = |d: V| unit(sub(d, scale(x, dot(d, x))));
        let upright = norm(cross([0.0, 0.0, 1.0], x)) < PARALLEL_LIMIT_DEG.to_radians().sin();
        square(if upright {
            [1.0, 0.0, 0.0]
        } else {
            [0.0, 0.0, 1.0]
        })
    };
    // Carried from one beam to the next by the turn that takes the one onto the other.
    let carry = |x: V, y: V, d: V| -> V {
        let axis = cross(x, y);
        let (sine, cosine) = (norm(axis), dot(x, y));
        let Some(axis) = unit(axis).filter(|_| sine > 1e-12) else {
            return d;
        };
        // Rodrigues' rotation formula.
        add(
            add(scale(d, cosine), scale(cross(axis, d), sine)),
            scale(axis, dot(axis, d) * (1.0 - cosine)),
        )
    };
    let mut carried = vec![automatic(along[0])?];
    let mut jumps = false;
    for w in along.windows(2) {
        let last = *carried.last()?;
        carried.push(carry(w[0], w[1], last));
        let (now, next) = (automatic(w[0])?, automatic(w[1])?);
        let kept = carry(w[0], w[1], now);
        jumps |= norm(cross(kept, next)).atan2(dot(kept, next)).to_degrees() > MOST_JUMP_DEG;
    }
    jumps.then_some(carried)
}

/// Turns the curves with these tags into beams.
pub(crate) fn beams_of(s: &mut Session, curves: &[i32]) -> Result<CadLines, MeshError> {
    let (lo, hi) = box_of(s, 1, curves)?;
    let diagonal = norm(sub(hi, lo));
    let near = touching(diagonal);
    let short = (SHORTEST_BEAM.min(SHORTEST_SHARE * diagonal)).max(2.0 * GAP_LIMIT_MIN);
    let mut read: Vec<Curve> = Vec::new();
    for c in curves {
        if s.occ_mass(1, *c)? > near {
            read.push(Curve::read(s, *c)?);
        }
    }
    let mut notes = Vec::new();
    if read.len() < curves.len() {
        notes.push(match curves.len() - read.len() {
            1 => "1 line without length was left out.".to_string(),
            n => format!("{n} lines without length were left out."),
        });
    }

    // The points where lines end, and the points of each line: those and the ends of others on
    // its middle.
    let mut points: Vec<BeamPoint> = Vec::new();
    let mut ends: Vec<[BeamPointId; 2]> = Vec::with_capacity(read.len());
    for c in &read {
        ends.push([c.start, c.end].map(|p| {
            let there = (points.iter())
                .find(|q| norm(sub(p, q.position.to_array())) <= near)
                .map(|q| q.id);
            there.unwrap_or_else(|| add_point(&mut points, p))
        }));
    }
    let mut stops: Vec<Vec<(f64, BeamPointId)>> = Vec::with_capacity(read.len());
    for (c, [first, last]) in read.iter().zip(&ends) {
        let mut own = Vec::new();
        for p in points.iter().filter(|p| p.id != *first && p.id != *last) {
            if let Some(t) = c.touches(s, p.position.to_array(), near)? {
                own.push((t, p.id));
            }
        }
        own.sort_by(|a, b| a.0.total_cmp(&b.0));
        own.insert(0, (c.from, *first));
        own.push((c.to, *last));
        stops.push(own);
    }
    let one = near_joints(&read, &points, &stops, short);
    let before: Vec<Vec<BeamPointId>> = (stops.iter())
        .map(|own| own.iter().map(|x| x.1).collect())
        .collect();
    for id in stops.iter_mut().flatten().map(|x| &mut x.1) {
        *id = one.of[id];
    }
    // On how many lines a point is.
    let mut lines_at: BTreeMap<BeamPointId, usize> = BTreeMap::new();
    for own in &stops {
        let own: BTreeSet<BeamPointId> = own.iter().map(|x| x.1).collect();
        own.into_iter()
            .for_each(|id| *lines_at.entry(id).or_default() += 1);
    }
    let mut pieces: Vec<Vec<Piece>> = Vec::with_capacity(read.len());
    let mut stubs = 0;
    for (c, own) in read.iter().zip(&stops) {
        // A short line can still have two ends, where one could not go to the other. With a free end it
        // joins nothing.
        let ends = [own.first(), own.last()].into_iter().flatten();
        let free = c.length < short && ends.clone().any(|x| lines_at.get(&x.1) == Some(&1));
        let list: Vec<Piece> = (own.windows(2))
            .filter(|_| !free)
            .map(|w| Piece {
                from: w[0].0,
                to: w[1].0,
                a: w[0].1,
                b: w[1].1,
            })
            // Between a point and itself only a closed curve is a piece.
            .filter(|p| p.a != p.b || (!c.straight && c.length_of(p.from, p.to) > 10.0 * short))
            .collect();
        stubs += usize::from(list.is_empty());
        pieces.push(list);
    }
    // A line that is left out has no joints: its two ends became one point only because it is short.
    let on_lines: BTreeSet<BeamPointId> = (before.iter().zip(&pieces))
        .filter(|(_, own)| !own.is_empty())
        .flat_map(|(ids, _)| ids.iter().copied())
        .collect();
    let (count, largest) = one.moved(&points, |id| on_lines.contains(&id));
    let twice = drop_doubles(
        s,
        &read,
        &mut pieces,
        if one.moved(&points, |_| true).0 > 0 {
            short
        } else {
            near
        },
    )?;
    let ends_at = |own: &[Piece], id: BeamPointId| {
        own.first().is_some_and(|p| p.a == id) || own.last().is_some_and(|p| p.b == id)
    };
    let mut joined = 0;
    for (i, own) in pieces.iter().enumerate() {
        let inside = own.iter().skip(1).map(|p| p.a);
        let of_another = |id: &BeamPointId| {
            (pieces.iter().enumerate()).any(|(j, other)| j != i && ends_at(other, *id))
        };
        joined += inside.filter(of_another).count();
    }

    // Only the points that are still used, numbered without gaps.
    let used: BTreeSet<BeamPointId> = (pieces.iter().flatten()).flat_map(|p| [p.a, p.b]).collect();
    points.retain(|p| used.contains(&p.id));
    let new: BTreeMap<BeamPointId, BeamPointId> =
        (used.into_iter()).zip((1..).map(BeamPointId)).collect();
    for p in &mut points {
        p.id = new[&p.id];
    }
    for p in pieces.iter_mut().flatten() {
        (p.a, p.b) = (new[&p.a], new[&p.b]);
    }

    let left: Vec<usize> = (0..read.len()).filter(|i| !pieces[*i].is_empty()).collect();
    let numbered = (1u32..).zip(left.iter().map(|i| read[*i].tag));
    let lines = part_edge_facts_as(s, numbered, diagonal)?;
    let mut beams: Vec<Beam> = Vec::new();
    let mut deviation = 0.0_f64;
    let mut off_by: Vec<f64> = Vec::with_capacity(lines.len());
    for (line, i) in lines.iter().zip(&left) {
        let (c, own) = (&read[*i], &pieces[*i]);
        let closed = own[0].a == own[own.len() - 1].b;
        let least = if closed {
            3_usize.div_ceil(own.len())
        } else {
            1
        };
        let mut ids = vec![own[0].a];
        let mut off = 0.0_f64;
        for piece in own {
            if !c.straight {
                let (at, by) = chain(s, c.tag, (piece.from, piece.to), least)?;
                off = off.max(by);
                for p in s.curve_points(c.tag, &at)? {
                    ids.push(add_point(&mut points, p));
                }
            }
            ids.push(piece.b);
        }
        deviation = deviation.max(off);
        off_by.push(off);
        let place = |id: &BeamPointId| points[id.0 as usize - 1].position.to_array();
        let places: Vec<V> = ids.iter().map(place).collect();
        let turned = if c.straight {
            None
        } else {
            directions(&places)
        };
        for (i, w) in ids.windows(2).enumerate() {
            beams.push(Beam {
                line: Some(line.id),
                direction: turned.as_ref().map(|d| v3(d[i])),
                ..Beam::new(BeamId(beams.len() as u32 + 1), w[0], w[1])
            });
        }
    }
    let curves: Vec<(&Curve, f64)> = left.iter().map(|i| &read[*i]).zip(off_by).collect();
    let crossings = crossings(s, &curves, &lines, &points, &beams, near)?;
    notes.extend(told(joined, &twice, crossings));
    if count > 0 {
        notes.push(format!(
            "In {} joints on a line are up to {} mm apart. They were made one point, or there would \
             be a very short beam between them.",
            places(count),
            two_digits(largest)
        ));
    }
    if stubs > 0 {
        notes.push(format!(
            "{} shorter than {} mm {} left out.",
            if stubs == 1 {
                "1 line".to_string()
            } else {
                format!("{stubs} lines")
            },
            two_digits(short),
            if stubs == 1 { "was" } else { "were" }
        ));
    }
    let own: Vec<BTreeSet<BeamPointId>> = (left.iter())
        .map(|i| pieces[*i].iter().flat_map(|p| [p.a, p.b]).collect())
        .collect();
    if let Some((count, gap)) = nearly_touching(s, &curves, &own, &points, (near, short), diagonal)?
    {
        notes.push(format!(
            "In {} a line ends close to another line without touching it: the largest gap is \
             {} mm. The beams are not joined there. If they should be, close the gaps in the \
             CAD file.",
            places(count),
            two_digits(gap)
        ));
    }
    Ok(CadLines {
        lines,
        points,
        beams,
        deviation,
        joined,
        notes,
    })
}

fn add_point(points: &mut Vec<BeamPoint>, p: V) -> BeamPointId {
    let id = BeamPointId(points.len() as u32 + 1);
    points.push(BeamPoint {
        id,
        position: v3(p),
    });
    id
}

fn places(n: usize) -> String {
    match n {
        1 => "1 place".to_string(),
        n => format!("{n} places"),
    }
}

/// A length with two significant digits.
fn two_digits(x: f64) -> String {
    if x <= 0.0 || !x.is_finite() {
        return "0".to_string();
    }
    let digits = (1.0 - x.log10().floor()).clamp(0.0, 12.0) as usize;
    let text = format!("{x:.digits$}");
    if text.contains('.') {
        text.trim_end_matches('0').trim_end_matches('.').to_string()
    } else {
        text
    }
}

/// Joints that become one point.
struct OnePoint {
    /// For every point the one that is kept.
    of: BTreeMap<BeamPointId, BeamPointId>,
}

impl OnePoint {
    /// How many of the points that `counts` accepts move to another one, and the farthest that one of
    /// them moves (mm).
    fn moved(&self, points: &[BeamPoint], counts: impl Fn(BeamPointId) -> bool) -> (usize, f64) {
        let place = |id: BeamPointId| points[id.0 as usize - 1].position.to_array();
        (self.of.iter())
            .filter(|(a, b)| a != b && counts(**a))
            .fold((0, 0.0), |(count, largest), (a, b)| {
                (count + 1, largest.max(norm(sub(place(*a), place(*b)))))
            })
    }
}

/// Finds neighbours on a line that are nearer to each other than `short` and makes them one
/// point, the lines from the longest to the shortest. The end of the longest line is kept, and
/// the end of a line rather than a point on its middle. No point moves by more than `short`, so a row
/// of close points does not shrink into one. Where a long line would lose its end because points that
/// were made one already are too far from it, those are taken apart again: the near ones go to the end.
fn near_joints(
    curves: &[Curve],
    points: &[BeamPoint],
    stops: &[Vec<(f64, BeamPointId)>],
    short: f64,
) -> OnePoint {
    let place = |id: BeamPointId| points[id.0 as usize - 1].position.to_array();
    let mut of: BTreeMap<BeamPointId, BeamPointId> = points.iter().map(|p| (p.id, p.id)).collect();
    // The length of the longest line that ends at a point.
    let mut ends_of: BTreeMap<BeamPointId, f64> = BTreeMap::new();
    for (c, own) in curves.iter().zip(stops) {
        for (_, id) in own.first().into_iter().chain(own.last()) {
            let l = ends_of.entry(*id).or_default();
            *l = l.max(c.length);
        }
    }
    let ends_of = |id: BeamPointId| ends_of.get(&id).copied().unwrap_or(0.0);
    let mut by_length: Vec<_> = curves.iter().zip(stops).collect();
    by_length.sort_by(|a, b| b.0.length.total_cmp(&a.0.length));
    // It ends by itself after a few rounds. The limit is for points that would be made one and taken apart
    // in turns.
    for _ in 0..4 * points.len() {
        let mut changed = false;
        for (c, own) in &by_length {
            let ends = [own.first(), own.last()].map(|x| x.map(|x| x.1));
            for w in own.windows(2) {
                let (a, b) = (of[&w[0].1], of[&w[1].1]);
                let far = norm(sub(place(a), place(b)));
                let length = c.length_of(w[0].0, w[1].0);
                // One end of a line that is too short itself may have moved away already.
                if a == b || (far >= short && length >= short) || length > 2.0 * short {
                    continue;
                }
                let is_end = |x: BeamPointId| ends.contains(&Some(x));
                let mut order = [(a, b), (b, a)];
                // Lengths that differ by round-off only are the same.
                let (la, lb) = (ends_of(a), ends_of(b));
                let differ = (la - lb).abs() > 1e-6 * la.max(lb);
                if (differ && lb > la) || (!differ && is_end(b) && !is_end(a)) {
                    order.reverse();
                }
                // Points that near would make a beam that no frame takes.
                let must = far < 2.0 * GAP_LIMIT_MIN;
                let near = |id: BeamPointId, keep| norm(sub(place(id), place(keep))) <= short;
                let fits = |(keep, drop): &(BeamPointId, BeamPointId)| {
                    (of.iter().filter(|(_, to)| *to == drop)).all(|(id, _)| near(*id, *keep))
                };
                let whole = order.into_iter().find(fits);
                let (keep, drop) = order[0];
                let some = || (of.iter()).any(|(id, to)| *to == drop && near(*id, keep));
                if differ && whole != Some(order[0]) && !must && some() {
                    for (id, to) in of.iter_mut().filter(|(_, to)| **to == drop) {
                        *to = if near(*id, keep) { keep } else { *id };
                    }
                    changed = true;
                } else if let Some((keep, drop)) = whole.or(must.then_some(order[0])) {
                    for to in of.values_mut().filter(|to| **to == drop) {
                        *to = keep;
                    }
                    changed = true;
                }
            }
        }
        if !changed {
            break;
        }
    }
    OnePoint { of }
}

/// Free ends of lines that are close to another line but do not touch it: how many, and the
/// largest gap.
fn nearly_touching(
    s: &mut Session,
    curves: &[(&Curve, f64)],
    own: &[BTreeSet<BeamPointId>],
    points: &[BeamPoint],
    (near, short): (f64, f64),
    diagonal: f64,
) -> Result<Option<(usize, f64)>, MeshError> {
    let limit = NEARLY.min(NEARLY_SHARE * diagonal);
    let mut found: Option<(usize, f64)> = None;
    for (i, ids) in own.iter().enumerate() {
        for p in [curves[i].0.start, curves[i].0.end] {
            // Joined to something already.
            let at = |id: &BeamPointId| points[id.0 as usize - 1].position.to_array();
            let here = |id: &&BeamPointId| norm(sub(at(id), p)) <= near.max(short);
            let id = ids.iter().find(here);
            let joined = |o: &BTreeSet<BeamPointId>| id.is_some_and(|id| o.contains(id));
            if own.iter().filter(|o| joined(o)).count() > 1 {
                continue;
            }
            let mut gap = f64::INFINITY;
            for (j, (c, _)) in curves.iter().enumerate() {
                // Lines that are joined to this one elsewhere are always close there.
                if j != i && own[j].is_disjoint(ids) && c.touches(s, p, limit)?.is_some() {
                    gap = gap.min(c.distance(s, p)?);
                }
            }
            if gap > near && gap <= limit {
                let (count, largest) = found.unwrap_or((0, 0.0));
                found = Some((count + 1, largest.max(gap)));
            }
        }
    }
    Ok(found)
}

/// How many lines lie on others.
struct Twice {
    whole: usize,
    parts: usize,
    /// Those that could not be left out.
    kept: usize,
}

/// Leaves out the pieces of lines that lie on a piece of another line. What is left of a line
/// stays in one part.
fn drop_doubles(
    s: &mut Session,
    curves: &[Curve],
    pieces: &mut [Vec<Piece>],
    near: f64,
) -> Result<Twice, MeshError> {
    let mut parts: BTreeSet<usize> = BTreeSet::new();
    let mut kept = 0;
    for i in 0..curves.len() {
        for j in 0..i {
            if !curves[i].is_near(&curves[j], near) {
                continue;
            }
            let mut k = 0;
            while k < pieces[i].len() {
                let mut same = None;
                for (m, other) in pieces[j].iter().enumerate() {
                    let one = &pieces[i][k];
                    let ends = |p: &Piece| (p.a.min(p.b), p.a.max(p.b));
                    if ends(one) == ends(other)
                        && lies_on(s, (&curves[i], one), (&curves[j], other), near)?
                    {
                        same = Some(m);
                        break;
                    }
                }
                let Some(m) = same else {
                    k += 1;
                    continue;
                };
                let at_end = |list: &[Piece], k: usize| k == 0 || k + 1 == list.len();
                if at_end(&pieces[i], k) {
                    pieces[i].remove(k);
                    parts.insert(i);
                } else if at_end(&pieces[j], m) {
                    pieces[j].remove(m);
                    parts.insert(j);
                    k += 1;
                } else {
                    kept += 1;
                    k += 1;
                }
            }
        }
    }
    let whole = parts.iter().filter(|i| pieces[**i].is_empty()).count();
    Ok(Twice {
        whole,
        parts: parts.len() - whole,
        kept,
    })
}

/// Whether a piece of a curve with the same ends as a piece of another lies on it. Two straight
/// ones always do.
fn lies_on(
    s: &mut Session,
    (curve, piece): (&Curve, &Piece),
    (other, there): (&Curve, &Piece),
    near: f64,
) -> Result<bool, MeshError> {
    if curve.straight && other.straight {
        return Ok(true);
    }
    let t = [0.25, 0.5, 0.75].map(|x| piece.from + x * (piece.to - piece.from));
    for p in s.curve_points(curve.tag, &t)? {
        let on = other.touches(s, p, near)?;
        if !on.is_some_and(|t| t > there.from && t < there.to) {
            return Ok(false);
        }
    }
    Ok(true)
}

/// The nearest points of two straight pieces: the smallest distance of two lines, with the
/// parameters kept inside the pieces (least squares in two unknowns, then one after the other).
fn nearest(p: [V; 2], q: [V; 2]) -> (V, V) {
    let (u, v, w) = (sub(p[1], p[0]), sub(q[1], q[0]), sub(p[0], q[0]));
    let (a, b, c, d, e) = (dot(u, u), dot(u, v), dot(v, v), dot(u, w), dot(v, w));
    let den = a * c - b * b;
    let mut x = if den > 1e-12 * a * c {
        ((b * e - c * d) / den).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let y = ((b * x + e) / c).clamp(0.0, 1.0);
    x = ((b * y - d) / a).clamp(0.0, 1.0);
    (add(p[0], scale(u, x)), add(q[0], scale(v, y)))
}

/// The number of places where lines touch without a common point there.
fn crossings(
    s: &mut Session,
    curves: &[(&Curve, f64)],
    lines: &[PartEdge],
    points: &[BeamPoint],
    beams: &[Beam],
    near: f64,
) -> Result<usize, MeshError> {
    let place = |id: BeamPointId| points[id.0 as usize - 1].position.to_array();
    let own: Vec<Vec<&Beam>> = (lines.iter())
        .map(|l| beams.iter().filter(|b| b.line == Some(l.id)).collect())
        .collect();
    let ids =
        |i: usize| -> BTreeSet<BeamPointId> { own[i].iter().flat_map(|b| [b.a, b.b]).collect() };
    let mut count = 0;
    for i in 0..curves.len() {
        for j in 0..i {
            let ((one, off), (other, by)) = (curves[i], curves[j]);
            if !one.is_near(other, near) {
                continue;
            }
            let common: Vec<V> = ids(i).intersection(&ids(j)).map(|p| place(*p)).collect();
            let mut found: Vec<V> = Vec::new();
            for b in &own[i] {
                for c in &own[j] {
                    let (mut p, mut q) =
                        nearest([place(b.a), place(b.b)], [place(c.a), place(c.b)]);
                    if norm(sub(p, q)) > near + off + by {
                        continue;
                    }
                    if !(one.straight && other.straight) {
                        // On the curves themselves: from one to the other and back.
                        for _ in 0..50 {
                            let last = p;
                            let on = |c: &Curve, s: &mut Session, p: V| {
                                let near = s.closest_on_curve(c.tag, &[p])?;
                                Ok::<V, MeshError>(near.first().map_or(p, |x| x.1))
                            };
                            q = on(other, s, p)?;
                            p = on(one, s, q)?;
                            if norm(sub(p, last)) < 1e-3 * near {
                                break;
                            }
                        }
                    }
                    let far = |x: &V| norm(sub(*x, p)) > 10.0 * near;
                    if norm(sub(p, q)) <= near && common.iter().all(far) && found.iter().all(far) {
                        found.push(p);
                    }
                }
            }
            count += found.len();
        }
    }
    Ok(count)
}

/// The notes about lines that touch.
fn told(joined: usize, twice: &Twice, crossings: usize) -> Vec<String> {
    let mut notes = Vec::new();
    if joined > 0 {
        notes.push(format!(
            "In {} a line ends on the middle of another line. The other line was divided there and \
             the beams are joined.",
            places(joined)
        ));
    }
    let doubled = twice.whole + twice.parts;
    if doubled > 0 {
        let what = match (twice.whole, twice.parts) {
            (1, 0) => "1 line lies on another line".to_string(),
            (n, 0) => format!("{n} lines lie on other lines"),
            (0, 1) => "A part of 1 line lies on another line".to_string(),
            (0, n) => format!("Parts of {n} lines lie on other lines"),
            (_, _) => format!("{doubled} lines lie on other lines, some of them only in part"),
        };
        notes.push(format!(
            "{what}. Only one beam was made there, or it would be twice as stiff."
        ));
    }
    if twice.kept > 0 {
        notes.push(format!(
            "In {} places two lines lie on each other and both are there, so the beam is twice as \
             stiff. Delete one of them in the CAD file.",
            twice.kept
        ));
    }
    if crossings > 0 {
        notes.push(format!(
            "In {} lines cross but none ends there. The beams are not joined there. To join them, \
             divide the lines at that point in the CAD file.",
            places(crossings)
        ));
    }
    notes
}

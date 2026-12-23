//! Beams from the lines of a CAD file (0.9.6, issue #363).
//!
//! # From lines to beams
//! A straight line becomes one beam. A curve becomes a chain of straight beams with their ends
//! on the curve, each turning by at most [`MOST_TURN_DEG`]: on an arc of radius R the chain is
//! at most 0.0022 R away from it (R (1 − cos 3.75°)). [`CadLines::deviation`] is the largest
//! distance measured in this file.
//!
//! Ends of lines that are within `TOUCHING_LINES` of each other become one point, so the beams
//! there are joined. A line that ends **on** another one, but not at its end, is not joined to
//! it; a note says so.
//!
//! # Which way the sections point
//! Without a direction, the first axis of a section points up (Z), or along X on an upright
//! beam. On a curve that is upright somewhere, that rule makes the section jump from one beam
//! to the next. There, every beam of the chain gets a direction of its own: the one of the
//! first beam, carried along the curve without twisting.

use simplesim_core::orthotropic::PARALLEL_LIMIT_DEG;
use simplesim_core::{
    Beam, BeamFrame, BeamId, BeamPoint, BeamPointId, Command, EdgeKind, FrameId, FrameSource,
    NewFrameFile, PartEdge, PartEdgeId, StepFile, StudyId, Vec3,
};

use crate::MeshError;
use crate::fit::{V, add, cross, dot, norm, scale, sub, unit};
use crate::import::part_edge_facts_as;
use crate::loose::{box_of, touching};
use crate::session::Session;

/// The most that a curve turns along one beam (degrees): 12 beams in 90°.
pub const MOST_TURN_DEG: f64 = 7.5;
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

/// Points along a curve so that it turns by at most [`MOST_TURN_DEG`] between two, with the
/// largest distance of the curve from the straight pieces.
fn chain(s: &mut Session, tag: i32) -> Result<(Vec<V>, f64), MeshError> {
    let (a, b) = s.curve_bounds(tag)?;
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
    let closed = norm(sub(on[0], on[SAMPLES])) <= 1e-9 * (1.0 + norm(on[0]));
    let least = if closed { 3 } else { 1 };
    let pieces = ((total / MOST_TURN_DEG - 1e-6).ceil() as usize).max(least);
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
    Ok((points, off))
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
    let mut kept: Vec<i32> = Vec::new();
    for c in curves {
        if s.occ_mass(1, *c)? > near {
            kept.push(*c);
        }
    }
    let mut notes = Vec::new();
    if kept.len() < curves.len() {
        notes.push(format!(
            "{} line(s) without length were left out.",
            curves.len() - kept.len()
        ));
    }
    let numbered = (1u32..).zip(kept.iter().copied());
    let lines = part_edge_facts_as(s, numbered, diagonal)?;
    let mut points: Vec<BeamPoint> = Vec::new();
    let mut beams: Vec<Beam> = Vec::new();
    let mut deviation = 0.0_f64;
    // The points that are ends of lines; only those are joined.
    let mut ends: Vec<(BeamPointId, V)> = Vec::new();
    for (line, tag) in lines.iter().zip(&kept) {
        let places = if line.kind == EdgeKind::Line {
            vec![line.start.to_array(), line.end.to_array()]
        } else {
            let (places, off) = chain(s, *tag)?;
            deviation = deviation.max(off);
            places
        };
        let turned = if places.len() > 2 {
            directions(&places)
        } else {
            None
        };
        let mut ids = Vec::with_capacity(places.len());
        for (i, p) in places.iter().enumerate() {
            let is_end = i == 0 || i + 1 == places.len();
            let there = (ends.iter()).find(|(_, q)| is_end && norm(sub(*p, *q)) <= near);
            if let Some((id, _)) = there {
                ids.push(*id);
                continue;
            }
            let id = BeamPointId(points.len() as u32 + 1);
            points.push(BeamPoint {
                id,
                position: v3(*p),
            });
            if is_end {
                ends.push((id, *p));
            }
            ids.push(id);
        }
        for (i, w) in ids.windows(2).enumerate() {
            beams.push(Beam {
                line: Some(line.id),
                direction: turned.as_ref().map(|d| v3(d[i])),
                ..Beam::new(BeamId(beams.len() as u32 + 1), w[0], w[1])
            });
        }
    }
    notes.extend(ends_on_lines(&points, &beams, near));
    Ok(CadLines {
        lines,
        points,
        beams,
        deviation,
        notes,
    })
}

/// A note for the ends of lines that lie on another line but not at its end.
fn ends_on_lines(points: &[BeamPoint], beams: &[Beam], near: f64) -> Option<String> {
    let frame = BeamFrame {
        id: FrameId(0),
        name: String::new(),
        points: points.to_vec(),
        beams: beams.to_vec(),
        source: None,
    };
    let mut found: Vec<(PartEdgeId, PartEdgeId)> = Vec::new();
    for b in beams {
        for end in [b.a, b.b] {
            let Some(p) = frame.point(end).map(|p| p.position.to_array()) else {
                continue;
            };
            for other in beams.iter().filter(|o| o.line != b.line) {
                let Some((u, v)) = frame
                    .ends(other)
                    .filter(|_| other.a != end && other.b != end)
                else {
                    continue;
                };
                let (u, chord) = (u.to_array(), v.minus(u).to_array());
                let share = dot(sub(p, u), chord) / dot(chord, chord);
                let on = (0.0..=1.0).contains(&share)
                    && norm(sub(p, add(u, scale(chord, share)))) <= near;
                if let (true, Some(x), Some(y)) = (on, b.line, other.line)
                    && !found.contains(&(x, y))
                {
                    found.push((x, y));
                }
            }
        }
    }
    let list: Vec<String> = (found.iter().take(5))
        .map(|(x, y)| format!("line {} on line {}", x.0, y.0))
        .collect();
    let more = found.len().saturating_sub(5);
    (!found.is_empty()).then(|| {
        format!(
            "Some lines end on another line, but not at its end: {}{}. The beams are not joined \
             there. Divide the other line at that point in the CAD file to join them.",
            list.join(", "),
            if more > 0 {
                format!(" and {more} more")
            } else {
                String::new()
            }
        )
    })
}

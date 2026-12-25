//! Picked points on shells and beams (0.9.6, issue #372): a point keeps **what was clicked**
//! (the side of a sheet, or the place on a beam's cross-section), so that the table reads
//! there what the probe read, also after a new run. Without this a point on a sheet that
//! stands on a solid would read the solid, and a point on a beam would find nothing.
//!
//! The reading comes from a drawing of the whole study (nothing hidden or moved apart).

use simplesim_core::run::{Point, RunResults};
use simplesim_core::{BeamId, FaceId, FrameId, PartId};

use super::thin_draw::{Drawn, DrawnOn};

/// What a kept point is on.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum On {
    /// A solid: read at the point itself.
    #[default]
    Solid,
    /// One side of a sheet.
    Sheet {
        /// The part.
        part: PartId,
        /// The CAD face.
        face: FaceId,
        /// The side the normal points to, or the other one.
        top: bool,
        /// The place of the sheet's mesh there (mm).
        at: Point,
    },
    /// A beam.
    Beam {
        /// The frame.
        frame: FrameId,
        /// The beam.
        beam: BeamId,
        /// The distance from its end `a` (mm).
        at: f64,
        /// (y, z) in its cross-section (mm).
        section: [f64; 2],
        /// Where a joint acts the beam has two values at one place: this is the one after
        /// it (towards end `b`).
        after: bool,
    },
}

/// What is at the kept place in the drawing.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Found {
    /// The clicked surface there (mm).
    pub point: Point,
    /// The plot's value, NaN where it has none.
    pub value: f64,
    /// The movement of the middle of the sheet or of the beam's line (mm).
    pub displacement: f64,
    /// False when the nearest place of the sheet or section was read.
    pub inside: bool,
}

fn sub(a: Point, b: Point) -> Point {
    std::array::from_fn(|k| a[k] - b[k])
}

fn dot(a: Point, b: Point) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// The (y, z) of a drawn corner of a beam beside its line.
fn in_section(
    results: &RunResults,
    frame: FrameId,
    beam: BeamId,
    at: f64,
    place: Point,
) -> Option<[f64; 2]> {
    let thin = results.thin.as_deref()?;
    let b = thin.frame(frame)?.beam(beam)?;
    let r = sub(place, b.position(at));
    Some([dot(r, b.axes[1]), dot(r, b.axes[2])])
}

/// What the drawn corner `node` is on. `place` is where it is drawn, without any moving apart
/// of the parts.
pub fn anchor(results: &RunResults, drawn: &Drawn, node: usize, place: Point) -> On {
    match drawn.on.get(node) {
        Some(DrawnOn::Sheet(..)) => {
            let tris = drawn.view.mesh.shells.tris.iter();
            let of = (tris.zip(drawn.sheet_tris.iter()))
                .find_map(|(t, of)| of.filter(|_| t.contains(&node)));
            let at = (drawn.node_of.get(node)).and_then(|n| results.mesh.nodes.get(*n));
            match (of, at) {
                (Some((part, face, top)), Some(at)) => On::Sheet {
                    part,
                    face,
                    top,
                    at: *at,
                },
                _ => On::Solid,
            }
        }
        Some(&DrawnOn::Beam(frame, beam, at)) => {
            match in_section(results, frame, beam, at, place) {
                Some(section) => On::Beam {
                    frame,
                    beam,
                    at,
                    section,
                    // A corner of the same place and point of the section was drawn before.
                    after: (drawn.on.iter().take(node).enumerate()).any(|(i, on)| {
                        *on == DrawnOn::Beam(frame, beam, at)
                            && (drawn.view.mesh.nodes.get(i))
                                .and_then(|p| in_section(results, frame, beam, at, *p))
                                .is_some_and(|[y, z]| {
                                    (y - section[0]).hypot(z - section[1]) <= 1e-9
                                })
                    }),
                },
                None => On::Solid,
            }
        }
        _ => On::Solid,
    }
}

/// The weights of the corners at the point of a triangle nearest to `p` (Ericson,
/// *Real-Time Collision Detection*, 5.1.5).
fn nearest_in_triangle(p: Point, [a, b, c]: [Point; 3]) -> [f64; 3] {
    let (ab, ac, ap) = (sub(b, a), sub(c, a), sub(p, a));
    let (d1, d2) = (dot(ab, ap), dot(ac, ap));
    if d1 <= 0.0 && d2 <= 0.0 {
        return [1.0, 0.0, 0.0];
    }
    let bp = sub(p, b);
    let (d3, d4) = (dot(ab, bp), dot(ac, bp));
    if d3 >= 0.0 && d4 <= d3 {
        return [0.0, 1.0, 0.0];
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        let v = d1 / (d1 - d3);
        return [1.0 - v, v, 0.0];
    }
    let cp = sub(p, c);
    let (d5, d6) = (dot(ab, cp), dot(ac, cp));
    if d6 >= 0.0 && d5 <= d6 {
        return [0.0, 0.0, 1.0];
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        let w = d2 / (d2 - d6);
        return [1.0 - w, 0.0, w];
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && d4 - d3 >= 0.0 && d5 - d6 >= 0.0 {
        let w = (d4 - d3) / ((d4 - d3) + (d5 - d6));
        return [0.0, 1.0 - w, w];
    }
    let all = va + vb + vc;
    let (v, w) = (vb / all, vc / all);
    [1.0 - v - w, v, w]
}

fn mix(corners: &[(usize, f64)], drawn: &Drawn, inside: bool) -> Found {
    let sum = |of: &dyn Fn(usize) -> f64| {
        (corners.iter())
            .filter(|(_, w)| w.abs() > 1e-9)
            .map(|&(i, w)| w * of(i))
            .sum::<f64>()
    };
    let at = |v: &[f64], i: usize| v.get(i).copied().unwrap_or(f64::NAN);
    let places = &drawn.view.mesh.nodes;
    Found {
        point: std::array::from_fn(|k| sum(&|i| places.get(i).map_or(f64::NAN, |p| p[k]))),
        value: sum(&|i| at(&drawn.data.values, i)),
        displacement: sum(&|i| at(&drawn.moved, i)),
        inside,
    }
}

/// How far off the sheet (as a share of the longest side of the element) a place still is on
/// it: a curved sheet meshed anew lies a little beside the old flat elements.
const ON_SHEET: f64 = 0.15;

/// The nearest triangle so far: its distance squared from the kept place, its corners as
/// drawn nodes, their weights at the nearest point and where they are in the mesh.
struct Nearest {
    far: f64,
    nodes: [usize; 3],
    weights: [f64; 3],
    corners: [Point; 3],
}

fn sheet(
    results: &RunResults,
    drawn: &Drawn,
    side: (PartId, FaceId, bool),
    at: Point,
) -> Option<Found> {
    let node = |i: usize| {
        (drawn.node_of.get(i))
            .and_then(|n| results.mesh.nodes.get(*n))
            .copied()
    };
    let mut best: Option<Nearest> = None;
    for (t, of) in drawn
        .view
        .mesh
        .shells
        .tris
        .iter()
        .zip(drawn.sheet_tris.iter())
    {
        if *of != Some(side) {
            continue;
        }
        let (Some(a), Some(b), Some(c)) = (node(t[0]), node(t[1]), node(t[2])) else {
            continue;
        };
        let w = nearest_in_triangle(at, [a, b, c]);
        let near: Point = std::array::from_fn(|k| w[0] * a[k] + w[1] * b[k] + w[2] * c[k]);
        let far = dot(sub(at, near), sub(at, near));
        if best.as_ref().is_none_or(|n| far < n.far) {
            best = Some(Nearest {
                far,
                nodes: *t,
                weights: w,
                corners: [a, b, c],
            });
        }
    }
    let Nearest {
        far,
        nodes: t,
        weights: w,
        corners: [a, b, c],
    } = best?;
    let longest = [sub(b, a), sub(c, b), sub(a, c)]
        .map(|e| dot(e, e).sqrt())
        .into_iter()
        .fold(0.0, f64::max);
    let far = far.sqrt();
    let corners = [(t[0], w[0]), (t[1], w[1]), (t[2], w[2])];
    (far <= longest).then(|| mix(&corners, drawn, far <= ON_SHEET * longest))
}

fn beam(
    results: &RunResults,
    drawn: &Drawn,
    frame: FrameId,
    id: BeamId,
    at: f64,
    section: [f64; 2],
    after: bool,
) -> Option<Found> {
    let length = results.thin.as_deref()?.frame(frame)?.beam(id)?.length;
    let slack = 1e-6 * length.max(1.0);
    if at > length + slack {
        return None;
    }
    // Per place along the beam: the corner of the section nearest to the kept one, before a
    // step at that place and after it (the same without one).
    let mut places: Vec<(f64, f64, usize, usize)> = Vec::new();
    let mut size: f64 = 0.0;
    for (i, on) in drawn.on.iter().enumerate() {
        let &DrawnOn::Beam(f, b, x) = on else {
            continue;
        };
        if (f, b) != (frame, id) {
            continue;
        }
        let [y, z] = in_section(results, f, b, x, *drawn.view.mesh.nodes.get(i)?)?;
        size = size.max(y.hypot(z));
        let far = (y - section[0]).hypot(z - section[1]);
        match places.last_mut() {
            Some(last) if (last.0 - x).abs() <= slack => {
                if far < last.1 - slack {
                    *last = (x, far, i, i);
                } else if far <= last.1 + slack {
                    last.3 = i;
                }
            }
            _ => places.push((x, far, i, i)),
        }
    }
    let next = places.iter().position(|p| p.0 >= at - slack)?;
    let (x1, far, i1, behind) = places[next];
    let inside = far <= 0.1 * size;
    if (x1 - at).abs() <= slack || next == 0 {
        let i = if after { behind } else { i1 };
        return Some(mix(&[(i, 1.0)], drawn, inside));
    }
    // Between two places: from after the step behind to before the step ahead.
    let (x0, _, _, i0) = places[next - 1];
    let t = (at - x0) / (x1 - x0);
    Some(mix(&[(i0, 1.0 - t), (i1, t)], drawn, inside))
}

/// What `on` reads in `drawn` (a drawing of the whole study). `None` for a solid, and when the
/// results have no such place any more.
pub fn read(results: &RunResults, drawn: &Drawn, on: On) -> Option<Found> {
    match on {
        On::Solid => None,
        On::Sheet {
            part,
            face,
            top,
            at,
        } => sheet(results, drawn, (part, face, top), at),
        On::Beam {
            frame,
            beam: id,
            at,
            section,
            after,
        } => beam(results, drawn, frame, id, at, section, after),
    }
}

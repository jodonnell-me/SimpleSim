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
//! Not the width: a strip that is only as wide as it is thick bends and twists as the solid does, if it
//! is long (measured: 0.1 and 1 %). So the narrow flange of a long part is no reason for a warning.
//!
//! # Beams
//! Length against height, the larger side of the section, of every **straight member**: beams that go on
//! in one line with the same section, also through points where others join it. A cross-bar near the
//! end of a post does not make a short beam out of the post's end.
//!
//! # Details
//! A sheet or member with less than [`DETAIL`] of the area or length of its part or frame, most of which
//! is above the same limit, is a detail: a tab, a pad, a lug. It changes the movement of the whole
//! little, so it does not stop the run and has no warning of its own (owner decision 2026-12-23). One
//! note per part tells that its own stress is less exact.
//!
//! # Curved sheets at an edge
//! See [`Thin::coarse_edges`]: a note where the mesh is too coarse for the bending at such an edge.
//!
//! # What this judges wrongly
//! * A round tube that is drawn as the middle of its wall, with pressure inside: the load is the pressure
//!   times the area of the drawn face, which is larger than the inside of the wall. With a
//!   diameter of 10 times the wall the sheet shows 8 % too much stress.
//! * A long sheet that is bent across its short side, as a low rib under a load from the side, is less
//!   exact than its length says.
//! * A plate with a web across it counts as one sheet when the web is joined to it by a joint, and as
//!   two when both are picked on one solid.

use super::report::{Sheets, chains, end_forces};
use super::{Thin, frames::Frame};
use crate::coupling::cross;
use crate::solve::SolveError;
use crate::surface::{add_scaled, dot, norm, sub, unit};
use simplesim_core::cross_section::SectionShape;
use simplesim_core::run::Point;
use simplesim_core::thin_results::{STOP_BELOW, SlenderOn, Slenderness, SoftCorners, WARN_BELOW};
use simplesim_core::units::Quantity;
use simplesim_core::{BeamPointId, FaceId, Project};
use std::collections::{BTreeMap, BTreeSet};

/// Below this share of its part or frame a sheet or member is a detail.
const DETAIL: f64 = 0.1;
/// Below this diameter against the wall a tube with pressure inside shows more than 4 % too little stress, 8 %
/// at 3 (docs/BENCHMARKS.md, section 19); that is worth a word.
const PRESSED: f64 = 5.0;
/// A sheet closes round if the sum of its normals is below this share of its area: 0 for a tube, 0.64
/// for half of one.
const CLOSES: f64 = 0.2;
/// Beams that meet at less than this angle (degrees) go on in a line; there is no corner.
const CORNER: f64 = 15.0;
/// Extra movement below this share is not told.
const SOFT: f64 = 0.05;

/// What [`Thin::limits`] finds.
pub(crate) struct Limits {
    pub slenderness: Vec<Slenderness>,
    pub notes: Vec<String>,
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
}

impl Region {
    /// Its length, or its diameter if it closes round, which the flag says.
    fn size(&self, thin: &Thin) -> (f64, bool) {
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
            return (2.0 * across / self.area, true);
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
        // The smallest rectangle, among those turned by 3° from each other.
        let long = (0..30).map(|i| {
            let (s, c) = (3.0 * f64::from(i)).to_radians().sin_cos();
            let (a, b) = (
                extent(add_scaled(u.map(|x| c * x), s, v)),
                extent(add_scaled(v.map(|x| c * x), -s, u)),
            );
            (a * b, a.max(b))
        });
        let long = long.min_by(|a, b| a.0.total_cmp(&b.0)).map_or(0.0, |x| x.1);
        (long.max(extent(n)), false)
    }
}

fn list(numbers: impl Iterator<Item = u32>) -> String {
    let all: Vec<String> = numbers.map(|n| n.to_string()).collect();
    match all.len() {
        0..=5 => all.join(", "),
        n => format!("{} and {} more", all[..5].join(", "), n - 5),
    }
}

impl Thin<'_> {
    /// The ratios of all sheets and members, with the warnings; refuses what is too thick or too short.
    /// Needs nothing but the mesh, so it runs before the solution.
    pub fn limits(&self, project: &Project, sheets: &Sheets) -> Result<Limits, SolveError> {
        let mut out = Vec::new();
        let mut details = Vec::new();
        let mut coarse_edges = false;
        let mut stop = Vec::new();
        let units = project.display_units;
        let mm = |v: f64| units.value_text(Quantity::Length, v);
        for s in &self.shells {
            let mut own: Vec<(Slenderness, f64)> = Vec::new();
            let regions = self.regions(s.elements.clone(), sheets);
            let whole: f64 = regions.iter().map(|r| r.area).sum();
            for r in regions {
                let (size, round) = r.size(self);
                let one = Slenderness {
                    on: SlenderOn::Sheet {
                        part: s.id,
                        faces: r.faces,
                    },
                    size,
                    thickness: r.thickness,
                    round,
                    detail: false,
                    warning: None,
                };
                own.push((one, r.area / whole));
            }
            let what = |x: &Slenderness| {
                let SlenderOn::Sheet { faces, .. } = &x.on else {
                    return String::new();
                };
                format!(
                    "Part '{}' (face{} {}): the sheet is only {} times as {} as it is thick ({} \
                     against {}).",
                    s.name,
                    if faces.len() == 1 { "" } else { "s" },
                    list(faces.iter().map(|f| f.0)),
                    ratio_text(x.ratio()),
                    if x.round { "wide" } else { "long" },
                    mm(x.size),
                    mm(x.thickness)
                )
            };
            let small = judge(
                &mut own,
                |x, stopped| {
                    let what = what(x);
                    if stopped {
                        return format!(
                            "{what} That is too thick for a shell. Calculate the part as a solid."
                        );
                    }
                    let more = if x.round && x.ratio() < PRESSED {
                        " With a pressure inside, the highest stress can be up to 10 % higher than shown."
                    } else {
                        ""
                    };
                    format!(
                        "{what} Below {WARN_BELOW} times a shell is less exact, most of all near its corners \
                     and joints.{more} Calculate the part as a solid if the result matters."
                    )
                },
                &mut stop,
            );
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
            let coarse = self.coarse_edges(s, sheets);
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
            for chain in chains(f.frame, false, |_| false) {
                let length: f64 = (chain.iter())
                    .map(|(b, _)| f.frame.length(b).unwrap_or(0.0))
                    .sum();
                let section = f
                    .sections
                    .iter()
                    .find(|s| Some(s.section.id) == chain[0].0.section);
                let one = Slenderness {
                    on: SlenderOn::Member {
                        frame: f.frame.id,
                        beams: chain.iter().map(|(b, _)| b.id).collect(),
                    },
                    size: length,
                    thickness: section.map_or(f64::NAN, |s| s.height()),
                    round: false,
                    detail: false,
                    warning: None,
                };
                own.push((one, length));
            }
            let whole: f64 = own.iter().map(|x| x.1).sum();
            own.iter_mut().for_each(|x| x.1 /= whole);
            let small = judge(
                &mut own,
                |x, stopped| {
                    let SlenderOn::Member { beams, .. } = &x.on else {
                        return String::new();
                    };
                    let one = beams.len() == 1;
                    let what = format!(
                        "Frame '{}', beam{} {}: only {} times as long as the cross-section is high ({} \
                     against {}).",
                        f.frame.name,
                        if one { "" } else { "s" },
                        list(beams.iter().map(|b| b.0)),
                        ratio_text(x.ratio()),
                        mm(x.size),
                        mm(x.thickness)
                    );
                    if stopped {
                        format!("{what} That is too short for a beam. Calculate it as a solid.")
                    } else {
                        format!(
                            "{what} Below {WARN_BELOW} times a beam is less exact, most of all near its ends \
                         and corners. Calculate it as a solid if the result matters."
                        )
                    }
                },
                &mut stop,
            );
            if small > 0 {
                details.push(format!(
                    "Frame '{}': {small} short {} less than {WARN_BELOW} times as long as high. The stress \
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
        })
    }

    /// The bending of a curved sheet at an edge that is held falls to nothing within about √(R t) (S. P.
    /// Timoshenko, S. Woinowsky-Krieger, *Theory of Plates and Shells*, 2nd ed., §114–115 — to be
    /// checked). Gives the size of the elements at the worst edge of a part and a better one, where
    /// they are larger than that: then more than 5 % of the stress there is lost, and with 2.7 times
    /// the length more than a quarter (docs/BENCHMARKS.md, section 19).
    fn coarse_edges(&self, s: &super::ShellPart, sheets: &Sheets) -> Option<(f64, f64)> {
        let mesh = self.mesh;
        let shells = &mesh.shells;
        // The smooth sheets at every node.
        let mut at: BTreeMap<usize, BTreeSet<usize>> = BTreeMap::new();
        for e in s.elements.clone() {
            for n in shells.tris[e] {
                at.entry(n).or_default().insert(sheets.region[e]);
            }
        }
        let mut worst: Option<(f64, f64, f64)> = None;
        for e in s.elements.clone() {
            let (tri, normals) = (shells.tris[e], shells.normals_of(e));
            let held = |k: usize| {
                let across = |d: &Point| dot(*d, normals[k]).abs() > 0.3;
                at.get(&tri[k]).is_some_and(|r| r.len() > 1)
                    || (self.edges_held.get(&tri[k])).is_some_and(|list| list.iter().any(across))
            };
            let sides = [[0, 1], [1, 2], [2, 0]].map(|[a, b]| {
                let way = sub(mesh.nodes[tri[a]], mesh.nodes[tri[b]]);
                let long = norm(way);
                // How much the sheet turns along the edge, for a side on it: the band is only there if it
                // does. Beside the straight edge of a half tube the sheet bends over a longer way.
                let bend = dot(sub(normals[a], normals[b]), way).abs() / (long * long);
                (long, if held(a) && held(b) { bend } else { 0.0 })
            });
            let size = sides.iter().map(|x| x.0).sum::<f64>() / 3.0;
            let bend = sides.iter().map(|x| x.1).fold(0.0, f64::max);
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

    fn regions(&self, elements: std::ops::Range<usize>, sheets: &Sheets) -> Vec<Region> {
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
    /// # Method
    /// A corner of two thin-walled members gives way like some more length k h of the members, h the
    /// height of the section. k was measured on solids of two equal members at a right angle, once cut at
    /// 45° and once standing on each other, without stiffening plates (docs/BENCHMARKS.md, section 19;
    /// the softer of the two counts). Then
    ///
    /// ```text
    ///   extra work = Σ over the corners  ½ k h M²/(E I),    share = extra work / work of the frame
    /// ```
    ///
    /// M is the moment that goes through the corner, in the plane of the two members or out of it. For one
    /// load the share is that of the movement at the load. Each beam end counts for half a corner.
    pub(super) fn soft_corners(&self, f: &Frame, u: &[f64]) -> Option<SoftCorners> {
        struct End {
            out: Point,
            moment: Point,
            /// k h/(E I) in the plane and out of it.
            soft: [f64; 2],
        }
        let mut at: BTreeMap<usize, Vec<End>> = BTreeMap::new();
        let ends: BTreeMap<usize, BeamPointId> =
            f.mesh.points.iter().map(|(p, n)| (*n, *p)).collect();
        let mut work = 0.0;
        for r in &self.rods[f.rods.clone()] {
            let values = &f.sections[r.section].values;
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
            let s = &f.sections[r.section];
            let [plane, across] = give(&s.section.shape);
            let to = s.height() / (e * i[0].max(i[1]));
            for k in 0..2 {
                if !ends.contains_key(&r.nodes[k]) || r.hinges[k] {
                    continue;
                }
                let [x, y, z] = r.beam.axes;
                let m = &both[k];
                let moment = std::array::from_fn(|c| {
                    m.torque * x[c] + m.moment_y * y[c] + m.moment_z * z[c]
                });
                at.entry(r.nodes[k]).or_default().push(End {
                    out: if k == 0 { x } else { x.map(|v| -v) },
                    moment,
                    soft: [plane * to, across * to],
                });
            }
        }
        let least = CORNER.to_radians().sin();
        let mut extra = 0.0;
        for list in at.values() {
            for (i, a) in list.iter().enumerate() {
                // The member that makes the widest corner with it gives the plane.
                let normals = (list.iter().enumerate())
                    .filter(|(j, _)| *j != i)
                    .map(|(_, b)| cross(a.out, b.out));
                let Some(n) = normals.max_by(|p, q| norm(*p).total_cmp(&norm(*q))) else {
                    continue;
                };
                if norm(n) < least {
                    continue;
                }
                let n = n.map(|v| v / norm(n));
                let inside = dot(a.moment, n);
                let across = dot(a.moment, a.moment) - inside * inside;
                extra += 0.25 * (a.soft[0] * inside * inside + a.soft[1] * across.max(0.0));
            }
        }
        let share = extra / work;
        (share > SOFT).then(|| SoftCorners {
            frame: f.frame.id,
            share,
            text: format!(
                "Frame '{}': its corners are calculated as stiff, but the walls of its cross-sections are \
                 thin and give way there. The real movement can be about {:.0} % larger, if the corners \
                 have no stiffening plates. This is an estimate, and not in the results.",
                f.frame.name,
                100.0 * share
            ),
        })
    }
}

/// k in the plane of a corner and out of it, by the height h over the wall t; see
/// [`Thin::soft_corners`]. Measured at h/t = 5, 10 and 20, and nothing at 5; larger ones follow the same
/// curve. An I section gives way in its own plane only: out of it, the beam model is too soft already.
fn give(shape: &SectionShape) -> [f64; 2] {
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
        } => of(height.max(width) / wall, [0.9, 0.4, 3.5, 1.35]),
        ISection {
            height,
            web,
            flange,
            ..
        } => of(height / web.min(flange), [1.3, 0.3, 0.0, 1.0]),
        _ => [0.0; 2],
    }
}

/// Marks the details, and gives every other one that is below the limits its text; those that stop go to
/// `stop`. Returns how many details are below the limit for a warning.
fn judge(
    list: &mut [(Slenderness, f64)],
    text: impl Fn(&Slenderness, bool) -> String,
    stop: &mut Vec<String>,
) -> usize {
    // Most of the part or frame is above a limit.
    let most = |limit: f64| {
        let above = list.iter().filter(|(x, _)| x.ratio() >= limit);
        above.map(|x| x.1).sum::<f64>() > 0.5
    };
    let (no_stop, no_warning) = (most(STOP_BELOW), most(WARN_BELOW));
    let mut small = 0;
    for (x, share) in list {
        if x.ratio().is_nan() || x.ratio() >= WARN_BELOW {
            continue;
        }
        let stops = x.ratio() < STOP_BELOW;
        if *share < DETAIL && if stops { no_stop } else { no_warning } {
            x.detail = true;
            small += 1;
        } else if stops {
            stop.push(text(x, true));
        } else {
            x.warning = Some(text(x, false));
        }
    }
    small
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

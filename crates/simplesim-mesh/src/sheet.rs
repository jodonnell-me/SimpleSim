//! The thickness of a thin solid below picked faces (0.9.6, issue #363).
//!
//! # How it is measured
//! From many points spread evenly over the face ([`SAMPLES`], fewer on a curved one), a line goes
//! into the solid, square to the face there, up to the first place where it leaves the solid. The
//! triangles of the [`Skin`] say where that is; on a curved back the place is then worked out on
//! the exact surface of the CAD file: the line is cut with the tangent plane at the nearest point
//! of the surface, and again from there, until it is on the surface to a billionth of the part
//! (Newton's method). So bent sheets, tubes and balls are measured as exactly as flat ones.
//! More lines go in beside the edges of the back of the sheet, so that a rib, a boss or a pocket
//! between the points is found too. (A dent without an edge, smaller than the distance of the
//! points, can still be missed.) Every point stands for the area around it.
//!
//! Straight through a round bar or a ball the line also comes out on the other side, but there
//! is no sheet: its middle would be a line or a point. Such points count as nothing found.
//!
//! # Constant or not
//! The thickness is that of the thinnest places where the back is parallel to the face, when all
//! of them are within [`SAME_THICKNESS`] of each other. Everything else must be one of these:
//! - a **wall or rib** that stands on the back of the sheet, also the side wall of a box or
//!   a tube along the border of the face. It is narrow: no circle wider than [`NARROW`] times
//!   the thickness fits into it, just behind the sheet. A round boss on a flat sheet, like a
//!   welded stud, counts too. The sheet itself goes on in front of
//!   it, so this does not change the thickness. [`FaceThickness::extra`] says where and how
//!   much, because a shell of this face leaves that material out;
//! - a **chamfer, rounding or countersink** of the back along a hole or the border of the face:
//!   thinner, with a slanting back, and at most twice the thickness wide
//!   ([`FaceThickness::thinner`]).
//!
//! On a curved sheet a straight way along the sheet leaves a wide thicker part through its own
//! curved back after a short distance. That is not the side of a wall. So a side counts only where
//! the way out is roughly square to it ([`SQUARE`]), and only when the material is really lower
//! just beyond it, measured from the face again ([`Solid::ends_there`]). In doubt there is no side,
//! and so no wall.
//!
//! Anything wider is a **thicker or thinner part** of the sheet: a pad, a boss, a pocket. Then the
//! thickness is not constant, and the smallest and largest values are reported, never one number.
//!
//! The same when more than half of the face is covered by such walls and chamfers, together with
//! the clear strips between two walls that are narrower than those walls
//! ([`FaceThickness::covered`]). A block with grooves is no sheet with ribs.
//!
//! # Faces that are no side of a sheet
//! A narrow face along the rim of a sheet is less wide than the solid is thick behind it, and
//! meets its neighbours at an angle. (The inside of a tight bend can also be narrow, but goes
//! over into its neighbours smoothly.) A face that is about as long as it is wide, with more
//! material behind it than that, belongs to a part that is no sheet: a cube.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use simplesim_core::run::RunControl;
use simplesim_core::{DisplayUnits, FaceId, Part, PartEdgeId, Quantity, ShellFace};

use crate::MeshError;
use crate::fit::{V, add, cross, dot, norm, scale, sub, unit};
use crate::import::{TempFile, cad_extension, open_part_file, read_logged};
use crate::joints::inner_points;
use crate::loose::TOUCHING_LINES;
use crate::measure::with_unit;
use crate::session::Session;
use crate::skin::{Hit, Skin, Triangle};
use crate::volume::check_cancel;

/// About how many points of a flat face are measured.
pub const SAMPLES: usize = 10_000;
/// The same for a curved face, where each takes longer.
pub const SAMPLES_CURVED: usize = 2_500;
/// Largest difference from the middle value, as a share of it, of a constant thickness.
pub const SAME_THICKNESS: f64 = 0.01;
/// The largest share of a face that walls, ribs and chamfers may cover.
pub const COVERED: f64 = 0.5;
/// Material behind a sheet that is at most this many times the thickness across is a wall or
/// rib, not a thicker part of the sheet.
pub const NARROW: f64 = 3.0;
/// A chamfer or countersink is at most this many times the thickness wide.
const CHAMFER: f64 = 2.0;
/// A back is parallel to the face when the cosine of the angle is above this (about 6°).
const PARALLEL: f64 = 0.995;
/// So many ways out are checked before a point has no side.
const CHECKED: usize = 6;
/// A way out of a wall goes through its side when the cosine between the way and the outward
/// normal there is above this (53°). Where two ribs cross, the nearest places are the corners
/// between them, at 45° to both sides, and the ways looked at are up to 7.5° off that.
const SQUARE: f64 = 0.6;
/// The free end of a conical boss may be this many times as wide as its foot.
const FLARE: f64 = 1.5;
/// The most lines through the part for one question. A line takes one or two microseconds.
const MOST_LINES: usize = 12_000_000;
/// A rim is at least this many times as long as wide.
const RIM_LENGTH: f64 = 3.0;
/// The most faces that are measured to see whether picked faces are on one side of a sheet.
const MOST_FACES: usize = 200;
/// Faces whose normals differ by less than this cosine (about 30°) go over into each other.
const SMOOTH: f64 = 0.87;

/// What was found behind a face.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SheetThickness {
    /// The same everywhere (mm).
    Constant(f64),
    /// Not the same everywhere: the smallest and the largest value (mm).
    Varies(f64, f64),
    /// The face has no opposite face: a solid ball or round bar.
    NoOpposite,
    /// The face is the narrow rim of a sheet.
    Rim,
    /// The part is too thick here to be a sheet (mm).
    TooThick(f64),
    /// The part has too many details to be measured in a sensible time.
    Unknown,
}

/// A wall, a rib or a round boss that stands on the back of a sheet.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WallBehind {
    /// The share of the face that it stands behind.
    pub share: f64,
    /// The faces on its two sides. A round boss has the same face on both.
    pub sides: [FaceId; 2],
}

/// The thickness below one face.
#[derive(Debug, Clone, PartialEq)]
pub struct FaceThickness {
    /// The face.
    pub face: FaceId,
    /// What was found.
    pub found: SheetThickness,
    /// The faces on the other side of the sheet, the one behind most of the face first.
    pub opposite: Vec<FaceId>,
    /// The share of the face that was measured directly; the rest has a wall behind it.
    pub share: f64,
    /// The walls and ribs behind the rest, when the thickness is constant.
    pub extra: Vec<WallBehind>,
    /// The share of the face where a chamfer, rounding or countersink makes the sheet thinner.
    pub thinner: f64,
    /// The share of the face covered by walls, chamfers and the narrow gaps between walls; 0 when
    /// the sheet itself is not equally thick.
    pub covered: f64,
}

impl FaceThickness {
    /// The thickness when it is one number (mm).
    pub fn constant(&self) -> Option<f64> {
        match self.found {
            SheetThickness::Constant(t) => Some(t),
            _ => None,
        }
    }

    /// What to tell the user when it is not one number.
    pub fn problem(&self, units: DisplayUnits) -> Option<String> {
        let id = self.face.0;
        let mm = |t| with_unit(units, Quantity::Length, t);
        match self.found {
            SheetThickness::Constant(_) => None,
            SheetThickness::Unknown => Some(format!(
                "The thickness below face {id} could not be measured, because the part has too many \
                 details. Type the thickness to calculate with, or keep the part a solid."
            )),
            SheetThickness::Varies(a, b) if self.covered > COVERED => Some(format!(
                "Walls, ribs or chamfers cover most of face {id} from behind ({:.0} %), so the sheet \
                 there has no one thickness: from {} to {}. Type the thickness to calculate with, or \
                 keep the part a solid.",
                100.0 * self.covered,
                mm(a),
                mm(b)
            )),
            SheetThickness::Varies(a, b) => Some(format!(
                "The sheet below face {id} is not equally thick: from {} to {}. Type the \
                 thickness to calculate with, or keep the part a solid.",
                mm(a),
                mm(b)
            )),
            SheetThickness::NoOpposite => Some(format!(
                "Face {id} has no opposite face, so there is no sheet below it. Pick a face of a \
                 thin sheet, or keep the part a solid."
            )),
            SheetThickness::Rim => Some(format!(
                "Face {id} is the narrow rim of a sheet. Pick the wide face beside it."
            )),
            SheetThickness::TooThick(t) => Some(format!(
                "The part is too thick behind face {id} to be a sheet: {}, more than the face is \
                 wide. Pick a wide face of a thin sheet, or keep the part a solid.",
                mm(t)
            )),
        }
    }
}

impl FaceThickness {
    /// What a shell of the faces `picked` leaves out behind this one, in sentences. A wall of
    /// which a side is picked too is in the shell.
    fn left_out(&self, picked: &[FaceId]) -> Vec<String> {
        let share_of = |x: f64| match (100.0 * x).round() {
            y if y < 1.0 => "less than 1".to_string(),
            y => format!("about {y}"),
        };
        let id = self.face.0;
        let mut notes = Vec::new();
        let out: Vec<&WallBehind> = (self.extra.iter())
            .filter(|w| !w.sides.iter().any(|f| picked.contains(f)))
            .collect();
        if !out.is_empty() {
            let share: f64 = out.iter().map(|w| w.share).sum();
            let only_bosses = out.iter().all(|w| w.sides[0] == w.sides[1]);
            let mut names: Vec<String> = (out.iter().take(3))
                .map(|w| match w.sides {
                    [a, b] if a == b => format!("the boss with round face {}", a.0),
                    [a, b] => format!("between faces {} and {}", a.0, b.0),
                })
                .collect();
            if out.len() > 3 {
                names.push(format!("{} more", out.len() - 3));
            }
            notes.push(format!(
                "{} stands behind {} % of face {id} ({}). The shell leaves it out: it \
                 has only the thickness of the sheet there.{}",
                if only_bosses {
                    "A boss"
                } else {
                    "A wall or rib"
                },
                share_of(share),
                names.join(", "),
                if only_bosses {
                    ""
                } else {
                    " To include the wall, pick one of its sides too."
                }
            ));
        }
        if self.thinner > 0.0 && self.constant().is_some() {
            notes.push(format!(
                "A chamfer, rounding or countersink makes the sheet thinner on {} % of face {id}. \
                 The shell has the full thickness there.",
                share_of(self.thinner)
            ));
        }
        notes
    }
}

/// Picked faces of a thin solid, ready for `Command::SetPartShell`.
#[derive(Debug, Clone, PartialEq)]
pub struct PickedShell {
    /// The faces with their measured thickness (none where it is not one number).
    pub faces: Vec<ShellFace>,
    /// The CAD edges of the faces.
    pub edges: Vec<PartEdgeId>,
    /// What was measured, face by face.
    pub measured: Vec<FaceThickness>,
    /// Faces whose thickness must be typed, and walls that the shell leaves out, one sentence
    /// each.
    pub notes: Vec<String>,
}

/// The unit normal of a surface at points on it; `None` where it has none (the tip of a
/// cone), or where the point is not on the face: outside its range of parameters the kernel
/// gives wrong ones, and slowly (found by test).
pub(crate) fn normals_at(
    s: &mut Session,
    tag: i32,
    points: &[V],
) -> Result<Vec<Option<V>>, MeshError> {
    if points.is_empty() {
        return Ok(Vec::new());
    }
    let uv = s.surface_parameters(tag, points)?;
    let normals = s.normals(tag, &uv)?;
    let back = s.surface_points(tag, &uv)?;
    if back.len() != points.len() || normals.len() != points.len() {
        return Err(MeshError::Gmsh(
            "the normals of a face could not be read".into(),
        ));
    }
    let size = points.iter().flatten().fold(0.0_f64, |a, x| a.max(x.abs()));
    let near = 2.0 * TOUCHING_LINES + 1e-7 * size;
    Ok((normals.into_iter().zip(points).zip(back))
        .map(|((n, p), q)| unit(n).filter(|_| norm(sub(*p, q)) <= near))
        .collect())
}

/// A point on a face: its place in the grid, its parameters and its position.
type Place = (Option<usize>, [f64; 2], V);

/// [`inner_points`], or points just inside the border for a face that is so narrow that no
/// grid finds it (the rim of a large bent sheet). Those have no place in a grid.
fn points_in(s: &mut Session, tag: i32, n: usize) -> Result<Vec<Place>, MeshError> {
    let found = inner_points(s, tag, n)?;
    if !found.is_empty() {
        return Ok((found.into_iter())
            .map(|(i, uv, p)| (Some(i), uv, p))
            .collect());
    }
    let mut inside = Vec::new();
    for (_, c) in s.boundary(2, tag, false)? {
        let c = c.abs();
        let by = 1e-3 * s.occ_mass(1, c)?;
        let (a, b) = s.curve_bounds(c)?;
        let t = [0.2, 0.5, 0.8].map(|x| a + x * (b - a));
        let points = s.curve_points(c, &t)?;
        let along = s.curve_directions(c, &t)?;
        let normals = normals_at(s, tag, &points)?;
        for ((p, along), n) in points.iter().zip(along).zip(normals) {
            let Some(to) = n.and_then(|n| unit(cross(n, along))) else {
                continue;
            };
            for by in [by, -by] {
                let q = s.closest_on_surface(tag, &[add(*p, scale(to, by))])?;
                if let Some(q) = q.first()
                    && s.is_on_surface(tag, *q)?
                {
                    inside.push(*q);
                }
            }
        }
    }
    let uv = s.surface_parameters(tag, &inside)?;
    Ok((uv.into_iter().zip(inside))
        .map(|(uv, p)| (None, uv, p))
        .collect())
}

/// +1 when Gmsh's normals of a face point out of the solid, −1 when they point into it.
pub(crate) fn outward_sign(
    s: &mut Session,
    volume: i32,
    tag: i32,
    diagonal: f64,
) -> Result<f64, MeshError> {
    let points: Vec<V> = (points_in(s, tag, 5)?.into_iter())
        .map(|(_, _, p)| p)
        .take(9)
        .collect();
    let normals = normals_at(s, tag, &points)?;
    // The step must stay inside a thin sheet, so it gets smaller, not larger.
    for step in [1e-4, 1e-5, 1e-6].map(|x| x * diagonal) {
        let mut votes = 0;
        for (p, n) in points.iter().zip(&normals) {
            let Some(n) = n else { continue };
            let ahead = s.is_inside(volume, add(*p, scale(*n, step)))?;
            let behind = s.is_inside(volume, sub(*p, scale(*n, step)))?;
            votes += i32::from(behind) - i32::from(ahead);
        }
        if votes.abs() * 2 > points.len() as i32 {
            return Ok(f64::from(votes.signum()));
        }
    }
    Err(MeshError::Gmsh(
        "the outside of a face could not be found".into(),
    ))
}

/// Where a line leaves the solid.
#[derive(Clone, Copy)]
struct Exit {
    face: i32,
    /// Distance along the line (mm).
    at: f64,
    /// How exact that is (mm).
    slack: f64,
    /// The outward normal there.
    normal: V,
}

/// One measuring point.
struct Probe {
    from: V,
    /// Into the solid.
    way: V,
    /// The area of the face that it stands for (mm²).
    weight: f64,
    /// 1/radius of the face where it bulges out of the solid, else 0.
    bulge: f64,
    exit: Option<Exit>,
}

impl Probe {
    /// Whether the back is parallel to the face.
    fn is_parallel(&self) -> bool {
        self.exit
            .is_some_and(|e| dot(e.normal, self.way) > PARALLEL)
    }
}

/// What the probes of a face saw.
struct Seen {
    thinnest: f64,
    thickest: f64,
    /// The middle value by area.
    middle: f64,
    /// The middle value of the thinnest places.
    sheet: f64,
}

impl Seen {
    /// `None` when most of the face has nothing opposite.
    fn of(probes: &[Probe]) -> Option<Self> {
        let all: f64 = probes.iter().map(|p| p.weight).sum();
        // Places that could not be worked out exactly say nothing about the thickness itself.
        let exact = |p: &Probe| p.is_parallel() && p.exit.is_some_and(|e| e.slack == 0.0);
        let mut found: Vec<(f64, f64, bool)> = (probes.iter())
            .filter_map(|p| Some((p.exit?.at, p.weight, exact(p))))
            .collect();
        found.sort_by(|a, b| a.0.total_cmp(&b.0));
        let thickest = found.last()?.0;
        if all <= 0.0 || found.iter().map(|x| x.1).sum::<f64>() < 0.5 * all {
            return None;
        }
        // The middle value by area of a sorted list.
        let middle_of = |list: &[(f64, f64, bool)]| {
            let half = list.iter().map(|x| x.1).sum::<f64>() / 2.0;
            let mut below = 0.0;
            let middle = list.iter().find(|x| {
                below += x.1;
                below >= half
            });
            middle.map(|x| x.0)
        };
        let middle = middle_of(&found)?;
        // A slanting back is no measure of the sheet, unless there is nothing else.
        let parallel: Vec<(f64, f64, bool)> = found.iter().filter(|x| x.2).copied().collect();
        let sheets = if parallel.is_empty() {
            &found
        } else {
            &parallel
        };
        let thinnest = sheets.first()?.0;
        let up_to = sheets.partition_point(|x| x.0 <= thinnest * (1.0 + 2.0 * SAME_THICKNESS));
        Some(Self {
            thinnest,
            thickest,
            middle,
            sheet: middle_of(&sheets[..up_to])?,
        })
    }

    fn same(&self, e: &Exit) -> bool {
        (e.at - self.sheet).abs() <= SAME_THICKNESS * self.sheet + e.slack
    }
}

/// The nearest side of the material behind a sheet, seen from a point in it.
#[derive(Clone)]
struct Side {
    /// How far it is, or the most that was asked for.
    far: f64,
    /// The ways to the nearest places on the sides and how far those are, the nearest first.
    near: Vec<(V, f64)>,
    /// The two faces between which the material is the thinnest.
    faces: [i32; 2],
}

/// What is above a point beyond the border of a face.
enum Above {
    /// Outside the solid.
    Nothing,
    /// A place on a face and the way into the solid there.
    Face(V, V),
    Unclear,
}

/// What picked faces have to do with each other.
enum Pieces {
    /// Nothing to say.
    Fine,
    /// A picked face, one on the other side of the sheet, and the one to pick instead of that.
    TwoSides([FaceId; 3]),
    /// Two picked faces, and the ones between them that are not picked.
    Apart([FaceId; 2], Vec<FaceId>),
    /// It would take too long to find out.
    Unknown,
}

/// The measuring of one solid.
struct Solid<'a> {
    diagonal: f64,
    faces: BTreeSet<i32>,
    /// The faces at each curve.
    at_curve: BTreeMap<i32, Vec<i32>>,
    skin: Skin,
    /// The sign of the outward normal of each face, once needed.
    signs: BTreeMap<i32, f64>,
    /// What was measured so far.
    measured: BTreeMap<FaceId, FaceThickness>,
    /// Lines sent through the part so far.
    lines: usize,
    control: &'a RunControl,
}

impl Solid<'_> {
    /// Counts lines and gives false when there were too many. Stops when cancelled.
    fn may_go_on(&mut self, lines: usize) -> Result<bool, MeshError> {
        check_cancel(self.control)?;
        self.lines += lines;
        Ok(self.lines <= MOST_LINES)
    }

    /// +1 when Gmsh's normals of a face point out of the solid, −1 when they point into it.
    fn sign(&mut self, s: &mut Session, face: i32) -> Result<f64, MeshError> {
        if let Some(sign) = self.signs.get(&face) {
            return Ok(*sign);
        }
        let own: Vec<&Triangle> = (self.skin.triangles.iter())
            .filter(|t| t.face == face)
            .take(20)
            .collect();
        let middles: Vec<V> = own.iter().map(|t| middle_of(&t.corners)).collect();
        let on = s.closest_on_surface(face, &middles)?;
        let sum: f64 = (own.iter().zip(normals_at(s, face, &on)?))
            .filter_map(|(t, n)| Some(dot(t.normal, n?)))
            .sum();
        let sign = if sum < 0.0 { -1.0 } else { 1.0 };
        self.signs.insert(face, sign);
        Ok(sign)
    }

    /// Points spread evenly over a face, with what is behind them, and their distance.
    fn probes(&mut self, s: &mut Session, face: i32) -> Result<(Vec<Probe>, f64), MeshError> {
        let own: Vec<usize> = (0..self.skin.triangles.len())
            .filter(|i| self.skin.triangles[*i].face == face)
            .collect();
        let area_of = |t: &Triangle| {
            let [a, b, c] = t.corners;
            norm(cross(sub(b, a), sub(c, a))) / 2.0
        };
        let area: f64 = own.iter().map(|i| area_of(&self.skin.triangles[*i])).sum();
        let flat = own.iter().all(|i| self.skin.triangles[*i].slack == 0.0);
        let wanted = if flat { SAMPLES } else { SAMPLES_CURVED };
        let apart = (area / wanted as f64).sqrt();
        // Of very many small triangles each takes the area of some before it too.
        let every = (own.len() / wanted).max(1);
        let mut probes = Vec::new();
        for group in own.chunks(every) {
            let areas = group.iter().map(|i| area_of(&self.skin.triangles[*i]));
            let weight: f64 = areas.sum();
            let t = &self.skin.triangles[group[group.len() / 2]];
            let k = (area_of(t).sqrt() / apart).ceil().clamp(1.0, 200.0) as usize;
            let [a, b, c] = t.corners;
            let (u, v) = (
                scale(sub(b, a), 1.0 / k as f64),
                scale(sub(c, a), 1.0 / k as f64),
            );
            for i in 0..k {
                for j in 0..k - i {
                    // The middles of the k² equal parts, which are the right way up or not.
                    for (more, there) in [(1.0 / 3.0, true), (2.0 / 3.0, i + j + 2 <= k)] {
                        if there {
                            let (x, y) = (i as f64 + more, j as f64 + more);
                            probes.push(Probe {
                                from: add(a, add(scale(u, x), scale(v, y))),
                                way: scale(t.normal, -1.0),
                                weight: weight / (k * k) as f64,
                                bulge: t.bulge,
                                exit: None,
                            });
                        }
                    }
                }
            }
        }
        if !flat {
            let sign = self.sign(s, face)?;
            for some in probes.chunks_mut(500) {
                check_cancel(self.control)?;
                let places: Vec<V> = some.iter().map(|p| p.from).collect();
                let on = s.closest_on_surface(face, &places)?;
                let normals = normals_at(s, face, &on)?;
                for ((p, on), n) in some.iter_mut().zip(on).zip(normals) {
                    p.from = on;
                    if let Some(n) = n {
                        p.way = scale(n, -sign);
                    }
                }
            }
        }
        self.leave(s, face, &mut probes)?;
        Ok((probes, apart))
    }

    /// Finds where lines from a face leave the solid.
    fn leave(&mut self, s: &mut Session, face: i32, probes: &mut [Probe]) -> Result<(), MeshError> {
        let least = 1e-9 * self.diagonal;
        // On curved faces the triangles are a little off, so the nearest one can be the wrong
        // one. The exact place then decides, and the next one is tried.
        let mut open: Vec<(usize, f64)> =
            (0..probes.len()).map(|i| (i, -self.skin.slack)).collect();
        for _ in 0..4 {
            if open.is_empty() {
                break;
            }
            check_cancel(self.control)?;
            self.lines += open.len();
            let mut curved: BTreeMap<i32, Vec<(usize, Hit)>> = BTreeMap::new();
            for (i, from) in &open {
                let p = &probes[*i];
                let skin = &self.skin;
                let mut best: Option<Hit> = None;
                skin.meet(p.from, p.way, *from, f64::INFINITY, |h| {
                    let t = &skin.triangles[h.triangle];
                    // Not the triangles that the line starts on.
                    let starts = t.face == face && h.at <= 2.0 * t.slack + least;
                    if h.out
                        && !starts
                        && h.at > least - t.slack
                        && best.is_none_or(|b| h.at < b.at)
                    {
                        best = Some(h);
                    }
                    best.map_or(f64::INFINITY, |b| b.at)
                });
                let Some(h) = best else { continue };
                let t = &skin.triangles[h.triangle];
                if t.slack == 0.0 {
                    probes[*i].exit = Some(Exit {
                        face: t.face,
                        at: h.at,
                        slack: 0.0,
                        normal: t.normal,
                    });
                } else {
                    curved.entry(t.face).or_default().push((*i, h));
                }
            }
            open.clear();
            for (tag, hits) in curved {
                let start = hits.iter().map(|(i, h)| (*i, h.at)).collect();
                let exact: BTreeMap<usize, f64> =
                    self.cross(s, probes, tag, start)?.into_iter().collect();
                let mut found = Vec::with_capacity(hits.len());
                for (i, h) in hits {
                    let slack = self.skin.triangles[h.triangle].slack;
                    let near = |d: &f64| (d - h.at).abs() <= 4.0 * slack + 1e-6 * self.diagonal;
                    match exact.get(&i).copied().filter(near) {
                        Some(d) if d <= least => open.push((i, h.at + least)),
                        Some(d) => found.push((i, d, 0.0, h.triangle)),
                        None => found.push((i, h.at, slack, h.triangle)),
                    }
                }
                let places: Vec<V> = (found.iter())
                    .map(|(i, d, ..)| add(probes[*i].from, scale(probes[*i].way, *d)))
                    .collect();
                let sign = self.sign(s, tag)?;
                for ((i, at, slack, t), n) in found.into_iter().zip(normals_at(s, tag, &places)?) {
                    probes[i].exit = Some(Exit {
                        face: tag,
                        at,
                        slack,
                        normal: n.map_or(self.skin.triangles[t].normal, |n| scale(n, sign)),
                    });
                }
            }
        }
        for p in probes {
            // Straight through a round bar or a ball there is no sheet: its middle would shrink
            // to a line or a point.
            if p.exit.is_some_and(|e| e.at / 2.0 * p.bulge > 0.95) {
                p.exit = None;
            }
        }
        Ok(())
    }

    /// More lines, just beside the edges of the back of the sheet: whatever stands on the back
    /// or is cut into it starts at such an edge, however small it is, and the points can miss
    /// it. They stand for no area.
    fn beside_the_back(
        &mut self,
        s: &mut Session,
        face: i32,
        sheet: f64,
        behind: &BTreeSet<i32>,
    ) -> Result<Vec<Probe>, MeshError> {
        // The wall of a through hole and the rim go from the back to the face itself, so nothing
        // stands behind the sheet there.
        let mut touching = BTreeSet::new();
        for (_, c) in s.boundary(2, face, false)? {
            touching.extend(self.at_curve.get(&c.abs()).into_iter().flatten().copied());
        }
        let mut places = Vec::new();
        for back in behind {
            for (_, c) in s.boundary(2, *back, false)? {
                let on = self.at_curve.get(&c.abs()).into_iter().flatten();
                if on.into_iter().any(|t| t != back && touching.contains(t)) {
                    continue;
                }
                check_cancel(self.control)?;
                let (a, b) = s.curve_bounds(c.abs())?;
                let t = [0.1, 0.5, 0.9].map(|x| a + x * (b - a));
                let points = s.curve_points(c.abs(), &t)?;
                let along = s.curve_directions(c.abs(), &t)?;
                let normals = normals_at(s, *back, &points)?;
                for ((p, along), n) in points.iter().zip(along).zip(normals) {
                    let Some(out) = n.and_then(|n| unit(cross(n, along))) else {
                        continue;
                    };
                    for by in [-0.25, -0.05, 0.05, 0.25] {
                        places.push(add(*p, scale(out, by * sheet)));
                    }
                }
            }
        }
        if places.is_empty() {
            return Ok(Vec::new());
        }
        let on = s.closest_on_surface(face, &places)?;
        let normals = normals_at(s, face, &on)?;
        let sign = self.sign(s, face)?;
        let mut probes: Vec<Probe> = Vec::new();
        for (p, n) in on.into_iter().zip(normals) {
            let Some(n) = n else { continue };
            let way = scale(n, -sign);
            // Only inside the outline: a line through the face there meets one of its triangles.
            let far = 2.0 * self.skin.slack + 1e-6 * self.diagonal;
            if self.is_on(face, p, way, far) {
                probes.push(Probe {
                    from: p,
                    way,
                    weight: 0.0,
                    bulge: 0.0,
                    exit: None,
                });
            }
        }
        self.leave(s, face, &mut probes)?;
        Ok(probes)
    }

    /// Where the lines of some probes cross the surface of face `tag`, also outside its
    /// outline: the probe and the distance along its line. `start` says from where each is
    /// followed.
    fn cross(
        &self,
        s: &mut Session,
        probes: &[Probe],
        tag: i32,
        start: Vec<(usize, f64)>,
    ) -> Result<Vec<(usize, f64)>, MeshError> {
        let tiny = 1e-9 * self.diagonal;
        let (mut on, mut at): (Vec<usize>, Vec<f64>) = start.into_iter().unzip();
        let mut done: Vec<(usize, f64)> = Vec::new();
        for _ in 0..30 {
            if on.is_empty() {
                break;
            }
            let there: Vec<V> = (on.iter().zip(&at))
                .map(|(i, d)| add(probes[*i].from, scale(probes[*i].way, *d)))
                .collect();
            let near = s.closest_on_surface(tag, &there)?;
            let mut next = (Vec::new(), Vec::new());
            for (k, i) in on.iter().enumerate() {
                let p = &probes[*i];
                // From the nearest point of a surface, the way to a point runs along its
                // normal there.
                let off = sub(there[k], near[k]);
                let far = norm(off);
                if far <= tiny {
                    done.push((*i, at[k]));
                    continue;
                }
                let slope = dot(p.way, off) / far;
                let d = at[k] - far / slope;
                // Else the line runs along the surface.
                if slope.abs() >= 1e-3 && d.abs() <= 2.0 * self.diagonal {
                    next.0.push(*i);
                    next.1.push(d);
                }
            }
            (on, at) = next;
        }
        Ok(done)
    }

    /// How far it is from a point in the material to its side, along the sheet, at most `most`.
    /// Stops looking when that is not more than `least`.
    fn side_distance(&mut self, p: V, way: V, most: f64, least: f64) -> f64 {
        let mut far = most;
        // Every fifth direction, all the way round: the near side is met sooner.
        let ways: Vec<V> = directions_along(way, WAYS).collect();
        for i in 0..WAYS {
            self.lines += 1;
            let along = ways[5 * i % WAYS];
            let hit = self.skin.way_out(p, along, far);
            far = hit.filter(|h| self.is_side(h, along)).map_or(far, |h| h.at);
            if far <= least {
                return far;
            }
        }
        self.corner_between(p, way, far, most)
    }

    /// The corner between two ribs that cross can be between two of the ways looked at, and the
    /// next ones pass it. So when a place seems wide, it is looked at in many more ways.
    fn corner_between(&mut self, p: V, way: V, mut far: f64, most: f64) -> f64 {
        if far > 0.8 * most {
            self.lines += 4 * WAYS;
            for along in directions_along(way, 4 * WAYS) {
                let hit = self.skin.way_out(p, along, far);
                far = hit.filter(|h| self.is_side(h, along)).map_or(far, |h| h.at);
            }
        }
        far
    }

    /// Whether `side` is the side of a round boss, like a welded stud, on the back of a flat
    /// sheet: one full cylinder or cone, with the picked face and all of the back flat. On a
    /// curved sheet such a face can be the curved back itself, so there it is never one.
    fn is_boss(
        &self,
        s: &mut Session,
        face: i32,
        side: i32,
        backs: &BTreeSet<i32>,
    ) -> Result<bool, MeshError> {
        for f in backs.iter().chain([&face]) {
            if s.entity_type(2, *f)? != "Plane" {
                return Ok(false);
            }
        }
        let kind = s.entity_type(2, side)?;
        // The seam of a full turn is on its border twice.
        let is_closed =
            (self.at_curve.values()).any(|on| on.iter().filter(|f| **f == side).count() > 1);
        if kind != "Cone" {
            return Ok(is_closed && kind == "Cylinder");
        }
        // Not one that flares out from a narrow foot: then the sheet beside it has material behind it.
        let (mut foot, mut widest) = (0.0_f64, 0.0_f64);
        for (_, c) in s.boundary(2, side, false)? {
            let on = self.at_curve.get(&c.abs()).into_iter().flatten();
            let (mut seam, mut at_sheet) = (0, false);
            for f in on {
                seam += usize::from(*f == side);
                at_sheet |= backs.contains(f);
            }
            if seam == 1 {
                let round = s.occ_mass(1, c.abs())?;
                widest = widest.max(round);
                if at_sheet {
                    foot = foot.max(round);
                }
            }
        }
        Ok(is_closed && widest <= FLARE * foot)
    }

    /// Whether a line leaves the material through a side of it, and not through a curved back that
    /// it only grazes.
    fn is_side(&self, h: &Hit, along: V) -> bool {
        dot(self.skin.triangles[h.triangle].normal, along) > SQUARE
    }

    fn are_opposite(&self, a: &Hit, b: &Hit) -> bool {
        let normal = |h: &Hit| self.skin.triangles[h.triangle].normal;
        dot(normal(a), normal(b)) < -0.5
    }

    /// The same, with the way to that side and the two faces between which the material is the
    /// thinnest there.
    fn sides(&mut self, p: V, way: V, most: f64) -> Side {
        self.lines += WAYS;
        let ways: Vec<(V, Option<Hit>)> = directions_along(way, WAYS)
            .map(|along| (along, self.skin.way_out(p, along, 3.0 * most)))
            .collect();
        let mut near: Vec<(V, f64)> = (ways.iter())
            .filter_map(|(along, h)| Some((*along, h.filter(|h| self.is_side(h, *along))?.at)))
            .filter(|x| x.1 < most)
            .collect();
        // Many more ways where the place seems wide: see `corner_between`.
        if near.iter().all(|x| x.1 > 0.8 * most) {
            self.lines += 4 * WAYS;
            for along in directions_along(way, 4 * WAYS) {
                let hit = self.skin.way_out(p, along, most);
                if let Some(h) = hit.filter(|h| self.is_side(h, along)) {
                    near.push((along, h.at));
                }
            }
        }
        near.sort_by(|a, b| a.1.total_cmp(&b.1));
        near.truncate(CHECKED);
        let (one, other) = ways.split_at(WAYS / 2);
        // Two sides that look away from each other come first, so not the end of a rib.
        let across = (one.iter().zip(other))
            .filter_map(|(a, b)| Some((a.1.as_ref()?, b.1.as_ref()?)))
            .map(|(a, b)| (a, b, !self.are_opposite(a, b)))
            .min_by(|x, y| (x.2.cmp(&y.2)).then((x.0.at + x.1.at).total_cmp(&(y.0.at + y.1.at))));
        let face = |h: &Hit| self.skin.triangles[h.triangle].face;
        let faces = match across {
            Some((a, b, _)) => [face(a), face(b)],
            None => [ways.iter().find_map(|x| x.1.as_ref()).map_or(0, face); 2],
        };
        Side {
            far: near.first().map_or(most, |x| x.1),
            near,
            faces: [faces[0].min(faces[1]), faces[0].max(faces[1])],
        }
    }

    /// Checks the nearest sides of points in the material behind a sheet: just beyond a side, the
    /// solid must be less deep, seen from the face, than the point is. Else the material goes on
    /// there, and the next nearest one is tried (beside the corner of two ribs that cross, one way
    /// out ends in the other rib). Without any the point has no side. `points`: the point, its depth and the way into the
    /// solid.
    fn ends_there(
        &mut self,
        s: &mut Session,
        face: i32,
        points: &[(V, f64, V)],
        sides: &mut [Side],
        most: f64,
    ) -> Result<(), MeshError> {
        let mut open: Vec<usize> = (0..points.len()).collect();
        for turn in 0..CHECKED {
            let mut places = Vec::new();
            for i in &open {
                match sides[*i].near.get(turn) {
                    Some((along, far)) => {
                        sides[*i].far = *far;
                        places.push((*i, add(points[*i].0, scale(*along, far + 0.05 * most))));
                    }
                    None => sides[*i].far = most,
                }
            }
            open = self.goes_on(s, face, points, &places)?;
        }
        for i in open {
            sides[i].far = most;
        }
        Ok(())
    }

    /// Of points in the material behind a sheet, each with a place just beyond a side: those where
    /// the material goes on there.
    fn goes_on(
        &mut self,
        s: &mut Session,
        face: i32,
        points: &[(V, f64, V)],
        places: &[(usize, V)],
    ) -> Result<Vec<usize>, MeshError> {
        let mut out = Vec::new();
        if places.is_empty() {
            return Ok(out);
        }
        let sign = self.sign(s, face)?;
        for some in places.chunks(500) {
            check_cancel(self.control)?;
            // The kernel is asked only about points that are not beyond the border of the face.
            let near: Vec<bool> = (some.iter())
                .map(|(i, p)| self.is_on(face, *p, points[*i].2, 2.0 * points[*i].1))
                .collect();
            let there: Vec<V> = (some.iter().zip(&near))
                .filter(|(_, near)| **near)
                .map(|(x, _)| x.1)
                .collect();
            let on = s.closest_on_surface(face, &there)?;
            let normals = normals_at(s, face, &on)?;
            let mut found = on.into_iter().zip(normals);
            let mut probes = Vec::new();
            let mut of = Vec::new();
            for ((i, beyond), near) in some.iter().zip(near) {
                let (_, depth, way) = points[*i];
                let far = 2.0 * self.skin.slack + 1e-6 * self.diagonal;
                let own = if near { found.next() } else { None };
                let own = own.and_then(|(p, n)| Some((p, scale(n?, -sign))));
                let own = own.filter(|(p, way)| self.is_on(face, *p, *way, far));
                let probe = if own.is_some() {
                    own
                } else {
                    // Beyond the border of the face: from the face above there, if any.
                    match self.above(*beyond, way, 2.0 * depth) {
                        Above::Nothing => None,
                        Above::Face(p, way) => Some((p, way)),
                        Above::Unclear => {
                            out.push(*i);
                            None
                        }
                    }
                };
                if let Some((from, way)) = probe {
                    of.push(*i);
                    probes.push(Probe {
                        from,
                        way,
                        weight: 0.0,
                        bulge: 0.0,
                        exit: None,
                    });
                }
            }
            self.leave(s, 0, &mut probes)?;
            for (i, p) in of.iter().zip(&probes) {
                // Nothing behind at all: the material goes on, or cannot be seen.
                let ends = p.exit.is_some_and(|e| e.at + e.slack < points[*i].1);
                if !ends {
                    out.push(*i);
                }
            }
        }
        Ok(out)
    }

    /// Whether a point is inside the outline of a face: a line through the face there meets one
    /// of its triangles.
    fn is_on(&self, face: i32, p: V, way: V, far: f64) -> bool {
        let mut inside = false;
        self.skin.meet(p, way, -far, far, |h| {
            inside |= self.skin.triangles[h.triangle].face == face;
            far
        });
        inside
    }

    /// What is above a point beyond the border of a face, against the way `way` into the solid.
    fn above(&mut self, p: V, way: V, most: f64) -> Above {
        self.lines += 2;
        let up = scale(way, -1.0);
        // From outside the solid the first thing met is where the line comes in.
        let Some(h) = self.skin.first(p, up, most) else {
            return Above::Nothing;
        };
        if !h.out {
            return Above::Nothing;
        }
        let t = &self.skin.triangles[h.triangle];
        if dot(t.normal, up) < SQUARE {
            return Above::Unclear;
        }
        Above::Face(add(p, scale(up, h.at)), scale(t.normal, -1.0))
    }

    /// Moves a point in the material behind a sheet to where the sides are the farthest, along the
    /// sheet; at most `most`. The point stays at the same depth below the face, so it goes along
    /// with a curved sheet.
    fn widest_near(
        &mut self,
        s: &mut Session,
        face: i32,
        (mut p, mut way, depth): (V, V, f64),
        most: f64,
    ) -> Result<(V, V, f64), MeshError> {
        let flat = !(self.skin.triangles.iter()).any(|t| t.face == face && t.slack > 0.0);
        let mut far = self.side_distance(p, way, most, 0.0);
        let mut step = 0.5 * far.max(0.02 * most);
        for _ in 0..60 {
            if far >= most || step < 0.01 * most {
                break;
            }
            let mut moved = false;
            for along in directions_along(way, 8) {
                self.lines += 1;
                if self.skin.way_out(p, along, step).is_some() {
                    continue;
                }
                let q = add(p, scale(along, step));
                if self.side_distance(q, way, most, far) <= far * (1.0 + 1e-6) {
                    continue;
                }
                let Some((q, into)) = self.below(s, (face, flat), q, way, depth)? else {
                    continue;
                };
                let there = self.side_distance(q, into, most, far);
                if there > far * (1.0 + 1e-6) {
                    (p, way, far, moved) = (q, into, there, true);
                    break;
                }
            }
            step *= if moved { 1.2 } else { 0.5 };
        }
        Ok((p, way, far))
    }

    /// The point at this depth below the place of a face that is the nearest to `p`, and the way
    /// into the solid there; `None` where that point is not in the solid. Beyond the border of the
    /// face it is below the next face, so that a thicker part that goes on there is seen whole.
    fn below(
        &mut self,
        s: &mut Session,
        (face, flat): (i32, bool),
        p: V,
        way: V,
        depth: f64,
    ) -> Result<Option<(V, V)>, MeshError> {
        if !self.is_on(face, p, way, 2.0 * depth) {
            let Above::Face(on, way) = self.above(p, way, 2.0 * depth) else {
                return Ok(None);
            };
            self.lines += 1;
            let start = add(on, scale(way, 1e-6 * depth));
            let more = self.skin.way_out(start, way, depth);
            return Ok((more.is_none()).then(|| (add(on, scale(way, depth)), way)));
        }
        if flat {
            return Ok(Some((p, way)));
        }
        let on = s.closest_on_surface(face, &[p])?;
        let normal = normals_at(s, face, &on)?.into_iter().next().flatten();
        let (Some(on), Some(n)) = (on.first(), normal) else {
            return Ok(None);
        };
        let way = scale(n, -self.sign(s, face)?);
        let far = 2.0 * self.skin.slack + 1e-6 * self.diagonal;
        if !self.is_on(face, *on, way, far) {
            return Ok(None);
        }
        let mut probe = [Probe {
            from: *on,
            way,
            weight: 0.0,
            bulge: 0.0,
            exit: None,
        }];
        self.leave(s, face, &mut probe)?;
        let deep = probe[0].exit.is_some_and(|e| e.at - e.slack > depth);
        Ok(deep.then(|| (add(*on, scale(way, depth)), way)))
    }

    /// Whether a point with nothing behind the sheet is in a gap between two walls that is
    /// narrower than both. `p`: just behind the sheet.
    fn in_a_gap(&mut self, p: V, way: V, most: f64) -> bool {
        let half = WAYS / 2;
        let ways: Vec<V> = directions_along(way, WAYS).collect();
        for along in &ways[..half] {
            let mut gap = 0.0;
            let mut walls = f64::INFINITY;
            let mut last: Option<Hit> = None;
            for along in [*along, scale(*along, -1.0)] {
                self.lines += 1;
                let Some(h) = self.skin.first(p, along, most).filter(|h| !h.out) else {
                    walls = 0.0;
                    break;
                };
                if last.is_some_and(|l| !self.are_opposite(&l, &h)) {
                    walls = 0.0;
                    break;
                }
                last = Some(h);
                gap += h.at;
                let inside = add(p, scale(along, h.at + 1e-6 * most));
                self.lines += 1;
                walls = walls.min(
                    self.skin
                        .way_out(inside, along, most)
                        .map_or(most, |h| h.at),
                );
            }
            if gap < walls {
                return true;
            }
        }
        false
    }

    /// [`Solid::measure_new`], each face once.
    fn measure(&mut self, s: &mut Session, id: FaceId) -> Result<FaceThickness, MeshError> {
        if let Some(m) = self.measured.get(&id) {
            return Ok(m.clone());
        }
        let m = self.measure_new(s, id)?;
        self.measured.insert(id, m.clone());
        Ok(m)
    }

    fn measure_new(&mut self, s: &mut Session, id: FaceId) -> Result<FaceThickness, MeshError> {
        let face = id.0 as i32;
        let nothing = |found| FaceThickness {
            face: id,
            found,
            opposite: Vec::new(),
            share: 0.0,
            extra: Vec::new(),
            thinner: 0.0,
            covered: 0.0,
        };
        if !self.may_go_on(0)? {
            return Ok(nothing(SheetThickness::Unknown));
        }
        let (mut probes, apart) = self.probes(s, face)?;
        let Some(first) = Seen::of(&probes) else {
            return Ok(nothing(SheetThickness::NoOpposite));
        };
        let backs: BTreeSet<i32> = (probes.iter().filter_map(|p| p.exit))
            .filter(|e| first.same(e))
            .map(|e| e.face)
            .collect();
        probes.extend(self.beside_the_back(s, face, first.sheet, &backs)?);
        let Some(seen) = Seen::of(&probes) else {
            return Ok(nothing(SheetThickness::NoOpposite));
        };
        let sheet = seen.sheet;
        let all: f64 = probes.iter().map(|p| p.weight).sum();
        let wide = 0.5 * NARROW * sheet;

        // What every point has behind it.
        let mut behind: BTreeMap<i32, f64> = BTreeMap::new();
        let mut clear: Vec<&Probe> = Vec::new();
        // Places with more behind them, with a point just behind the sheet, how far the side is
        // from it, and the sides.
        let mut deep: Vec<(&Probe, V, f64)> = Vec::new();
        let mut uneven = false;
        let mut thinner = 0.0;
        let mut chamfered = false;
        for (n, p) in probes.iter().enumerate() {
            if n % 500 == 0 && !self.may_go_on(0)? {
                return Ok(nothing(SheetThickness::Unknown));
            }
            if let Some(e) = p.exit.filter(|e| seen.same(e)) {
                *behind.entry(e.face).or_default() += p.weight / all;
                clear.push(p);
                continue;
            }
            let more = p.exit.map_or(0.5 * sheet, |e| e.at - sheet);
            if more < 0.0 {
                let near = self.skin.border_distance(face, p.from) <= CHAMFER * sheet;
                if near && !p.is_parallel() {
                    thinner += p.weight / all;
                    chamfered = true;
                } else {
                    uneven = true;
                }
                continue;
            }
            let depth = sheet + (0.5 * more).min(0.5 * sheet);
            let q = add(p.from, scale(p.way, depth));
            deep.push((p, q, depth));
        }
        let mut sides: Vec<Side> = Vec::with_capacity(deep.len());
        for (n, (p, q, _)) in deep.iter().enumerate() {
            if n % 500 == 0 && !self.may_go_on(0)? {
                return Ok(nothing(SheetThickness::Unknown));
            }
            sides.push(self.sides(*q, p.way, 1.01 * wide));
        }
        let points: Vec<(V, f64, V)> = deep.iter().map(|(p, q, d)| (*q, *d, p.way)).collect();
        self.ends_there(s, face, &points, &mut sides, 1.01 * wide)?;
        // A wall is between two faces. Places where both are the same are the round end of a
        // wall, when that face is next to a side of one, or a round boss on a flat sheet; else
        // they are no wall.
        let next_to =
            |f: i32, g: i32| (self.at_curve.values()).any(|on| on.contains(&f) && on.contains(&g));
        let mut pairs: BTreeSet<[i32; 2]> = BTreeSet::new();
        pairs.extend(sides.iter().map(|x| x.faces).filter(|f| f[0] != f[1]));
        let singles: BTreeSet<i32> = (sides.iter())
            .filter(|x| x.faces[0] == x.faces[1])
            .map(|x| x.faces[0])
            .collect();
        let ends: BTreeMap<i32, [i32; 2]> = (singles.iter().copied())
            .filter_map(|f| {
                let wall = |w: &&[i32; 2]| !w.contains(&f) && w.iter().all(|g| next_to(f, *g));
                Some((f, *pairs.iter().find(wall)?))
            })
            .collect();
        let backs: BTreeSet<i32> = behind.keys().copied().collect();
        let mut bosses: BTreeSet<i32> = BTreeSet::new();
        // Face 0: no side was found near enough.
        for f in (singles.iter()).filter(|f| **f != 0 && !ends.contains_key(f)) {
            if self.is_boss(s, face, *f, &backs)? {
                bosses.insert(*f);
            }
        }
        for x in sides.iter_mut().filter(|x| x.faces[0] == x.faces[1]) {
            match ends.get(&x.faces[0]) {
                Some(wall) => x.faces = *wall,
                None if bosses.contains(&x.faces[0]) => {}
                None => x.far = 1.01 * wide,
            }
        }
        let deeper: Vec<(&Probe, V, f64, [i32; 2])> = (deep.into_iter().zip(&sides))
            .map(|((p, q, _), side)| (p, q, side.far, side.faces))
            .collect();

        // The widest circles that fit into the material behind. Where one is wider than a wall,
        // the sheet is thicker.
        let mut thicker: Vec<f64> = (deeper.iter())
            .filter(|(_, _, far, _)| *far >= wide)
            .map(|(p, ..)| p.exit.map_or(seen.thickest, |e| e.at))
            .collect();
        if thicker.is_empty() && !uneven {
            let mut seeds: Vec<(V, V, f64)> = Vec::new();
            let dense: Vec<V> = (deeper.iter())
                .filter(|(p, ..)| p.weight > 0.0)
                .map(|(p, ..)| p.from)
                .collect();
            let mut by_width: Vec<&(&Probe, V, f64, [i32; 2])> = deeper.iter().collect();
            by_width.sort_by(|a, b| b.2.total_cmp(&a.2));
            for (p, q, far, _) in by_width {
                // Two circles that wide are not nearer to each other than this.
                let taken = |r: &(V, V, f64)| norm(sub(r.0, *q)) < 0.5 * wide;
                let small =
                    p.weight == 0.0 && !dense.iter().any(|d| norm(sub(*d, p.from)) < 1.5 * apart);
                // At the border of the face the material can go on behind the next one.
                let at_border = self.skin.border_distance(face, p.from) < apart;
                if (far + apart >= wide || small || at_border) && !seeds.iter().any(taken) {
                    seeds.push((*q, p.way, norm(sub(*q, p.from))));
                }
            }
            for (q, way, depth) in seeds {
                if !self.may_go_on(0)? {
                    return Ok(nothing(SheetThickness::Unknown));
                }
                let (middle, way, far) = self.widest_near(s, face, (q, way, depth), 1.01 * wide)?;
                if far >= wide {
                    let more = self.skin.way_out(middle, way, f64::INFINITY);
                    // The exact value from the points around, when they are as thick.
                    let around = (deeper.iter())
                        .filter(|(_, p, ..)| norm(sub(*p, q)) < 2.0 * wide)
                        .filter_map(|(p, ..)| Some(p.exit?.at))
                        .fold(sheet, f64::max);
                    let here = more.map_or(seen.thickest, |h| h.at + depth);
                    thicker.push(around.max(here - 2.0 * self.skin.slack));
                    break;
                }
            }
        }

        let mut walls: BTreeMap<[i32; 2], f64> = BTreeMap::new();
        for (p, _, _, sides) in &deeper {
            *walls.entry(*sides).or_default() += p.weight / all;
        }
        let mut covered = walls.values().sum::<f64>() + thinner;
        if thicker.is_empty() && !uneven && !walls.is_empty() && covered <= COVERED {
            for (n, p) in clear.iter().filter(|p| p.weight > 0.0).enumerate() {
                if n % 500 == 0 && !self.may_go_on(0)? {
                    return Ok(nothing(SheetThickness::Unknown));
                }
                let q = add(p.from, scale(p.way, sheet * (1.0 + 5.0 * SAME_THICKNESS)));
                if self.in_a_gap(q, p.way, 2.0 * NARROW * sheet) {
                    covered += p.weight / all;
                }
            }
        }
        let even = !uneven && thicker.is_empty();
        let constant = even && covered <= COVERED;
        let depth = if even { sheet } else { seen.middle };
        if let Some(what) = self.no_side(s, face, depth)? {
            return Ok(nothing(what));
        }
        let by_share = |a: f64, b: f64| b.total_cmp(&a);
        let share = behind.values().sum();
        let mut opposite: Vec<(i32, f64)> = behind.into_iter().collect();
        opposite.sort_by(|a, b| by_share(a.1, b.1));
        let mut extra: Vec<WallBehind> = (walls.into_iter())
            .filter(|_| constant)
            .map(|(sides, share)| WallBehind {
                share,
                sides: sides.map(|t| FaceId(t as u32)),
            })
            .collect();
        extra.sort_by(|a, b| by_share(a.share, b.share));
        Ok(FaceThickness {
            face: id,
            found: if constant {
                SheetThickness::Constant(sheet)
            } else {
                // Without the walls, when anything else is thicker.
                let largest = thicker.iter().copied().fold(0.0, f64::max);
                let largest = if thicker.is_empty() {
                    seen.thickest
                } else {
                    largest
                };
                SheetThickness::Varies(seen.thinnest, largest)
            },
            opposite: (opposite.into_iter())
                .map(|(t, _)| FaceId(t as u32))
                .collect(),
            share,
            extra,
            // Never less than a trace, so that a note comes also for the smallest one.
            thinner: if chamfered { thinner.max(1e-9) } else { 0.0 },
            covered: if even { covered } else { 0.0 },
        })
    }

    /// Looks for picked faces on different sides of one bent sheet, like the outside of one arm
    /// of a bracket and the inside of the other: a picked face, the one on the other side, and
    /// the one to pick instead of that.
    ///
    /// From each connected group of picked faces it goes on over the edges to the other faces on
    /// that side, up to the rims. Where one of those has a picked face as its back, that one is
    /// on the wrong side. It must be the whole back and have no other front: on a plate with a
    /// wall, the back of the plate and a side of the wall belong together.
    ///
    /// Where it comes to a picked face of another group, those are one side of the sheet with
    /// something between them that was not picked, like the bend of a bracket.
    fn two_sides(&mut self, s: &mut Session, picked: &[FaceId]) -> Result<Pieces, MeshError> {
        let mut next_to: BTreeMap<i32, BTreeSet<i32>> = BTreeMap::new();
        for on in self.at_curve.values() {
            for (a, b) in on.iter().flat_map(|a| on.iter().map(move |b| (*a, *b))) {
                if a != b {
                    next_to.entry(a).or_default().insert(b);
                }
            }
        }
        let group = |first: i32, among: &dyn Fn(i32) -> bool| {
            let mut out = BTreeSet::from([first]);
            let mut open = vec![first];
            while let Some(f) = open.pop() {
                for n in next_to.get(&f).into_iter().flatten() {
                    if among(*n) && out.insert(*n) {
                        open.push(*n);
                    }
                }
            }
            out
        };
        let is_picked = |t: i32| picked.contains(&FaceId(t as u32));
        let mut done: BTreeSet<i32> = BTreeSet::new();
        let mut apart = Pieces::Fine;
        for first in picked.iter().map(|f| f.0 as i32) {
            if done.contains(&first) {
                continue;
            }
            let own = group(first, &is_picked);
            done.extend(&own);
            if own.len() == picked.len() {
                return Ok(Pieces::Fine);
            }
            // Every face with the one it was reached from; the nearest ones first.
            let mut side: BTreeMap<i32, i32> = own.iter().map(|f| (*f, 0)).collect();
            let mut open: VecDeque<i32> = own.iter().copied().collect();
            while let Some(f) = open.pop_front() {
                for n in next_to.get(&f).into_iter().flatten() {
                    if side.contains_key(n) {
                        continue;
                    }
                    if side.len() >= MOST_FACES || !self.may_go_on(0)? {
                        return Ok(Pieces::Unknown);
                    }
                    side.insert(*n, f);
                    let m = self.measure(s, FaceId(*n as u32))?;
                    if m.found == SheetThickness::Unknown {
                        return Ok(Pieces::Unknown);
                    }
                    let SheetThickness::Constant(_) = m.found else {
                        continue;
                    };
                    if is_picked(*n) {
                        if matches!(apart, Pieces::Fine) {
                            let mut between = Vec::new();
                            let mut at = f;
                            while !own.contains(&at) {
                                between.push(FaceId(at as u32));
                                at = side.get(&at).copied().unwrap_or(first);
                            }
                            between.reverse();
                            apart = Pieces::Apart([FaceId(at as u32), m.face], between);
                        }
                        continue;
                    }
                    open.push_back(*n);
                    if let [back] = m.opposite.as_slice()
                        && is_picked(back.0 as i32)
                        && !own.contains(&(back.0 as i32))
                        && self.measure(s, *back)?.opposite == [m.face]
                    {
                        return Ok(Pieces::TwoSides([FaceId(first as u32), *back, m.face]));
                    }
                }
            }
        }
        Ok(apart)
    }

    /// What a face is that is less wide than the solid is deep behind it and meets its
    /// neighbours at an angle: a rim, or a side of a part that is no sheet.
    fn no_side(
        &mut self,
        s: &mut Session,
        face: i32,
        depth: f64,
    ) -> Result<Option<SheetThickness>, MeshError> {
        // A curve that the face uses twice is the seam of a round face, not a border.
        let mut uses: BTreeMap<i32, usize> = BTreeMap::new();
        for (_, c) in s.boundary(2, face, true)? {
            *uses.entry(c.abs()).or_default() += 1;
        }
        let border: Vec<i32> = (uses.into_iter())
            .filter(|(_, n)| *n == 1)
            .map(|(c, _)| c)
            .collect();
        let mut length = 0.0;
        for c in &border {
            length += s.occ_mass(1, *c)?;
        }
        // A strip of width w and length k w has 2 area / border = w k / (k + 1), which is w for
        // a long one, and area / (that)² = (k + 1)² / k.
        let area = s.occ_mass(2, face)?;
        let wide = 2.0 * area / length;
        if length <= 0.0 || wide >= depth {
            return Ok(None);
        }
        let rim = area / (wide * wide) >= (RIM_LENGTH + 1.0).powi(2) / RIM_LENGTH;
        let sign = self.sign(s, face)?;
        let mut smooth = 0.0;
        for c in border {
            let on = self.at_curve.get(&c).into_iter().flatten();
            let Some(beside) = on.copied().find(|t| *t != face) else {
                continue;
            };
            let (a, b) = s.curve_bounds(c)?;
            let points = s.curve_points(c, &[0.25, 0.5, 0.75].map(|x| a + x * (b - a)))?;
            let other = self.sign(s, beside)?;
            let here = normals_at(s, face, &points)?;
            let there = normals_at(s, beside, &points)?;
            let agree = here.iter().zip(&there).all(|(m, n)| match (m, n) {
                (Some(m), Some(n)) => sign * other * dot(*m, *n) > SMOOTH,
                _ => false,
            });
            if agree {
                smooth += s.occ_mass(1, c)?;
            }
        }
        let what = if rim {
            SheetThickness::Rim
        } else {
            SheetThickness::TooThick(depth)
        };
        Ok((smooth < 0.5 * length).then_some(what))
    }
}

/// Directions looked at for the sides of a wall: every 15°.
const WAYS: usize = 24;

/// Unit directions square to `across`, evenly spread over a full circle. They start a little off
/// the axes, so that no line runs exactly into the edge between two walls.
fn directions_along(across: V, count: usize) -> impl Iterator<Item = V> {
    let axis = (0..3).min_by(|a, b| across[*a].abs().total_cmp(&across[*b].abs()));
    let mut along = [0.0; 3];
    along[axis.unwrap_or(0)] = 1.0;
    let u = unit(sub(along, scale(across, dot(along, across)))).unwrap_or(along);
    let v = cross(across, u);
    (0..count).map(move |i| {
        let angle = 0.01 + std::f64::consts::TAU * i as f64 / count as f64;
        let (sine, cosine) = angle.sin_cos();
        add(scale(u, cosine), scale(v, sine))
    })
}

fn middle_of([a, b, c]: &[V; 3]) -> V {
    scale(add(add(*a, *b), *c), 1.0 / 3.0)
}

/// Opens the solid of a part.
fn open_solid_of<'a>(
    s: &mut Session,
    file: &TempFile,
    part: &Part,
    control: &'a RunControl,
) -> Result<Solid<'a>, MeshError> {
    let volumes = open_part_file(s, file.path(), part)?;
    let [(_, volume)] = volumes.as_slice() else {
        return Err(MeshError::Input(format!(
            "Part '{}' is not one solid body, so its thickness cannot be measured.",
            part.name
        )));
    };
    let (lo, hi) = s.bounding_box(3, *volume)?;
    let diagonal = norm(sub(hi, lo));
    let mut faces = BTreeSet::new();
    let mut at_curve: BTreeMap<i32, Vec<i32>> = BTreeMap::new();
    for (_, t) in s.boundary(3, *volume, false)? {
        let t = t.abs();
        faces.insert(t);
        for (_, c) in s.boundary(2, t, false)? {
            at_curve.entry(c.abs()).or_default().push(t);
        }
    }
    check_cancel(control)?;
    let tags: Vec<i32> = faces.iter().copied().collect();
    Ok(Solid {
        diagonal,
        skin: Skin::of(s, *volume, &tags, diagonal)?,
        faces,
        at_curve,
        signs: BTreeMap::new(),
        measured: BTreeMap::new(),
        lines: 0,
        control,
    })
}

fn with_solid<T>(
    part: &Part,
    faces: &[FaceId],
    control: &RunControl,
    f: impl FnOnce(&mut Session, &mut Solid) -> Result<T, MeshError>,
) -> Result<T, MeshError> {
    if !part.split_lines.is_empty() {
        return Err(MeshError::Input(format!(
            "Part '{}' has split lines, which do not work yet on a part calculated as a shell. \
             Delete them first.",
            part.name
        )));
    }
    let ext = cad_extension(&part.step.file_name, &part.step.bytes)?;
    let file = TempFile::write(&ext, &part.step.bytes)?;
    read_logged(|s| {
        let mut solid = open_solid_of(s, &file, part, control)?;
        if let Some(f) = (faces.iter()).find(|f| !solid.faces.contains(&(f.0 as i32))) {
            return Err(MeshError::Input(format!(
                "Part '{}' has no face {}.",
                part.name, f.0
            )));
        }
        f(s, &mut solid)
    })
}

/// Measures the thickness of a thin solid below these faces; see the module notes. Cancel stops
/// it soon.
pub fn measure_thickness(
    part: &Part,
    faces: &[FaceId],
    control: &RunControl,
) -> Result<Vec<FaceThickness>, MeshError> {
    with_solid(part, faces, control, |s, solid| {
        faces.iter().map(|f| solid.measure(s, *f)).collect()
    })
}

/// Makes a shell of picked faces of a thin solid. Refused, with what to do instead, when a
/// face is the rim of a sheet or has nothing opposite, or when both sides of a sheet are
/// picked. A thickness that is not one number is left open, with a note. Cancel stops it soon.
pub fn pick_shell(
    part: &Part,
    faces: &[FaceId],
    units: DisplayUnits,
    control: &RunControl,
) -> Result<PickedShell, MeshError> {
    if faces.is_empty() {
        return Err(MeshError::Input(
            "Pick at least one face for the shell.".into(),
        ));
    }
    let (measured, edges, pieces) = with_solid(part, faces, control, |s, solid| {
        let mut measured = Vec::with_capacity(faces.len());
        let mut edges = BTreeSet::new();
        for f in faces {
            measured.push(solid.measure(s, *f)?);
            for (_, c) in s.boundary(2, f.0 as i32, false)? {
                edges.insert(PartEdgeId(c.unsigned_abs()));
            }
        }
        let pieces = solid.two_sides(s, faces)?;
        Ok((measured, edges, pieces))
    })?;
    for m in &measured {
        let is_sheet = matches!(
            m.found,
            SheetThickness::Constant(_) | SheetThickness::Varies(..) | SheetThickness::Unknown
        );
        if let (false, Some(why)) = (is_sheet, m.problem(units)) {
            return Err(MeshError::Input(why));
        }
        if let Some(back) = m.opposite.iter().find(|f| faces.contains(f)) {
            return Err(MeshError::Input(format!(
                "Faces {} and {} are the two sides of the same sheet. Pick one side only: the \
                 shell is made half the thickness below it.",
                m.face.0, back.0
            )));
        }
    }
    if let Pieces::TwoSides([first, wrong, instead]) = pieces {
        return Err(MeshError::Input(format!(
            "Faces {} and {} are on different sides of the same sheet, so the shell would come \
             out in two pieces. Pick face {} instead of face {}.",
            first.0, wrong.0, instead.0, wrong.0
        )));
    }
    let mut notes: Vec<String> = measured.iter().filter_map(|m| m.problem(units)).collect();
    notes.extend(measured.iter().flat_map(|m| m.left_out(faces)));
    match pieces {
        Pieces::Apart([one, other], between) if !between.is_empty() => {
            let list: Vec<String> = between.iter().map(|f| f.0.to_string()).collect();
            notes.push(format!(
                "Faces {} and {} are parts of one sheet, but not what is between them, so the shell \
                 comes out in separate pieces. To get one piece, pick face{} {} too.",
                one.0,
                other.0,
                if list.len() == 1 { "" } else { "s" },
                list.join(", ")
            ));
        }
        Pieces::Unknown => notes.push(
            "The part has too many details to check whether all picked faces are on the same side \
             of their sheet. Look at the shell before you use it."
                .into(),
        ),
        _ => {}
    }
    Ok(PickedShell {
        faces: (measured.iter())
            .map(|m| ShellFace {
                measured: m.constant(),
                ..ShellFace::new(m.face)
            })
            .collect(),
        edges: edges.into_iter().collect(),
        measured,
        notes,
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use simplesim_core::{Command, Project, StepFile};

    #[test]
    fn too_much_work_gives_no_number() {
        if !crate::is_available() {
            assert!(std::env::var("SIMPLESIM_REQUIRE_GMSH").is_err());
            return;
        }
        let bytes = crate::testing::box_step([50.0, 40.0, 2.0]).unwrap();
        let bodies = crate::read_bodies("p.step", &bytes).unwrap();
        let mut p = simplesim_core::Session::new(Project::new("t"));
        p.apply(Command::AddBodies {
            bodies: crate::new_bodies(p.project(), "p.step", &bodies, &[0]),
            step: StepFile::new("p.step", bytes),
            studies: vec![],
        })
        .unwrap();
        let part = &p.project().parts[0];
        let largest = |f: &&simplesim_core::Face| (f.area > 1999.0).then_some(f.id);
        let face = part.faces.iter().find_map(|f| largest(&f)).unwrap();
        let control = RunControl::default();
        let m = with_solid(part, &[face], &control, |s, solid| {
            solid.lines = MOST_LINES + 1;
            solid.measure(s, face)
        });
        let m = m.unwrap();
        assert_eq!(m.found, SheetThickness::Unknown);
        let why = m.problem(DisplayUnits::default()).unwrap();
        assert!(why.contains("could not be measured") && why.contains("Type the thickness"));
    }
}

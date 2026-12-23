//! The thickness of a thin solid below picked faces (0.9.6, issue #363).
//!
//! # How it is measured
//! At points of a grid over the whole face ([`POINTS`] × [`POINTS`] over its parameters, those
//! inside its outline), a line goes into the solid, square to the face there, up to the first
//! place where it leaves the solid. Where it leaves is worked out on the exact surfaces of the
//! CAD file: the line is cut with the tangent plane at the nearest point of the surface, and
//! again from there, until it is on the surface to a billionth of the part (Newton's method). So bent sheets,
//! tubes and balls are measured as exactly as flat ones.
//! More lines go in beside the edges of the back of the sheet, so that a rib, a boss or a pocket
//! between the points of the grid is found too. (A dent without an edge, smaller than a cell of
//! the grid, can still be missed.)
//!
//! Straight through a round bar or a ball the line also comes out on the other side, but there
//! is no sheet: its middle would be a line or a point. Such points count as nothing found.
//!
//! # Constant or not
//! The thickness is that of the thinnest places, when all of them are within
//! [`SAME_THICKNESS`] of each other. Everywhere else there is more material behind the face:
//! - a **wall or rib** that stands on the back of the sheet, also the side wall of a box or
//!   a tube along the border of the face. It is narrow: no more than [`NARROW`] times the
//!   thickness across, measured just behind the sheet. The sheet itself goes on in front of
//!   it, so this does not change the thickness. [`FaceThickness::extra`] says where and how
//!   much, because a shell of this face leaves that material out;
//! - a **thicker part** of the sheet, a pad or a boss: wider than that. Then the thickness is
//!   not constant, and the smallest and largest values are reported, never one number.
//!
//! At least [`SHARE`] of the face must be measured directly.
//!
//! # Faces that are no side of a sheet
//! A narrow face along the rim of a sheet is less wide than the solid is thick behind it, and
//! meets its neighbours at an angle. (The inside of a tight bend can also be narrow, but goes
//! over into its neighbours smoothly.) A face that is about as long as it is wide, with more
//! material behind it than that, belongs to a part that is no sheet: a cube.

use std::collections::{BTreeMap, BTreeSet};

use simplesim_core::{DisplayUnits, FaceId, Part, PartEdgeId, Quantity, ShellFace};

use crate::MeshError;
use crate::fit::{V, add, cross, dot, norm, scale, sub, unit};
use crate::import::{TempFile, cad_extension, open_part_file, read_logged};
use crate::joints::inner_points;
use crate::loose::TOUCHING_LINES;
use crate::measure::with_unit;
use crate::session::Session;

/// Points along each side of the grid over a face.
pub const POINTS: usize = 16;
/// Largest difference from the middle value, as a share of it, of a constant thickness.
pub const SAME_THICKNESS: f64 = 0.01;
/// The least share of a face that must be measured directly.
pub const SHARE: f64 = 0.1;
/// Material behind a sheet that is at most this many times the thickness across is a wall or
/// rib, not a thicker part of the sheet.
pub const NARROW: f64 = 3.0;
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
}

/// A wall or rib that stands on the back of a sheet.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WallBehind {
    /// The share of the face that it stands behind.
    pub share: f64,
    /// The faces on its two sides.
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
    /// What a shell of the faces `picked` leaves out behind this one, in a sentence. A wall of
    /// which a side is picked too is in the shell.
    fn left_out(&self, picked: &[FaceId]) -> Option<String> {
        let out: Vec<&WallBehind> = (self.extra.iter())
            .filter(|w| !w.sides.iter().any(|f| picked.contains(f)))
            .collect();
        let share: f64 = out.iter().map(|w| w.share).sum();
        if out.is_empty() {
            return None;
        }
        let mut names: Vec<String> = (out.iter().take(3))
            .map(|w| format!("between faces {} and {}", w.sides[0].0, w.sides[1].0))
            .collect();
        if out.len() > 3 {
            names.push(format!("{} more", out.len() - 3));
        }
        Some(format!(
            "A wall or rib stands behind {} % of face {} ({}). The shell leaves it out: it \
             has only the thickness of the sheet there. To include the wall, pick one of its sides \
             too.",
            match (100.0 * share).round() {
                x if x < 5.0 => "less than 5".to_string(),
                x => format!("about {x}"),
            },
            self.face.0,
            names.join(", ")
        ))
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
    /// The outward normal there.
    normal: V,
}

/// One measuring point.
struct Probe {
    from: V,
    /// Into the solid.
    way: V,
    /// How much of the face it stands for.
    weight: f64,
    /// 1/radius of the face where it bulges out of the solid, else 0.
    bulge: f64,
    exit: Option<Exit>,
}

/// How far the material goes along the sheet from a point behind it.
#[derive(Default)]
struct Across {
    /// The sides of a wall around it.
    wall: Option<[i32; 2]>,
    /// Two near faces at an angle to each other.
    corner: Option<[i32; 2]>,
    /// The middles of the long ways through the material.
    middles: Vec<V>,
}

/// What the probes of a face saw.
struct Seen {
    /// The area of the whole face, in the unit of the weights.
    all: f64,
    thinnest: f64,
    thickest: f64,
    /// The middle value by area.
    middle: f64,
    /// The middle value of the thinnest places.
    sheet: f64,
    /// The faces behind the places with that thickness, with their area.
    behind: BTreeMap<i32, f64>,
}

impl Seen {
    /// `None` when most of the face has nothing opposite.
    fn of(probes: &[Probe]) -> Option<Self> {
        let all: f64 = probes.iter().map(|p| p.weight).sum();
        let mut found: Vec<(f64, f64, i32)> = (probes.iter())
            .filter_map(|p| Some((p.exit?.at, p.weight, p.exit?.face)))
            .collect();
        found.sort_by(|a, b| a.0.total_cmp(&b.0));
        let (thinnest, thickest) = (found.first()?.0, found.last()?.0);
        if all <= 0.0 || found.iter().map(|x| x.1).sum::<f64>() < 0.5 * all {
            return None;
        }
        // The middle value by area, of all places up to `limit`.
        let middle_of = |limit: f64| {
            let those = || found.iter().take_while(|x| x.0 <= limit);
            let half = those().map(|x| x.1).sum::<f64>() / 2.0;
            let mut below = 0.0;
            let middle = those().find(|x| {
                below += x.1;
                below >= half
            });
            middle.map_or(thinnest, |x| x.0)
        };
        let mut out = Self {
            all,
            thinnest,
            thickest,
            middle: middle_of(f64::INFINITY),
            sheet: middle_of(thinnest * (1.0 + 2.0 * SAME_THICKNESS)),
            behind: BTreeMap::new(),
        };
        let mut behind: BTreeMap<i32, f64> = BTreeMap::new();
        for (_, w, face) in found.iter().filter(|x| out.same(x.0)) {
            *behind.entry(*face).or_default() += w;
        }
        out.behind = behind;
        Some(out)
    }

    fn same(&self, t: f64) -> bool {
        (t - self.sheet).abs() <= SAME_THICKNESS * self.sheet
    }
}

/// The measuring of one solid.
struct Solid {
    volume: i32,
    diagonal: f64,
    /// Every face with its box and, once needed, the sign of its outward normal.
    faces: BTreeMap<i32, ((V, V), Option<f64>)>,
    /// The faces at each curve.
    at_curve: BTreeMap<i32, Vec<i32>>,
    /// What was measured so far.
    measured: BTreeMap<FaceId, FaceThickness>,
}

impl Solid {
    fn sign(&mut self, s: &mut Session, face: i32) -> Result<f64, MeshError> {
        if let Some((_, Some(sign))) = self.faces.get(&face) {
            return Ok(*sign);
        }
        let sign = outward_sign(s, self.volume, face, self.diagonal)?;
        if let Some(f) = self.faces.get_mut(&face) {
            f.1 = Some(sign);
        }
        Ok(sign)
    }

    /// The measuring points of a face, with what is behind them.
    fn probes(&mut self, s: &mut Session, face: i32) -> Result<Vec<Probe>, MeshError> {
        let sign = self.sign(s, face)?;
        // A long narrow face that is bent has few points of the grid inside.
        let mut points = Vec::new();
        let mut across = POINTS;
        for n in [1, 3, 9].map(|k| k * POINTS) {
            points = points_in(s, face, n)?;
            across = n;
            if points.len() >= POINTS {
                break;
            }
        }
        let uv: Vec<[f64; 2]> = points.iter().map(|p| p.1).collect();
        let stretch = s.surface_stretch(face, &uv)?;
        let normals: Vec<Option<V>> = s.normals(face, &uv)?.into_iter().map(unit).collect();
        let place: BTreeMap<usize, usize> = (points.iter().enumerate())
            .filter_map(|(i, p)| Some((p.0?, i)))
            .collect();
        // How much the face bulges out of the solid at a point: 1/radius, from the normals at
        // the next points of the grid (on an arc that is exact).
        let bulge = |i: usize| -> f64 {
            let next = points[i]
                .0
                .map(|k| [k + 1, k + across].map(|n| place.get(&n)));
            (next.into_iter().flatten().flatten())
                .filter_map(|j| {
                    let along = sub(points[*j].2, points[i].2);
                    let turn = scale(sub(normals[*j]?, normals[i]?), sign);
                    Some(dot(turn, along) / dot(along, along))
                })
                .filter(|x| x.is_finite())
                .fold(0.0, f64::max)
        };
        let mut probes: Vec<Probe> = Vec::with_capacity(points.len());
        for (i, (p, weight)) in points.iter().zip(stretch).enumerate() {
            if let Some(n) = normals[i] {
                probes.push(Probe {
                    from: p.2,
                    way: scale(n, -sign),
                    weight,
                    bulge: bulge(i),
                    exit: None,
                });
            }
        }
        self.leave(s, face, &mut probes)?;
        Ok(probes)
    }

    /// Finds where lines from a face leave the solid.
    fn leave(&mut self, s: &mut Session, face: i32, probes: &mut [Probe]) -> Result<(), MeshError> {
        let others: Vec<(i32, (V, V))> = (self.faces.iter())
            .filter(|(t, _)| **t != face)
            .map(|(t, (b, _))| (*t, *b))
            .collect();
        for (tag, around) in others {
            self.meet(s, probes, tag, around)?;
        }
        for p in probes {
            // Straight through a round bar or a ball there is no sheet: its middle would shrink
            // to a line or a point.
            if p.exit.is_some_and(|e| e.at / 2.0 * p.bulge > 0.95) {
                p.exit = None;
            }
            // What is between must be the solid.
            if let Some(e) = p.exit {
                let middle = add(p.from, scale(p.way, e.at / 2.0));
                if !s.is_inside(self.volume, middle)? {
                    p.exit = None;
                }
            }
        }
        Ok(())
    }

    /// More lines, just beside the edges of the back of the sheet: whatever stands on the back
    /// or is cut into it starts at such an edge, however small it is, and the grid can miss it.
    /// They stand for no area.
    fn beside_the_back(
        &mut self,
        s: &mut Session,
        face: i32,
        sheet: f64,
        behind: &[i32],
    ) -> Result<Vec<Probe>, MeshError> {
        let mut border = Vec::new();
        for (_, c) in s.boundary(2, face, false)? {
            border.push(c.abs());
        }
        let mut places = Vec::new();
        // The wall of a through hole and the rim go from the back to the face itself, so nothing
        // stands behind the sheet there.
        let touching: BTreeSet<i32> = (border.iter())
            .flat_map(|c| self.at_curve.get(c).into_iter().flatten().copied())
            .collect();
        for back in behind {
            for (_, c) in s.boundary(2, *back, false)? {
                let on = self.at_curve.get(&c.abs()).into_iter().flatten();
                if on.into_iter().any(|t| t != back && touching.contains(t)) {
                    continue;
                }
                let (a, b) = s.curve_bounds(c.abs())?;
                let t = [0.1, 0.3, 0.5, 0.7, 0.9].map(|x| a + x * (b - a));
                let points = s.curve_points(c.abs(), &t)?;
                let along = s.curve_directions(c.abs(), &t)?;
                let normals = normals_at(s, *back, &points)?;
                for ((p, along), n) in points.iter().zip(along).zip(normals) {
                    let Some(out) = n.and_then(|n| unit(cross(n, along))) else {
                        continue;
                    };
                    for by in [-0.25, -0.05, 0.05, 0.25] {
                        let q = add(*p, scale(out, by * sheet));
                        if !s.is_on_surface(*back, q)? {
                            places.push(q);
                        }
                    }
                }
            }
        }
        if places.is_empty() {
            return Ok(Vec::new());
        }
        let mut on = Vec::new();
        for p in s.closest_on_surface(face, &places)? {
            if s.is_on_surface(face, p)? {
                on.push(p);
            }
        }
        let sign = self.sign(s, face)?;
        let mut probes: Vec<Probe> = (on.iter().zip(normals_at(s, face, &on)?))
            .filter_map(|(p, n)| {
                Some(Probe {
                    from: *p,
                    way: scale(n?, -sign),
                    weight: 0.0,
                    bulge: 0.0,
                    exit: None,
                })
            })
            .collect();
        self.leave(s, face, &mut probes)?;
        // Along the border of the face the back often has a chamfer or a rounding. Those do not
        // make the sheet thinner.
        let mut out = Vec::new();
        for p in probes {
            let Some(e) = p.exit else { continue };
            let mut at_border = false;
            if e.at < sheet * (1.0 - SAME_THICKNESS) {
                for c in &border {
                    let near = s.closest_on_curve(*c, &[p.from])?;
                    at_border |= (near.first()).is_some_and(|x| norm(sub(x.1, p.from)) < sheet);
                }
            }
            if !at_border {
                out.push(p);
            }
        }
        Ok(out)
    }

    /// Finds where the probes leave the solid through the face `tag`.
    fn meet(
        &mut self,
        s: &mut Session,
        probes: &mut [Probe],
        tag: i32,
        around: (V, V),
    ) -> Result<(), MeshError> {
        let wide = 1e-6 * self.diagonal;
        // A line can cross a round surface twice, so it is followed from both ends of the box.
        let ways: Vec<(usize, (f64, f64))> = (0..probes.len())
            .filter_map(|i| Some((i, hits_box(probes[i].from, probes[i].way, around, wide)?)))
            .collect();
        let forth = self.cross(
            s,
            probes,
            tag,
            ways.iter().map(|(i, _)| (*i, 0.0)).collect(),
        )?;
        let back = ways.iter().map(|(i, (_, end))| (*i, *end)).collect();
        let back = self.cross(s, probes, tag, back)?;
        let least = 1e-6 * self.diagonal;
        let mut leaves: Vec<(usize, f64, V)> = Vec::new();
        for (i, d) in forth.into_iter().chain(back) {
            if d <= least {
                continue;
            }
            let p = &probes[i];
            let there = add(p.from, scale(p.way, d));
            if p.exit.is_none_or(|x| d < x.at) && s.is_on_surface(tag, there)? {
                leaves.push((i, d, there));
            }
        }
        if leaves.is_empty() {
            return Ok(());
        }
        // Only where the line comes out: from inside, towards the outside of the face.
        let sign = self.sign(s, tag)?;
        let places: Vec<V> = leaves.iter().map(|x| x.2).collect();
        for ((i, d, _), n) in leaves.iter().zip(normals_at(s, tag, &places)?) {
            let p = &mut probes[*i];
            let Some(normal) = n.map(|n| scale(n, sign)) else {
                continue;
            };
            if dot(p.way, normal) > 0.0 && p.exit.is_none_or(|x| *d < x.at) {
                p.exit = Some(Exit {
                    face: tag,
                    at: *d,
                    normal,
                });
            }
        }
        Ok(())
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

    /// For points just behind a sheet, each with the direction square to it: whether they are in
    /// a wall that is at most `most` across, and then the faces on its two sides. Eight
    /// directions along the sheet are tried, so a wall can seem up to 8 % wider.
    ///
    /// The two sides must look away from each other. Where two walls meet, only sides at an angle
    /// are near, as at the corner of a wide pad. There the middles of the longer ways through the
    /// material must be in a wall.
    fn walls(
        &mut self,
        s: &mut Session,
        points: &[(V, V)],
        most: f64,
    ) -> Result<Vec<Option<[i32; 2]>>, MeshError> {
        let mut found = self.across(s, points, most)?;
        let mut middles = Vec::new();
        for (i, a) in found.iter().enumerate() {
            if let (None, Some(_)) = (a.wall, a.corner) {
                middles.extend(a.middles.iter().map(|m| (i, (*m, points[i].1))));
            }
        }
        let places: Vec<(V, V)> = middles.iter().map(|m| m.1).collect();
        let there = self.across(s, &places, most)?;
        for a in found.iter_mut().filter(|a| a.middles.is_empty()) {
            a.corner = None;
        }
        for ((i, _), a) in middles.iter().zip(there) {
            if a.wall.is_none() {
                found[*i].corner = None;
            }
        }
        Ok(found.into_iter().map(|a| a.wall.or(a.corner)).collect())
    }

    /// How far the material goes in eight directions from each point; see [`Solid::walls`].
    fn across(
        &mut self,
        s: &mut Session,
        points: &[(V, V)],
        most: f64,
    ) -> Result<Vec<Across>, MeshError> {
        let mut out: Vec<Across> = points.iter().map(|_| Across::default()).collect();
        let near: Vec<(i32, (V, V))> = (self.faces.iter())
            .map(|(t, (b, _))| (*t, *b))
            .filter(|(_, (lo, hi))| {
                (points.iter())
                    .any(|(p, _)| (0..3).all(|k| p[k] >= lo[k] - most && p[k] <= hi[k] + most))
            })
            .collect();
        // One degree off, so that no line runs exactly into the edge between two walls.
        for turn in [1.0, 91.0, 46.0, 136.0_f64] {
            let open: Vec<usize> = (0..points.len())
                .filter(|i| out[*i].wall.is_none())
                .collect();
            let (sine, cosine) = turn.to_radians().sin_cos();
            let mut probes = Vec::with_capacity(2 * open.len());
            for i in &open {
                let (p, across) = points[*i];
                // Two directions along the sheet: the first one square to the axis that is the
                // least square to it, as walls mostly run along the axes.
                let axis = (0..3).min_by(|a, b| across[*a].abs().total_cmp(&across[*b].abs()));
                let mut along = [0.0; 3];
                along[axis.unwrap_or(0)] = 1.0;
                let u = unit(sub(along, scale(across, dot(along, across)))).unwrap_or(along);
                let way = add(scale(u, cosine), scale(cross(across, u), sine));
                for way in [way, scale(way, -1.0)] {
                    probes.push(Probe {
                        from: p,
                        way,
                        weight: 0.0,
                        bulge: 0.0,
                        exit: None,
                    });
                }
            }
            for (tag, around) in &near {
                self.meet(s, &mut probes, *tag, *around)?;
            }
            for (i, both) in open.iter().zip(probes.chunks_exact(2)) {
                let (Some(a), Some(b)) = (both[0].exit, both[1].exit) else {
                    continue;
                };
                let sides = Some([a.face.min(b.face), a.face.max(b.face)]);
                let there = &mut out[*i];
                if a.at + b.at > most {
                    let by = (a.at - b.at) / 2.0;
                    there
                        .middles
                        .push(add(both[0].from, scale(both[0].way, by)));
                } else if dot(a.normal, b.normal) < -0.5 {
                    there.wall = sides;
                } else {
                    there.corner = sides;
                }
            }
        }
        Ok(out)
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
        let nothing = |found| FaceThickness {
            face: id,
            found,
            opposite: Vec::new(),
            share: 0.0,
            extra: Vec::new(),
        };
        let mut probes = self.probes(s, id.0 as i32)?;
        let Some(first) = Seen::of(&probes) else {
            return Ok(nothing(SheetThickness::NoOpposite));
        };
        let backs: Vec<i32> = first.behind.keys().copied().collect();
        probes.extend(self.beside_the_back(s, id.0 as i32, first.sheet, &backs)?);
        let Some(seen) = Seen::of(&probes) else {
            return Ok(nothing(SheetThickness::NoOpposite));
        };
        let (sheet, all) = (seen.sheet, seen.all);
        let share = seen.behind.values().sum::<f64>() / all;
        // Places with more behind them, and a point there just behind the sheet.
        let mut deeper: Vec<(&Probe, V)> = Vec::new();
        let mut uneven = false;
        for p in probes
            .iter()
            .filter(|p| !p.exit.is_some_and(|e| seen.same(e.at)))
        {
            let more = p.exit.map_or(0.5 * sheet, |e| e.at - sheet);
            if more <= SAME_THICKNESS * sheet {
                uneven = true;
                continue;
            }
            let depth = sheet + (0.5 * more).min(0.5 * sheet);
            deeper.push((p, add(p.from, scale(p.way, depth))));
        }
        let mut walls: BTreeMap<[i32; 2], f64> = BTreeMap::new();
        let mut thicker: Vec<f64> = Vec::new();
        if !uneven {
            let points: Vec<(V, V)> = deeper.iter().map(|(p, q)| (*q, p.way)).collect();
            for ((p, _), wall) in deeper.iter().zip(self.walls(s, &points, NARROW * sheet)?) {
                match wall {
                    Some(sides) => *walls.entry(sides).or_default() += p.weight / all,
                    None => thicker.push(p.exit.map_or(seen.thickest, |e| e.at)),
                }
            }
        }
        let constant = !uneven && thicker.is_empty() && share >= SHARE;
        let depth = if constant { sheet } else { seen.middle };
        if let Some(what) = self.no_side(s, id.0 as i32, depth)? {
            return Ok(nothing(what));
        }
        let by_share = |a: f64, b: f64| b.total_cmp(&a);
        let mut opposite: Vec<(i32, f64)> = seen.behind.into_iter().collect();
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
    fn two_sides(
        &mut self,
        s: &mut Session,
        picked: &[FaceId],
    ) -> Result<Option<[FaceId; 3]>, MeshError> {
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
        for first in picked.iter().map(|f| f.0 as i32) {
            if done.contains(&first) {
                continue;
            }
            let own = group(first, &is_picked);
            done.extend(&own);
            if own.len() == picked.len() {
                return Ok(None);
            }
            let mut side = own.clone();
            let mut open: Vec<i32> = own.iter().copied().collect();
            while let Some(f) = open.pop() {
                for n in next_to.get(&f).into_iter().flatten() {
                    if side.contains(n) || side.len() >= MOST_FACES {
                        continue;
                    }
                    side.insert(*n);
                    let m = self.measure(s, FaceId(*n as u32))?;
                    let SheetThickness::Constant(_) = m.found else {
                        continue;
                    };
                    open.push(*n);
                    if let [back] = m.opposite.as_slice()
                        && is_picked(back.0 as i32)
                        && !own.contains(&(back.0 as i32))
                        && self.measure(s, *back)?.opposite == [m.face]
                    {
                        return Ok(Some([FaceId(first as u32), *back, m.face]));
                    }
                }
            }
        }
        Ok(None)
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

/// From where to where the line from `p` along `way` is in a box widened by `wide`.
fn hits_box(p: V, way: V, (lo, hi): (V, V), wide: f64) -> Option<(f64, f64)> {
    let (mut a, mut b) = (0.0_f64, f64::INFINITY);
    for k in 0..3 {
        let (lo, hi) = (lo[k] - wide - p[k], hi[k] + wide - p[k]);
        if way[k].abs() < 1e-12 {
            if lo > 0.0 || hi < 0.0 {
                return None;
            }
            continue;
        }
        let (x, y) = (lo / way[k], hi / way[k]);
        a = a.max(x.min(y));
        b = b.min(x.max(y));
    }
    (a <= b).then_some((a, b))
}

/// Opens the solid of a part.
fn open_solid_of(s: &mut Session, file: &TempFile, part: &Part) -> Result<Solid, MeshError> {
    let volumes = open_part_file(s, file.path(), part)?;
    let [(_, volume)] = volumes.as_slice() else {
        return Err(MeshError::Input(format!(
            "Part '{}' is not one solid body, so its thickness cannot be measured.",
            part.name
        )));
    };
    let (lo, hi) = s.bounding_box(3, *volume)?;
    let mut faces = BTreeMap::new();
    let mut at_curve: BTreeMap<i32, Vec<i32>> = BTreeMap::new();
    for (_, t) in s.boundary(3, *volume, false)? {
        let t = t.abs();
        faces.insert(t, (s.bounding_box(2, t)?, None));
        for (_, c) in s.boundary(2, t, false)? {
            at_curve.entry(c.abs()).or_default().push(t);
        }
    }
    Ok(Solid {
        volume: *volume,
        diagonal: norm(sub(hi, lo)),
        faces,
        at_curve,
        measured: BTreeMap::new(),
    })
}

fn with_solid<T>(
    part: &Part,
    faces: &[FaceId],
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
        let mut solid = open_solid_of(s, &file, part)?;
        if let Some(f) = (faces.iter()).find(|f| !solid.faces.contains_key(&(f.0 as i32))) {
            return Err(MeshError::Input(format!(
                "Part '{}' has no face {}.",
                part.name, f.0
            )));
        }
        f(s, &mut solid)
    })
}

/// Measures the thickness of a thin solid below these faces; see the module notes.
pub fn measure_thickness(part: &Part, faces: &[FaceId]) -> Result<Vec<FaceThickness>, MeshError> {
    with_solid(part, faces, |s, solid| {
        faces.iter().map(|f| solid.measure(s, *f)).collect()
    })
}

/// Makes a shell of picked faces of a thin solid. Refused, with what to do instead, when a
/// face is the rim of a sheet or has nothing opposite, or when both sides of a sheet are
/// picked. A thickness that is not one number is left open, with a note.
pub fn pick_shell(
    part: &Part,
    faces: &[FaceId],
    units: DisplayUnits,
) -> Result<PickedShell, MeshError> {
    if faces.is_empty() {
        return Err(MeshError::Input(
            "Pick at least one face for the shell.".into(),
        ));
    }
    let (measured, edges, mixed) = with_solid(part, faces, |s, solid| {
        let mut measured = Vec::with_capacity(faces.len());
        let mut edges = BTreeSet::new();
        for f in faces {
            measured.push(solid.measure(s, *f)?);
            for (_, c) in s.boundary(2, f.0 as i32, false)? {
                edges.insert(PartEdgeId(c.unsigned_abs()));
            }
        }
        let mixed = solid.two_sides(s, faces)?;
        Ok((measured, edges, mixed))
    })?;
    for m in &measured {
        let is_sheet = matches!(
            m.found,
            SheetThickness::Constant(_) | SheetThickness::Varies(..)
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
    if let Some([first, wrong, instead]) = mixed {
        return Err(MeshError::Input(format!(
            "Faces {} and {} are on different sides of the same sheet, so the shell would come \
             out in two pieces. Pick face {} instead of face {}.",
            first.0, wrong.0, instead.0, wrong.0
        )));
    }
    let mut notes: Vec<String> = measured.iter().filter_map(|m| m.problem(units)).collect();
    notes.extend(measured.iter().filter_map(|m| m.left_out(faces)));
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

//! The thickness of a thin solid below picked faces (0.9.6, issue #363).
//!
//! # How it is measured
//! At points of a grid over the whole face ([`POINTS`] × [`POINTS`] over its parameters, those
//! inside its outline), a line goes into the solid, square to the face there, up to the first
//! place where it leaves the solid. Where it leaves is worked out on the exact surfaces of the
//! CAD file: the line is cut with the tangent plane at the nearest point of the surface, and
//! again from there, until it is on the surface to a billionth of the part (Newton's method). So bent sheets,
//! tubes and balls are measured as exactly as flat ones. A dent smaller than a cell of the
//! grid can be missed.
//!
//! Straight through a round bar or a ball the line also comes out on the other side, but there
//! is no sheet: its middle would be a line or a point. Such points count as nothing found.
//!
//! # Constant or not
//! The thickness is **constant** when all values are within [`SAME_THICKNESS`] of the middle
//! one. Where another wall or rib stands behind the sheet, or at a corner, the line runs on
//! into that. Such a point counts as the same thickness only when the back of the sheet,
//! carried on, lies there at that same thickness; and at least [`SHARE`] of the face must be
//! measured directly. Anything else is reported with the smallest and largest value, and
//! never made into one number.
//!
//! # Faces that are no side of a sheet
//! A narrow face along the rim of a sheet is less wide than the solid is thick behind it, and
//! meets its neighbours at an angle. (The inside of a tight bend can also be narrow, but goes
//! over into its neighbours smoothly.)

use std::collections::{BTreeMap, BTreeSet};

use simplesim_core::{DisplayUnits, FaceId, Part, PartEdgeId, Quantity, ShellFace};

use crate::MeshError;
use crate::fit::{V, add, dot, norm, scale, sub, unit};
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
pub const SHARE: f64 = 0.75;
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
    /// The share of the face that was measured directly; the rest has another wall behind it.
    pub share: f64,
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
        }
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
    /// Faces whose thickness must be typed, one sentence each.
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

/// +1 when Gmsh's normals of a face point out of the solid, −1 when they point into it.
pub(crate) fn outward_sign(
    s: &mut Session,
    volume: i32,
    tag: i32,
    diagonal: f64,
) -> Result<f64, MeshError> {
    let points: Vec<V> = (inner_points(s, tag, 5)?.into_iter())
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
    /// Where it meets the surfaces of faces, also outside their outline.
    carried_on: Vec<Exit>,
}

/// The measuring of one solid.
struct Solid {
    volume: i32,
    diagonal: f64,
    /// Every face with its box and, once needed, the sign of its outward normal.
    faces: BTreeMap<i32, ((V, V), Option<f64>)>,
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
            points = inner_points(s, face, n)?;
            across = n;
            if points.len() >= POINTS {
                break;
            }
        }
        let uv: Vec<[f64; 2]> = points.iter().map(|p| p.1).collect();
        let stretch = s.surface_stretch(face, &uv)?;
        let normals: Vec<Option<V>> = s.normals(face, &uv)?.into_iter().map(unit).collect();
        let place: BTreeMap<usize, usize> =
            (points.iter().enumerate()).map(|(i, p)| (p.0, i)).collect();
        // How much the face bulges out of the solid at a point: 1/radius, from the normals at
        // the next points of the grid (on an arc that is exact).
        let bulge = |i: usize| -> f64 {
            let next = [points[i].0 + 1, points[i].0 + across].map(|n| place.get(&n));
            (next.into_iter().flatten())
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
                    carried_on: Vec::new(),
                });
            }
        }
        let others: Vec<(i32, (V, V))> = (self.faces.iter())
            .filter(|(t, _)| **t != face)
            .map(|(t, (b, _))| (*t, *b))
            .collect();
        for (tag, around) in others {
            self.meet(s, &mut probes, tag, around)?;
        }
        for p in &mut probes {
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
        Ok(probes)
    }

    /// Finds where the probes leave the solid through the face `tag`.
    fn meet(
        &mut self,
        s: &mut Session,
        probes: &mut [Probe],
        tag: i32,
        around: (V, V),
    ) -> Result<(), MeshError> {
        // The box of the face is widened, so that the surface is also found a little outside
        // the outline, for the back of a sheet carried on.
        let wide = 0.5 * norm(sub(around.1, around.0)) + 1e-3 * self.diagonal;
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
            let p = &mut probes[i];
            p.carried_on.push(Exit { face: tag, at: d });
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
            if n.is_some_and(|n| sign * dot(p.way, n) > 0.0) && p.exit.is_none_or(|x| *d < x.at) {
                p.exit = Some(Exit { face: tag, at: *d });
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

    fn measure(&mut self, s: &mut Session, id: FaceId) -> Result<FaceThickness, MeshError> {
        let probes = self.probes(s, id.0 as i32)?;
        let all: f64 = probes.iter().map(|p| p.weight).sum();
        let mut found: Vec<(f64, f64, i32)> = (probes.iter())
            .filter_map(|p| Some((p.exit?.at, p.weight, p.exit?.face)))
            .collect();
        found.sort_by(|a, b| a.0.total_cmp(&b.0));
        let seen: f64 = found.iter().map(|x| x.1).sum();
        let nothing = |found| FaceThickness {
            face: id,
            found,
            opposite: Vec::new(),
            share: 0.0,
        };
        if all <= 0.0 || seen < 0.5 * all {
            return Ok(nothing(SheetThickness::NoOpposite));
        }
        // The middle value by area.
        let mut below = 0.0;
        let middle = (found.iter())
            .find(|x| {
                below += x.1;
                below >= seen / 2.0
            })
            .map_or(0.0, |x| x.0);
        if self.is_rim(s, id.0 as i32, middle)? {
            return Ok(nothing(SheetThickness::Rim));
        }
        let same = |t: f64| (t - middle).abs() <= SAME_THICKNESS * middle;
        let mut behind: BTreeMap<i32, f64> = BTreeMap::new();
        for (_, w, face) in found.iter().filter(|x| same(x.0)) {
            *behind.entry(*face).or_default() += w;
        }
        let share = behind.values().sum::<f64>() / all;
        // A point with another wall behind it: farther, and the back carried on is there.
        let wall_behind = |p: &Probe| {
            p.exit.is_none_or(|e| e.at > middle)
                && (p.carried_on.iter()).any(|e| behind.contains_key(&e.face) && same(e.at))
        };
        let rest: Vec<&Probe> = (probes.iter())
            .filter(|p| !p.exit.is_some_and(|e| same(e.at)) && !wall_behind(p))
            .collect();
        let constant = rest.is_empty() && share >= SHARE;
        let mut opposite: Vec<(i32, f64)> = behind.into_iter().collect();
        opposite.sort_by(|a, b| b.1.total_cmp(&a.1));
        let result = if constant {
            SheetThickness::Constant(middle)
        } else {
            let values = (rest.iter().filter_map(|p| p.exit))
                .map(|e| e.at)
                .chain([middle]);
            // With too much of the face in front of other walls, those count too.
            let others = (found.iter().map(|x| x.0)).filter(|_| share < SHARE || rest.is_empty());
            let (lo, hi) = values
                .chain(others)
                .fold((f64::INFINITY, 0.0_f64), |(a, b), t| (a.min(t), b.max(t)));
            SheetThickness::Varies(lo, hi)
        };
        Ok(FaceThickness {
            face: id,
            found: result,
            opposite: (opposite.into_iter())
                .map(|(t, _)| FaceId(t as u32))
                .collect(),
            share,
        })
    }

    /// Whether a face is narrower than `depth` and meets its neighbours at an angle.
    fn is_rim(&mut self, s: &mut Session, face: i32, depth: f64) -> Result<bool, MeshError> {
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
        if length <= 0.0 || 2.0 * s.occ_mass(2, face)? / length >= depth {
            return Ok(false);
        }
        let sign = self.sign(s, face)?;
        let tags: Vec<i32> = self.faces.keys().copied().collect();
        let mut smooth = 0.0;
        for c in border {
            let mut beside = None;
            for t in tags.iter().filter(|t| **t != face) {
                if s.boundary(2, *t, false)?.iter().any(|(_, x)| x.abs() == c) {
                    beside = Some(*t);
                    break;
                }
            }
            let Some(beside) = beside else { continue };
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
        Ok(smooth < 0.5 * length)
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
    for (_, t) in s.boundary(3, *volume, false)? {
        faces.insert(t.abs(), (s.bounding_box(2, t.abs())?, None));
    }
    Ok(Solid {
        volume: *volume,
        diagonal: norm(sub(hi, lo)),
        faces,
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
    let (measured, edges) = with_solid(part, faces, |s, solid| {
        let mut measured = Vec::with_capacity(faces.len());
        let mut edges = BTreeSet::new();
        for f in faces {
            measured.push(solid.measure(s, *f)?);
            for (_, c) in s.boundary(2, f.0 as i32, false)? {
                edges.insert(PartEdgeId(c.unsigned_abs()));
            }
        }
        Ok((measured, edges))
    })?;
    for m in &measured {
        if matches!(m.found, SheetThickness::Rim | SheetThickness::NoOpposite)
            && let Some(why) = m.problem(units)
        {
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
    let notes = measured.iter().filter_map(|m| m.problem(units)).collect();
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

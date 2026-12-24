//! Finer elements at the held edges of curved sheets (0.9.6; owner decision 2026-12-23).
//!
//! Where a curved sheet is held, or meets another one, it bends in a narrow band: the bending falls to
//! nothing within about √(R t), with R the radius along the edge and t the thickness (S. P. Timoshenko,
//! S. Woinowsky-Krieger, *Theory of Plates and Shells*, 2nd ed., §114–115 — to be checked). The automatic
//! size goes by the size of the whole part and does not know that. So it is [`SIZE`] √(R t) at such an
//! edge, and grows from there by [`controls::GROWTH`] of the distance, which is as good as an even band:
//! the bending is highest at the edge. docs/BENCHMARKS.md, section 19, has the measurements.
//!
//! The same bands are where a force pushes across the sheet at its edge, and in a sheet on which the round
//! edge of another one stands, like a ring round a tube, along that edge.
//!
//! Only the automatic size does this: one that the user typed holds everywhere, and the smallest size and
//! a control win too: one on the face, and a sphere or a box inside it. (Elsewhere a control only makes a
//! mesh finer, and one that is not finer than the overall size does nothing, here too.) The solver has a note for elements that are too large there.

use std::collections::BTreeSet;

use simplesim_core::adaptive::{HeldOn, HeldSheet};
use simplesim_core::run::Point;
use simplesim_core::shell::ShellFace;
use simplesim_core::{FaceId, MeshRegion, MeshSettings, MeshSize, PartEdgeId, Shell, Target};

use crate::MeshError;
use crate::controls;
use crate::fit::{add, dot, norm, scale, sub, unit};
use crate::session::Session;
use crate::sheet::normals_at;

/// The size of the elements at such an edge, over √(R t).
const SIZE: f64 = 0.3;
/// Sheets that meet at more than this angle (degrees) hold each other.
const FOLD: f64 = 10.0;
/// About the most elements in the bands of a part. With more, all of them get larger.
const MOST_ELEMENTS: f64 = 20_000.0;
/// A direction holds a sheet when its share square to the sheet is above this.
const ACROSS: f64 = 0.3;
/// Places at which an edge is looked at.
const SAMPLES: usize = 24;

/// The band along an edge, on one of the faces there.
struct Band {
    on: Along,
    face: i32,
    length: f64,
    /// √(R t).
    reach: f64,
}

/// What a band goes along.
enum Along {
    Curve(i32),
    /// Places on the face, in order.
    Places(Vec<Point>),
}

/// The fields of the finer bands, and the smallest size in them.
pub(crate) fn add_bands(
    s: &mut Session,
    shell: &Shell,
    faces: &[(FaceId, i32)],
    edges: &[(PartEdgeId, i32)],
    held: &[HeldSheet],
    settings: &MeshSettings,
    size: f64,
) -> Result<(Vec<f64>, f64), MeshError> {
    if settings.size != MeshSize::Auto {
        return Ok((Vec::new(), f64::INFINITY));
    }
    let has_control = |id: FaceId| {
        settings.controls.iter().filter(|c| c.size < size).any(|c| {
            matches!(&c.region, MeshRegion::Target { target: Target::Faces { faces, .. } }
                if faces.contains(&id))
        })
    };
    let mut bands: Vec<Band> = Vec::new();
    let mut borders = Vec::with_capacity(faces.len());
    for (id, tag) in faces {
        let all = s.boundary(2, *tag, false)?;
        let own: BTreeSet<i32> = all.iter().map(|(_, c)| c.abs()).collect();
        borders.push((*id, *tag, own));
    }
    for (id, curve) in edges {
        let there: Vec<(FaceId, i32)> = (borders.iter())
            .filter(|b| b.2.contains(curve))
            .map(|b| (b.0, b.1))
            .collect();
        let holds = |on: HeldOn| held.iter().filter(move |h| h.on == on);
        if there.is_empty() || (there.len() == 1 && holds(HeldOn::Edge(*id)).next().is_none()) {
            continue;
        }
        let length = s.occ_mass(1, *curve)?;
        let (a, b) = s.curve_bounds(*curve)?;
        let at = |i: usize| a + (b - a) * (i as f64 + 0.5) / SAMPLES as f64;
        let t: Vec<f64> = (0..SAMPLES).map(at).collect();
        let points = s.curve_points(*curve, &t)?;
        let mut normals = Vec::with_capacity(there.len());
        for (_, face) in &there {
            normals.push(normals_at(s, *face, &points)?);
        }
        let thickness = |f: FaceId| shell.face(f).and_then(ShellFace::thickness);
        let meets = match (there.as_slice(), normals.as_slice()) {
            ([(f, _), (g, _)], [m, n]) => {
                let least = FOLD.to_radians().cos();
                let folds = |(m, n): (&Option<Point>, &Option<Point>)| match (m, n) {
                    (Some(m), Some(n)) => dot(*m, *n).abs() < least,
                    _ => false,
                };
                thickness(*f) != thickness(*g) || m.iter().zip(n).any(folds)
            }
            ([_], _) => false,
            _ => true,
        };
        let is_held = |f: FaceId| holds(HeldOn::Face(f)).next().is_some();
        for ((own, face), normals) in there.iter().zip(&normals) {
            let Some(t) = thickness(*own).filter(|_| !has_control(*own)) else {
                continue;
            };
            let across = |h: &HeldSheet| {
                h.directions.is_empty()
                    || (normals.iter().flatten()).any(|n| {
                        h.directions
                            .iter()
                            .any(|d| dot(d.to_array(), *n).abs() > ACROSS)
                    })
            };
            let beside = || {
                (there.iter().filter(|_| !is_held(*own)))
                    .flat_map(|(f, _)| holds(HeldOn::Face(*f)))
                    .any(across)
            };
            if !meets && !holds(HeldOn::Edge(*id)).any(across) && !beside() {
                continue;
            }
            if let Some(reach) = reach(&points, normals, t) {
                bands.push(Band {
                    on: Along::Curve(*curve),
                    face: *face,
                    length,
                    reach,
                });
            }
        }
    }
    for h in held {
        let HeldOn::Line(id, places) = &h.on else {
            continue;
        };
        let face = faces.iter().find(|f| f.0 == *id);
        let t = shell.face(*id).and_then(ShellFace::thickness);
        let Some(((_, face), t)) = face.zip(t).filter(|_| !has_control(*id)) else {
            continue;
        };
        let places: Vec<Point> = places.iter().map(|p| p.to_array()).collect();
        let places = s.closest_on_surface(*face, &places)?;
        let normals = normals_at(s, *face, &places)?;
        if let Some(reach) = reach(&places, &normals, t) {
            let length = places.windows(2).map(|w| norm(sub(w[1], w[0]))).sum();
            bands.push(Band {
                on: Along::Places(places),
                face: *face,
                length,
                reach,
            });
        }
    }
    // As beside a bend: see `shell_mesh::element_sizes`.
    let count = |by: f64| -> f64 {
        let one = |b: &Band| {
            let h = by * SIZE * b.reach;
            if h >= size {
                return 0.0;
            }
            // Beside a line inside a face there are elements on both sides.
            let sides = match b.on {
                Along::Curve(_) => 1.0,
                Along::Places(_) => 2.0,
            };
            sides * b.length / (0.433 * h * controls::GROWTH)
        };
        bands.iter().map(one).sum()
    };
    let mut by = 1.0;
    while count(by) > MOST_ELEMENTS {
        by *= 1.1;
    }
    let inside = regions(s, settings, size)?;
    let mut fields = Vec::new();
    let mut smallest = f64::INFINITY;
    for b in &bands {
        let h = (by * SIZE * b.reach).max(settings.min_size.unwrap_or(0.0));
        if h >= size {
            continue;
        }
        smallest = smallest.min(h);
        let mut of = field(s, b, h, size)?;
        if !inside.is_empty() {
            // The larger one is the band outside the regions, and at least the control's size in them.
            let most = s.field_add("Max")?;
            let list: Vec<f64> = inside.iter().copied().chain([of]).collect();
            s.field_set_numbers(most, "FieldsList", &list)?;
            of = f64::from(most);
        }
        fields.push(of);
    }
    Ok((fields, smallest))
}

/// For each sphere and box of the mesh controls a field with the control's size inside and nothing outside.
fn regions(s: &mut Session, settings: &MeshSettings, size: f64) -> Result<Vec<f64>, MeshError> {
    let mut out = Vec::new();
    for c in settings.controls.iter().filter(|c| c.size < size) {
        let numbers = match &c.region {
            MeshRegion::Sphere { centre, radius } => vec![
                ("Radius", *radius),
                ("XCenter", centre.x),
                ("YCenter", centre.y),
                ("ZCenter", centre.z),
            ],
            MeshRegion::Box { min, max } => vec![
                ("XMin", min.x),
                ("XMax", max.x),
                ("YMin", min.y),
                ("YMax", max.y),
                ("ZMin", min.z),
                ("ZMax", max.z),
            ],
            MeshRegion::Target { .. } => continue,
        };
        let kind = if numbers.len() == 4 { "Ball" } else { "Box" };
        let f = s.field_add(kind)?;
        for (name, value) in numbers.into_iter().chain([("VIn", c.size), ("VOut", 0.0)]) {
            s.field_set_number(f, name, value)?;
        }
        out.push(f64::from(f));
    }
    Ok(out)
}

/// √(R t) at the place of an edge where that is least, from how much the normals turn along it; `None`
/// where the sheet is flat along the edge, or bent so tightly that it is no thin sheet.
fn reach(points: &[Point], normals: &[Option<Point>], t: f64) -> Option<f64> {
    let mut most = 0.0_f64;
    for (p, n) in points.windows(2).zip(normals.windows(2)) {
        let (&[p, q], &[Some(m), Some(n)]) = (p, n) else {
            continue;
        };
        let way = sub(q, p);
        let far = norm(way);
        if let Some(way) = unit(way) {
            most = most.max(dot(sub(n, m), way).abs() / far);
        }
    }
    let ratio = most * t;
    (ratio > 1e-6 && ratio < 1.0 / 3.0).then(|| (t / most).sqrt())
}

/// A field with the size `h` at the edge and growing sizes behind it, on its face only.
fn field(s: &mut Session, b: &Band, h: f64, size: f64) -> Result<f64, MeshError> {
    let grows = match &b.on {
        Along::Curve(c) => controls::add_growing(s, &[(*c, b.length)], h, size)?,
        Along::Places(places) => {
            // Points of the model closer together than the elements. They get a node each, which no element
            // uses and which is not taken into the mesh.
            let mut tags = Vec::new();
            let steps = (2.0 * b.length / h / places.len() as f64)
                .ceil()
                .clamp(1.0, 50.0) as u32;
            for w in places.windows(2) {
                for i in 0..steps {
                    let p = add(
                        w[0],
                        scale(sub(w[1], w[0]), f64::from(i) / f64::from(steps)),
                    );
                    tags.push(f64::from(s.occ_add_point(p)?));
                }
            }
            s.occ_synchronize()?;
            let far = s.field_add("Distance")?;
            s.field_set_numbers(far, "PointsList", &tags)?;
            controls::add_threshold(s, far, h, size)?
        }
    };
    let on = s.field_add("Restrict")?;
    s.field_set_number(on, "InField", grows)?;
    s.field_set_numbers(on, "SurfacesList", &[f64::from(b.face)])?;
    s.field_set_number(on, "IncludeBoundary", 1.0)?;
    Ok(f64::from(on))
}

//! Analytical test geometry built in Rust with Gmsh's OpenCASCADE kernel: boxes,
//! cylinders, spheres and boolean cut / fuse / intersect, written out as STEP bytes.
//!
//! The bytes are imported with [`import_cad`](crate::import_cad) like a user's file, so
//! benchmark parts take the same path as real parts. All lengths are in mm.

use crate::MeshError;
use crate::import::TempFile;
use crate::session::Session;

/// A solid described by its construction: primitives and booleans of them.
///
/// ```ignore
/// // A plate with a through hole.
/// let plate = Solid::cuboid([0.0; 3], [100.0, 50.0, 10.0])
///     .cut(Solid::cylinder([50.0, 25.0, -1.0], [0.0, 0.0, 12.0], 8.0));
/// let step_bytes = build_step(&plate)?;
/// ```
#[derive(Debug, Clone, PartialEq)]
pub enum Solid {
    /// An axis-aligned box.
    Box {
        /// Corner with the smallest coordinates (mm).
        origin: [f64; 3],
        /// Extent along X, Y and Z (mm).
        size: [f64; 3],
    },
    /// A circular cylinder.
    Cylinder {
        /// Centre of the base circle (mm).
        base: [f64; 3],
        /// Vector from the base to the top; its length is the height (mm).
        axis: [f64; 3],
        /// Radius (mm).
        radius: f64,
    },
    /// A ball.
    Sphere {
        /// Centre (mm).
        centre: [f64; 3],
        /// Radius (mm).
        radius: f64,
    },
    /// A flat polygon pushed straight along Z: a prism with the given outline.
    Prism {
        /// Corners of the outline in the XY plane (mm), in order round the shape; at
        /// least three.
        outline: Vec<[f64; 2]>,
        /// Z of the bottom face (mm).
        z0: f64,
        /// Height along +Z (mm).
        height: f64,
    },
    /// A straight bar of rectangular section along +X from x = 0, centred on the X axis
    /// and turning smoothly about it: the section at x is turned by `twist * x / length`
    /// (a helical twist, for example the MacNeal-Harder twisted beam). Built as a smooth
    /// loft through `sections` + 1 evenly spaced sections.
    TwistedBar {
        /// Length along X (mm).
        length: f64,
        /// Section size along Y at x = 0 (mm).
        width: f64,
        /// Section size along Z at x = 0 (mm).
        thickness: f64,
        /// Total turn from x = 0 to x = length, counter-clockwise about +X (radians).
        twist: f64,
        /// Number of loft intervals (at least 2; 18 gives 5 degrees per interval for a
        /// quarter turn).
        sections: usize,
    },
    /// The first solid with the second removed.
    Cut(Box<Solid>, Box<Solid>),
    /// The two solids joined.
    Fuse(Box<Solid>, Box<Solid>),
    /// The volume the two solids share.
    Intersect(Box<Solid>, Box<Solid>),
    /// The two solids joined like [`Solid::Fuse`], but the outer faces stay split along
    /// the seam where the two met. Use it to "imprint" a patch on a face: join the part
    /// cut by a tool with the part inside the tool, and the face keeps the tool's outline
    /// as an edge, so a load can be put on the patch alone.
    Join(Box<Solid>, Box<Solid>),
    /// The solid with one edge rounded (a fillet).
    Fillet {
        /// The solid.
        of: Box<Solid>,
        /// A point on the edge (mm): the nearest edge is rounded.
        edge: [f64; 3],
        /// Radius (mm).
        radius: f64,
    },
}

impl Solid {
    /// An axis-aligned box with its smallest corner at `origin`.
    pub fn cuboid(origin: [f64; 3], size: [f64; 3]) -> Solid {
        Solid::Box { origin, size }
    }

    /// A cylinder from `base` along `axis` (the vector's length is the height).
    pub fn cylinder(base: [f64; 3], axis: [f64; 3], radius: f64) -> Solid {
        Solid::Cylinder { base, axis, radius }
    }

    /// A ball.
    pub fn sphere(centre: [f64; 3], radius: f64) -> Solid {
        Solid::Sphere { centre, radius }
    }

    /// A prism: `outline` (corners in the XY plane, in order) from `z0` up by `height`.
    pub fn prism(outline: Vec<[f64; 2]>, z0: f64, height: f64) -> Solid {
        Solid::Prism {
            outline,
            z0,
            height,
        }
    }

    /// A twisted bar of rectangular section; see [`Solid::TwistedBar`].
    pub fn twisted_bar(
        length: f64,
        width: f64,
        thickness: f64,
        twist: f64,
        sections: usize,
    ) -> Solid {
        Solid::TwistedBar {
            length,
            width,
            thickness,
            twist,
            sections,
        }
    }

    /// This solid with `tool` removed.
    pub fn cut(self, tool: Solid) -> Solid {
        Solid::Cut(Box::new(self), Box::new(tool))
    }

    /// This solid joined with `other`.
    pub fn fuse(self, other: Solid) -> Solid {
        Solid::Fuse(Box::new(self), Box::new(other))
    }

    /// The volume this solid shares with `other`.
    pub fn intersect(self, other: Solid) -> Solid {
        Solid::Intersect(Box::new(self), Box::new(other))
    }

    /// This solid joined with `other`, keeping the faces split where they met
    /// (see [`Solid::Join`]).
    pub fn join(self, other: Solid) -> Solid {
        Solid::Join(Box::new(self), Box::new(other))
    }

    /// This solid with the edge through the point `edge` rounded.
    pub fn fillet(self, edge: [f64; 3], radius: f64) -> Solid {
        Solid::Fillet {
            of: Box::new(self),
            edge,
            radius,
        }
    }

    /// This solid with the part of its surface inside `tool` split off as faces of their
    /// own (an "imprint"; the shape is unchanged). A load or support can then be put on
    /// just that patch. The tool must cut right through the wall where the patch is.
    pub fn imprint(self, tool: Solid) -> Solid {
        let inside = self.clone().intersect(tool.clone());
        self.cut(tool).join(inside)
    }
}

/// Add `solid` to Gmsh's OpenCASCADE model and return its tag.
fn add(s: &mut Session, solid: &Solid) -> Result<i32, MeshError> {
    match solid {
        Solid::Box { origin, size } => s.occ_add_box(*origin, *size),
        Solid::Cylinder { base, axis, radius } => s.occ_add_cylinder(*base, *axis, *radius),
        Solid::Sphere { centre, radius } => s.occ_add_sphere(*centre, *radius),
        Solid::Prism {
            outline,
            z0,
            height,
        } => {
            let points: Vec<[f64; 3]> = outline.iter().map(|p| [p[0], p[1], *z0]).collect();
            let loop_tag = s.occ_add_polygon(&points, false)?;
            s.occ_extrude_loop(loop_tag, [0.0, 0.0, *height])
        }
        Solid::TwistedBar {
            length,
            width,
            thickness,
            twist,
            sections,
        } => {
            let mut wires = Vec::with_capacity(*sections + 1);
            for k in 0..=*sections {
                let f = k as f64 / *sections as f64;
                let (sin, cos) = (twist * f).sin_cos();
                let corners = [
                    (-width / 2.0, -thickness / 2.0),
                    (width / 2.0, -thickness / 2.0),
                    (width / 2.0, thickness / 2.0),
                    (-width / 2.0, thickness / 2.0),
                ];
                let points: Vec<[f64; 3]> = corners
                    .iter()
                    .map(|(y, z)| [length * f, y * cos - z * sin, y * sin + z * cos])
                    .collect();
                wires.push(s.occ_add_polygon(&points, true)?);
            }
            s.occ_loft(&wires)
        }
        Solid::Cut(a, b) => boolean(s, 0, a, b),
        Solid::Fuse(a, b) => boolean(s, 1, a, b),
        Solid::Intersect(a, b) => boolean(s, 2, a, b),
        Solid::Join(a, b) => join(s, a, b),
        Solid::Fillet { of, edge, radius } => {
            let volume = add(s, of)?;
            s.occ_synchronize()?;
            let curve = nearest_curve(s, volume, *edge)?;
            s.occ_fillet(volume, &[curve], *radius)
        }
    }
}

/// The edge of `volume` that comes nearest to `p`, from points along each edge.
fn nearest_curve(s: &mut Session, volume: i32, p: [f64; 3]) -> Result<i32, MeshError> {
    const POINTS: usize = 64;
    let mut best: Option<(f64, i32)> = None;
    for c in crate::import::solid_curves(s, volume)? {
        let (a, b) = s.curve_bounds(c)?;
        let t: Vec<f64> = (0..=POINTS)
            .map(|i| a + (b - a) * i as f64 / POINTS as f64)
            .collect();
        for q in s.curve_points(c, &t)? {
            let d = (0..3).map(|i| (q[i] - p[i]).powi(2)).sum::<f64>();
            if best.is_none_or(|(least, _)| d < least) {
                best = Some((d, c));
            }
        }
    }
    best.map(|b| b.1)
        .ok_or_else(|| MeshError::Input("The solid has no edges to round.".into()))
}

/// A fuse that keeps the seam faces. By default Gmsh merges faces of a fuse that lie on
/// the same surface; the option is switched off only for this one fuse (after both parts
/// are built, so a join inside a part cannot switch it back on early) and put back
/// afterwards, so no other operation in the tree is affected.
fn join(s: &mut Session, a: &Solid, b: &Solid) -> Result<i32, MeshError> {
    let ta = add(s, a)?;
    let tb = add(s, b)?;
    s.set_number("Geometry.OCCUnionUnify", 0.0)?;
    let out = s.occ_boolean(1, ta, tb);
    let restore = s.set_number("Geometry.OCCUnionUnify", 1.0);
    let out = out?;
    restore?;
    single(out)
}

fn boolean(s: &mut Session, kind: u8, a: &Solid, b: &Solid) -> Result<i32, MeshError> {
    let ta = add(s, a)?;
    let tb = add(s, b)?;
    let out = s.occ_boolean(kind, ta, tb)?;
    single(out)
}

/// The one solid a boolean must leave.
fn single(out: Vec<i32>) -> Result<i32, MeshError> {
    match out.as_slice() {
        [one] => Ok(*one),
        [] => Err(MeshError::Input(
            "The shapes do not overlap in the way the operation needs: nothing is left.".into(),
        )),
        _ => Err(MeshError::Input(
            "The operation left more than one separate solid.".into(),
        )),
    }
}

/// Build `solid` and return it as the bytes of a STEP file (millimetres).
///
/// Fails when a dimension is not a positive finite number, when a boolean leaves nothing
/// or several separate solids, or when Gmsh is not available.
pub fn build_step(solid: &Solid) -> Result<Vec<u8>, MeshError> {
    build_step_bodies(std::slice::from_ref(solid))
}

/// [`build_step`] for a file with several separate solid bodies, in this order.
pub fn build_step_bodies(solids: &[Solid]) -> Result<Vec<u8>, MeshError> {
    solids.iter().try_for_each(check_dimensions)?;
    let mut s = Session::new()?;
    s.clear()?;
    s.set_string("Geometry.OCCTargetUnit", "MM")?;
    let built = (solids.iter())
        .try_for_each(|solid| add(&mut s, solid).map(|_| ()))
        .and_then(|()| s.occ_synchronize());
    let result = built.and_then(|()| {
        let file = TempFile::write("step", b"")?;
        s.write(file.path())?;
        std::fs::read(file.path())
            .map_err(|e| MeshError::Input(format!("could not read back the STEP file: {e}")))
    });
    // Options persist between uses of Gmsh: put back the default.
    let _ = s.set_number("Geometry.OCCUnionUnify", 1.0);
    let _ = s.clear();
    result
}

fn check_dimensions(solid: &Solid) -> Result<(), MeshError> {
    let positive = |v: f64| v > 0.0 && v.is_finite();
    let finite = |v: &[f64]| v.iter().all(|x| x.is_finite());
    let bad = |what: &str| Err(MeshError::Input(format!("The {what} has a bad size.")));
    match solid {
        Solid::Box { origin, size } => {
            if !finite(origin) || !size.iter().all(|v| positive(*v)) {
                return bad("box");
            }
        }
        Solid::Cylinder { base, axis, radius } => {
            let height = axis.iter().map(|v| v * v).sum::<f64>().sqrt();
            if !finite(base) || !positive(height) || !positive(*radius) {
                return bad("cylinder");
            }
        }
        Solid::Sphere { centre, radius } => {
            if !finite(centre) || !positive(*radius) {
                return bad("sphere");
            }
        }
        Solid::Prism {
            outline,
            z0,
            height,
        } => {
            if outline.len() < 3
                || !outline.iter().all(|p| finite(p))
                || !z0.is_finite()
                || !positive(*height)
            {
                return bad("prism");
            }
        }
        Solid::TwistedBar {
            length,
            width,
            thickness,
            twist,
            sections,
        } => {
            if !positive(*length)
                || !positive(*width)
                || !positive(*thickness)
                || !twist.is_finite()
                || *sections < 2
            {
                return bad("twisted bar");
            }
        }
        Solid::Fillet { of, edge, radius } => {
            check_dimensions(of)?;
            if !finite(edge) || !positive(*radius) {
                return bad("rounding");
            }
        }
        Solid::Cut(a, b) | Solid::Fuse(a, b) | Solid::Intersect(a, b) | Solid::Join(a, b) => {
            check_dimensions(a)?;
            check_dimensions(b)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;
    use crate::{import_cad, is_available};
    use simplesim_core::FaceKind;

    fn gmsh() -> bool {
        if is_available() {
            return true;
        }
        assert!(
            !std::env::var("SIMPLESIM_REQUIRE_GMSH").is_ok_and(|v| v == "1"),
            "SIMPLESIM_REQUIRE_GMSH is set but Gmsh is not available"
        );
        eprintln!("Gmsh not available: test skipped");
        false
    }

    fn area_sum(bytes: &[u8]) -> (usize, f64) {
        let p = import_cad("part.step", bytes).unwrap();
        (p.faces.len(), p.faces.iter().map(|f| f.area).sum())
    }

    #[test]
    fn box_has_six_faces() {
        if !gmsh() {
            return;
        }
        let bytes = build_step(&Solid::cuboid([0.0; 3], [10.0, 20.0, 30.0])).unwrap();
        let (n, a) = area_sum(&bytes);
        assert_eq!(n, 6);
        assert!((a - 2.0 * (200.0 + 300.0 + 600.0)).abs() < 1e-6);
    }

    #[test]
    fn sphere_area() {
        if !gmsh() {
            return;
        }
        let bytes = build_step(&Solid::sphere([1.0, 2.0, 3.0], 5.0)).unwrap();
        let p = import_cad("s.step", &bytes).unwrap();
        let a: f64 = p.faces.iter().map(|f| f.area).sum();
        let want = 4.0 * std::f64::consts::PI * 25.0;
        assert!((a - want).abs() < 1e-6 * want, "area {a}");
        assert!(p.faces.iter().all(|f| f.kind == FaceKind::Sphere));
    }

    #[test]
    fn cut_makes_a_hole_and_fuse_joins() {
        if !gmsh() {
            return;
        }
        let plate = Solid::cuboid([0.0; 3], [100.0, 50.0, 10.0]);
        let hole = Solid::cylinder([50.0, 25.0, -1.0], [0.0, 0.0, 12.0], 8.0);
        let (n, a) = area_sum(&build_step(&plate.clone().cut(hole)).unwrap());
        let want = 2.0 * (5000.0 + 1000.0 + 500.0) - 2.0 * std::f64::consts::PI * 64.0
            + 2.0 * std::f64::consts::PI * 8.0 * 10.0;
        assert_eq!(n, 7);
        assert!((a - want).abs() < 1e-6 * want, "area {a} want {want}");
        // Two touching boxes fuse into one box.
        let two =
            Solid::cuboid([0.0; 3], [10.0; 3]).fuse(Solid::cuboid([10.0, 0.0, 0.0], [10.0; 3]));
        let (n, a) = area_sum(&build_step(&two).unwrap());
        println!("fused boxes: {n} faces, area {a}");
        // 20 x 10 x 10 box: 2 (200 + 200 + 100) = 1000, however Gmsh splits the faces.
        assert!((a - 1000.0).abs() < 1e-6 * 1000.0, "area {a}");
    }

    #[test]
    fn prism_is_an_extruded_polygon() {
        if !gmsh() {
            return;
        }
        // Cook's membrane outline, 1 thick: a trapezoid with parallel sides 44 (x = 0)
        // and 16 (x = 48) mm long, 48 mm apart: area (44 + 16) / 2 x 48 = 1440 mm^2.
        let outline = vec![[0.0, 0.0], [48.0, 44.0], [48.0, 60.0], [0.0, 44.0]];
        let bytes = build_step(&Solid::prism(outline, 0.0, 1.0)).unwrap();
        let p = import_cad("p.step", &bytes).unwrap();
        assert_eq!(p.faces.len(), 6);
        let area: f64 = p.faces.iter().map(|f| f.area).sum();
        let side = |a: f64, b: f64| (a * a + b * b).sqrt();
        let want = 2.0 * 1440.0 + 44.0 + 16.0 + side(48.0, 44.0) + side(48.0, 16.0);
        assert!((area - want).abs() < 1e-6 * want, "area {area} want {want}");
    }

    #[test]
    fn twisted_bar_keeps_the_end_sections() {
        if !gmsh() {
            return;
        }
        let bar = Solid::twisted_bar(1200.0, 110.0, 32.0, std::f64::consts::FRAC_PI_2, 18);
        let p = import_cad("t.step", &build_step(&bar).unwrap()).unwrap();
        assert_eq!(p.faces.len(), 6);
        // The end caps are flat: root at x = 0, tip at x = 1200, each 110 x 32 mm.
        let planes: Vec<_> = p
            .faces
            .iter()
            .filter(|f| f.kind == FaceKind::Plane)
            .collect();
        assert_eq!(planes.len(), 2);
        for f in planes {
            assert!((f.area - 110.0 * 32.0).abs() < 1e-6, "{}", f.area);
        }
    }

    #[test]
    fn intersect_keeps_the_shared_volume() {
        if !gmsh() {
            return;
        }
        let a = Solid::cuboid([0.0; 3], [10.0; 3]);
        let b = Solid::cuboid([5.0, 5.0, 5.0], [10.0; 3]);
        let (n, area) = area_sum(&build_step(&a.intersect(b)).unwrap());
        assert_eq!(n, 6);
        assert!((area - 6.0 * 25.0).abs() < 1e-6);
    }

    #[test]
    fn imprint_splits_a_face_without_changing_the_shape() {
        if !gmsh() {
            return;
        }
        // A 100 x 100 x 10 plate; a cylinder through its thickness at the corner marks a
        // patch on the top face.
        let plate = Solid::cuboid([0.0; 3], [100.0, 100.0, 10.0]);
        let tool = Solid::cylinder([30.0, 30.0, -5.0], [0.0, 0.0, 20.0], 5.0);
        let p = import_cad("p.step", &build_step(&plate.clone().imprint(tool)).unwrap()).unwrap();
        let top: Vec<_> = p
            .faces
            .iter()
            .filter(|f| f.normal.is_some_and(|n| n.z > 0.5))
            .collect();
        assert_eq!(top.len(), 2, "the top face should be split in two");
        let patch = std::f64::consts::PI * 25.0;
        assert!(top.iter().any(|f| (f.area - patch).abs() < 1e-6 * patch));
        let total: f64 = p.faces.iter().map(|f| f.area).sum();
        let want = 2.0 * (10000.0 + 1000.0 + 1000.0);
        assert!((total - want).abs() < 1e-6 * want, "area {total}");
    }

    #[test]
    fn bad_input_is_refused() {
        // These do not need Gmsh: the sizes are checked first.
        assert!(build_step(&Solid::cuboid([0.0; 3], [0.0, 1.0, 1.0])).is_err());
        assert!(build_step(&Solid::sphere([0.0; 3], f64::NAN)).is_err());
        if !gmsh() {
            return;
        }
        let far = Solid::cuboid([0.0; 3], [1.0; 3]).intersect(Solid::cuboid([5.0; 3], [1.0; 3]));
        assert!(build_step(&far).is_err());
        // A failed build leaves Gmsh usable.
        assert!(build_step(&Solid::cuboid([0.0; 3], [1.0; 3])).is_ok());
    }
}

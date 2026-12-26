//! Helpers that build small CAD files with Gmsh's OpenCASCADE kernel, so tests need no
//! binary fixtures. Not part of the supported API.

use crate::MeshError;
use crate::import::TempFile;
use crate::session::Session;

/// Holds the process-wide Gmsh lock until what it gives is dropped, as a study that is being
/// meshed does: for tests of what must not wait for it.
pub fn hold_gmsh() -> Result<impl Sized, MeshError> {
    Session::new()
}

fn export(
    build: impl FnOnce(&mut Session) -> Result<(), MeshError>,
    unit: &str,
) -> Result<Vec<u8>, MeshError> {
    let mut s = Session::new()?;
    s.clear()?;
    s.set_string("Geometry.OCCTargetUnit", unit)?;
    build(&mut s)?;
    s.occ_synchronize()?;
    let file = TempFile::write("step", b"")?;
    let r = s.write(file.path());
    let _ = s.clear();
    r?;
    std::fs::read(file.path())
        .map_err(|e| MeshError::Input(format!("could not read back a test file: {e}")))
}

/// The bytes of a CAD file (`ext`: "step" or "iges") of a shape written in Gmsh's own script
/// language with the OpenCASCADE kernel, in mm: for surfaces, lines and shapes that
/// [`Solid`](crate::Solid) does not have. One statement a line.
pub fn cad_of_script(script: &str, ext: &str) -> Result<Vec<u8>, MeshError> {
    let input = TempFile::write(
        "geo",
        format!("SetFactory(\"OpenCASCADE\");\n{script}\n").as_bytes(),
    )?;
    let mut s = Session::new()?;
    s.clear()?;
    s.set_string("Geometry.OCCTargetUnit", "MM")?;
    let result = (|| {
        s.open(input.path())?;
        s.occ_synchronize()?;
        let file = TempFile::write(ext, b"")?;
        s.write(file.path())?;
        std::fs::read(file.path())
            .map_err(|e| MeshError::Input(format!("could not read back a test file: {e}")))
    })();
    let _ = s.clear();
    result
}

/// A STEP file with one box `size` (mm) with a corner at the origin.
pub fn box_step(size: [f64; 3]) -> Result<Vec<u8>, MeshError> {
    export(|s| s.occ_add_box([0.0; 3], size).map(|_| ()), "MM")
}

/// A STEP file whose length unit is metres, with one box of `size` metres.
///
/// Gmsh always writes millimetres, so the box is written with its numbers as given and
/// the file's unit declaration (`SI_UNIT(.MILLI.,.METRE.)`) is changed to plain metres.
pub fn box_step_metres(size: [f64; 3]) -> Result<Vec<u8>, MeshError> {
    let bytes = export(|s| s.occ_add_box([0.0; 3], size).map(|_| ()), "MM")?;
    let text = String::from_utf8_lossy(&bytes);
    if !text.contains("SI_UNIT(.MILLI.,.METRE.)") {
        return Err(MeshError::Input(
            "the test file has no millimetre unit declaration to change".into(),
        ));
    }
    Ok(text
        .replace("SI_UNIT(.MILLI.,.METRE.)", "SI_UNIT($,.METRE.)")
        .into_bytes())
}

/// A STEP file with one cylinder (axis along +Z from the origin), in mm.
pub fn cylinder_step(radius: f64, height: f64) -> Result<Vec<u8>, MeshError> {
    export(
        |s| {
            s.occ_add_cylinder([0.0; 3], [0.0, 0.0, height], radius)
                .map(|_| ())
        },
        "MM",
    )
}

/// A STEP file with a hollow pressure vessel: a tube along +Z from the origin (outer radius
/// `outer`, wall `wall`, straight length `length`, open at z = 0) closed at the top by a
/// hemispherical dome of the same radii, in mm. Used to make the M8 example
/// `crates/simplesim-cli/examples/vessel.step`.
pub fn vessel_step(outer: f64, wall: f64, length: f64) -> Result<Vec<u8>, MeshError> {
    export(
        |s| {
            let inner = outer - wall;
            let body_cyl = s.occ_add_cylinder([0.0; 3], [0.0, 0.0, length], outer)?;
            let body_dome = s.occ_add_sphere([0.0, 0.0, length], outer)?;
            let body = *s
                .occ_boolean(1, body_cyl, body_dome)?
                .first()
                .ok_or_else(|| MeshError::Gmsh("the fuse gave no solid".into()))?;
            // The hollow reaches below z = 0 so the bottom end is open.
            let hole_cyl = s.occ_add_cylinder([0.0, 0.0, -1.0], [0.0, 0.0, length + 1.0], inner)?;
            let hole_dome = s.occ_add_sphere([0.0, 0.0, length], inner)?;
            let hole = *s
                .occ_boolean(1, hole_cyl, hole_dome)?
                .first()
                .ok_or_else(|| MeshError::Gmsh("the fuse gave no solid".into()))?;
            // The sphere's lower half lies inside the cylinder, so the fused solid has no
            // part below the cylinder's bottom.
            s.occ_boolean(0, body, hole).map(|_| ())
        },
        "MM",
    )
}

/// A STEP file with two separate boxes (two solid bodies).
pub fn two_boxes_step() -> Result<Vec<u8>, MeshError> {
    export(
        |s| {
            s.occ_add_box([0.0; 3], [10.0; 3])?;
            s.occ_add_box([50.0, 0.0, 0.0], [10.0; 3])?;
            Ok(())
        },
        "MM",
    )
}

/// The same solid with every face it crosses split by the plane `z = z0`, as a STEP file
/// (mm). The solid stays one body; a curved face that the plane cuts through becomes two
/// faces that meet along a CAD edge on the plane, so a mesh has nodes exactly on that line
/// and a benchmark can support it there (NAFEMS LE10's line EE'). Not part of the
/// supported API.
///
/// Method: fragment the body with a box covering everything above `z0`, drop the
/// left-over piece of the box, and fuse the two body pieces again (a fuse keeps the
/// split in the outer faces).
pub fn split_step_at_z(step: &[u8], z0: f64) -> Result<Vec<u8>, MeshError> {
    let input = TempFile::write("step", step)?;
    let mut s = Session::new()?;
    let result = split_in_session(&mut s, input.path(), z0);
    // Options persist between uses of Gmsh: put back the default.
    let _ = s.set_number("Geometry.OCCUnionUnify", 1.0);
    let _ = s.clear();
    result
}

fn split_in_session(
    s: &mut Session,
    path: &std::path::Path,
    z0: f64,
) -> Result<Vec<u8>, MeshError> {
    s.clear()?;
    s.set_string("Geometry.OCCTargetUnit", "MM")?;
    // Keep the split: by default a fuse merges faces that lie on the same surface.
    s.set_number("Geometry.OCCUnionUnify", 0.0)?;
    s.open(path)?;
    let volumes = s.entities(3)?;
    let [(_, body)] = volumes.as_slice() else {
        return Err(MeshError::Input(
            "the file needs exactly one solid body".into(),
        ));
    };
    let (lo, hi) = s.bounding_box(3, *body)?;
    if !(lo[2] < z0 && z0 < hi[2]) {
        return Err(MeshError::Input(format!(
            "the plane z = {z0} does not cut through the body"
        )));
    }
    let diag = (0..3).map(|k| (hi[k] - lo[k]).powi(2)).sum::<f64>().sqrt();
    let margin = diag;
    let upper = s.occ_add_box(
        [lo[0] - margin, lo[1] - margin, z0],
        [
            hi[0] - lo[0] + 2.0 * margin,
            hi[1] - lo[1] + 2.0 * margin,
            hi[2] - z0 + margin,
        ],
    )?;
    let pieces = s.occ_boolean(3, *body, upper)?;
    s.occ_synchronize()?;
    // Pieces inside the body's own bounding box are the two halves; the rest is the part
    // of the box that stuck out.
    // Gmsh's bounding boxes of curved shapes are a little loose.
    let tol = 0.05 * diag;
    let mut halves = Vec::new();
    let mut leftovers = Vec::new();
    for tag in pieces {
        let (a, b) = s.bounding_box(3, tag)?;
        let inside = (0..3).all(|k| a[k] >= lo[k] - tol && b[k] <= hi[k] + tol);
        if inside {
            halves.push(tag);
        } else {
            leftovers.push(tag);
        }
    }
    let [first, second] = halves.as_slice() else {
        return Err(MeshError::Gmsh(format!(
            "splitting the body gave {} pieces inside it, expected 2",
            halves.len()
        )));
    };
    for tag in leftovers {
        // Cutting the piece with a box that covers it removes both and leaves nothing.
        let (a, b) = s.bounding_box(3, tag)?;
        let cover = s.occ_add_box(
            [a[0] - 1.0, a[1] - 1.0, a[2] - 1.0],
            [b[0] - a[0] + 2.0, b[1] - a[1] + 2.0, b[2] - a[2] + 2.0],
        )?;
        s.occ_boolean(0, tag, cover)?;
    }
    let fused = s.occ_boolean(1, *first, *second)?;
    if fused.len() != 1 {
        return Err(MeshError::Gmsh(format!(
            "joining the halves gave {} bodies, expected 1",
            fused.len()
        )));
    }
    s.occ_synchronize()?;
    let out = TempFile::write("step", b"")?;
    s.write(out.path())?;
    std::fs::read(out.path())
        .map_err(|e| MeshError::Input(format!("could not read back the split file: {e}")))
}

/// Sets a numeric option of Gmsh for all meshes that this process makes from now on, to force what is rare.
pub fn set_gmsh_option(name: &str, value: f64) -> Result<(), MeshError> {
    Session::new()?.set_number(name, value)
}

#[cfg(test)]
mod split_tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn splitting_a_cylinder_adds_a_cad_edge_at_the_plane() {
        if !crate::is_available() {
            assert!(!std::env::var("SIMPLESIM_REQUIRE_GMSH").is_ok_and(|v| v == "1"));
            return;
        }
        let whole = cylinder_step(10.0, 40.0).unwrap();
        let split = split_step_at_z(&whole, 15.0).unwrap();
        let a = crate::import_cad("a.step", &whole).unwrap();
        let b = crate::import_cad("b.step", &split).unwrap();
        // Cylinder: side + two ends. Split: two side faces + two ends.
        assert_eq!(a.faces.len(), 3);
        assert_eq!(b.faces.len(), 4);
        let area = |p: &crate::ImportedPart| p.faces.iter().map(|f| f.area).sum::<f64>();
        assert!((area(&a) - area(&b)).abs() < 1e-6 * area(&a));
        assert!(split_step_at_z(&whole, 100.0).is_err());
    }
}

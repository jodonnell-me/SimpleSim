//! Helpers that build small CAD files with Gmsh's OpenCASCADE kernel, so tests need no
//! binary fixtures. Not part of the supported API.

use crate::MeshError;
use crate::import::TempFile;
use crate::session::Session;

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

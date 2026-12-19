#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Makes the two STEP files that only the M8 examples use (`shaft.step`, `vessel.step`)
//! with Gmsh's OpenCASCADE kernel. They are committed; run this only to make them again:
//! `SIMPLESIM_WRITE_EXAMPLE_STEP=1 cargo test -p simplesim-cli --test make_example_step -- --ignored`.

use std::path::Path;

#[test]
#[ignore = "writes files into the repository; run by hand"]
fn write_the_new_example_step_files() {
    if std::env::var("SIMPLESIM_WRITE_EXAMPLE_STEP").is_err() {
        return;
    }
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples");
    let shaft = simplesim_mesh::testing::cylinder_step(15.0, 120.0).unwrap();
    std::fs::write(dir.join("shaft.step"), shaft).unwrap();
    let vessel = simplesim_mesh::testing::vessel_step(50.0, 5.0, 120.0).unwrap();
    std::fs::write(dir.join("vessel.step"), vessel).unwrap();
}

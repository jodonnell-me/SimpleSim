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

/// `bolted-bracket.step`: a plate and an L-shaped bracket standing on it, each with two
/// holes of 9 mm for M8 bolts, as two named solids in one file.
#[test]
#[ignore = "writes files into the repository; run by hand"]
fn write_the_bolted_bracket_step_file() {
    use simplesim_mesh::{Solid, build_step_bodies};
    if std::env::var("SIMPLESIM_WRITE_EXAMPLE_STEP").is_err() {
        return;
    }
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples");
    let holes = |solid: Solid, z0: f64, height: f64| {
        [15.0, 45.0].into_iter().fold(solid, |s, y| {
            s.cut(Solid::cylinder(
                [65.0, y, z0 - 1.0],
                [0.0, 0.0, height + 2.0],
                4.5,
            ))
        })
    };
    let plate = holes(Solid::cuboid([0.0, 0.0, 0.0], [100.0, 60.0, 8.0]), 0.0, 8.0);
    let flange = Solid::cuboid([50.0, 0.0, 8.0], [40.0, 60.0, 6.0]);
    let upright = Solid::cuboid([84.0, 0.0, 14.0], [6.0, 60.0, 40.0]);
    let bracket = holes(flange.fuse(upright), 8.0, 6.0);
    let mut text = String::from_utf8(build_step_bodies(&[plate, bracket]).unwrap()).unwrap();
    // The writing library numbers its own names; give the solids readable ones.
    let start = text.find("'Open CASCADE STEP translator").unwrap() + 1;
    let whole = text[start..].split('\'').next().unwrap().to_string();
    for (i, name) in ["Plate", "Bracket"].iter().enumerate() {
        text = text.replace(&format!("'{whole}.{}'", i + 1), &format!("'{name}'"));
    }
    std::fs::write(dir.join("bolted-bracket.step"), text).unwrap();
}

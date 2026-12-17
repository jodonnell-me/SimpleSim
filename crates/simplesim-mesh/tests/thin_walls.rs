//! Issue #59: the automatic mesh puts at least 2 to 3 elements through thin walls.
//!
//! Tests that need Gmsh are skipped with a note when it is missing, but fail when
//! `SIMPLESIM_REQUIRE_GMSH=1` (CI sets it).

use simplesim_mesh::{
    Solid, auto_size, auto_size_for_wall, build_step, is_available, testing, thinnest_wall,
};

fn gmsh_ready() -> bool {
    if is_available() {
        return true;
    }
    if std::env::var("SIMPLESIM_REQUIRE_GMSH").is_ok_and(|v| v == "1") {
        panic!("Gmsh is required (SIMPLESIM_REQUIRE_GMSH=1) but could not be loaded");
    }
    eprintln!("SKIPPED: the Gmsh library is not available");
    false
}

fn wall_and_size(bytes: &[u8]) -> (Option<f64>, f64) {
    let wall = thinnest_wall("p.step", bytes).expect("thinnest wall");
    let (lo_hi_diag, vol) = (diag_of(bytes), None);
    (wall, auto_size_for_wall(lo_hi_diag, wall, vol))
}

fn diag_of(bytes: &[u8]) -> f64 {
    let part = simplesim_mesh::import_cad("p.step", bytes).expect("import");
    let (mut lo, mut hi) = ([f64::MAX; 3], [f64::MIN; 3]);
    for f in &part.display.positions {
        for k in 0..3 {
            lo[k] = lo[k].min(f[k]);
            hi[k] = hi[k].max(f[k]);
        }
    }
    (0..3).map(|k| (hi[k] - lo[k]).powi(2)).sum::<f64>().sqrt()
}

#[test]
fn long_thin_bar_gets_a_size_that_fits_the_thickness() {
    if !gmsh_ready() {
        return;
    }
    let bytes = testing::box_step([610.0, 20.0, 10.0]).expect("bar");
    let (wall, size) = wall_and_size(&bytes);
    let wall = wall.expect("a wall");
    assert!((wall - 10.0).abs() < 1e-6, "wall {wall}");
    assert!(size <= 10.0 / 2.5 + 1e-9, "size {size}");
}

#[test]
fn cube_keeps_todays_size() {
    if !gmsh_ready() {
        return;
    }
    let bytes = testing::box_step([100.0, 100.0, 100.0]).expect("cube");
    let (wall, size) = wall_and_size(&bytes);
    assert!((wall.expect("a wall") - 100.0).abs() < 1e-6);
    let diag = (3.0f64).sqrt() * 100.0;
    assert_eq!(size, auto_size(diag));
}

#[test]
fn tube_wall_is_the_radius_difference() {
    if !gmsh_ready() {
        return;
    }
    let tube = Solid::cylinder([0.0; 3], [0.0, 0.0, 200.0], 20.0).cut(Solid::cylinder(
        [0.0, 0.0, -1.0],
        [0.0, 0.0, 202.0],
        18.0,
    ));
    let bytes = build_step(&tube).expect("tube");
    let wall = thinnest_wall("tube.step", &bytes).expect("wall");
    let wall = wall.expect("a wall");
    assert!((wall - 2.0).abs() < 1e-6, "wall {wall}");
}

#[test]
fn a_step_in_a_shaft_is_not_a_thin_wall() {
    if !gmsh_ready() {
        return;
    }
    // Radius 20 and 19: both outer surfaces, so the 1 mm difference is not a wall.
    let shaft = Solid::cylinder([0.0; 3], [0.0, 0.0, 100.0], 20.0).fuse(Solid::cylinder(
        [0.0, 0.0, 100.0],
        [0.0, 0.0, 100.0],
        19.0,
    ));
    let bytes = build_step(&shaft).expect("shaft");
    let wall = thinnest_wall("shaft.step", &bytes).expect("wall");
    // The only wall is the shaft's own length-wise diameter, not 1 mm.
    assert!(wall.is_none_or(|w| w > 30.0), "wall {wall:?}");
}

#[test]
fn a_slot_is_not_a_wall() {
    if !gmsh_ready() {
        return;
    }
    // A 3 mm slot through a 60 mm block: the slot walls face each other across air.
    let block = Solid::cuboid([0.0; 3], [60.0, 60.0, 60.0])
        .cut(Solid::cuboid([28.5, -1.0, 10.0], [3.0, 62.0, 60.0]));
    let bytes = build_step(&block).expect("block");
    let wall = thinnest_wall("slot.step", &bytes).expect("wall");
    assert!(wall.is_none_or(|w| w > 9.0), "wall {wall:?}");
}

#[test]
fn element_count_guard_raises_the_size_but_not_above_today() {
    // A 1 mm sheet 1000 x 1000: 1e6 mm3, wall rule wants 0.4 mm (about 90 million
    // elements); the guard keeps the count near 1.4 million.
    let diag = (1000.0f64 * 1000.0 + 1000.0 * 1000.0 + 1.0).sqrt();
    let size = auto_size_for_wall(diag, Some(1.0), Some(1.0e6));
    assert!(size > 0.4 && size <= auto_size(diag), "size {size}");
    let elements = 1.0e6 / (0.117_851 * size.powi(3));
    assert!(elements < 1.6e6, "{elements} elements");
    // A very small thickness never makes the size larger than today's.
    assert!(auto_size_for_wall(100.0, Some(1e-6), Some(1.0)) <= auto_size(100.0));
    // No wall: unchanged.
    assert_eq!(auto_size_for_wall(100.0, None, Some(1.0)), auto_size(100.0));
}

#[test]
fn bracket_wall_is_found() {
    if !gmsh_ready() {
        return;
    }
    let bytes = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/data/bracket.step"
    ))
    .expect("bracket.step");
    let wall = thinnest_wall("bracket.step", &bytes).expect("wall");
    eprintln!("bracket thinnest wall: {wall:?}");
    assert!(wall.is_some());
}

//! Helpers for the app's tests.

/// Make a test wait for Gmsh to be idle when it ends (also when it fails). Background
/// threads the test started (CAD reads, measuring) can still be inside Gmsh when the test
/// body finishes; a test program that exits then can crash (seen as an intermittent
/// access violation on Windows). Declare it first: `let _idle = WaitForGmsh;`.
pub struct WaitForGmsh;

impl Drop for WaitForGmsh {
    fn drop(&mut self) {
        simplesim_mesh::background::wait_for_background();
    }
}

/// Whether Gmsh can be loaded: a test that needs it starts with `if !gmsh() { return; }`.
/// With `SIMPLESIM_REQUIRE_GMSH=1` (CI sets it) a missing Gmsh fails the test instead.
pub(crate) fn gmsh() -> bool {
    if simplesim_mesh::is_available() {
        return true;
    }
    assert!(
        !std::env::var("SIMPLESIM_REQUIRE_GMSH").is_ok_and(|v| v == "1"),
        "Gmsh is required (SIMPLESIM_REQUIRE_GMSH=1) but could not be loaded"
    );
    eprintln!("SKIPPED: the Gmsh library is not available");
    false
}

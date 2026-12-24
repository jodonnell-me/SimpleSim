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

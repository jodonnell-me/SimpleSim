#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The example with a fine model (0.9.5, #360): it runs with `run_fine_study`, as in the
//! window, and its cut check passes with room to spare. Needs Gmsh; skipped with a note
//! when it is missing, unless `SIMPLESIM_REQUIRE_GMSH=1`.

use std::path::Path;

use simplesim_core::ElementOrder;
use simplesim_core::run::RunControl;
use simplesim_solver::{FineRequest, FullRunKind, run_fine_study};

/// The example must stay at least this far below its limit of 5 %.
const WITH_ROOM: f64 = 0.04;

#[test]
fn the_fine_model_of_the_example_passes_its_cut_check() {
    if !simplesim_mesh::is_available() {
        assert!(
            !std::env::var("SIMPLESIM_REQUIRE_GMSH").is_ok_and(|v| v == "1"),
            "Gmsh is required (SIMPLESIM_REQUIRE_GMSH=1) but could not be loaded"
        );
        eprintln!("SKIPPED: the Gmsh library is not available");
        return;
    }
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/plate-fine-model.ssim");
    let project = simplesim_core::file::open(&path).unwrap();
    let study = &project.studies[0];
    let mesh = &project.mesh_cell(study.mesh_cell).unwrap().settings;
    assert_eq!(mesh.element, ElementOrder::Quadratic, "high quality");
    let [model] = study.fine_models.as_slice() else {
        panic!("one fine model expected");
    };
    assert_eq!(
        model.cut_limit,
        simplesim_core::fine_model::DEFAULT_CUT_LIMIT
    );

    let request = FineRequest {
        model: model.id,
        full: &[],
    };
    let started = std::time::Instant::now();
    let run = run_fine_study(
        &project,
        &request,
        &simplesim_mesh::GmshMesher,
        &RunControl::new(),
    );
    let fine = run.result.expect("the fine model runs");
    assert_eq!(fine.full_run, FullRunKind::Own);
    assert!(
        fine.results.checks.all_ok(),
        "{:?}",
        fine.results.checks.lines()
    );
    let cut = &fine.outcome.cut_check;
    println!(
        "EXAMPLE cut check {:.2} %, highest stress {:.1} MPa, {:.0} s\n{:?}",
        cut.difference * 100.0,
        cut.highest_stress,
        started.elapsed().as_secs_f64(),
        fine.outcome.numbers
    );
    assert!(model.cut_check_passes(cut.difference));
    assert!(cut.difference <= WITH_ROOM, "{}", cut.difference);
}

//! Runs the pull-request level of the suite and asserts every gate (issue #39).
//! Needs Gmsh; without it the test is skipped unless `SIMPLESIM_REQUIRE_GMSH=1`.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use simplesim_bench::case::Level;
use simplesim_bench::cases;
use simplesim_bench::cli::{read_json, write_json};
use simplesim_bench::run::{SCHEMA_VERSION, run_cases, select_cases};

fn gmsh() -> bool {
    if simplesim_mesh::is_available() {
        return true;
    }
    assert!(
        !std::env::var("SIMPLESIM_REQUIRE_GMSH").is_ok_and(|v| v == "1"),
        "Gmsh is required (SIMPLESIM_REQUIRE_GMSH=1) but could not be loaded"
    );
    eprintln!("Gmsh not available: test skipped");
    false
}

#[test]
fn pr_level_passes_its_gates_and_the_report_round_trips() {
    if !gmsh() {
        return;
    }
    let selected = select_cases(cases::all(), Level::Pr, None);
    assert!(!selected.is_empty());
    let t = std::time::Instant::now();
    let report = run_cases(&selected, Level::Pr, &mut |_| {});
    let elapsed = t.elapsed().as_secs_f64();
    println!("{}", report.table());
    println!("pr level took {elapsed:.1} s");

    // Every run finished and every record has numbers.
    for r in &report.records {
        assert!(
            r.failure.is_none(),
            "{} {} {:?}: {:?}",
            r.case,
            r.element,
            r.size,
            r.failure
        );
        let dofs = if r.element.starts_with("Tri") { 2 } else { 3 };
        assert!(r.nodes > 0 && r.equations == dofs * r.nodes);
        // Force balance is a solve check: reactions equal the load.
        let fb = r
            .force_balance_error
            .expect("the solver reports a force balance");
        assert!(fb < 1e-6, "{} force balance {fb}", r.case);
    }
    assert!(report.records.iter().any(|r| r.element == "Tet4"));
    // hinge-torsion's fine mesh runs nightly only (time budget): no fine record here,
    // and its gate says so instead of passing a check it did not make.
    assert!(
        !report
            .records
            .iter()
            .any(|r| r.case == "hinge-torsion" && r.size == simplesim_bench::run::SizeLabel::Fine)
    );
    let g = report
        .gates
        .iter()
        .find(|g| g.case == "hinge-torsion")
        .expect("hinge-torsion is gated");
    assert!(
        g.checks
            .iter()
            .any(|c| c.name == simplesim_bench::gate::FINE_NIGHTLY_ONLY)
    );
    assert!(
        g.checks
            .iter()
            .any(|c| c.name.starts_with("default mesh within"))
    );
    // The 2D cases run at the pull-request level too: Tri6 gated, Tri3 recorded.
    for name in [
        "nafems-le1-2d",
        "lame-axisym",
        "lame-plane-strain",
        "kirsch-2d",
    ] {
        for element in ["Tri6", "Tri3"] {
            assert!(
                report
                    .records
                    .iter()
                    .any(|r| r.case == name && r.element == element),
                "{name} {element} did not run at the pull-request level"
            );
        }
    }
    for g in report.gates.iter().filter(|g| g.gated) {
        assert!(!g.checks.is_empty());
        for c in &g.checks {
            assert!(
                c.passed,
                "{} / {}: {} ({})",
                g.case, g.measure, c.name, c.detail
            );
        }
    }
    assert!(report.passed());
    assert!(elapsed < 60.0, "pr level took {elapsed:.1} s (limit 60 s)");

    // JSON round trip.
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("results.json");
    write_json(&report, &path).unwrap();
    let back = read_json(&path).unwrap();
    assert_eq!(back.schema_version, SCHEMA_VERSION);
    assert!(back == report, "the report changed in the JSON round trip");
}

/// The bench-only constraint hook: a case with an (empty) hook is solved by hand with
/// `solve_with_extra_constraints` and must agree with the normal study run.
#[test]
fn extra_constraint_hook_matches_the_study_run() {
    use simplesim_bench::run::{SizeLabel, prepare, run_once};
    use simplesim_core::ElementOrder;
    if !gmsh() {
        return;
    }
    let plain = cases::bar();
    let mut hooked = cases::bar();
    hooked.extra_constraints = Some(|_mesh| Vec::new());
    let a = run_once(
        &plain,
        &mut prepare(&plain).unwrap(),
        ElementOrder::Quadratic,
        SizeLabel::Coarse,
    );
    let b = run_once(
        &hooked,
        &mut prepare(&hooked).unwrap(),
        ElementOrder::Quadratic,
        SizeLabel::Coarse,
    );
    assert!(a.failure.is_none() && b.failure.is_none());
    assert_eq!(a.nodes, b.nodes);
    for (x, y) in a.measures.iter().zip(&b.measures) {
        assert!(
            (x.value.unwrap() - y.value.unwrap()).abs() < 1e-9,
            "{x:?} {y:?}"
        );
    }
}

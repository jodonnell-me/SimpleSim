//! Runs the pull-request level of the suite and asserts every gate (issue #39).
//! Needs Gmsh; without it the test is skipped unless `SIMPLESIM_REQUIRE_GMSH=1`.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use simplesim_bench::case::Case;
use simplesim_bench::case::Level;
use simplesim_bench::cases;
use simplesim_bench::cli::{read_json, write_json};
use simplesim_bench::run::{Report, SCHEMA_VERSION, run_cases, select_cases};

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

/// How many cases run at the same time: the processor count, 2 to 4.
fn workers() -> usize {
    std::thread::available_parallelism()
        .map_or(2, |n| n.get())
        .clamp(2, 4)
}

/// Runs each case with `simplesim-bench run --level pr --case NAME --json FILE` (this
/// package's own program), `workers` at a time, and joins the reports in case order. A
/// case runs exactly as in a one-process run: every mesh call sets all the Gmsh options it
/// depends on, so nothing carries over between cases.
fn run_in_processes(cases: &[Case], workers: usize) -> Report {
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicUsize, Ordering};
    let dir = tempfile::tempdir().unwrap();
    let next = AtomicUsize::new(0);
    let failures = Mutex::new(Vec::new());
    std::thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| {
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some(case) = cases.get(i) else { break };
                    let json = dir.path().join(format!("{i}.json"));
                    let out = std::process::Command::new(env!("CARGO_BIN_EXE_simplesim-bench"))
                        .args(["run", "--level", "pr", "--case", &case.name, "--json"])
                        .arg(&json)
                        .output()
                        .unwrap();
                    if !json.exists() {
                        failures.lock().unwrap().push(format!(
                            "{}: {}{}",
                            case.name,
                            String::from_utf8_lossy(&out.stdout),
                            String::from_utf8_lossy(&out.stderr)
                        ));
                    }
                }
            });
        }
    });
    let failures = failures.into_inner().unwrap();
    assert!(failures.is_empty(), "{failures:?}");
    let mut report = Report {
        schema_version: SCHEMA_VERSION,
        level: Level::Pr,
        simplesim_version: String::new(),
        records: Vec::new(),
        gates: Vec::new(),
        info: None,
        speed: Vec::new(),
        draft_vs_high: Vec::new(),
    };
    for i in 0..cases.len() {
        let part = read_json(&dir.path().join(format!("{i}.json"))).unwrap();
        report.simplesim_version = part.simplesim_version;
        report.records.extend(part.records);
        report.gates.extend(part.gates);
    }
    report
}

/// Mesh and solve seconds per case (cases run side by side, so they share the processor).
fn case_times(report: &Report) -> String {
    let mut rows: Vec<(String, f64, f64)> = Vec::new();
    for r in &report.records {
        match rows.iter_mut().find(|(c, _, _)| *c == r.case) {
            Some(row) => {
                row.1 += r.mesh_seconds;
                row.2 += r.solve_seconds;
            }
            None => rows.push((r.case.clone(), r.mesh_seconds, r.solve_seconds)),
        }
    }
    let mut t = format!("{:<22} {:>8} {:>8}\n", "case", "mesh s", "solve s");
    for (case, mesh, solve) in rows {
        t.push_str(&format!("{case:<22} {mesh:>8.2} {solve:>8.2}\n"));
    }
    t
}

#[test]
fn pr_level_passes_its_gates_and_the_report_round_trips() {
    if !gmsh() {
        return;
    }
    let selected = select_cases(cases::all(), Level::Pr, None);
    assert!(!selected.is_empty());
    // Several cases at once, each in its own `simplesim-bench run --case` process (each
    // with its own Gmsh, which is not thread-safe), so meshing runs in parallel too
    // (issue #222). Same records and gates as one run of all cases; only times differ.
    let workers = workers();
    let t = std::time::Instant::now();
    let report = run_in_processes(&selected, workers);
    let elapsed = t.elapsed().as_secs_f64();
    println!("{}", report.table());
    println!("{}", case_times(&report));
    println!("pr level took {elapsed:.1} s ({workers} processes at a time)");

    // Every selected case gave results: a case that ran in no process (or wrote an empty
    // report) must fail the test, never drop out of the gates silently.
    for case in &selected {
        assert!(
            report.records.iter().any(|r| r.case == case.name),
            "case {} gave no results",
            case.name
        );
    }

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
        let dofs = match r.element.as_str() {
            "Tri3" | "Tri6" => 2,
            "Shell3" | "Shell6" => 6,
            _ => 3,
        };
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

/// The report with the times and run details taken out (the only things allowed to differ).
fn without_times(report: &Report) -> Report {
    let mut r = report.clone();
    for rec in &mut r.records {
        rec.mesh_seconds = 0.0;
        rec.solve_seconds = 0.0;
    }
    r.info = None;
    r.simplesim_version = String::new();
    r
}

fn same_as_one_run(names: Option<&[&str]>) {
    let selected: Vec<Case> = select_cases(cases::all(), Level::Pr, None)
        .into_iter()
        .filter(|c| names.is_none_or(|n| n.contains(&c.name.as_str())))
        .collect();
    assert!(!selected.is_empty());
    let one = without_times(&run_cases(&selected, Level::Pr, &mut |_| {}));
    let many = without_times(&run_in_processes(&selected, 3));
    assert_eq!(one.records.len(), many.records.len());
    for (a, b) in one.records.iter().zip(&many.records) {
        assert!(a == b, "{} {} {:?} differs", a.case, a.element, a.size);
    }
    assert!(one == many, "the gates differ");
}

/// Cases run side by side in their own processes give exactly the records and gates of
/// one run of all cases in this process (same meshes, same values, same order): a small
/// set of 3D and 2D cases.
#[test]
fn cases_side_by_side_give_the_same_records_as_one_run() {
    if !gmsh() {
        return;
    }
    same_as_one_run(Some(&["bar", "elastic-bar-2d", "lame-axisym"]));
}

/// The same for the whole pull-request level (slow: run by hand with `--ignored`).
#[test]
#[ignore = "slow: about two pull-request runs"]
fn the_whole_pr_level_side_by_side_matches_one_run() {
    if !gmsh() {
        return;
    }
    same_as_one_run(None);
}

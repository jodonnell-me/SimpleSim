#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Adaptive meshing through every way to run a study without a window (issue #328): the
//! command line, MCP, the report and the design study give the same adaptive result, and
//! the design study's switch turns it off for its runs. On the shipped bracket example.
//! Skipped with a note without Gmsh, but failing when `SIMPLESIM_REQUIRE_GMSH=1`.

use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use simplesim_core::design::{DesignParameter, DesignValues, LoadField, RowState};
use simplesim_core::run::{RunControl, RunResults};
use simplesim_core::{
    AdaptiveSettings, Command, DesignStudyId, ElementOrder, Project, Session, StudyId, file,
};
use simplesim_mcp::design_run::{run_table, table_text};

fn gmsh_ready() -> bool {
    if simplesim_mesh::is_available() {
        return true;
    }
    if std::env::var("SIMPLESIM_REQUIRE_GMSH").is_ok_and(|v| v == "1") {
        panic!("Gmsh is required (SIMPLESIM_REQUIRE_GMSH=1) but could not be loaded");
    }
    eprintln!("SKIPPED: the Gmsh library is not available");
    false
}

/// The bracket with adaptive meshing (draft elements, two passes, to be quick) and a
/// design study on the size of its load.
fn adaptive_bracket() -> (Session, StudyId, DesignStudyId) {
    let path: PathBuf = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/bracket.ssim");
    let project = file::open(&path).unwrap();
    let study = project.studies[0].clone();
    let load = project.load_cell(study.load_cell).unwrap().loads[0].id;
    let mut session = Session::new(project);
    session
        .apply(Command::SetAdaptiveMeshing {
            study: study.id,
            adaptive: Some(AdaptiveSettings {
                target_percent: 2.0,
                max_passes: 2,
                max_nodes: 15_000,
            }),
        })
        .unwrap();
    let mut settings = mesh_settings(session.project(), study.id);
    settings.element = ElementOrder::Linear;
    session
        .apply(Command::SetMeshSettings {
            study: study.id,
            settings,
        })
        .unwrap();
    let out = session
        .apply(Command::AddDesignStudy {
            name: "Force sweep".into(),
            study: study.id,
            parameter: DesignParameter::Load {
                load,
                field: LoadField::Size,
            },
            values: DesignValues::List {
                values: vec![100.0, 200.0],
            },
        })
        .unwrap();
    let id = DesignStudyId(out.created[0]);
    (session, study.id, id)
}

fn mesh_settings(project: &Project, study: StudyId) -> simplesim_core::MeshSettings {
    let cell = project.study(study).unwrap().mesh_cell;
    project.mesh_cell(cell).unwrap().settings.clone()
}

fn highest(r: &RunResults) -> f64 {
    r.von_mises.iter().copied().fold(0.0, f64::max)
}

#[test]
fn every_way_to_run_the_study_uses_the_adaptive_run() {
    if !gmsh_ready() {
        return;
    }
    let (session, study, _) = adaptive_bracket();
    let project = session.project();
    let direct = simplesim_solver::adaptive::run(
        project,
        study,
        &simplesim_mesh::GmshMesher,
        &RunControl::new(),
    )
    .unwrap();
    let a = direct.adaptive.as_ref().unwrap();
    assert_eq!(a.passes.len(), 2);
    println!("{:#?}", a.messages(simplesim_core::DisplayUnits::MmNMpa));

    // The report.
    let report = simplesim_report::headless::solve(project, study).unwrap();
    assert_eq!(report.stress, direct.stress);

    // The command line prints the passes and the messages.
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("bracket.ssim");
    file::save(project, &path).unwrap();
    let path = path.to_str().unwrap();
    let mut out = Vec::new();
    let mut err = Vec::new();
    let code = simplesim_cli::run(&["solve", path].map(String::from), &mut out, &mut err);
    assert_eq!(code, 0, "{}", String::from_utf8_lossy(&err));
    let text = String::from_utf8(out).unwrap();
    assert!(text.contains("Adaptive meshing:\n  Pass 1: "), "{text}");
    let last = a.last().unwrap();
    assert!(
        text.contains(&format!("  Pass 2: {} nodes, ", last.nodes)),
        "{text}"
    );
    for m in a.messages(simplesim_core::DisplayUnits::MmNMpa) {
        assert!(text.contains(&m), "{m}\nnot in\n{text}");
    }

    // `export` too.
    let csv = dir.path().join("nodes.csv");
    let mut out = Vec::new();
    let args = ["export", path, "--csv", csv.to_str().unwrap()].map(String::from);
    let code = simplesim_cli::run(&args, &mut out, &mut err);
    assert_eq!(code, 0, "{}", String::from_utf8_lossy(&err));
    let rows = std::fs::read_to_string(&csv).unwrap();
    assert!(rows.lines().count() > last.nodes, "one row per node");

    // MCP.
    let mut server = simplesim_mcp::Server::new();
    let mut call = |name: &str, args: Value| -> Value {
        let line = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
            "params": {"name": name, "arguments": args}});
        let reply: Value =
            serde_json::from_str(&server.handle_line(&line.to_string()).unwrap()).unwrap();
        let text = reply["result"]["content"][0]["text"].as_str().unwrap();
        assert_eq!(reply["result"]["isError"], json!(false), "{text}");
        serde_json::from_str(text).unwrap()
    };
    call("project_open", json!({"path": path}));
    call("run_study", json!({}));
    let reply = call("results_summary", json!({}));
    let shown = &reply["data"]["adaptive"];
    assert_eq!(shown["passes"].as_array().unwrap().len(), 2);
    assert_eq!(shown["passes"][1]["nodes"], json!(last.nodes));
    assert_eq!(shown["target_reached"], json!(a.reached_target()));
    assert_eq!(
        shown["maximum_stress_is_reliable"],
        json!(!a.maximum_is_unreliable())
    );
    assert!(reply["message"].as_str().unwrap().contains("Stopped") || a.reached_target());
}

#[test]
fn the_design_study_switch_turns_adaptive_meshing_off_for_its_runs() {
    if !gmsh_ready() {
        return;
    }
    let (mut session, study, id) = adaptive_bracket();
    let control = RunControl::new();
    let on = run_table(session.project(), id, &control).unwrap();
    assert!(!table_text(session.project(), id, &on).contains("Adaptive meshing was off"));
    session
        .apply(Command::SetDesignStudyAdaptive { id, on: false })
        .unwrap();
    let project = session.project();
    let off = run_table(project, id, &control).unwrap();
    let text = table_text(project, id, &off);
    assert!(
        text.contains("Adaptive meshing was off in these runs"),
        "{text}"
    );

    // Each row is exactly one run: adaptive with the switch on, plain with it off.
    for (rows, adaptive) in [(&on, true), (&off, false)] {
        for row in rows {
            assert_eq!(row.state, RowState::Done);
            let mut one = project.clone();
            one.design_study_mut(id).unwrap().adaptive_in_each_run = adaptive;
            let ds = one.design_study(id).unwrap().clone();
            simplesim_core::design::apply(&mut one, &ds, &row.value).unwrap();
            let r =
                simplesim_solver::adaptive::run(&one, study, &simplesim_mesh::GmshMesher, &control)
                    .unwrap();
            assert_eq!(r.adaptive.is_some(), adaptive);
            let (a, b) = (row.max_von_mises.unwrap(), highest(&r));
            assert!((a - b).abs() <= 1e-9 * b, "{a} {b}");
        }
    }
    assert!(on[0].max_von_mises != off[0].max_von_mises);
}

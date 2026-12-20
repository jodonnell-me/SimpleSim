#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The design study runner on the shipped bracket example (issue #306): a rising force
//! gives a rising maximum stress, the command line prints the table and writes the CSV,
//! and a failing value fills one row without stopping the others. Tests that need Gmsh
//! are skipped with a note when it is missing, but fail when `SIMPLESIM_REQUIRE_GMSH=1`.

use simplesim_core::design::{DesignParameter, DesignValues, LoadField, RowState};
use simplesim_core::run::RunControl;
use simplesim_core::{Command, DesignStudyId, Project, Session, file};
use simplesim_mcp::design_run::run_table;
use std::path::{Path, PathBuf};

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

fn bracket() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/bracket.ssim")
}

/// The bracket with a design study on the size of its first load.
fn with_design(values: DesignValues) -> (Project, DesignStudyId) {
    let project = file::open(&bracket()).unwrap();
    let study = project.studies[0].id;
    let load = project
        .load_cell(project.studies[0].load_cell)
        .unwrap()
        .loads[0]
        .id;
    let mut session = Session::new(project);
    let out = session
        .apply(Command::AddDesignStudy {
            name: "Force sweep".into(),
            study,
            parameter: DesignParameter::Load {
                load,
                field: LoadField::Size,
            },
            values,
        })
        .unwrap();
    (session.project().clone(), DesignStudyId(out.created[0]))
}

#[test]
fn a_rising_force_gives_a_rising_maximum_stress() {
    if !gmsh_ready() {
        return;
    }
    let (project, id) = with_design(DesignValues::List {
        values: vec![100.0, 200.0, 400.0],
    });
    let rows = run_table(&project, id, &RunControl::new()).unwrap();
    assert_eq!(rows.len(), 3);
    assert!(rows.iter().all(|r| r.state == RowState::Done), "{rows:?}");
    let stress: Vec<f64> = rows.iter().map(|r| r.max_von_mises.unwrap()).collect();
    assert!(stress[0] < stress[1] && stress[1] < stress[2], "{stress:?}");
    // The solution is linear: twice the force, twice the stress.
    assert!((stress[1] / stress[0] - 2.0).abs() < 1e-6, "{stress:?}");
    let fos: Vec<f64> = rows
        .iter()
        .map(|r| r.min_factor_of_safety.unwrap())
        .collect();
    assert!(fos[0] > fos[1] && fos[1] > fos[2], "{fos:?}");
    // Pass means the smallest factor of safety is at least 1.
    for r in &rows {
        assert_eq!(r.pass, Some(r.min_factor_of_safety.unwrap() >= 1.0));
    }
    // The user's project was not changed.
    assert!(
        project
            .design_study(id)
            .unwrap()
            .table
            .iter()
            .all(|r| r.state == RowState::NotRun)
    );
}

#[test]
fn a_failing_run_is_shown_in_its_row() {
    if !gmsh_ready() {
        return;
    }
    let (mut project, id) = with_design(DesignValues::List {
        values: vec![100.0, 200.0],
    });
    let rows = run_table(&project, id, &RunControl::new()).unwrap();
    assert!(rows.iter().all(|r| r.state == RowState::Done));
    // Take the load out of the study: every run fails with a plain message.
    let study = project.studies[0].clone();
    if let Some(cell) = project.load_cell_mut(study.load_cell) {
        cell.loads.clear();
    }
    let rows = run_table(&project, id, &RunControl::new()).unwrap();
    assert_eq!(rows.len(), 2);
    assert!(
        rows.iter()
            .all(|r| matches!(&r.state, RowState::Failed { message } if !message.is_empty()))
    );
}

#[test]
fn the_command_line_prints_the_table_and_writes_the_csv() {
    if !gmsh_ready() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let (project, _) = with_design(DesignValues::List {
        values: vec![100.0, 300.0],
    });
    let file_path = dir.path().join("sweep.ssim");
    file::save(&project, &file_path).unwrap();
    let csv = dir.path().join("table.csv");
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_simplesim-cli"))
        .args([
            "design",
            file_path.to_str().unwrap(),
            "Force sweep",
            "--csv",
            csv.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    let stdout = String::from_utf8(output.stdout.clone()).unwrap();
    assert_eq!(
        output.status.code(),
        Some(0),
        "{stdout} {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(stdout.contains("Design study 'Force sweep'"), "{stdout}");
    assert!(stdout.contains("1. 100:"), "{stdout}");
    assert!(stdout.contains("2. 300:"), "{stdout}");
    let text = std::fs::read_to_string(&csv).unwrap();
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 3);
    assert!(lines[0].starts_with("Run,Load '"), "{}", lines[0]);
    assert!(lines[0].contains("Max von Mises (MPa)"));
    assert!(lines[1].starts_with("1,100,"), "{}", lines[1]);
    assert!(lines[2].ends_with(",Done"), "{}", lines[2]);
    // The project file is not changed.
    let after = file::open(&file_path).unwrap();
    assert!(
        after.design_studies[0]
            .table
            .iter()
            .all(|r| r.state == RowState::NotRun)
    );
}

#[test]
fn an_unknown_design_study_is_a_plain_error() {
    let dir = tempfile::tempdir().unwrap();
    let (project, _) = with_design(DesignValues::List { values: vec![1.0] });
    let file_path = dir.path().join("sweep.ssim");
    file::save(&project, &file_path).unwrap();
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_simplesim-cli"))
        .args(["design", file_path.to_str().unwrap(), "No such"])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&output.stderr).contains("no such design study"));
}

#[test]
fn the_mcp_tool_runs_the_design_study_and_records_the_table_as_one_undo_step() {
    if !gmsh_ready() {
        return;
    }
    use serde_json::{Value, json};
    let dir = tempfile::tempdir().unwrap();
    let (project, id) = with_design(DesignValues::List {
        values: vec![100.0, 200.0],
    });
    let path = dir.path().join("sweep.ssim");
    file::save(&project, &path).unwrap();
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
    call("project_open", json!({"path": path.to_str().unwrap()}));
    let reply = call("run_design_study", json!({"design_study": "Force sweep"}));
    let rows = reply["data"]["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0]["state"], "Done");
    assert!(
        rows[0]["max_von_mises_mpa"].as_f64().unwrap()
            < rows[1]["max_von_mises_mpa"].as_f64().unwrap()
    );
    // The table is in the project now, and one undo takes all of it back.
    let saved = dir.path().join("after.ssim");
    call("project_save", json!({"path": saved.to_str().unwrap()}));
    let table = file::open(&saved).unwrap().design_studies[0].table.clone();
    assert!(table.iter().all(|r| r.state == RowState::Done), "{table:?}");
    call("undo", json!({}));
    call("project_save", json!({"path": saved.to_str().unwrap()}));
    let table = file::open(&saved).unwrap().design_studies[0].table.clone();
    assert!(
        table.iter().all(|r| r.state == RowState::NotRun),
        "{table:?}"
    );
    let _ = id;
}

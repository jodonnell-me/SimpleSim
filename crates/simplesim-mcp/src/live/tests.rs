//! Acceptance tests of the live tool set (issue #190).
#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::*;
use crate::base64::tests::decode;
use crate::tools::State;
use simplesim_core::MaterialId;
use simplesim_core::run::{FeMesh, SolveChecks};
use simplesim_core::{
    CellKind, Dimension, DisplayUnits, Face, FaceId, FaceKind, ForceDirection, LoadKind, Material,
    MaterialSource, PartId, Quantity, StepFile, Vec3,
};
use std::sync::Arc;

/// Every tool the live set offers, read and suggest. A new tool must be added here
/// consciously (and checked against the owner's rule: the AI never moves the view).
const ALLOWED: [&str; 68] = [
    "run_fine_model",
    "list_fine_models",
    "fine_results",
    "add_fine_model",
    "update_fine_model",
    "delete_fine_model",
    "list_splits",
    "add_split_line",
    "update_split_line",
    "add_split_point",
    "update_split_point",
    "delete_split",
    "set_adaptive_meshing",
    "set_design_study_adaptive",
    "project_info",
    "app_status",
    "results_summary",
    "sample_points",
    "sample_path",
    "section_forces",
    "hot_spots",
    "result_component",
    "list_questions",
    "read_question",
    "list_suggestions",
    "view_picture",
    "add_fixture",
    "add_load",
    "set_material",
    "update_material",
    "set_material_orientation",
    "set_solver_settings",
    "set_mesh",
    "link_cell",
    "copy_cell",
    "unlink_cell",
    "duplicate_study",
    "apply_command",
    "add_coordinate_system",
    "add_design_study",
    "set_report_settings",
    "set_study_parts",
    "place_part",
    "face_to_face",
    "set_part_material",
    "set_gap_limit",
    "add_joint",
    "update_joint",
    "add_connector",
    "update_connector",
    "run_study",
    "run_design_study",
    "withdraw_suggestion",
    "beam_results",
    "list_joints",
    "make_shell",
    "set_shell",
    "set_part_solid",
    "add_frame",
    "add_beams",
    "move_beam_points",
    "set_beams",
    "delete_beams",
    "add_cross_section",
    "update_cross_section",
    "set_study_frames",
    "set_frame_material",
    "switch_joint",
];

/// Tools the user does themselves, and anything that would move the view.
const DENIED: [&str; 6] = [
    "project_new",
    "project_open",
    "project_save",
    "import_part",
    "undo",
    "redo",
];
const VIEW_WORDS: [&str; 14] = [
    "camera",
    "rotate",
    "zoom",
    "pan",
    "orbit",
    "look_at",
    "set_view",
    "view_set",
    "plot",
    "section_view",
    "set_section",
    "iso",
    "clip",
    "deformed",
];

fn face(id: u32) -> Face {
    Face {
        id: FaceId(id),
        kind: FaceKind::Plane,
        area: 100.0,
        centroid: Vec3::new(id as f64, 0.0, 0.0),
        normal: Some(Vec3::new(0.0, 0.0, 1.0)),
        axis: None,
        radius: None,
        fingerprint: format!("plane-{id}"),
    }
}

fn steel() -> Material {
    Material {
        orthotropic: None,
        id: MaterialId(0),
        name: "Steel".into(),
        youngs_modulus: 200_000.0,
        poisson_ratio: 0.3,
        density: 7.85e-9,
        yield_strength: Some(250.0),
        ultimate_strength: None,
        compressive_strength: None,
        notes: String::new(),
        source: MaterialSource::User,
    }
}

/// Part 1 (faces 1–3), material Steel (2), studies "A" (3) and "B"; B shares A's
/// material cell.
fn project() -> Project {
    let mut s = Session::new(Project::new("Live test"));
    s.apply(Command::AddPart {
        name: "Bracket".into(),
        step: StepFile::new("bracket.step", b"STEP DATA".to_vec()),
        faces: vec![face(1), face(2), face(3)],
        edges: Vec::new(),
    })
    .unwrap();
    s.apply(Command::AddMaterial { material: steel() }).unwrap();
    for name in ["A", "B"] {
        s.apply(Command::NewStudy {
            name: name.into(),
            dimension: Dimension::Solid3d,
            part: Some(PartId(1)),
            section: None,
        })
        .unwrap();
    }
    let (a, b) = (s.project().studies[0].id, s.project().studies[1].id);
    s.apply(Command::SetStudyMaterial {
        study: a,
        material: Some(MaterialId(2)),
    })
    .unwrap();
    s.apply(Command::LinkCell {
        from_study: a,
        to_study: b,
        cell: CellKind::Material,
    })
    .unwrap();
    s.project().clone()
}

fn study_a(p: &Project) -> StudyId {
    p.studies[0].id
}

/// Sends one request; returns the JSON-RPC message.
fn request(
    session: &mut LiveSession,
    host: &mut dyn LiveHost,
    method: &str,
    params: Value,
) -> Value {
    let line = json!({"jsonrpc": "2.0", "id": 7, "method": method, "params": params}).to_string();
    let mut answer = session.handle_line(host, &line);
    if let Some(LiveReply::Measure(job)) = answer {
        answer = session.finish_measure(host, job.run());
    }
    match answer {
        Some(LiveReply::Now(reply)) => serde_json::from_str(&reply).unwrap(),
        Some(LiveReply::Measure(_)) => panic!("measured twice"),
        Some(LiveReply::WaitPicture { .. }) => panic!("unexpected picture wait"),
        None => panic!("no reply"),
    }
}

/// Calls a tool; returns (isError, the `{ok, message, data}` reply, the whole result).
fn call_tool(
    session: &mut LiveSession,
    host: &mut dyn LiveHost,
    name: &str,
    args: Value,
) -> (bool, Value, Value) {
    let reply = request(
        session,
        host,
        "tools/call",
        json!({"name": name, "arguments": args}),
    );
    let result = reply["result"].clone();
    assert!(result.is_object(), "{reply}");
    let text = result["content"][0]["text"].as_str().unwrap();
    let inner: Value = serde_json::from_str(text).unwrap();
    (result["isError"].as_bool().unwrap(), inner, result)
}

fn connected(host: &mut MemoryHost, name: &str) -> LiveSession {
    let mut session = LiveSession::new();
    let reply = request(
        &mut session,
        host,
        "initialize",
        json!({"protocolVersion": "2025-06-18", "clientInfo": {"name": name, "version": "1"}}),
    );
    assert_eq!(reply["result"]["serverInfo"]["name"], "simplesim");
    session
}

// 1. The tool list: nothing the user does themselves, nothing that moves the view.
#[test]
fn the_live_tools_are_exactly_the_allowed_ones_and_none_moves_the_view() {
    let mut host = MemoryHost::new(project());
    let mut session = connected(&mut host, "claude-code");
    let reply = request(&mut session, &mut host, "tools/list", json!({}));
    let names: Vec<String> = reply["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap().to_string())
        .collect();
    for denied in DENIED {
        assert!(!names.iter().any(|n| n == denied), "{denied} is offered");
    }
    for name in &names {
        assert!(
            ALLOWED.contains(&name.as_str()),
            "{name} is not in the allow list"
        );
        for word in VIEW_WORDS {
            assert!(
                !name.contains(word),
                "{name} looks like a view tool ({word})"
            );
        }
    }
    let mut sorted = names.clone();
    sorted.sort();
    sorted.dedup();
    assert_eq!(sorted.len(), ALLOWED.len(), "every allowed tool once");
    for def in reply["result"]["tools"].as_array().unwrap() {
        let text = def["description"].as_str().unwrap().to_lowercase();
        for phrase in [
            "turns the camera",
            "moves the view",
            "changes the plot",
            "sets the camera",
            "shows the plot",
        ] {
            assert!(!text.contains(phrase), "{}: {text}", def["name"]);
        }
    }
    // A denied tool cannot be called either.
    let reply = request(
        &mut session,
        &mut host,
        "tools/call",
        json!({"name": "undo", "arguments": {}}),
    );
    assert_eq!(reply["error"]["code"], -32602);
    // initialize tells the AI the rules.
    let init = request(&mut session, &mut host, "initialize", json!({}));
    let text = init["result"]["instructions"].as_str().unwrap();
    assert!(text.contains("suggestion"));
    assert!(text.contains("cannot move the view"));
    assert!(text.contains("view_picture"));
    assert!(text.contains("list_questions"));
}

/// The suggest tools and arguments that work on [`project`].
fn suggest_cases(p: &Project) -> Vec<(&'static str, Value)> {
    let custom = json!({"name": "Aluminium test", "youngs_modulus": {"value": 70, "unit": "GPa"},
        "poisson_ratio": 0.33, "density": {"value": 2700, "unit": "kg/m3"}});
    let _ = p;
    vec![
        (
            "add_fixture",
            json!({"study": "A", "faces": [1], "kind": "fixed", "name": "Base"}),
        ),
        (
            "add_load",
            json!({"study": "A", "faces": [2], "kind": "force",
                "force": {"x": 0, "y": 0, "z": -1, "unit": "kN"}}),
        ),
        ("set_material", json!({"study": "A", "custom": custom})),
        ("set_material", json!({"study": "A", "material_id": 2})),
        (
            "update_material",
            json!({"material_id": 2, "material": custom}),
        ),
        (
            "set_material_orientation",
            json!({"study": "A", "source": "part_axes", "direction1": "y"}),
        ),
        (
            "set_solver_settings",
            json!({"study": "A", "free_parts": "soft_springs"}),
        ),
        (
            "set_mesh",
            json!({"study": "A", "quality": "high", "size": {"value": 5, "unit": "mm"}}),
        ),
        ("link_cell", json!({"from": "A", "to": "B", "cell": "mesh"})),
        (
            "copy_cell",
            json!({"from": "A", "to": "B", "cell": "loads"}),
        ),
        ("unlink_cell", json!({"study": "B", "cell": "material"})),
        ("duplicate_study", json!({"study": "A", "name": "A copy"})),
        (
            "apply_command",
            json!({"command": {"command": "set_project_name", "name": "Renamed"}}),
        ),
    ]
}

// 2. Each suggest tool queues exactly the headless tool's commands and changes nothing.
#[test]
fn each_suggest_tool_queues_the_headless_commands_and_changes_nothing() {
    let base = project();
    for (name, args) in suggest_cases(&base) {
        // Headless: the commands it applies.
        let mut state = State::with_project(base.clone());
        crate::tools::call(&mut state, name, &args).unwrap_or_else(|e| panic!("{name}: {e}"));
        let headless: Vec<Command> = state.session().history().cloned().collect();
        assert!(!headless.is_empty(), "{name}");

        // Live: a suggestion with the same commands; nothing changes.
        let mut host = MemoryHost::new(base.clone());
        let mut session = connected(&mut host, "claude-code");
        let mut live_args = args.clone();
        live_args["reason"] = json!("Because the test says so.");
        let (is_error, reply, _) = call_tool(&mut session, &mut host, name, live_args);
        assert!(!is_error, "{name}: {reply}");
        assert_eq!(host.session.project(), &base, "{name} changed the project");
        assert!(!host.session.can_undo(), "{name} added an undo step");
        assert_eq!(host.assistant.pending().len(), 1, "{name}");
        let s = &host.assistant.pending()[0];
        assert_eq!(s.reason, "Because the test says so.");
        assert_eq!(s.client, "claude-code");
        assert_eq!(
            s.change,
            SuggestedChange::Commands(headless.clone()),
            "{name}: live and headless commands differ"
        );
        assert_eq!(reply["data"]["status"], "pending");
        assert_eq!(reply["data"]["id"], "s1");
        let message = reply["message"].as_str().unwrap();
        assert!(
            message.starts_with(&format!("Suggested (s1): {}.", s.summary)),
            "{message}"
        );
        assert!(message.ends_with("Nothing changes until the user clicks Apply."));

        // Apply gives the project the headless tool made, in one undo step.
        let id = s.id;
        host.assistant.apply(id, &mut host.session).unwrap();
        assert_eq!(host.session.project(), state.project(), "{name}");
        assert_eq!(host.session.undo_len(), 1, "{name}");
    }
}

#[test]
fn the_summary_says_what_changes_and_the_ais_own_text_joins_the_reason() {
    let base = project();
    let mut host = MemoryHost::new(base.clone());
    let mut session = connected(&mut host, "x");
    let (_, reply, _) = call_tool(
        &mut session,
        &mut host,
        "set_material",
        json!({"study": "A", "reason": "r", "custom": {"name": "Brass test",
            "youngs_modulus": {"value": 100, "unit": "GPa"}, "poisson_ratio": 0.34,
            "density": {"value": 8500, "unit": "kg/m3"}}}),
    );
    assert_eq!(
        reply["data"]["summary"],
        "Add material 'Brass test': E 100000 MPa; Material of study 'A': Steel → Brass test"
    );
    let (_, reply, _) = call_tool(
        &mut session,
        &mut host,
        "add_fixture",
        json!({"study": "A", "faces": [1], "kind": "fixed", "reason": "r",
            "summary": "Hold the base"}),
    );
    let summary = reply["data"]["summary"].as_str().unwrap().to_string();
    assert!(
        summary.starts_with("Add fixture '") && summary.ends_with(": fixed, on 1 face"),
        "{summary}"
    );
    let pending = host.assistant.pending();
    assert_eq!(pending[1].reason, "Hold the base — r");
}

// 3. No reason: an error, nothing queued.
#[test]
fn a_suggestion_without_a_reason_is_an_error_and_queues_nothing() {
    let mut host = MemoryHost::new(project());
    let mut session = connected(&mut host, "x");
    for reason in [None, Some(json!("   ")), Some(json!(5))] {
        let mut args = json!({"study": "A", "faces": [1], "kind": "fixed"});
        if let Some(r) = reason {
            args["reason"] = r;
        }
        let (is_error, reply, _) = call_tool(&mut session, &mut host, "add_fixture", args);
        assert!(is_error);
        assert_eq!(reply["ok"], false);
        assert!(reply["message"].as_str().unwrap().contains("reason"));
    }
    let (is_error, _, _) = call_tool(&mut session, &mut host, "run_study", json!({"study": "A"}));
    assert!(is_error);
    assert!(host.assistant.pending().is_empty());
    assert_eq!(host.assistant.generation(), 0);
}

#[test]
fn a_change_that_does_not_apply_is_refused_with_the_command_message() {
    let mut host = MemoryHost::new(project());
    let mut session = connected(&mut host, "x");
    let (is_error, reply, _) = call_tool(
        &mut session,
        &mut host,
        "link_cell",
        json!({"from": "A", "to": "A", "cell": "mesh", "reason": "r"}),
    );
    assert!(is_error, "{reply}");
    assert!(host.assistant.pending().is_empty());
}

// 4. Units at the edge.
#[test]
fn units_are_converted_at_the_edge_and_read_replies_carry_units() {
    let base = project();
    let mut host = MemoryHost::new(base.clone());
    let mut session = connected(&mut host, "x");
    let (is_error, _, _) = call_tool(
        &mut session,
        &mut host,
        "add_load",
        json!({"study": "A", "faces": [2], "kind": "force", "reason": "r",
            "force": {"x": 0, "y": 0, "z": -1, "unit": "kN"}}),
    );
    assert!(!is_error);
    let SuggestedChange::Commands(commands) = &host.assistant.pending()[0].change else {
        panic!("not commands");
    };
    let Command::AddLoad {
        kind:
            LoadKind::Force {
                direction: ForceDirection::Vector { force, .. },
                ..
            },
        ..
    } = &commands[0]
    else {
        panic!("not a force: {commands:?}");
    };
    assert_eq!((force.x, force.y, force.z), (0.0, 0.0, -1000.0));

    // A number without a unit is refused.
    let (is_error, reply, _) = call_tool(
        &mut session,
        &mut host,
        "add_load",
        json!({"study": "A", "faces": [2], "kind": "force", "reason": "r",
            "force": {"x": 0, "y": 0, "z": -1}}),
    );
    assert!(is_error);
    assert!(
        reply["message"].as_str().unwrap().contains("unit"),
        "{reply}"
    );
    assert_eq!(host.assistant.pending().len(), 1);

    // Read replies carry the project's display units.
    for units in [DisplayUnits::MmNMpa, DisplayUnits::Ips] {
        host.session
            .apply(Command::SetDisplayUnits { units })
            .unwrap();
        let (_, reply, _) = call_tool(&mut session, &mut host, "project_info", json!({}));
        let area = &reply["data"]["parts"][0]["faces"][0]["area"];
        assert_eq!(area["unit"], units.unit_label(Quantity::Area));
        assert_eq!(
            area["value"].as_f64().unwrap(),
            units.to_display(Quantity::Area, 100.0)
        );
    }
    assert_ne!(
        DisplayUnits::MmNMpa.unit_label(Quantity::Area),
        DisplayUnits::Ips.unit_label(Quantity::Area)
    );
}

// 5. A run is a suggestion.
#[test]
fn run_study_queues_a_run_suggestion_and_runs_nothing() {
    let base = project();
    let mut host = MemoryHost::new(base.clone());
    let mut session = connected(&mut host, "x");
    let (is_error, reply, _) = call_tool(
        &mut session,
        &mut host,
        "run_study",
        json!({"study": "A", "reason": "See the stress."}),
    );
    assert!(!is_error, "{reply}");
    assert_eq!(reply["data"]["summary"], "Run study 'A'");
    // With a known last run time the summary says how long it takes.
    host.run_times
        .insert(study_a(&base), std::time::Duration::from_millis(3600));
    let (_, reply, _) = call_tool(
        &mut session,
        &mut host,
        "run_study",
        json!({"study": "A", "reason": "Again."}),
    );
    assert_eq!(reply["data"]["summary"], "Run study 'A' (about 4 s)");
    assert_eq!(
        host.assistant.pending()[0].change,
        SuggestedChange::Run {
            study: study_a(&base)
        }
    );
    assert_eq!(host.session.project(), &base);
    assert!(host.results.is_empty(), "nothing ran");
}

// 5b. A design study run is a suggestion too.
#[test]
fn run_design_study_queues_a_suggestion_and_runs_nothing() {
    let mut base = project();
    let study = study_a(&base);
    let mut s = Session::new(base.clone());
    s.apply(Command::AddDesignStudy {
        name: "Sweep".into(),
        study,
        parameter: simplesim_core::design::DesignParameter::MeshSize,
        values: simplesim_core::design::DesignValues::List {
            values: vec![4.0, 2.0],
        },
    })
    .unwrap();
    base = s.project().clone();
    let design = base.design_studies[0].id;
    let mut host = MemoryHost::new(base.clone());
    let mut session = connected(&mut host, "x");
    let (is_error, reply, _) = call_tool(
        &mut session,
        &mut host,
        "run_design_study",
        json!({"design_study": "Sweep", "reason": "Compare mesh sizes."}),
    );
    assert!(!is_error, "{reply}");
    assert_eq!(
        reply["data"]["summary"],
        "Run design study 'Sweep' (2 runs)"
    );
    assert_eq!(
        host.assistant.pending()[0].change,
        SuggestedChange::RunDesign { design }
    );
    assert_eq!(host.session.project(), &base);
    assert!(host.results.is_empty(), "nothing ran");
    // Applying asks the app to start it; nothing changes in the project.
    let id = host.assistant.pending()[0].id;
    let applied = host.assistant.apply(id, &mut host.session).unwrap();
    assert_eq!(
        applied,
        simplesim_core::Applied::DesignRunRequested { design }
    );
}

// 6. Questions.
#[test]
fn read_question_marks_it_read() {
    let mut host = MemoryHost::new(project());
    let q1 = host.assistant.ask(
        "Fixture 'Base'".into(),
        "Fixed support on face 1".into(),
        json!({"fixture": 5}),
    );
    host.assistant
        .ask("Hot spot 1".into(), "312 MPa".into(), Value::Null);
    let mut session = connected(&mut host, "x");
    let (_, reply, _) = call_tool(&mut session, &mut host, "list_questions", json!({}));
    let rows = reply["data"]["questions"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0]["id"], "q1");
    assert_eq!(rows[0]["read"], false);
    assert_eq!(rows[0]["asked"], "just now");

    let (is_error, reply, _) = call_tool(
        &mut session,
        &mut host,
        "read_question",
        json!({"id": "q1"}),
    );
    assert!(!is_error);
    assert_eq!(reply["data"]["data"]["fixture"], 5);
    assert_eq!(reply["data"]["details"], "Fixed support on face 1");
    assert!(host.assistant.question(q1).unwrap().read);

    let (_, reply, _) = call_tool(&mut session, &mut host, "list_questions", json!({}));
    let rows = reply["data"]["questions"].as_array().unwrap();
    assert_eq!(rows[0]["read"], true);
    assert_eq!(rows[1]["read"], false);

    let (is_error, reply, _) = call_tool(
        &mut session,
        &mut host,
        "read_question",
        json!({"id": "q9"}),
    );
    assert!(is_error);
    assert!(reply["message"].as_str().unwrap().contains("q9"));
}

// 7. The AI learns what the user did.
#[test]
fn list_suggestions_shows_applied_and_rejected() {
    let mut host = MemoryHost::new(project());
    let mut session = connected(&mut host, "x");
    for name in ["Base", "Top", "Side"] {
        let (is_error, _, _) = call_tool(
            &mut session,
            &mut host,
            "add_fixture",
            json!({"study": "A", "faces": [1], "kind": "fixed", "name": name, "reason": "r"}),
        );
        assert!(!is_error);
    }
    let ids: Vec<SuggestionId> = host.assistant.pending().iter().map(|s| s.id).collect();
    host.assistant.apply(ids[0], &mut host.session).unwrap();
    assert!(host.assistant.reject(ids[1]));
    let (_, reply, _) = call_tool(&mut session, &mut host, "list_suggestions", json!({}));
    let pending = reply["data"]["pending"].as_array().unwrap();
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0]["id"], "s3");
    assert_eq!(pending[0]["reason"], "r");
    assert_eq!(pending[0]["kind"], "change");
    let log = reply["data"]["log"].as_array().unwrap();
    assert_eq!(log[0]["id"], "s1");
    assert_eq!(log[0]["outcome"], "applied");
    assert_eq!(log[1]["id"], "s2");
    assert_eq!(log[1]["outcome"], "rejected");
}

#[test]
fn only_the_suggesting_program_can_withdraw() {
    let mut host = MemoryHost::new(project());
    let mut code = connected(&mut host, "claude-code");
    let mut desktop = connected(&mut host, "claude-ai");
    call_tool(
        &mut code,
        &mut host,
        "add_fixture",
        json!({"study": "A", "faces": [1], "kind": "fixed", "reason": "r"}),
    );
    assert_eq!(code.client_name(), Some("claude-code"));
    let (is_error, _, _) = call_tool(
        &mut desktop,
        &mut host,
        "withdraw_suggestion",
        json!({"id": "s1"}),
    );
    assert!(is_error);
    assert_eq!(host.assistant.pending().len(), 1);
    let (is_error, reply, _) = call_tool(
        &mut code,
        &mut host,
        "withdraw_suggestion",
        json!({"id": "s1"}),
    );
    assert!(!is_error, "{reply}");
    assert!(host.assistant.pending().is_empty());
    assert_eq!(host.assistant.log()[0].outcome(), "withdrawn");
}

// 8. The picture.
#[test]
fn view_picture_returns_the_host_png_as_image_content() {
    let mut host = MemoryHost::new(project());
    let png = host.picture.clone();
    assert!(png.starts_with(&[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]));
    let mut session = connected(&mut host, "x");
    let (is_error, reply, result) = call_tool(&mut session, &mut host, "view_picture", json!({}));
    assert!(!is_error);
    assert_eq!(reply["data"]["bytes"], png.len());
    // Without a description the text is only the fixed sentence.
    assert_eq!(
        reply["message"],
        "A picture of the 3D view as the user sees it now (PNG)."
    );
    host.description = "It shows study A.".into();
    let (_, reply, _) = call_tool(&mut session, &mut host, "view_picture", json!({}));
    assert!(
        reply["message"]
            .as_str()
            .unwrap()
            .ends_with(" It shows study A.")
    );
    let image = &result["content"][1];
    assert_eq!(image["type"], "image");
    assert_eq!(image["mimeType"], "image/png");
    let decoded = decode(image["data"].as_str().unwrap()).unwrap();
    assert_eq!(decoded, png);
    assert!(decoded.starts_with(&[0x89, b'P', b'N', b'G']));

    // A picture that comes later: the transport waits, then builds the same reply.
    host.picture_later = true;
    let line = json!({"jsonrpc": "2.0", "id": "p1", "method": "tools/call",
        "params": {"name": "view_picture"}})
    .to_string();
    let Some(LiveReply::WaitPicture {
        picture,
        id,
        description,
    }) = session.handle_line(&mut host, &line)
    else {
        panic!("expected a wait");
    };
    assert_eq!(id, json!("p1"));
    assert_eq!(description, "It shows study A.");
    let reply: Value = serde_json::from_str(&LiveSession::picture_reply(
        &id,
        picture.recv().unwrap(),
        &description,
    ))
    .unwrap();
    assert_eq!(reply["id"], "p1");
    let text = reply["result"]["content"][0]["text"].as_str().unwrap();
    assert!(text.contains("It shows study A."));
    let data = reply["result"]["content"][1]["data"].as_str().unwrap();
    assert_eq!(decode(data).unwrap(), png);
    // No picture: a tool error with the reason.
    let reply: Value = serde_json::from_str(&LiveSession::picture_reply(
        &id,
        Err("No view yet.".into()),
        "",
    ))
    .unwrap();
    assert_eq!(reply["result"]["isError"], true);
    assert!(
        reply["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("No view yet.")
    );
}

fn line_results(study: StudyId, von_mises: Vec<f64>) -> RunResults {
    let nodes: Vec<[f64; 3]> = (0..von_mises.len())
        .map(|i| [10.0 * i as f64, 0.0, 0.0])
        .collect();
    RunResults {
        error_estimate: None,
        adaptive: None,
        assembly: None,
        thin: None,
        study,
        dimension: Dimension::Solid3d,
        inputs_hash: String::new(),
        mesh: Arc::new(FeMesh {
            nodes: nodes.clone(),
            ..Default::default()
        }),
        displacement: vec![[0.0; 3]; nodes.len()],
        stress: vec![[0.0; 6]; nodes.len()],
        strain: vec![[0.0; 6]; nodes.len()],
        reactions: vec![],
        von_mises,
        yield_strength: Some(250.0),
        ultimate_strength: None,
        compressive_strength: None,
        reaction_total: [0.0; 3],
        applied_total: [0.0; 3],
        checks: SolveChecks::default(),
        mesh_seconds: 0.0,
        solve_seconds: 0.0,
    }
}

#[test]
fn results_are_read_from_the_host_and_a_stale_result_says_so() {
    let base = project();
    let a = study_a(&base);
    let mut host = MemoryHost::new(base);
    let mut session = connected(&mut host, "x");
    let (is_error, reply, _) = call_tool(
        &mut session,
        &mut host,
        "results_summary",
        json!({"study": "A"}),
    );
    assert!(is_error);
    assert!(
        reply["message"]
            .as_str()
            .unwrap()
            .contains("no results yet")
    );

    host.results
        .insert(a, (line_results(a, vec![10.0, 90.0, 30.0]), true));
    let (is_error, reply, _) = call_tool(
        &mut session,
        &mut host,
        "results_summary",
        json!({"study": "A"}),
    );
    assert!(!is_error, "{reply}");
    assert_eq!(reply["data"]["max_von_mises"]["value"], 90.0);
    assert_eq!(reply["data"]["max_von_mises"]["unit"], "MPa");
    let (is_error, reply, _) = call_tool(
        &mut session,
        &mut host,
        "hot_spots",
        json!({"study": "A", "count": 1}),
    );
    assert!(!is_error, "{reply}");
    assert_eq!(reply["data"]["hot_spots"][0]["value"]["value"], 90.0);

    host.results.get_mut(&a).unwrap().1 = false;
    let (is_error, reply, _) = call_tool(
        &mut session,
        &mut host,
        "results_summary",
        json!({"study": "A"}),
    );
    assert!(is_error);
    assert!(reply["message"].as_str().unwrap().contains("out of date"));
    let (_, reply, _) = call_tool(&mut session, &mut host, "project_info", json!({}));
    assert_eq!(reply["data"]["studies"][0]["has_results"], true);
}

#[test]
fn app_status_says_what_is_open() {
    let base = project();
    let mut host = MemoryHost::new(base.clone());
    host.active = Some(study_a(&base));
    host.file = Some("bracket.ssim".into());
    host.assistant.ask("q".into(), "d".into(), Value::Null);
    let mut session = connected(&mut host, "x");
    call_tool(
        &mut session,
        &mut host,
        "run_study",
        json!({"study": "A", "reason": "r"}),
    );
    let (is_error, reply, _) = call_tool(&mut session, &mut host, "app_status", json!({}));
    assert!(!is_error);
    let d = &reply["data"];
    assert_eq!(d["file"], "bracket.ssim");
    assert_eq!(d["active_study"]["name"], "A");
    assert_eq!(d["display_units"], "mm, N, MPa");
    assert_eq!(d["pending_suggestions"], 1);
    assert_eq!(d["questions"], 1);
    assert_eq!(d["unread_questions"], 1);
}

#[test]
fn protocol_errors_and_panics_behave_like_the_headless_server() {
    let mut host = MemoryHost::new(project());
    let mut session = LiveSession::new();
    let Some(LiveReply::Now(reply)) = session.handle_line(&mut host, "not json") else {
        panic!("no reply");
    };
    let reply: Value = serde_json::from_str(&reply).unwrap();
    assert_eq!(reply["error"]["code"], -32700);
    assert!(
        session
            .handle_line(
                &mut host,
                r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#
            )
            .is_none()
    );
    let reply = request(&mut session, &mut host, "nope", json!({}));
    assert_eq!(reply["error"]["code"], -32601);
    let reply = request(&mut session, &mut host, "ping", json!({}));
    assert_eq!(reply["result"], json!({}));
    // Before initialize, suggestions are made by an unnamed program.
    assert_eq!(session.client_name(), None);
    let (is_error, _, _) = call_tool(
        &mut session,
        &mut host,
        "add_fixture",
        json!({"study": "A", "faces": [1], "kind": "fixed", "reason": "r"}),
    );
    assert!(!is_error);
    assert_eq!(host.assistant.pending()[0].client, "unnamed program");
}

#[test]
fn bridge_helpers_follow_the_protocol_rules() {
    assert!(expects_reply(r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#));
    assert!(!expects_reply(
        r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#
    ));
    assert!(!expects_reply(r#"{"jsonrpc":"2.0","id":3,"result":{}}"#));
    assert!(expects_reply("junk"));
    assert!(expects_reply("[1,2]"));
    assert!(!expects_reply("   "));
    // The same as what LiveSession does.
    let mut host = MemoryHost::new(project());
    let mut session = LiveSession::new();
    for line in [
        r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#,
        r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
        r#"{"jsonrpc":"2.0","id":3,"result":{}}"#,
        r#"{"jsonrpc":"2.0","id":4}"#,
        "junk",
        "[1,2]",
        "",
    ] {
        assert_eq!(
            session.handle_line(&mut host, line).is_some(),
            expects_reply(line),
            "{line}"
        );
    }
    assert!(is_initialize(
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#
    ));
    assert!(!is_initialize(
        r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#
    ));

    // Offline: the usual answers, and every tool call says to open SimpleSim.
    let init: Value = serde_json::from_str(
        &offline_reply(r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#).unwrap(),
    )
    .unwrap();
    assert_eq!(init["result"]["instructions"], INSTRUCTIONS);
    let list: Value = serde_json::from_str(
        &offline_reply(r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#).unwrap(),
    )
    .unwrap();
    assert_eq!(list["result"]["tools"], json!(definitions()));
    let call: Value = serde_json::from_str(
        &offline_reply(
            r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"app_status"}}"#,
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(call["id"], 3);
    assert_eq!(call["result"]["isError"], true);
    assert!(
        call["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains(NOT_OPEN)
    );
    assert!(offline_reply(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#).is_none());

    let busy: Value = serde_json::from_str(
        &busy_reply(r#"{"jsonrpc":"2.0","id":"a","method":"tools/call"}"#).unwrap(),
    )
    .unwrap();
    assert_eq!(busy["id"], "a");
    assert_eq!(busy["result"]["isError"], true);
    assert!(
        busy["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("busy")
    );
    assert!(busy_reply(r#"{"jsonrpc":"2.0","method":"x"}"#).is_none());
    let junk: Value = serde_json::from_str(&not_text_reply()).unwrap();
    assert_eq!(junk["error"]["code"], -32700);
}

/// A support along a line (issue #227): `add_fixture` with `edges` becomes a suggestion
/// whose command holds the part's CAD edges; lengths keep their units (0.1 in = 2.54 mm)
/// and kinds that need faces are refused before anything is queued.
#[test]
fn add_fixture_with_edges_suggests_a_line_support() {
    let mut base = project();
    let edges = vec![
        simplesim_core::PartEdge {
            id: simplesim_core::PartEdgeId(7),
            kind: simplesim_core::EdgeKind::Line,
            length: 100.0,
            start: Vec3::new(0.0, 0.0, 0.0),
            end: Vec3::new(100.0, 0.0, 0.0),
            midpoint: Vec3::new(50.0, 0.0, 0.0),
            fingerprint: "e7".into(),
            circle: None,
        },
        simplesim_core::PartEdge {
            id: simplesim_core::PartEdgeId(8),
            kind: simplesim_core::EdgeKind::Line,
            length: 20.0,
            start: Vec3::new(0.0, 0.0, 0.0),
            end: Vec3::new(0.0, 20.0, 0.0),
            midpoint: Vec3::new(0.0, 10.0, 0.0),
            fingerprint: "e8".into(),
            circle: None,
        },
    ];
    base.parts[0].edges = Arc::new(edges);
    let mut host = MemoryHost::new(base.clone());
    let mut session = connected(&mut host, "x");
    // project_info lists the edges with their units.
    let (_, info, _) = call_tool(&mut session, &mut host, "project_info", json!({}));
    let listed = &info["data"]["parts"][0]["edges"];
    assert_eq!(listed[0]["id"], 7);
    assert_eq!(listed[0]["kind"], "line");
    assert_eq!(listed[0]["length"]["value"], 100.0);
    assert_eq!(listed[0]["length"]["unit"], "mm");
    assert_eq!(listed[1]["end"]["y"], 20.0);
    let (is_error, reply, _) = call_tool(
        &mut session,
        &mut host,
        "add_fixture",
        json!({"study": "A", "edges": [7, 8], "kind": "displacement",
            "z": {"value": 0.1, "unit": "in"}, "reason": "hold the line"}),
    );
    assert!(!is_error, "{reply}");
    let summary = reply["data"]["summary"].as_str().unwrap();
    assert!(summary.ends_with("on 2 edges"), "{summary}");
    let pending = host.assistant.pending();
    assert_eq!(pending.len(), 1);
    let SuggestedChange::Commands(cmds) = &pending[0].change else {
        panic!("not a command suggestion");
    };
    let Command::AddFixture { target, kind, .. } = &cmds[0] else {
        panic!("{cmds:?}");
    };
    assert_eq!(
        *target,
        simplesim_core::Target::PartEdges {
            part: PartId(1),
            edges: vec![simplesim_core::PartEdgeId(7), simplesim_core::PartEdgeId(8)],
        }
    );
    let simplesim_core::FixtureKind::Displacement { x, y, z, .. } = kind else {
        panic!("{kind:?}");
    };
    assert_eq!((*x, *y), (None, None));
    assert!((z.unwrap() - 2.54).abs() < 1e-12);
    // A roller needs faces; an edge the part does not have is refused; faces and edges
    // together are refused. None of them is queued.
    for (args, words) in [
        (
            json!({"study": "A", "edges": [7], "kind": "roller", "reason": "r"}),
            "needs faces",
        ),
        (
            json!({"study": "A", "edges": [99], "kind": "fixed", "reason": "r"}),
            "edge 99",
        ),
        (
            json!({"study": "A", "edges": [7], "faces": [1], "kind": "fixed", "reason": "r"}),
            "not both",
        ),
    ] {
        let (is_error, reply, _) = call_tool(&mut session, &mut host, "add_fixture", args);
        assert!(is_error, "{reply}");
        let message = reply["message"].as_str().unwrap();
        assert!(message.contains(words), "{message}");
    }
    assert_eq!(host.assistant.pending().len(), 1);
}

/// A split is a suggestion that waits for Apply, and one worked out before another split
/// changed is refused rather than undo that change.
#[test]
fn a_split_waits_for_apply_and_a_stale_one_is_refused() {
    if !simplesim_mesh::is_available() {
        assert!(
            std::env::var("SIMPLESIM_REQUIRE_GMSH").is_err(),
            "Gmsh is required (SIMPLESIM_REQUIRE_GMSH) but could not be loaded"
        );
        eprintln!("SKIPPED: the Gmsh library is not available");
        return;
    }
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/bracket.ssim");
    let project = simplesim_core::file::open(&path).unwrap();
    let face = project.parts[0]
        .faces
        .iter()
        .filter(|f| f.normal.is_some_and(|n| n.z > 0.99))
        .max_by(|a, b| a.area.total_cmp(&b.area))
        .unwrap()
        .clone();
    let mut host = MemoryHost::new(project);
    let mut session = connected(&mut host, "claude-code");
    let c = face.centroid;
    for diameter in [8.0, 12.0] {
        let (failed, inner, _) = call_tool(
            &mut session,
            &mut host,
            "add_split_line",
            json!({"reason": "a pad", "kind": {"type": "circle", "face": face.id.0,
                   "centre": {"x": c.x, "y": c.y, "z": c.z}, "diameter": diameter}}),
        );
        assert!(!failed, "{inner}");
    }
    assert!(host.session.project().parts[0].split_lines.is_empty());
    let ids: Vec<SuggestionId> = host.assistant.pending().iter().map(|s| s.id).collect();
    host.assistant.apply(ids[0], &mut host.session).unwrap();
    let why = host.assistant.apply(ids[1], &mut host.session).unwrap_err();
    assert!(why.contains("split lines changed"), "{why}");
    assert_eq!(host.session.project().parts[0].split_lines.len(), 1);
}

#[test]
fn a_suggestion_says_what_else_it_changes_before_and_after_apply() {
    let mut p = project();
    let mut s = Session::new(p.clone());
    let study = study_a(&p);
    s.apply(Command::AddLoad {
        study,
        name: "Push".into(),
        target: simplesim_core::Target::Faces {
            part: PartId(1),
            faces: vec![FaceId(1), FaceId(2)],
        },
        kind: simplesim_core::LoadKind::Pressure { value: 1.0.into() },
    })
    .unwrap();
    p = s.project().clone();
    let mut host = MemoryHost::new(p);
    let mut session = connected(&mut host, "claude-code");
    let command =
        json!({"command": "set_part_shell", "part": 1, "faces": [{"face": 1, "typed": 2}]});
    let args = json!({"command": command, "reason": "A thin plate"});
    let (bad, body, _) = call_tool(&mut session, &mut host, "apply_command", args);
    assert!(!bad, "{body}");
    let line = "Load 'Push' loses 1 of its 2 faces, which are not in the shell.";
    assert!(body["message"].as_str().unwrap().contains(line), "{body}");
    assert_eq!(body["data"]["notes"], json!([line]));
    let (_, list) = super::list_suggestions(&mut host);
    assert!(list.to_string().contains(line), "{list}");
    let id = host.assistant().pending()[0].id;
    let applied = host.assistant.apply(id, &mut s).unwrap();
    let simplesim_core::Applied::Changed { description } = applied else {
        panic!("{applied:?}");
    };
    assert!(description.contains(line), "{description}");
}

#[test]
/// The open window offers the tools for several parts as suggestions; Apply then
/// applies exactly these commands.
fn the_tools_for_several_parts_are_suggestions() {
    let defs = definitions();
    for name in crate::assembly_tools::CHANGING {
        let def = defs.iter().find(|d| d["name"] == name).unwrap();
        let required = def["inputSchema"]["required"].as_array().unwrap();
        assert!(required.iter().any(|r| r == "reason"), "{name}");
    }
    let mut session = simplesim_core::Session::new(Project::new("p"));
    session
        .apply(Command::NewStudy {
            name: "Study 1".into(),
            dimension: simplesim_core::model::Dimension::Solid3d,
            part: None,
            section: None,
        })
        .unwrap();
    let change = planned(
        session.project(),
        "set_gap_limit",
        &json!({"gap_limit": {"value": 1, "unit": "mm"}}),
    )
    .unwrap();
    let SuggestedChange::Commands(commands) = change else {
        unreachable!("a change of the project");
    };
    assert!(matches!(
        commands.as_slice(),
        [Command::SetGapLimit { gap_limit: Some(g), .. }] if *g == 1.0
    ));
}

#[test]
fn fine_models_are_suggestions_and_their_results_come_from_the_window() {
    let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/bracket.ssim");
    let project = simplesim_core::file::open(&file).unwrap();
    let mut host = MemoryHost::new(project);
    let mut session = connected(&mut host, "claude");
    let v = |x: f64, y: f64, z: f64| json!({"x": x, "y": y, "z": z, "unit": "mm"});
    let before = host.session.project().clone();
    let (error, reply, _) = call_tool(
        &mut session,
        &mut host,
        "add_fine_model",
        json!({"centre": v(5.0, 25.0, 45.0), "size": v(20.0, 30.0, 30.0), "reason": "The root."}),
    );
    assert!(!error, "{reply}");
    assert_eq!(host.session.project(), &before);
    assert_eq!(host.assistant.pending().len(), 1);
    let id = host.assistant.pending()[0].id;
    host.assistant.apply(id, &mut host.session).unwrap();
    let (error, reply, _) = call_tool(&mut session, &mut host, "list_fine_models", json!({}));
    assert!(!error, "{reply}");
    assert_eq!(reply["data"]["fine_models"][0]["results"], "not run");
    let (error, reply, _) = call_tool(&mut session, &mut host, "fine_results", json!({}));
    assert!(error);
    assert!(
        reply["message"]
            .as_str()
            .unwrap()
            .contains("run_fine_model"),
        "{reply}"
    );
    // A run is a suggestion: nothing changes and nothing runs before Apply.
    let project = host.session.project().clone();
    let (error, reply, _) = call_tool(
        &mut session,
        &mut host,
        "run_fine_model",
        json!({"reason": "Look at the root."}),
    );
    assert!(!error, "{reply}");
    assert_eq!(host.session.project(), &project);
    let pending = &host.assistant.pending()[0];
    assert!(pending.is_run(), "{pending:?}");
    assert!(pending.summary.starts_with("Run fine model 'Fine model 1'"));
    let id = pending.id;
    let applied = host.assistant.apply(id, &mut host.session).unwrap();
    assert!(matches!(
        applied,
        simplesim_core::Applied::FineRunRequested { .. }
    ));
    // Faces need results here: the window never meshes for a suggestion.
    let (error, reply, _) = call_tool(
        &mut session,
        &mut host,
        "add_fine_model",
        json!({"around_faces": [4], "reason": "The load."}),
    );
    assert!(error, "{reply}");
}

#[test]
fn shells_and_beams_are_suggested_in_plain_english() {
    let base = project();
    let mut host = MemoryHost::new(base.clone());
    let mut session = connected(&mut host, "x");
    let (bad, reply, _) = call_tool(
        &mut session,
        &mut host,
        "add_cross_section",
        json!({"name": "Bar", "reason": "r",
            "shape": {"type": "rectangle", "height": 20, "width": 10, "unit": "mm"}}),
    );
    assert!(!bad, "{reply}");
    let (bad, reply, _) = call_tool(
        &mut session,
        &mut host,
        "add_frame",
        json!({"name": "Rail", "study": "A", "reason": "r",
            "points": [{"x": 0, "unit": "mm"}, {"x": 500, "unit": "mm"}]}),
    );
    assert!(!bad, "{reply}");
    let said: Vec<&str> = (host.assistant.pending().iter())
        .map(|s| s.summary.as_str())
        .collect();
    assert_eq!(
        said,
        [
            "Add cross-section 'Bar': Rectangle",
            "Add frame 'Rail': 2 points, 1 beam"
        ]
    );
    assert_eq!(host.session.project(), &base);
}

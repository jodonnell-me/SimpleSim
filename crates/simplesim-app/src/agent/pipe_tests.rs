//! The AI connection end to end (issue #191): a real `SimpleSimApp` (no window) with its
//! server on a unique pipe, a pump loop on this thread, and programs talking JSON-RPC over
//! the real pipe from other threads. Linux runs the Unix socket, Windows the named pipe.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::io::{BufRead, BufReader, Write};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use simplesim_core::{
    Command, Dimension, Face, FaceId, FaceKind, ForceDirection, LoadKind, PartId, Project, Session,
    StepFile, Vec3,
};
use simplesim_mcp::pipe::{self, Stream};

use super::server::{PICTURE_NOT_AVAILABLE, UI_TIMEOUT};
use super::status::AgentStatus;
use crate::app::SimpleSimApp;
use crate::document::Document;
use crate::settings::UiSettings;
use crate::testing::WaitForGmsh;

static NEXT: AtomicU32 = AtomicU32::new(0);

fn unique() -> String {
    format!(
        "simplesim-app{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    )
}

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

/// An app with a part (faces 1–3) and studies "Bracket" and "Second", listening on a
/// unique pipe. Returns the pipe name.
fn app() -> (SimpleSimApp, String) {
    let mut s = Session::new(Project::new("Pipe test"));
    s.apply(Command::AddPart {
        name: "Bracket part".into(),
        step: StepFile::new("bracket.step", b"STEP DATA".to_vec()),
        faces: vec![face(1), face(2), face(3)],
    })
    .unwrap();
    for name in ["Bracket", "Second"] {
        s.apply(Command::NewStudy {
            name: name.into(),
            dimension: Dimension::Solid3d,
            part: Some(PartId(1)),
            section: None,
        })
        .unwrap();
    }
    let mut app = SimpleSimApp::with_settings(UiSettings::default());
    app.doc = Document::from_recovered(s.project().clone());
    let name = unique();
    app.start_agent_server_on(&name, None, UI_TIMEOUT);
    assert_eq!(app.agent.status(), AgentStatus::NotConnected);
    (app, name)
}

/// A program on the other end of the pipe.
struct Client {
    reader: BufReader<Stream>,
    writer: Stream,
    next_id: i64,
}

impl Client {
    fn connect(name: &str) -> Self {
        let writer = pipe::connect(name).unwrap();
        let reader = BufReader::new(writer.try_clone().unwrap());
        Self {
            reader,
            writer,
            next_id: 0,
        }
    }

    fn send_line(&mut self, line: &str) {
        writeln!(self.writer, "{line}").unwrap();
        self.writer.flush().unwrap();
    }

    fn read(&mut self) -> Value {
        let mut line = String::new();
        self.reader.read_line(&mut line).unwrap();
        assert!(!line.is_empty(), "the window closed the connection");
        serde_json::from_str(&line).unwrap()
    }

    fn request(&mut self, method: &str, params: Value) -> Value {
        self.next_id += 1;
        let id = self.next_id;
        self.send_line(
            &json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}).to_string(),
        );
        let reply = self.read();
        assert_eq!(reply["id"], id, "{reply}");
        reply
    }

    fn initialize(&mut self, name: &str) -> Value {
        self.request(
            "initialize",
            json!({"protocolVersion": "2025-06-18", "clientInfo": {"name": name, "version": "1"}}),
        )
    }

    /// Calls a tool; returns (isError, the `{ok, message, data}` reply, the whole result).
    fn tool(&mut self, name: &str, args: Value) -> (bool, Value, Value) {
        let reply = self.request("tools/call", json!({"name": name, "arguments": args}));
        let result = reply["result"].clone();
        let text = result["content"][0]["text"].as_str().unwrap();
        (
            result["isError"].as_bool().unwrap(),
            serde_json::from_str(text).unwrap(),
            result,
        )
    }
}

/// Runs `client` on another thread while this thread pumps the app like the window does.
fn talk<T: Send + 'static>(
    app: &mut SimpleSimApp,
    client: impl FnOnce() -> T + Send + 'static,
) -> T {
    let handle = std::thread::spawn(client);
    let deadline = Instant::now() + Duration::from_secs(30);
    while !handle.is_finished() {
        app.agent_pump(None);
        std::thread::sleep(Duration::from_millis(2));
        assert!(Instant::now() < deadline, "the conversation took too long");
    }
    app.agent_pump(None);
    handle.join().unwrap()
}

/// Pumps the app until `done` holds (disconnects arrive a moment after the program
/// leaves), failing after 10 s.
fn pump_until(app: &mut SimpleSimApp, what: &str, done: impl Fn(&SimpleSimApp) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !done(app) {
        app.agent_pump(None);
        std::thread::sleep(Duration::from_millis(2));
        assert!(Instant::now() < deadline, "timed out waiting: {what}");
    }
}

// 1. initialize and tools/list over the pipe; the program shows in the client list.
#[test]
fn initialize_and_tools_list_over_the_pipe() {
    let (mut app, name) = app();
    let (tools, held) = talk(&mut app, {
        let name = name.clone();
        move || {
            let mut c = Client::connect(&name);
            let init = c.initialize("claude-code");
            assert_eq!(init["result"]["serverInfo"]["name"], "simplesim");
            let list = c.request("tools/list", json!({}));
            (list["result"]["tools"].clone(), c)
        }
    });
    assert_eq!(tools, json!(simplesim_mcp::live::definitions()));
    // Still connected: listed by name.
    assert_eq!(app.agent.clients.len(), 1);
    assert_eq!(app.agent.clients[0].name, "claude-code");
    assert_eq!(
        app.agent.status(),
        AgentStatus::Connected(vec!["claude-code".into()])
    );
    assert_eq!(app.agent.status().text(), "Claude connected");
    drop(held);
    pump_until(&mut app, "the program leaves the list", |a| {
        a.agent.clients.is_empty()
    });
    assert_eq!(app.agent.status().text(), "No AI connected");
}

// 2. A suggestion changes nothing until Apply; Apply is one undo step.
// 6. Units: kN in, N after Apply; read replies carry units.
#[test]
fn a_suggestion_waits_for_apply_and_units_arrive_in_newtons() {
    let (mut app, name) = app();
    let before = app.doc.project().clone();
    let (reply, area) = talk(&mut app, move || {
        let mut c = Client::connect(&name);
        c.initialize("claude-code");
        let (is_error, reply, _) = c.tool(
            "add_load",
            json!({"study": "Bracket", "faces": [2], "kind": "force", "name": "Push",
                "force": {"x": 0, "y": 0, "z": -1, "unit": "kN"}, "reason": "The handle is pushed down."}),
        );
        assert!(!is_error, "{reply}");
        let (_, info, _) = c.tool("project_info", json!({}));
        (reply, info["data"]["parts"][0]["faces"][0]["area"].clone())
    });
    assert_eq!(reply["data"]["id"], "s1");
    assert_eq!(area["unit"], "mm²");
    assert_eq!(app.doc.project(), &before, "nothing changes before Apply");
    assert_eq!(app.doc.session().undo_len(), 0);
    assert_eq!(app.agent.assistant.pending().len(), 1);
    let id = app.agent.assistant.pending()[0].id;
    app.apply_suggestion(id).unwrap();
    assert_eq!(app.doc.session().undo_len(), 1);
    let study = app.doc.project().studies[0].id;
    let load = app
        .doc
        .project()
        .study(study)
        .and_then(|s| app.doc.project().load_cell(s.load_cell))
        .and_then(|c| c.loads.first())
        .cloned()
        .unwrap();
    let LoadKind::Force {
        direction: ForceDirection::Vector { force },
        ..
    } = load.kind
    else {
        panic!("not a force");
    };
    assert_eq!(force.z, -1000.0);
}

// 3. Reject in the app; the program sees it.
#[test]
fn a_rejected_suggestion_shows_as_rejected_to_the_program() {
    let (mut app, name) = app();
    let before = app.doc.project().clone();
    let c = talk(&mut app, {
        let name = name.clone();
        move || {
            let mut c = Client::connect(&name);
            c.initialize("claude-ai");
            let (is_error, _, _) = c.tool(
                "add_fixture",
                json!({"study": "Bracket", "faces": [1], "kind": "fixed", "reason": "Hold it."}),
            );
            assert!(!is_error);
            c
        }
    });
    let id = app.agent.assistant.pending()[0].id;
    assert!(app.reject_suggestion(id));
    assert_eq!(app.doc.project(), &before);
    let log = talk(&mut app, move || {
        let mut c = c;
        let (_, reply, _) = c.tool("list_suggestions", json!({}));
        reply["data"]["log"].clone()
    });
    assert_eq!(log[0]["id"], "s1");
    assert_eq!(log[0]["outcome"], "rejected");
}

// 4. A suggested run starts only after Apply.
#[test]
fn a_run_suggested_over_the_pipe_starts_only_after_apply() {
    let _idle = WaitForGmsh;
    let (mut app, name) = app();
    talk(&mut app, move || {
        let mut c = Client::connect(&name);
        c.initialize("claude-code");
        let (is_error, reply, _) = c.tool(
            "run_study",
            json!({"study": "Second", "reason": "See the stress."}),
        );
        assert!(!is_error, "{reply}");
        assert_eq!(reply["data"]["summary"], "Run study 'Second'");
    });
    assert!(!app.run.is_running(), "no run before Apply");
    let id = app.agent.assistant.pending()[0].id;
    app.apply_suggestion(id).unwrap();
    let second = app.doc.project().studies[1].id;
    assert_eq!(app.run.running_study(), Some(second));
    app.run.cancel();
}

/// Valid arguments for every live tool on the test project.
fn arguments(tool: &str) -> Value {
    let r = "Because.";
    match tool {
        "sample_points" => {
            json!({"study": "Bracket", "points": [{"x": 0, "y": 0, "z": 0, "unit": "mm"}]})
        }
        "sample_path" | "section_forces" => json!({"study": "Bracket",
            "start": {"x": 0, "y": 0, "z": 0, "unit": "mm"}, "end": {"x": 10, "y": 0, "z": 0, "unit": "mm"}}),
        "results_summary" | "hot_spots" => json!({"study": "Bracket"}),
        "read_question" => json!({"id": "q1"}),
        "add_fixture" => json!({"study": "Bracket", "faces": [1], "kind": "fixed", "reason": r}),
        "add_load" => json!({"study": "Bracket", "faces": [2], "kind": "pressure",
            "pressure": {"value": 1, "unit": "MPa"}, "reason": r}),
        "set_material" => json!({"study": "Bracket", "reason": r, "custom": {"name": "Test metal",
            "youngs_modulus": {"value": 70, "unit": "GPa"}, "poisson_ratio": 0.3,
            "density": {"value": 2700, "unit": "kg/m3"}}}),
        "update_material" => json!({"material_id": 999, "reason": r, "material": {"name": "x",
            "density": {"value": 1, "unit": "kg/m3"}, "youngs_modulus": {"value": 1, "unit": "GPa"},
            "poisson_ratio": 0.3}}),
        "set_material_orientation" => {
            json!({"study": "Bracket", "source": "part_axes", "reason": r})
        }
        "set_solver_settings" => {
            json!({"study": "Bracket", "free_parts": "soft_springs", "reason": r})
        }
        "set_mesh" => json!({"study": "Bracket", "quality": "high", "reason": r}),
        "link_cell" | "copy_cell" => {
            json!({"from": "Bracket", "to": "Second", "cell": "loads", "reason": r})
        }
        "unlink_cell" => json!({"study": "Bracket", "cell": "loads", "reason": r}),
        "duplicate_study" => json!({"study": "Bracket", "name": "Copy", "reason": r}),
        "apply_command" => {
            json!({"command": {"command": "set_project_name", "name": "New"}, "reason": r})
        }
        "run_study" => json!({"study": "Bracket", "reason": r}),
        "withdraw_suggestion" => json!({"id": "s1"}),
        _ => json!({}),
    }
}

// 5. No tool moves the view.
#[test]
fn calling_every_tool_leaves_the_view_alone() {
    let (mut app, name) = app();
    app.agent
        .assistant
        .ask("Fixture".into(), "details".into(), Value::Null);
    app.view.camera.half_height = 123.0;
    app.view.show_deformed = true;
    app.view.set_section_on(true);
    let before = app.view.fingerprint();
    let plot_before = app.results.plots().current();
    let project_before = app.doc.project().clone();
    let (mut client, tools) = talk(&mut app, move || {
        let mut c = Client::connect(&name);
        c.initialize("claude-code");
        let list = c.request("tools/list", json!({}));
        let tools: Vec<String> = list["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["name"].as_str().unwrap().to_string())
            .collect();
        (c, tools)
    });
    assert_eq!(tools.len(), simplesim_mcp::live::definitions().len());
    assert!(tools.iter().any(|t| t == "view_picture"));
    for tool in &tools {
        let name = tool.clone();
        client = talk(&mut app, move || {
            client.tool(&name, arguments(&name));
            client
        });
        assert_eq!(app.view.fingerprint(), before, "{tool} moved the view");
        assert_eq!(
            app.results.plots().current(),
            plot_before,
            "{tool} changed the plot"
        );
        assert_eq!(
            app.doc.project(),
            &project_before,
            "{tool} changed the project"
        );
        assert!(!app.run.is_running(), "{tool} started a run");
    }
}

// 7. Several programs, a program that drops mid-call, a junk line.
#[test]
fn two_programs_a_dropped_call_and_junk_do_not_stop_the_window() {
    let (mut app, name) = app();
    let n = name.clone();
    let (a_name, b_name) = talk(&mut app, move || {
        let mut a = Client::connect(&n);
        let mut b = Client::connect(&n);
        a.initialize("program-a");
        b.initialize("program-b");
        let (_, ra, _) = a.tool("app_status", json!({}));
        let (_, rb, _) = b.tool("app_status", json!({}));
        assert_eq!(ra["ok"], true);
        assert_eq!(rb["ok"], true);
        // Junk gets a JSON-RPC error and the session goes on.
        a.send_line("this is not json");
        let junk = a.read();
        assert_eq!(junk["error"]["code"], -32700);
        let ping = a.request("ping", json!({}));
        assert_eq!(ping["result"], json!({}));
        (
            a.initialize("program-a")["result"]["serverInfo"]["name"].clone(),
            {
                b.request("ping", json!({}));
                "b".to_string()
            },
        )
    });
    assert_eq!(a_name, "simplesim");
    assert_eq!(b_name, "b");

    // A program asks and leaves before the answer.
    let n = name.clone();
    talk(&mut app, move || {
        let mut c = Client::connect(&n);
        c.send_line(
            r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"project_info"}}"#,
        );
        drop(c);
    });
    // The next program is still served, quickly.
    let started = Instant::now();
    talk(&mut app, move || {
        let mut c = Client::connect(&name);
        let ping = c.request("ping", json!({}));
        assert_eq!(ping["result"], json!({}));
    });
    assert!(started.elapsed() < Duration::from_secs(5));
    pump_until(&mut app, "every program leaves the list", |a| {
        a.agent.clients.is_empty()
    });
}

#[test]
fn a_window_that_does_not_answer_says_it_is_busy() {
    let mut app = SimpleSimApp::with_settings(UiSettings::default());
    let name = unique();
    app.start_agent_server_on(&name, None, Duration::from_millis(200));
    // Nobody pumps: the connection answers on its own after the wait.
    let mut c = Client::connect(&name);
    let (is_error, reply, _) = c.tool("app_status", json!({}));
    assert!(is_error);
    assert_eq!(reply["message"], simplesim_mcp::live::BUSY);
    // Then the window answers again.
    let ping = talk(&mut app, move || c.request("ping", json!({})));
    assert_eq!(ping["result"], json!({}));
}

#[test]
fn a_picture_is_waited_for_on_the_connection_thread() {
    let (mut app, name) = app();
    let n = name.clone();
    let (is_error, reply) = talk(&mut app, move || {
        let mut c = Client::connect(&n);
        let (is_error, reply, _) = c.tool("view_picture", json!({}));
        (is_error, reply)
    });
    assert!(is_error);
    assert_eq!(reply["message"], PICTURE_NOT_AVAILABLE);

    // With a picture (what the view will hand over), it arrives as image content.
    let png = simplesim_core::export::png_bytes(1, 1, &[1, 2, 3, 255]).unwrap();
    app.agent.test_picture = Some(png.clone());
    let image = talk(&mut app, move || {
        let mut c = Client::connect(&name);
        let (is_error, _, result) = c.tool("view_picture", json!({}));
        assert!(!is_error);
        result["content"][1].clone()
    });
    assert_eq!(image["type"], "image");
    assert_eq!(image["mimeType"], "image/png");
    // Exactly the bytes handed over (the reply the live tools build for this PNG).
    let expected: Value = serde_json::from_str(&simplesim_mcp::live::LiveSession::picture_reply(
        &json!(1),
        Ok(png),
    ))
    .unwrap();
    assert_eq!(image["data"], expected["result"]["content"][1]["data"]);
    assert!(app.agent.picture_requests.is_empty());
}

#[test]
fn a_second_window_says_another_window_is_connected() {
    let (app, name) = app();
    let mut second = SimpleSimApp::with_settings(UiSettings::default());
    second.start_agent_server_on(&name, None, UI_TIMEOUT);
    assert_eq!(second.agent.status(), AgentStatus::OtherWindow);
    assert_eq!(
        second.agent.status().text(),
        "Another SimpleSim window is connected to the AI"
    );
    drop(app);
}

#[test]
fn a_suggestion_over_the_pipe_asks_for_a_frame_at_once() {
    let (mut app, name) = app();
    let ctx = egui::Context::default();
    let handle = std::thread::spawn(move || {
        let mut c = Client::connect(&name);
        let (is_error, _, _) = c.tool(
            "add_fixture",
            json!({"study": "Bracket", "faces": [1], "kind": "fixed", "reason": "Hold it."}),
        );
        assert!(!is_error);
        c
    });
    let deadline = Instant::now() + Duration::from_secs(30);
    let mut asked = false;
    while !handle.is_finished() || app.agent.assistant.pending().is_empty() {
        let before = app.agent.assistant.generation();
        app.agent_pump(Some(&ctx));
        if app.agent.assistant.generation() != before {
            asked = ctx.has_requested_repaint();
        }
        std::thread::sleep(Duration::from_millis(2));
        assert!(Instant::now() < deadline);
    }
    let _client = handle.join().unwrap();
    assert!(
        asked,
        "no repaint was asked for when the suggestion arrived"
    );
    // Shown on the next frame: the toast says so (the Agent tab is not open).
    app.agent_frame(&ctx);
    assert_eq!(
        app.agent.toast.as_ref().unwrap().text,
        "Claude suggests 1 change"
    );
}

#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The MCP tools for fine models, as whole sessions on the bracket example. They need Gmsh
//! and are skipped without it unless `SIMPLESIM_REQUIRE_GMSH=1`.

use serde_json::{Value, json};
use simplesim_mcp::Server;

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

struct Client {
    server: Server,
    next: u64,
}

impl Client {
    fn new() -> Self {
        Self {
            server: Server::new(),
            next: 1,
        }
    }

    /// Sends a request and returns the whole reply message.
    fn request(&mut self, method: &str, params: Value) -> Value {
        let id = self.next;
        self.next += 1;
        let line = json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params});
        let reply = self.server.handle_line(&line.to_string()).unwrap();
        let reply: Value = serde_json::from_str(&reply).unwrap();
        assert_eq!(reply["jsonrpc"], "2.0");
        assert_eq!(reply["id"], id);
        reply
    }

    /// Calls a tool; returns (is_error, `{ok, message, data}`).
    fn tool(&mut self, name: &str, args: Value) -> (bool, Value) {
        let reply = self.request("tools/call", json!({"name": name, "arguments": args}));
        let result = &reply["result"];
        assert!(result.is_object(), "no result: {reply}");
        let text = result["content"][0]["text"].as_str().unwrap();
        let body: Value = serde_json::from_str(text).unwrap();
        let is_error = result["isError"].as_bool().unwrap();
        assert_eq!(body["ok"].as_bool().unwrap(), !is_error);
        (is_error, body)
    }

    /// Calls a tool that must work; returns its data.
    fn ok(&mut self, name: &str, args: Value) -> Value {
        let (is_error, body) = self.tool(name, args);
        assert!(!is_error, "{name} failed: {body}");
        body["data"].clone()
    }

    /// Calls a tool that must fail; returns its message.
    fn fails(&mut self, name: &str, args: Value) -> String {
        let (is_error, body) = self.tool(name, args);
        assert!(is_error, "{name} should have failed: {body}");
        assert!(body["data"].is_null());
        body["message"].as_str().unwrap().to_string()
    }
}

fn initialized() -> Client {
    let mut c = Client::new();
    let reply = c.request(
        "initialize",
        json!({"protocolVersion": "2025-06-18", "capabilities": {},
               "clientInfo": {"name": "test", "version": "1"}}),
    );
    assert_eq!(reply["result"]["serverInfo"]["name"], "simplesim");
    assert!(reply["result"]["capabilities"]["tools"].is_object());
    let note = json!({"jsonrpc": "2.0", "method": "notifications/initialized"});
    assert!(c.server.handle_line(&note.to_string()).is_none());
    c
}

fn example(name: &str) -> String {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples")
        .join(name);
    path.to_str().unwrap().to_string()
}

/// The bracket with a coarser mesh, so the runs are quick.
fn bracket() -> Client {
    let mut c = initialized();
    c.ok("project_open", json!({"path": example("bracket.ssim")}));
    c.ok("set_mesh", json!({"size": {"value": 6, "unit": "mm"}}));
    c
}

fn mm(x: f64, y: f64, z: f64) -> Value {
    json!({"x": x, "y": y, "z": z, "unit": "mm"})
}

/// A box at the root of the upright, away from the load and the fixture.
fn add_box(c: &mut Client) -> Value {
    c.ok(
        "add_fine_model",
        json!({"centre": mm(5.0, 25.0, 45.0), "size": mm(20.0, 30.0, 30.0)}),
    )
}

fn passed(run: &Value) -> bool {
    run["cut_check"]["passed"].as_bool().unwrap()
}

#[test]
fn a_fine_model_from_adding_it_to_reading_its_results() {
    if !gmsh() {
        return;
    }
    let mut c = bracket();
    let (_, listed) = c.tool("list_fine_models", json!({}));
    assert!(
        listed["message"]
            .as_str()
            .unwrap()
            .contains("no fine models")
    );
    let added = add_box(&mut c);
    let id = added["created"][0].as_u64().unwrap();
    let listed = c.ok("list_fine_models", json!({}));
    assert_eq!(listed["fine_models"][0]["name"], "Fine model 1");
    assert_eq!(listed["fine_models"][0]["results"], "not run");
    let info = c.ok("project_info", json!({}));
    assert_eq!(info["studies"][0]["fine_models"][0]["id"], id);
    let none = c.fails("fine_results", json!({"fine_model": id}));
    assert!(none.contains("no results yet"), "{none}");

    let (is_error, reply) = c.tool("run_fine_model", json!({"fine_model": "Fine model 1"}));
    assert!(!is_error, "{reply}");
    let text = reply["message"].as_str().unwrap();
    for part in [
        "had no results yet, so it was run first",
        "Highest von Mises stress",
        "Lowest factor of safety",
        "Largest displacement",
        "Cut check:",
        "limit 5 %",
        "locked",
        "Force through the cut",
        "Reaction total",
        "Fixture 'Fixed base' is outside the area",
    ] {
        assert!(text.contains(part), "missing '{part}' in:\n{text}");
    }
    assert!(!text.to_lowercase().contains("submodel"), "{text}");
    // Every note once.
    for line in text.lines().filter(|l| l.starts_with("Note: ")) {
        assert_eq!(text.matches(&line[6..]).count(), 1, "{line}");
    }
    let run = &reply["data"];
    assert_eq!(run["full_run"], "own");
    assert_eq!(run["cut_check"]["is_a_proof"], false);
    assert!(run["cut_check"]["difference_percent"].as_f64().unwrap() >= 0.0);
    assert_eq!(
        run["table"]["highest_stress"]["fine_model"]["value"]["unit"],
        "MPa"
    );
    // The full study's run became the study's results.
    c.ok("results_summary", json!({}));
    // The report again, also through results_summary, and by another criterion.
    let again = c.ok(
        "fine_results",
        json!({"fine_model": id, "criterion": "tresca"}),
    );
    assert_eq!(again["table"]["criterion"], "tresca");
    c.ok("results_summary", json!({"fine_model": id}));

    // Probes, hot spots and plots read the fine model and say so.
    let at = json!([mm(2.0, 25.0, 45.0)]);
    let (is_error, fine) = c.tool("sample_points", json!({"points": at, "fine_model": id}));
    assert!(!is_error, "{fine}");
    assert!(
        fine["message"]
            .as_str()
            .unwrap()
            .starts_with("Read from fine model 'Fine model 1'")
    );
    assert_eq!(fine["data"]["read_from"]["fine_model"]["id"], id);
    let full = c.ok("sample_points", json!({"points": at}));
    assert_eq!(full["read_from"], "full study");
    let spots = c.ok("hot_spots", json!({"fine_model": id}));
    for spot in spots["hot_spots"].as_array().unwrap() {
        assert!(
            spot["point"]["z"].as_f64().unwrap() >= 30.0 - 1e-6,
            "{spot}"
        );
    }
    c.ok(
        "result_component",
        json!({"component": "x", "fine_model": id}),
    );
    c.ok(
        "sample_path",
        json!({"start": mm(0.0, 25.0, 45.0), "end": mm(10.0, 25.0, 45.0), "fine_model": id}),
    );
    c.ok(
        "section_forces",
        json!({"start": mm(5.0, 25.0, 35.0), "end": mm(5.0, 25.0, 55.0), "fine_model": id}),
    );

    // A name is no input: the results stay. Undo gives the old name back.
    c.ok(
        "update_fine_model",
        json!({"fine_model": id, "name": "Root"}),
    );
    c.ok("fine_results", json!({"fine_model": "Root"}));
    c.ok("undo", json!({}));
    let listed = c.ok("list_fine_models", json!({}));
    assert_eq!(listed["fine_models"][0]["name"], "Fine model 1");

    // Delete is one undo step.
    c.ok("delete_fine_model", json!({"fine_model": id}));
    let listed = c.ok("list_fine_models", json!({}));
    assert_eq!(listed["fine_models"], json!([]));
    c.ok("undo", json!({}));
    let listed = c.ok("list_fine_models", json!({}));
    assert_eq!(listed["fine_models"][0]["results"], "results up to date");

    // A changed box, then a changed full study: out of date, never shown as current.
    c.ok(
        "update_fine_model",
        json!({"fine_model": id, "size": mm(22.0, 30.0, 30.0)}),
    );
    let old = c.fails("fine_results", json!({"fine_model": id}));
    assert!(old.contains("out of date"), "{old}");
    let old = c.fails("sample_points", json!({"points": at, "fine_model": id}));
    assert!(old.contains("out of date"), "{old}");
    let listed = c.ok("list_fine_models", json!({}));
    assert!(
        listed["fine_models"][0]["results"]
            .as_str()
            .unwrap()
            .contains("OUT OF DATE")
    );
    c.ok("undo", json!({}));
    c.ok("fine_results", json!({"fine_model": id}));
    c.ok("set_mesh", json!({"size": {"value": 5, "unit": "mm"}}));
    let old = c.fails("fine_results", json!({"fine_model": id}));
    assert!(old.contains("out of date"), "{old}");
    let (_, reply) = c.tool("run_fine_model", json!({"fine_model": id}));
    let text = reply["message"].as_str().unwrap();
    assert!(
        text.contains("were out of date, so the study was run again first"),
        "{text}"
    );
}

#[test]
fn a_draft_full_study_is_run_at_high_quality_and_keeps_its_own_results() {
    if !gmsh() {
        return;
    }
    let mut c = bracket();
    c.ok("set_mesh", json!({"quality": "draft"}));
    add_box(&mut c);
    c.ok("run_study", json!({}));
    let draft = c.ok("results_summary", json!({}));
    assert_eq!(draft["mesh"]["element"], "Tet4");
    let (is_error, reply) = c.tool("run_fine_model", json!({}));
    assert!(!is_error, "{reply}");
    let text = reply["message"].as_str().unwrap();
    assert!(
        text.contains("is set to draft quality. It was run at high quality first"),
        "{text}"
    );
    assert_eq!(reply["data"]["full_run"], "high_quality");
    // Settings and the study's own results are unchanged.
    let after = c.ok("results_summary", json!({}));
    assert_eq!(after["mesh"], draft["mesh"]);
    assert_eq!(after["max_von_mises"], draft["max_von_mises"]);
    let info = c.ok("project_info", json!({}));
    assert_eq!(info["studies"][0]["mesh"]["quality"], "draft");
    // The kept run serves the next fine run.
    let again = c.ok("run_fine_model", json!({}));
    assert!(again["full_study_ran_first"].is_null(), "{again}");
    assert_eq!(again["full_run"], "high_quality");
    // Set to high quality: the fine results are of the old study.
    c.ok("set_mesh", json!({"quality": "high"}));
    let old = c.fails("fine_results", json!({}));
    assert!(old.contains("out of date"), "{old}");
    let stale = c.fails("results_summary", json!({}));
    assert!(stale.contains("out of date"), "{stale}");
    // Now the run is the study's own, and becomes its results.
    let own = c.ok("run_fine_model", json!({}));
    assert_eq!(own["full_run"], "own");
    let summary = c.ok("results_summary", json!({}));
    assert_eq!(summary["mesh"]["element"], "Tet10");
}

#[test]
fn a_failed_cut_check_warns_and_the_limit_is_judged_again_without_a_run() {
    if !gmsh() {
        return;
    }
    let mut c = bracket();
    add_box(&mut c);
    c.ok(
        "update_fine_model",
        json!({"fine_model": "Fine model 1", "cut_limit_percent": 0.001}),
    );
    let (is_error, reply) = c.tool("run_fine_model", json!({}));
    assert!(!is_error, "{reply}");
    let text = reply["message"].as_str().unwrap();
    assert!(text.contains("Cut check: FAILED"), "{text}");
    assert!(
        text.contains("WARNING:") && text.contains("Make the area larger"),
        "{text}"
    );
    let run = &reply["data"];
    assert!(!passed(run));
    assert!(run["cut_check"]["warning"].is_string());
    let spots = c.tool("hot_spots", json!({"fine_model": "Fine model 1"})).1;
    assert!(
        spots["message"].as_str().unwrap().contains("limit 0.001 %"),
        "{spots}"
    );
    c.ok(
        "update_fine_model",
        json!({"fine_model": "Fine model 1", "cut_limit_percent": 50}),
    );
    let (_, reply) = c.tool("fine_results", json!({}));
    let text = reply["message"].as_str().unwrap();
    assert!(
        text.contains("Cut check: passed") && text.contains("not a proof"),
        "{text}"
    );
    assert!(passed(&reply["data"]));
}

#[test]
fn a_box_can_be_suggested_round_faces_or_a_hot_spot() {
    if !gmsh() {
        return;
    }
    let mut c = bracket();
    let faces = c.ok(
        "add_fine_model",
        json!({"around_faces": [4], "name": "At the load"}),
    );
    assert!(
        faces["notes"][0].as_str().unwrap().contains("faces"),
        "{faces}"
    );
    let none = c.fails("add_fine_model", json!({"around_hot_spot": 1}));
    assert!(none.contains("Run the study first"), "{none}");
    c.ok("run_study", json!({}));
    let spot = c.ok("add_fine_model", json!({"around_hot_spot": 1}));
    assert!(
        spot["notes"][0].as_str().unwrap().contains("hot spot 1"),
        "{spot}"
    );
    let listed = c.ok("list_fine_models", json!({}));
    assert_eq!(listed["fine_models"].as_array().unwrap().len(), 2);
    let wrong = c.fails("add_fine_model", json!({"around_faces": [999]}));
    assert!(wrong.contains("no face 999"), "{wrong}");
}

#[test]
fn refusals_are_plain_english() {
    if !gmsh() {
        return;
    }
    let mut c = bracket();
    for (args, part) in [
        (json!({}), "Say which area"),
        (
            json!({"centre": mm(0.0, 0.0, 0.0)}),
            "both its centre and its size",
        ),
        (json!({"corner1": mm(0.0, 0.0, 0.0)}), "Give both"),
        (json!({"centre": {"x": 1, "unit": "mm"}}), "needs x, y, z"),
        (
            json!({"centre": mm(0.0, 0.0, 0.0), "size": mm(1.0, 1.0, 1.0), "around_faces": [4]}),
            "one way only",
        ),
        (
            json!({"centre": mm(0.0, 0.0, 0.0), "size": mm(1.0, 0.0, 1.0)}),
            "above zero",
        ),
        (
            json!({"centre": mm(0.0, 0.0, 0.0), "size": mm(9.0, 9.0, 9.0), "cut_limit_percent": 90}),
            "at most 50 %",
        ),
    ] {
        let why = c.fails("add_fine_model", args.clone());
        assert!(why.contains(part), "{args}: {why}");
    }
    let why = c.fails("run_fine_model", json!({}));
    assert!(why.contains("no fine model yet"), "{why}");
    let why = c.fails("delete_fine_model", json!({"fine_model": "Nothing"}));
    assert!(why.contains("no fine model 'Nothing'"), "{why}");
    // A box that misses the part: the run says so.
    c.ok(
        "add_fine_model",
        json!({"corner1": mm(900.0, 900.0, 900.0), "corner2": mm(910.0, 910.0, 910.0)}),
    );
    let why = c.fails("run_fine_model", json!({}));
    assert!(why.to_lowercase().contains("box"), "{why}");
    // The full study that ran first is kept.
    c.ok("results_summary", json!({}));
    let size = json!({"centre": mm(0.0, 0.0, 0.0), "size": mm(9.0, 9.0, 9.0)});
    for (file, what) in [
        ("plate-2d.ssim", "is 2D"),
        ("bolted-bracket.ssim", "has several parts"),
    ] {
        c.ok("project_open", json!({"path": example(file)}));
        let why = c.fails("add_fine_model", size.clone());
        assert!(
            why.contains(what) && why.contains("Fine models only work"),
            "{why}"
        );
        let why = c.fails("add_fine_model", json!({"around_faces": [1]}));
        assert!(why.contains(what), "{why}");
    }
}

#[test]
fn inch_projects_type_and_read_inches() {
    if !gmsh() {
        return;
    }
    let mut c = bracket();
    c.ok(
        "apply_command",
        json!({"command": {"command": "set_display_units", "units": "ips"}}),
    );
    let inch = |x: f64, y: f64, z: f64| json!({"x": x, "y": y, "z": z, "unit": "in"});
    c.ok(
        "add_fine_model",
        json!({"centre": inch(0.2, 1.0, 1.75), "size": inch(0.8, 1.2, 1.2),
            "element_size": {"value": 0.1, "unit": "in"}}),
    );
    let listed = c.ok("list_fine_models", json!({}));
    let row = &listed["fine_models"][0];
    assert_eq!(
        row["size"],
        json!({"x": 0.8, "y": 1.2, "z": 1.2, "unit": "in"})
    );
    assert_eq!(row["element_size"]["unit"], "in");
    let (is_error, reply) = c.tool("run_fine_model", json!({}));
    assert!(!is_error, "{reply}");
    let text = reply["message"].as_str().unwrap();
    assert!(
        text.contains("size (0.8, 1.2, 1.2) in") && text.contains(" psi"),
        "{text}"
    );
    assert!(!text.contains("MPa") && !text.contains(" mm"), "{text}");
    assert_eq!(
        reply["data"]["table"]["largest_displacement"]["fine_model"]["value"]["unit"],
        "in"
    );
    assert_eq!(reply["data"]["cut_force"]["unit"], "lbf");
}

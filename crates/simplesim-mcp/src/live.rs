//! The tools an AI program may call while SimpleSim is open ("live"), independent of how
//! it is connected.
//!
//! The AI reads the project and the latest results freely. Every change it wants is a
//! pending suggestion ([`simplesim_core::Assistant`]): nothing changes until the user clicks
//! Apply. A run is a suggestion too. No tool moves the view (camera, plot, section,
//! deformed shape, iso/clip); the AI can only ask for a picture of it.
//!
//! The suggest tools read their arguments with the same code as the headless tools, so a
//! suggestion holds exactly the commands the headless tool would apply (already in mm, N,
//! MPa: units are converted here, at the edge).
//!
//! The window implements [`LiveHost`]; each connected program gets a [`LiveSession`].

use std::collections::HashMap;
use std::sync::mpsc::Receiver;
use std::time::SystemTime;

pub use crate::tools::FineResultsRef;
use serde_json::{Value, json};
use simplesim_core::Part;
use simplesim_core::run::RunResults;
use simplesim_core::{
    Assistant, Command, FineModelId, Project, QuestionId, Session, StudyId, SuggestedChange,
    SuggestionId, ago_text,
};
use simplesim_mesh::PickedShell;

use crate::VERSION;
use crate::protocol::{self, CallOutcome, Dispatch, Handled};
use crate::thin_tools::{ShellRequest, shell_plan, shell_request};
use crate::tools::{self, MaterialChoice, Reader, ToolResult, present, tool};

/// A picture of the 3D view, now or later.
pub enum PictureReply {
    /// The PNG bytes (or why there is no picture), ready now.
    Ready(Result<Vec<u8>, String>),
    /// The picture is drawn on the window's next frame and arrives on this channel.
    Later(Receiver<Result<Vec<u8>, String>>),
}

/// What the live tools need from the open window. The window owns the project and the
/// assistant; the tools never change the project, the undo history or the view.
pub trait LiveHost {
    /// The open project.
    fn project(&self) -> &Project;
    /// Whether undo and redo have something to do (shown by `project_info`).
    fn can_undo_redo(&self) -> (bool, bool);
    /// The suggestions and questions of the window.
    fn assistant(&mut self) -> &mut Assistant;
    /// The latest results of `study` and whether they are fresh (match the study as it
    /// is now).
    fn results(&self, study: StudyId) -> Option<(&RunResults, bool)>;
    /// The study the user has chosen in the window.
    fn active_study(&self) -> Option<StudyId>;
    /// The project's file name, if it has been saved or opened.
    fn file_name(&self) -> Option<String>;
    /// A PNG picture of the 3D view as the user sees it (read-only).
    fn view_picture(&mut self) -> PictureReply;
    /// Plain-English words for what the picture shows: the study, the plot and its unit,
    /// the deformed shape (on or off, with its scale) and the section (on or off). Empty
    /// when the host does not know.
    fn view_description(&self) -> String {
        String::new()
    }
    /// The last results of the fine model `id`, if the window has them; whether they are
    /// current is checked here.
    fn fine_results(&self, _id: FineModelId) -> Option<FineResultsRef<'_>> {
        None
    }
    /// How long the last run of `study` took, when known (for "Run study 'X' (about 4 s)").
    fn last_run_time(&self, _study: StudyId) -> Option<std::time::Duration> {
        None
    }
}

/// What [`LiveSession::handle_line`] came to.
pub enum LiveReply {
    /// The reply line (without the newline).
    Now(String),
    /// A picture is on its way. Wait for it away from the window's thread, then send
    /// [`LiveSession::picture_reply`] for `id`.
    WaitPicture {
        /// Where the picture arrives.
        picture: Receiver<Result<Vec<u8>, String>>,
        /// The JSON-RPC id of the request.
        id: Value,
        /// What the picture shows, for the reply text.
        description: String,
    },
    /// A shell's thickness is to be measured, which takes time and waits for the CAD reader.
    /// Call [`Measure::run`] away from the window's thread, then hand what it gives to
    /// [`LiveSession::finish_measure`] on the window's thread.
    Measure(Box<Measure>),
}

/// The measuring a `make_shell` suggestion waits for.
#[derive(Debug)]
pub struct Measure {
    line: String,
    request: ShellRequest,
}

impl Measure {
    /// Measures. Waits while a study is being meshed.
    pub fn run(self) -> Measured {
        Measured {
            picked: self.request.measure(),
            part: self.request.part,
            line: self.line,
        }
    }
}

/// What [`Measure::run`] found.
#[derive(Debug)]
pub struct Measured {
    line: String,
    part: Part,
    picked: Result<PickedShell, String>,
}

/// One connected AI program: remembers its name from `initialize`.
#[derive(Debug, Default)]
pub struct LiveSession {
    client: Option<String>,
}

/// Name used for a program that did not say its name.
const UNNAMED: &str = "unnamed program";

/// Suggest tools built from the headless tool of the same name.
const SUGGEST_TOOLS: [&str; 15] = [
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
];

impl LiveSession {
    /// A session for a program that has not said its name yet.
    pub fn new() -> Self {
        Self::default()
    }

    /// The program's name from its `initialize` (`clientInfo.name`), once known.
    pub fn client_name(&self) -> Option<&str> {
        self.client.as_deref()
    }

    /// Handles one line from the program. `None` when no reply is due (a notification or
    /// an empty line). Same JSON-RPC rules, error codes and reply shape `{ok, message,
    /// data}` as the headless server; never panics.
    pub fn handle_line(&mut self, host: &mut dyn LiveHost, line: &str) -> Option<LiveReply> {
        if let Some(request) = to_measure(host.project(), line) {
            return Some(LiveReply::Measure(Box::new(Measure {
                line: line.to_string(),
                request,
            })));
        }
        self.answer(host, line, None)
    }

    /// The reply to the request that waited for `measured`: the suggestion is made now.
    pub fn finish_measure(
        &mut self,
        host: &mut dyn LiveHost,
        measured: Measured,
    ) -> Option<LiveReply> {
        let line = measured.line.clone();
        self.answer(host, &line, Some(measured))
    }

    fn answer(
        &mut self,
        host: &mut dyn LiveHost,
        line: &str,
        measured: Option<Measured>,
    ) -> Option<LiveReply> {
        let mut live = Live {
            session: self,
            host,
            measured,
        };
        Some(match protocol::handle_line(&mut live, line)? {
            Handled::Reply(reply) => LiveReply::Now(reply),
            Handled::WaitPicture {
                id,
                picture,
                description,
            } => LiveReply::WaitPicture {
                picture,
                id,
                description,
            },
        })
    }

    /// The reply line for a picture that arrived after [`LiveReply::WaitPicture`]: an image
    /// content item, or a tool error with the reason.
    pub fn picture_reply(
        id: &Value,
        picture: Result<Vec<u8>, String>,
        description: &str,
    ) -> String {
        protocol::picture_reply(id, picture, description)
    }
}

/// The `initialize` result of the live tools.
pub fn initialize_result(params: &Value) -> Value {
    json!({
        "protocolVersion": protocol::negotiated_version(params),
        "capabilities": {"tools": {"listChanged": false}},
        "serverInfo": {"name": "simplesim", "version": VERSION},
        "instructions": INSTRUCTIONS,
    })
}

/// What the AI is told on `initialize`.
pub const INSTRUCTIONS: &str = "SimpleSim is open on the user's computer. You may read the \
    project and the latest results freely (project_info, app_status, results_summary, \
    sample_points, sample_path, section_forces, hot_spots, result_component, list_fine_models, \
    fine_results). Fine models (a small area with its own fine mesh) you may suggest with \
    add_fine_model and suggest a run of with run_fine_model. Every change you want is a \
    suggestion: give a one-line reason; the user sees it with a preview and clicks Apply or \
    Reject. Nothing changes until Apply, and a run (run_study, run_fine_model) also starts \
    only after Apply. \
    Check list_suggestions to see what the user applied or rejected. You cannot move the \
    view (camera, plot, section, deformed shape, iso/clip); ask for a picture of it with \
    view_picture. The user can send you items with \"Ask AI about this\": read them with \
    list_questions and read_question. Every number carries its unit.";

/// The live tool list for `tools/list`.
pub fn definitions() -> Vec<Value> {
    let headless = tools::definitions();
    let find = |name: &str| {
        headless
            .iter()
            .find(|d| d["name"] == name)
            .cloned()
            .unwrap_or(Value::Null)
    };
    let mut defs = Vec::new();
    for name in [
        "project_info",
        "results_summary",
        "beam_results",
        "list_joints",
    ] {
        defs.push(find(name));
    }
    defs.push(tool(
        "app_status",
        "What is open in SimpleSim: the file, the study the user has chosen, the display units, how many of your suggestions wait for the user and how many questions the user has sent. Changes nothing.",
        json!({}),
        &[],
    ));
    for name in [
        "sample_points",
        "sample_path",
        "section_forces",
        "hot_spots",
        "result_component",
    ] {
        defs.push(find(name));
    }
    defs.push(tool(
        "list_questions",
        "The user's \"Questions for the AI\": items they right-clicked with \"Ask AI about this\" (a work tree item, a result plot, a warning or a hot spot), with whether you have read each. Changes nothing.",
        json!({}),
        &[],
    ));
    defs.push(tool(
        "read_question",
        "Reads one question in full (its details and data) and marks it as read for the user.",
        json!({"id": {"type": "string", "description": "The question id, e.g. \"q1\"."}}),
        &["id"],
    ));
    defs.push(tool(
        "list_suggestions",
        "Your suggestions that wait for the user, and what happened to earlier ones: applied, run_started, rejected, failed (with why), withdrawn or dropped. Changes nothing.",
        json!({}),
        &[],
    ));
    defs.push(tool(
        "view_picture",
        "A PNG picture of the 3D view exactly as the user sees it now. Read-only: it does not turn the camera or change what is shown.",
        json!({}),
        &[],
    ));
    defs.push(find("list_splits"));
    defs.push(find("list_fine_models"));
    defs.push(find("fine_results"));
    for name in crate::fine_tools::CHANGING {
        defs.push(suggest_definition(find(name)));
    }
    for name in SUGGEST_TOOLS
        .iter()
        .chain(&crate::splits_tools::CHANGING)
        .chain(&crate::assembly_tools::CHANGING)
        .chain(&crate::thin_tools::CHANGING)
    {
        defs.push(suggest_definition(find(name)));
    }
    defs.push(tool(
        "run_study",
        "Suggests running a study (meshing and solving it). The run starts only when the user clicks Apply; read its results afterwards with results_summary.",
        suggest_properties(json!({"study": tools::study_schema()})),
        &["reason"],
    ));
    defs.push(tool(
        "run_fine_model",
        "Suggests running a fine model (its full study first when that has no current results; a draft full study is run at high quality for the fine model only). The run starts only when the user clicks Apply; read its report afterwards with fine_results.",
        suggest_properties(json!({"study": tools::study_schema(),
            "fine_model": crate::fine_tools::model_schema()})),
        &["reason"],
    ));
    defs.push(tool(
        "run_design_study",
        "Suggests running a design study (its base study once per value, one after another). The runs start only when the user clicks Apply; the table fills in the Design study window.",
        suggest_properties(json!({"design_study": {"description": "The design study's id or name."}})),
        &["reason", "design_study"],
    ));
    defs.push(tool(
        "withdraw_suggestion",
        "Takes back one of your own suggestions that still waits for the user.",
        json!({"id": {"type": "string", "description": "The suggestion id, e.g. \"s3\"."}}),
        &["id"],
    ));
    defs
}

/// Turns a headless tool definition into its suggest form: same arguments plus `reason`
/// (required) and `summary`.
fn suggest_definition(mut def: Value) -> Value {
    let description = def["description"].as_str().unwrap_or_default().to_string();
    def["description"] = json!(format!(
        "Suggests a change to the user: {description} Nothing changes until the user clicks Apply."
    ));
    let props = def["inputSchema"]["properties"].take();
    def["inputSchema"]["properties"] = suggest_properties(props);
    if let Some(required) = def["inputSchema"]["required"].as_array_mut() {
        required.push(json!("reason"));
    }
    def
}

fn suggest_properties(mut props: Value) -> Value {
    if let Some(obj) = props.as_object_mut() {
        obj.insert(
            "reason".into(),
            json!({"type": "string", "description": "One line for the user: why you suggest this."}),
        );
        obj.insert(
            "summary".into(),
            json!({"type": "string", "description": "Optional one-line summary of your own. The user's summary line is worked out by SimpleSim (what changes, with values and units); yours is shown with the reason."}),
        );
    }
    props
}

/// The measuring that the request in `line` needs first: a `make_shell` whose arguments are
/// right. Anything else, a wrong call too, is answered at once.
fn to_measure(project: &Project, line: &str) -> Option<ShellRequest> {
    let v: Value = serde_json::from_str(line.trim()).ok()?;
    if v["method"] != "tools/call" || v["params"]["name"] != "make_shell" || v.get("id").is_none() {
        return None;
    }
    let args = &v["params"]["arguments"];
    if args["reason"].as_str().is_none_or(|r| r.trim().is_empty()) {
        return None;
    }
    shell_request(project, args).ok()
}

/// The JSON-RPC dispatch of one live call.
struct Live<'a> {
    session: &'a mut LiveSession,
    host: &'a mut dyn LiveHost,
    /// What was measured for this request, away from the window's thread.
    measured: Option<Measured>,
}

impl Dispatch for Live<'_> {
    fn initialize(&mut self, params: &Value) -> Value {
        let name = params
            .pointer("/clientInfo/name")
            .and_then(Value::as_str)
            .map(|n| n.trim().chars().take(64).collect::<String>())
            .filter(|n| !n.is_empty());
        if let Some(name) = name {
            self.session.client = Some(name);
        }
        initialize_result(params)
    }

    fn definitions(&self) -> Vec<Value> {
        definitions()
    }

    fn call(&mut self, name: &str, args: &Value) -> CallOutcome {
        let client = self
            .session
            .client
            .as_deref()
            .unwrap_or(UNNAMED)
            .to_string();
        call(self.host, &client, name, args, self.measured.take())
    }
}

/// [`Reader`] over a live host: the host says whether results are fresh.
struct HostReader<'a>(&'a dyn LiveHost);

impl Reader for HostReader<'_> {
    fn project(&self) -> &Project {
        self.0.project()
    }

    fn fresh_results(&self, study: StudyId) -> Result<&RunResults, String> {
        match self.0.results(study) {
            Some((results, true)) => Ok(results),
            Some((_, false)) => Err(
                "The study changed after its last run, so those results are \
                 out of date. Suggest a run with run_study; it starts when the user clicks Apply."
                    .into(),
            ),
            None => Err(
                "This study has no results yet. Suggest a run with run_study; it \
                 starts when the user clicks Apply."
                    .into(),
            ),
        }
    }

    fn has_results(&self, study: StudyId) -> bool {
        self.0.results(study).is_some()
    }

    fn stored_fine_results(&self, id: FineModelId) -> Option<FineResultsRef<'_>> {
        self.0.fine_results(id)
    }

    fn fresh_fine_results(&self, id: FineModelId) -> Result<FineResultsRef<'_>, String> {
        match self.fine_results(id) {
            Some((r, true)) => Ok(r),
            Some((_, false)) => Err("The fine model or its full study changed after its last \
                 run, so those results are out of date. Suggest a run with run_fine_model; it \
                 starts when the user clicks Apply."
                .into()),
            None => Err(
                "There are no results of this fine model here. Suggest a run with \
                 run_fine_model; it starts when the user clicks Apply."
                    .into(),
            ),
        }
    }

    fn file(&self) -> Option<String> {
        self.0.file_name()
    }

    fn can_undo_redo(&self) -> (bool, bool) {
        self.0.can_undo_redo()
    }
}

fn call(
    host: &mut dyn LiveHost,
    client: &str,
    name: &str,
    args: &Value,
    measured: Option<Measured>,
) -> CallOutcome {
    let done = CallOutcome::Done;
    match name {
        "project_info" => done(Ok(tools::project_info(&HostReader(host)))),
        "results_summary" => done(tools::results_summary(&HostReader(host), args)),
        "sample_points" | "sample_path" | "section_forces" | "hot_spots" | "result_component" => {
            done(
                crate::query::call(&HostReader(host), name, args)
                    .unwrap_or_else(|| Err(format!("Unknown tool '{name}'."))),
            )
        }
        "app_status" => done(Ok(app_status(host))),
        "list_splits" => done(Ok(tools::list_splits(host.project()))),
        "list_joints" => done(crate::thin_tools::list_joints(host.project(), args)),
        "beam_results" => done(crate::thin_report::beam_results(&HostReader(host), args)),
        "list_fine_models" => done(crate::fine_tools::list(&HostReader(host), args)),
        "fine_results" => done(crate::fine_tools::results(&HostReader(host), args)),
        "list_questions" => done(Ok(list_questions(host))),
        "read_question" => done(read_question(host, args)),
        "list_suggestions" => done(Ok(list_suggestions(host))),
        "view_picture" => match host.view_picture() {
            PictureReply::Ready(Ok(png)) => CallOutcome::Image {
                result: protocol::picture_message(png.len(), &host.view_description()),
                png,
            },
            PictureReply::Ready(Err(message)) => done(Err(message)),
            PictureReply::Later(picture) => CallOutcome::WaitPicture {
                picture,
                description: host.view_description(),
            },
        },
        "withdraw_suggestion" => done(withdraw(host, client, args)),
        _ => done(suggest_tool(host, client, name, args, measured)),
    }
}

/// The change a suggest tool asks for, and its default summary.
fn planned(project: &Project, name: &str, args: &Value) -> Result<SuggestedChange, String> {
    let one = |c: Command| SuggestedChange::Commands(vec![c]);
    Ok(match name {
        "add_fixture" => one(tools::fixture_command(project, args)?),
        "add_load" => one(tools::load_command(project, args)?),
        "set_material" => match tools::material_choice(project, args)? {
            MaterialChoice::Existing(c) => one(c),
            MaterialChoice::New { study, material } => {
                // Ids come from `next_id` while commands are applied, so the new material
                // gets this id (Apply refuses the suggestion if it would not).
                let plan = simplesim_core::assembly_edit::material_plan(project, &material);
                let mut commands: Vec<Command> = plan.add.into_iter().collect();
                commands.push(Command::SetStudyMaterial {
                    study,
                    material: Some(plan.id),
                });
                SuggestedChange::Commands(commands)
            }
        },
        "update_material" => one(tools::update_material_command(project, args)?),
        "set_material_orientation" => one(tools::orientation_command(project, args)?),
        "set_solver_settings" => one(tools::solver_settings_command(project, args)?),
        "set_mesh" => one(tools::mesh_command(project, args)?),
        "link_cell" => one(tools::cell_pair_command(project, args, true)?),
        "copy_cell" => one(tools::cell_pair_command(project, args, false)?),
        "unlink_cell" => one(tools::unlink_cell_command(project, args)?),
        "duplicate_study" => one(tools::duplicate_study_command(project, args)?),
        "apply_command" => one(tools::parse_command(args)?),
        "add_coordinate_system" => one(crate::format7::coordinate_system_command(project, args)?),
        "add_design_study" => one(crate::format7::design_study_command(project, args)?),
        "set_report_settings" => one(crate::format7::report_command(project, args)?),
        "run_fine_model" => SuggestedChange::RunFine {
            model: crate::fine_tools::model_arg(project, args)?,
        },
        "run_study" => SuggestedChange::Run {
            study: tools::study_id(project, args)?,
        },
        "run_design_study" => SuggestedChange::RunDesign {
            design: crate::design_run::find_design_study(project, args)?,
        },
        other if crate::assembly_tools::CHANGING.contains(&other) => {
            SuggestedChange::Commands(crate::assembly_tools::commands(project, other, args)?)
        }
        other if crate::splits_tools::CHANGING.contains(&other) => {
            one(crate::splits_tools::command(project, other, args)?)
        }
        other => return Err(format!("Unknown tool '{other}'.")),
    })
}

fn suggest_tool(
    host: &mut dyn LiveHost,
    client: &str,
    name: &str,
    args: &Value,
    measured: Option<Measured>,
) -> ToolResult {
    let reason = match present(args, "reason") {
        Some(Value::String(r)) if !r.trim().is_empty() => r.clone(),
        Some(Value::String(_)) | None => {
            return Err(
                "Give a \"reason\": one line telling the user why. Nothing was suggested.".into(),
            );
        }
        Some(_) => return Err("\"reason\" must be text. Nothing was suggested.".into()),
    };
    let summary = match present(args, "summary") {
        None => None,
        Some(Value::String(s)) => Some(s.clone()),
        Some(_) => return Err("\"summary\" must be text. Nothing was suggested.".into()),
    };
    let project = host.project().clone();
    // What the suggestion itself says, for example how a fine model's box was chosen.
    let mut about = Vec::new();
    let change = if crate::fine_tools::CHANGING.contains(&name) {
        // Never meshes here: that would hold the window up.
        let (command, lines) = crate::fine_tools::command(&HostReader(host), name, args, false)?;
        about = lines;
        SuggestedChange::Commands(vec![command])
    } else if name == "make_shell" {
        // Never measures here: that would hold the window up.
        let request = shell_request(&project, args)?;
        let measured = measured.ok_or(BUSY)?;
        if measured.part != request.part {
            return Err("The part changed while it was measured. Suggest it again.".into());
        }
        let plan = shell_plan(&project, &request, measured.picked?)?;
        about = plan.notes;
        SuggestedChange::Commands(plan.commands)
    } else if crate::thin_tools::CHANGING.contains(&name) {
        let plan = crate::thin_tools::plan(&project, name, args)?;
        about = plan.notes;
        SuggestedChange::Commands(plan.commands)
    } else {
        planned(&project, name, args)?
    };
    let took = match &change {
        SuggestedChange::Run { study } => host.last_run_time(*study),
        SuggestedChange::Commands(_)
        | SuggestedChange::RunFine { .. }
        | SuggestedChange::RunDesign { .. } => None,
    };
    // The summary is worked out by the assistant; the AI's own one joins the reason line.
    let change_copy = change.clone();
    let id = host.assistant().propose_timed(
        &project,
        summary,
        reason,
        change,
        client.to_string(),
        took,
    )?;
    let summary = host
        .assistant()
        .get(id)
        .map(|s| s.summary.clone())
        .unwrap_or_default();
    let notes: Vec<String> = (host.assistant().get(id)).map_or_else(Vec::new, |s| s.notes.clone());
    let lost: Vec<String> = match &change_copy {
        SuggestedChange::Commands(commands) => commands
            .iter()
            .flat_map(|c| crate::splits::needs_picking(&project, c))
            .collect(),
        _ => Vec::new(),
    };
    let said: Vec<&str> = lost.iter().chain(&notes).map(String::as_str).collect();
    let all_notes = [about.clone(), notes.clone()].concat();
    let about_text: String = about.iter().map(|n| format!(" {n}")).collect();
    let after = if said.is_empty() {
        String::new()
    } else {
        format!(" After Apply: {}", said.join(" "))
    };
    Ok((
        format!(
            "Suggested ({id}): {summary}. Nothing changes until the user clicks Apply.{about_text}{after}"
        ),
        json!({"suggestion": id.0, "id": id.to_string(), "summary": summary, "status": "pending", "needs_picking": lost,
            "notes": all_notes}),
    ))
}

fn id_text(args: &Value) -> Result<String, String> {
    match present(args, "id") {
        Some(Value::String(s)) => Ok(s.clone()),
        Some(Value::Number(n)) => Ok(n.to_string()),
        _ => Err("\"id\" is missing.".into()),
    }
}

fn withdraw(host: &mut dyn LiveHost, client: &str, args: &Value) -> ToolResult {
    let id: SuggestionId = id_text(args)?.parse()?;
    host.assistant().withdraw(id, client)?;
    Ok((
        format!("Withdrew suggestion {id}."),
        json!({"suggestion": id.0, "id": id.to_string(), "status": "withdrawn"}),
    ))
}

fn app_status(host: &mut dyn LiveHost) -> (String, Value) {
    let file = host.file_name();
    let units = tools::units_name(host.project().display_units);
    let active = host
        .active_study()
        .and_then(|id| host.project().study(id))
        .map(|s| (s.id.0, s.name.clone()));
    let assistant = host.assistant();
    let pending = assistant.pending().len();
    let questions = assistant.questions().len();
    let unread = assistant.questions().iter().filter(|q| !q.read).count();
    let message = format!(
        "SimpleSim is open with {}{}. {pending} suggestion(s) wait for the user; {questions} question(s) from the user ({unread} not read).",
        file.as_deref()
            .map_or("a project not saved yet".to_string(), |f| format!("'{f}'")),
        active.as_ref().map_or(String::new(), |(_, name)| format!(
            ", study '{name}' chosen"
        )),
    );
    (
        message,
        json!({
            "file": file,
            "active_study": active.map(|(id, name)| json!({"id": id, "name": name})),
            "display_units": units,
            "pending_suggestions": pending,
            "questions": questions,
            "unread_questions": unread,
        }),
    )
}

fn list_questions(host: &mut dyn LiveHost) -> (String, Value) {
    let now = SystemTime::now();
    let assistant = host.assistant();
    let rows: Vec<Value> = assistant
        .questions()
        .iter()
        .map(|q| {
            json!({"id": q.id.to_string(), "title": q.title, "details": q.details,
                "read": q.read, "asked": ago_text(q.asked, now)})
        })
        .collect();
    let unread = assistant.questions().iter().filter(|q| !q.read).count();
    (
        format!(
            "{} question(s) from the user; {unread} not read yet.",
            rows.len()
        ),
        json!({"questions": rows}),
    )
}

fn read_question(host: &mut dyn LiveHost, args: &Value) -> ToolResult {
    let id: QuestionId = id_text(args)?.parse()?;
    let assistant = host.assistant();
    let q = assistant
        .question(id)
        .cloned()
        .ok_or_else(|| format!("There is no question {id}. See list_questions."))?;
    assistant.mark_read(id);
    Ok((
        format!("Question {id}: {}. {}", q.title, q.details),
        json!({"id": id.to_string(), "title": q.title, "details": q.details, "data": q.data,
            "asked": ago_text(q.asked, SystemTime::now()), "read": true}),
    ))
}

fn list_suggestions(host: &mut dyn LiveHost) -> (String, Value) {
    let now = SystemTime::now();
    let assistant = host.assistant();
    let pending: Vec<Value> = assistant
        .pending()
        .iter()
        .map(|s| {
            json!({"id": s.id.to_string(), "summary": s.summary, "reason": s.reason,
                "notes": s.notes,
                "kind": if s.is_run() { "run" } else { "change" },
                "client": s.client, "suggested": ago_text(s.created, now)})
        })
        .collect();
    let log: Vec<Value> = assistant
        .log()
        .iter()
        .map(|e| {
            let why = match &e.kind {
                simplesim_core::LogKind::Failed(w) | simplesim_core::LogKind::Dropped(w) => {
                    json!(w)
                }
                _ => Value::Null,
            };
            json!({"id": e.suggestion.to_string(), "summary": e.summary,
                "outcome": e.outcome(), "why": why, "text": e.text(),
                "kind": if e.run { "run" } else { "change" },
                "when": ago_text(e.at, now)})
        })
        .collect();
    (
        format!(
            "{} suggestion(s) wait for the user; {} earlier one(s) in the log.",
            pending.len(),
            log.len()
        ),
        json!({"pending": pending, "log": log}),
    )
}

/// The reply to a tool call while SimpleSim is not open (the bridge answers it).
pub const NOT_OPEN: &str = "SimpleSim is not open. Open SimpleSim and try again.";

/// The reply when the window did not answer in time.
pub const BUSY: &str = "SimpleSim is busy \u{2014} try again.";

/// True if the server answers `line` (a request with an id, or a message it must refuse);
/// false for notifications, replies from the client and empty lines. Same rules as
/// [`LiveSession::handle_line`].
pub fn expects_reply(line: &str) -> bool {
    let line = line.trim();
    if line.is_empty() {
        return false;
    }
    let Ok(Value::Object(obj)) = serde_json::from_str::<Value>(line) else {
        return true;
    };
    match (obj.get("method"), obj.get("id")) {
        (Some(_), Some(_)) => true,
        (Some(_), None) => false,
        (None, Some(_)) => !(obj.contains_key("result") || obj.contains_key("error")),
        (None, None) => true,
    }
}

/// True if `line` is an `initialize` request.
pub fn is_initialize(line: &str) -> bool {
    serde_json::from_str::<Value>(line.trim())
        .ok()
        .is_some_and(|v| v["method"] == "initialize")
}

/// The answer to `line` while SimpleSim is not open: `initialize`, `ping` and `tools/list`
/// as usual, every tool call an error saying to open SimpleSim.
pub fn offline_reply(line: &str) -> Option<String> {
    match protocol::handle_line(&mut Offline, line)? {
        Handled::Reply(reply) => Some(reply),
        Handled::WaitPicture { id, .. } => {
            Some(protocol::picture_reply(&id, Err(NOT_OPEN.into()), ""))
        }
    }
}

/// A tool error for `line` saying SimpleSim is busy (the window did not answer in time);
/// `None` if `line` needs no reply.
pub fn busy_reply(line: &str) -> Option<String> {
    tool_error_reply(line, BUSY)
}

/// A `tools/call`-style error result with `message` for the request in `line` (its id,
/// or null); `None` if `line` needs no reply.
pub fn tool_error_reply(line: &str, message: &str) -> Option<String> {
    if !expects_reply(line) {
        return None;
    }
    let id = serde_json::from_str::<Value>(line.trim())
        .ok()
        .and_then(|v| v.get("id").cloned())
        .filter(|id| id.is_string() || id.is_number())
        .unwrap_or(Value::Null);
    let result = protocol::tool_result(Err(message.into()));
    Some(json!({"jsonrpc": "2.0", "id": id, "result": result}).to_string())
}

/// True for a request that changes nothing in the window whatever it is (so it may be
/// sent again): `initialize`, `ping`, `tools/list` and notifications. Tool calls are not:
/// a suggestion sent twice would show twice.
pub fn is_safe_to_resend(line: &str) -> bool {
    let Ok(v) = serde_json::from_str::<Value>(line.trim()) else {
        return true;
    };
    !matches!(v.get("method").and_then(Value::as_str), Some(m) if m == "tools/call")
}

/// The reply to a line that is not valid text (UTF-8).
pub fn not_text_reply() -> String {
    protocol::error_reply(
        &Value::Null,
        protocol::PARSE_ERROR,
        "That line is not valid text (UTF-8).",
    )
    .to_string()
}

/// Answers for the bridge while the window is closed.
struct Offline;

impl Dispatch for Offline {
    fn initialize(&mut self, params: &Value) -> Value {
        initialize_result(params)
    }

    fn definitions(&self) -> Vec<Value> {
        definitions()
    }

    fn call(&mut self, _name: &str, _args: &Value) -> CallOutcome {
        CallOutcome::Done(Err(NOT_OPEN.into()))
    }
}

/// A [`LiveHost`] held in memory: a session, an assistant, results and a fixed picture.
/// For tests and tools that do not need a window.
pub struct MemoryHost {
    /// The project and its undo history (Apply goes through it).
    pub session: Session,
    /// The suggestions and questions.
    pub assistant: Assistant,
    /// Results by study, with whether they are fresh.
    pub results: HashMap<StudyId, (RunResults, bool)>,
    /// The chosen study.
    pub active: Option<StudyId>,
    /// The file name.
    pub file: Option<String>,
    /// The PNG `view_picture` returns.
    pub picture: Vec<u8>,
    /// True to hand the picture over later, through a channel.
    pub picture_later: bool,
    /// What `view_description` says.
    pub description: String,
    /// How long the last run of a study took (`last_run_time`).
    pub run_times: HashMap<StudyId, std::time::Duration>,
}

impl MemoryHost {
    /// A host on `project` with no results and a 2 × 2 grey PNG as its picture.
    pub fn new(project: Project) -> Self {
        let picture = simplesim_core::export::png_bytes(2, 2, &[128; 16]).unwrap_or_default();
        Self {
            session: Session::new(project),
            assistant: Assistant::new(),
            results: HashMap::new(),
            run_times: HashMap::new(),
            active: None,
            file: None,
            picture,
            picture_later: false,
            description: String::new(),
        }
    }
}

impl LiveHost for MemoryHost {
    fn project(&self) -> &Project {
        self.session.project()
    }

    fn can_undo_redo(&self) -> (bool, bool) {
        (self.session.can_undo(), self.session.can_redo())
    }

    fn assistant(&mut self) -> &mut Assistant {
        &mut self.assistant
    }

    fn results(&self, study: StudyId) -> Option<(&RunResults, bool)> {
        self.results.get(&study).map(|(r, fresh)| (r, *fresh))
    }

    fn active_study(&self) -> Option<StudyId> {
        self.active
    }

    fn file_name(&self) -> Option<String> {
        self.file.clone()
    }

    fn view_description(&self) -> String {
        self.description.clone()
    }

    fn last_run_time(&self, study: StudyId) -> Option<std::time::Duration> {
        self.run_times.get(&study).copied()
    }

    fn view_picture(&mut self) -> PictureReply {
        if self.picture_later {
            let (tx, rx) = std::sync::mpsc::channel();
            let _ = tx.send(Ok(self.picture.clone()));
            PictureReply::Later(rx)
        } else {
            PictureReply::Ready(Ok(self.picture.clone()))
        }
    }
}

#[cfg(test)]
mod tests;

//! Fine models for the command line and MCP: reading a box (typed, or suggested round faces
//! or a hot spot), building the commands, running, and the MCP tools.

use serde_json::{Value, json};
use simplesim_core::adaptive::StudyMesher as _;
use simplesim_core::fine_model::{self, DEFAULT_CUT_LIMIT, FineBox, FineMesh, FineModel};
use simplesim_core::hot_spots::{Extreme, hot_spots};
use simplesim_core::model::{ElementOrder, MeshSettings, MeshSize};
use simplesim_core::run::{Point, RunControl, RunResults, bounds_of, study_inputs_hash};
use simplesim_core::stress::FosCriterion;
use simplesim_core::{Command, FineModelId, Project, Quantity, StudyId, Vec3};
use simplesim_solver::{FineRequest, FineStudyRun, FullRunKind, run_fine_study};

use crate::fine_report;
use crate::tools::{
    Reader, State, ToolResult, present, study_id, study_schema, tool, vector_schema,
};
use crate::units::{quantity, vector};

/// The tools that change the project.
pub(crate) const CHANGING: [&str; 3] = ["add_fine_model", "update_fine_model", "delete_fine_model"];

/// How the area of a fine model was given (lengths in mm).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct AreaSpec {
    /// Its middle.
    pub centre: Option<Vec3>,
    /// Its lengths along X, Y and Z.
    pub size: Option<Vec3>,
    /// Two opposite corners.
    pub corners: Option<(Vec3, Vec3)>,
    /// Suggest a box round these faces.
    pub faces: Option<Vec<u32>>,
    /// Suggest a box round this hot spot of the full study (1 is the highest).
    pub hot_spot: Option<usize>,
}

impl AreaSpec {
    /// True when nothing about the box was given.
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

/// What else can be set on a fine model; `None` keeps the value (or takes the default).
#[derive(Debug, Clone, Default)]
pub struct Settings {
    /// Its name.
    pub name: Option<String>,
    /// Element quality.
    pub quality: Option<ElementOrder>,
    /// Element size.
    pub element_size: Option<MeshSize>,
    /// Limit of the cut check, as a fraction.
    pub cut_limit: Option<f64>,
}

impl Settings {
    fn mesh(&self, from: FineMesh) -> FineMesh {
        FineMesh {
            element: self.quality.unwrap_or(from.element),
            size: self.element_size.unwrap_or(from.size),
        }
    }
}

/// The command that adds a fine model.
pub fn add_command(study: StudyId, settings: &Settings, area: FineBox) -> Command {
    Command::AddFineModel {
        study,
        name: settings.name.clone().unwrap_or_default(),
        area,
        mesh: settings.mesh(FineMesh::default()),
        cut_limit: settings.cut_limit.unwrap_or(DEFAULT_CUT_LIMIT),
    }
}

/// The command that changes the fine model `id`; `area` `None` keeps its box.
pub fn update_command(
    project: &Project,
    id: FineModelId,
    settings: &Settings,
    area: Option<FineBox>,
) -> Result<Command, String> {
    let (_, f) = project
        .fine_model(id)
        .ok_or_else(|| format!("There is no fine model with id {}.", id.0))?;
    Ok(Command::UpdateFineModel {
        id,
        name: settings.name.clone().unwrap_or_else(|| f.name.clone()),
        area: area.unwrap_or(f.area),
        mesh: settings.mesh(f.mesh),
        cut_limit: settings.cut_limit.unwrap_or(f.cut_limit),
    })
}

/// The box `spec` asks for, with sentences to show; `None` when `spec` gives nothing.
/// `current` is the box being changed. `results` are results of the full study as it is now,
/// if there are any: a hot spot needs them. For faces without them the part is meshed when
/// `may_mesh`.
pub fn area_from(
    project: &Project,
    study: StudyId,
    spec: &AreaSpec,
    current: Option<FineBox>,
    results: Option<&RunResults>,
    may_mesh: bool,
) -> Result<Option<(FineBox, Vec<String>)>, String> {
    if spec.is_empty() {
        return Ok(None);
    }
    let typed = spec.centre.is_some() || spec.size.is_some();
    let ways = [
        typed,
        spec.corners.is_some(),
        spec.faces.is_some(),
        spec.hot_spot.is_some(),
    ];
    if ways.iter().filter(|w| **w).count() > 1 {
        return Err(
            "Give the box in one way only: centre and size, two corners, faces or a hot spot."
                .into(),
        );
    }
    let s = project
        .study(study)
        .ok_or_else(|| format!("There is no study with id {}.", study.0))?;
    if let Some(why) = fine_model::refusal(project, s) {
        return Err(why);
    }
    if let Some((a, b)) = spec.corners {
        let (a, b) = (a.to_array(), b.to_array());
        let low: Point = std::array::from_fn(|k| a[k].min(b[k]));
        let high: Point = std::array::from_fn(|k| a[k].max(b[k]));
        return Ok(Some((FineBox::from_bounds(low, high), Vec::new())));
    }
    if typed {
        let centre = spec.centre.or(current.map(|b| b.centre));
        let size = spec.size.or(current.map(|b| b.size));
        let (Some(centre), Some(size)) = (centre, size) else {
            return Err("A typed box needs both its centre and its size.".into());
        };
        return Ok(Some((FineBox { centre, size }, Vec::new())));
    }
    let part = s
        .part
        .and_then(|id| project.part(id))
        .ok_or_else(|| format!("Study '{}' has no part yet. Choose its part first.", s.name))?;
    let meshed;
    let mesh = match results {
        Some(r) => &*r.mesh,
        None if spec.hot_spot.is_some() => {
            return Err(
                "A box round a hot spot needs current results of the full study. Run the study \
                 first."
                    .into(),
            );
        }
        None if !may_mesh => {
            return Err(
                "A box round faces needs current results of the study here. Run the study first, \
                 or type the box."
                    .into(),
            );
        }
        None => {
            // Only the outline of the faces is needed: a quick draft mesh.
            let settings = MeshSettings {
                element: ElementOrder::Linear,
                ..MeshSettings::default()
            };
            meshed =
                simplesim_mesh::GmshMesher.mesh_part(part, &settings, None, &RunControl::new())?;
            &meshed
        }
    };
    let whole = bounds_of(&mesh.nodes).ok_or("The part has no mesh.")?;
    let u = project.display_units;
    let mut notes = Vec::new();
    let area = if let Some(n) = spec.hot_spot {
        let r = results.ok_or("A box round a hot spot needs results.")?;
        let spots = hot_spots(mesh, &r.von_mises, n.max(1), None, Extreme::Largest)?;
        let spot = n
            .checked_sub(1)
            .and_then(|i| spots.get(i))
            .ok_or_else(|| format!("There is no hot spot {n}; there are {}.", spots.len()))?;
        notes.push(format!(
            "Box suggested round hot spot {n} ({} at ({}, {}, {})).",
            u.value_text(Quantity::Stress, spot.value),
            u.value_text(Quantity::Length, spot.point[0]),
            u.value_text(Quantity::Length, spot.point[1]),
            u.value_text(Quantity::Length, spot.point[2]),
        ));
        fine_model::suggest_box_around_point(spot.point, whole)
    } else {
        let faces = spec.faces.as_deref().unwrap_or_default();
        let mut bounds = Vec::new();
        for id in faces {
            let tris = mesh.face_tris.get(&simplesim_core::FaceId(*id));
            let nodes: Vec<Point> = tris
                .into_iter()
                .flatten()
                .flatten()
                .map(|n| mesh.nodes[*n])
                .collect();
            bounds.push(
                bounds_of(&nodes)
                    .ok_or_else(|| format!("Part '{}' has no face {id}.", part.name))?,
            );
        }
        if bounds.is_empty() {
            return Err("Pick at least one face.".into());
        }
        notes.push("Box suggested round the picked faces.".into());
        fine_model::suggest_box_around_faces(&bounds, whole)
    }
    .ok_or("No box could be suggested there. Type the box instead.")?;
    notes.push(
        "The suggestion is only a start: the cut check after the run judges whether the cut is \
         far enough from the detail."
            .into(),
    );
    if area.covers(whole) {
        notes.push(
            "This box covers the whole part, so it cuts nothing and the fine model cannot run. \
             Make it smaller."
                .into(),
        );
    }
    Ok(Some((area, notes)))
}

/// The fine model named by `key` (its id or its name), within `study` when given.
pub fn find_fine_model(
    project: &Project,
    key: &Value,
    study: Option<StudyId>,
) -> Result<FineModelId, String> {
    let all: Vec<&FineModel> = project
        .studies
        .iter()
        .filter(|s| study.is_none_or(|id| s.id == id))
        .flat_map(|s| &s.fine_models)
        .collect();
    let by_id = |n: u64| all.iter().find(|f| f.id.0 == n).map(|f| f.id);
    let found = match key {
        Value::Number(n) => n.as_u64().and_then(by_id),
        Value::String(name) => {
            let named: Vec<_> = all.iter().filter(|f| &f.name == name).collect();
            match named.as_slice() {
                [one] => Some(one.id),
                [] => name.parse().ok().and_then(by_id),
                _ => {
                    return Err(format!(
                        "More than one fine model is called '{name}'. Use its id, or say which \
                         study."
                    ));
                }
            }
        }
        _ => return Err("\"fine_model\" must be an id or a name.".into()),
    };
    found.ok_or_else(|| {
        let name = key.as_str().map_or_else(|| key.to_string(), str::to_string);
        format!("This project has no fine model '{name}'. See list_fine_models.")
    })
}

/// Runs the fine model `id` with the real mesher and solver (see
/// `simplesim_solver::run_fine_study`). `own` are the study's results, `high` a high-quality
/// run kept for a study set to draft; either may be out of date.
pub fn run(
    project: &Project,
    id: FineModelId,
    own: Option<&RunResults>,
    high: Option<&RunResults>,
    control: &RunControl,
) -> FineStudyRun {
    // A kept high-quality run is for a draft study only: it is never the study's results.
    let draft = project
        .fine_model(id)
        .is_some_and(|(s, _)| fine_model::full_study_is_draft(project, s.id));
    let full: Vec<&RunResults> = own.into_iter().chain(high.filter(|_| draft)).collect();
    let request = FineRequest {
        model: id,
        full: &full,
    };
    run_fine_study(project, &request, &simplesim_mesh::GmshMesher, control)
}

// ---------------------------------------------------------------------------------------
// MCP arguments

fn box_vector(args: &Value, key: &str) -> Result<Option<Vec3>, String> {
    let Some(v) = present(args, key) else {
        return Ok(None);
    };
    if ["x", "y", "z"].iter().any(|k| v.get(*k).is_none()) {
        return Err(format!("\"{key}\" needs x, y, z and a unit."));
    }
    vector(v, Quantity::Length, key).map(Some)
}

fn area_spec(args: &Value) -> Result<AreaSpec, String> {
    let corners = match (box_vector(args, "corner1")?, box_vector(args, "corner2")?) {
        (Some(a), Some(b)) => Some((a, b)),
        (None, None) => None,
        _ => return Err("Give both \"corner1\" and \"corner2\".".into()),
    };
    let faces = match present(args, "around_faces") {
        None => None,
        Some(v) => Some(
            v.as_array()
                .and_then(|list| {
                    list.iter()
                        .map(|n| n.as_u64().and_then(|n| u32::try_from(n).ok()))
                        .collect::<Option<Vec<_>>>()
                })
                .ok_or("\"around_faces\" must be a list of whole face numbers.")?,
        ),
    };
    let hot_spot = match present(args, "around_hot_spot") {
        None => None,
        Some(v) => Some(
            v.as_u64()
                .filter(|n| *n >= 1)
                .ok_or("\"around_hot_spot\" must be a whole number, 1 for the highest.")?
                as usize,
        ),
    };
    Ok(AreaSpec {
        centre: box_vector(args, "centre")?,
        size: box_vector(args, "size")?,
        corners,
        faces,
        hot_spot,
    })
}

fn settings(args: &Value) -> Result<Settings, String> {
    let name = match present(args, "name") {
        None => None,
        Some(Value::String(s)) => Some(s.clone()),
        Some(_) => return Err("\"name\" must be text.".into()),
    };
    let quality = match present(args, "quality").map(|v| v.as_str()) {
        None => None,
        Some(Some("draft")) => Some(ElementOrder::Linear),
        Some(Some("high")) => Some(ElementOrder::Quadratic),
        Some(_) => return Err("\"quality\" must be \"draft\" or \"high\".".into()),
    };
    let element_size = match present(args, "element_size") {
        None => None,
        Some(Value::String(s)) if s == "auto" => Some(MeshSize::Auto),
        Some(v) => Some(MeshSize::Value {
            size: quantity(v, Quantity::Length, "the element size")?,
        }),
    };
    let cut_limit = match present(args, "cut_limit_percent") {
        None => None,
        Some(v) => Some(
            v.as_f64()
                .ok_or("\"cut_limit_percent\" must be a number.")?
                / 100.0,
        ),
    };
    Ok(Settings {
        name,
        quality,
        element_size,
        cut_limit,
    })
}

fn optional_study(project: &Project, args: &Value) -> Result<Option<StudyId>, String> {
    present(args, "study")
        .map(|_| study_id(project, args))
        .transpose()
}

/// The fine model named by `args["fine_model"]`, within `args["study"]` when given. With no
/// name, the only fine model.
pub(crate) fn model_arg(project: &Project, args: &Value) -> Result<FineModelId, String> {
    let study = optional_study(project, args)?;
    if let Some(key) = present(args, "fine_model") {
        return find_fine_model(project, key, study);
    }
    let all: Vec<FineModelId> = project
        .studies
        .iter()
        .filter(|s| study.is_none_or(|id| s.id == id))
        .flat_map(|s| s.fine_models.iter().map(|f| f.id))
        .collect();
    match all.as_slice() {
        [one] => Ok(*one),
        [] => Err("This project has no fine model yet. Add one with add_fine_model.".into()),
        _ => Err("There are several fine models. Say which one with \"fine_model\".".into()),
    }
}

/// Results of the study as it is now, its own or a kept high-quality run.
fn current(state: &dyn Reader, study: StudyId) -> Option<&RunResults> {
    state
        .fresh_high_quality(study)
        .or_else(|| state.fresh_results(study).ok())
}

/// The command and the sentences about a suggested box for one of the [`CHANGING`] tools.
pub(crate) fn command(
    state: &dyn Reader,
    name: &str,
    args: &Value,
    may_mesh: bool,
) -> Result<(Command, Vec<String>), String> {
    let project = state.project();
    match name {
        "add_fine_model" => {
            let study = study_id(project, args)?;
            let s = project.study(study).ok_or("There is no such study.")?;
            if let Some(why) = fine_model::refusal(project, s) {
                return Err(why);
            }
            let results = current(state, study);
            let (area, notes) =
                area_from(project, study, &area_spec(args)?, None, results, may_mesh)?.ok_or(
                    "Say which area: \"centre\" and \"size\", \"corner1\" and \"corner2\", \
                 \"around_faces\" or \"around_hot_spot\".",
                )?;
            Ok((add_command(study, &settings(args)?, area), notes))
        }
        "update_fine_model" => {
            let id = model_arg(project, args)?;
            let (s, f) = project
                .fine_model(id)
                .ok_or("There is no such fine model.")?;
            let results = current(state, s.id);
            let area = area_from(
                project,
                s.id,
                &area_spec(args)?,
                Some(f.area),
                results,
                may_mesh,
            )?;
            let (area, notes) = area.map_or((None, Vec::new()), |(a, n)| (Some(a), n));
            Ok((update_command(project, id, &settings(args)?, area)?, notes))
        }
        "delete_fine_model" => {
            if present(args, "fine_model").is_none() {
                return Err("\"fine_model\" is missing.".into());
            }
            let id = model_arg(project, args)?;
            Ok((Command::Delete { id: id.0 }, Vec::new()))
        }
        other => Err(format!("Unknown tool '{other}'.")),
    }
}

fn status_of(state: &dyn Reader, f: &FineModel) -> String {
    match state.fine_results(f.id) {
        None => "not run".into(),
        Some((_, true)) => "results up to date".into(),
        Some((_, false)) => "results OUT OF DATE, run again".into(),
    }
}

/// The `list_fine_models` reply.
pub(crate) fn list(state: &dyn Reader, args: &Value) -> ToolResult {
    let project = state.project();
    let study = optional_study(project, args)?;
    let lines = fine_report::list_lines(project, study, &|f| Some(status_of(state, f)));
    let rows: Vec<Value> = project
        .studies
        .iter()
        .filter(|s| study.is_none_or(|id| s.id == id))
        .flat_map(|s| {
            s.fine_models.iter().map(|f| {
                let mut row = fine_report::model_data(project.display_units, s, f);
                row["results"] = json!(status_of(state, f));
                row
            })
        })
        .collect();
    let text = if lines.is_empty() {
        "There are no fine models.".to_string()
    } else {
        lines.join("\n")
    };
    Ok((text, json!({"fine_models": rows})))
}

pub(crate) fn criterion_arg(args: &Value) -> Result<FosCriterion, String> {
    match present(args, "criterion") {
        None => Ok(FosCriterion::default()),
        Some(v) => v
            .as_str()
            .and_then(FosCriterion::from_cli_name)
            .ok_or_else(|| {
                format!(
                    "\"criterion\" must be one of: {}.",
                    FosCriterion::ALL.map(FosCriterion::cli_name).join(", ")
                )
            }),
    }
}

/// The `fine_results` reply: the report of the last run of a fine model, if still current.
pub(crate) fn results(state: &dyn Reader, args: &Value) -> ToolResult {
    let id = model_arg(state.project(), args)?;
    let criterion = criterion_arg(args)?;
    let results = state.fresh_fine_results(id)?;
    let project = state.project();
    let text = fine_report::report_text(project, results, criterion);
    let data = fine_report::report_data(project, results, criterion);
    text.zip(data)
        .ok_or_else(|| "That fine model does not exist.".into())
}

/// The `run_fine_model` tool.
pub(crate) fn run_tool(state: &mut State, args: &Value) -> ToolResult {
    let id = model_arg(state.project(), args)?;
    let criterion = criterion_arg(args)?;
    let study = state
        .project()
        .fine_model(id)
        .map(|(s, _)| s.id)
        .ok_or("There is no such fine model.")?;
    let (own, high) = state.full_runs(study);
    let out = run(state.project(), id, own, high, &RunControl::new());
    let new_full = out.new_full;
    let notes = new_full
        .as_ref()
        .map(|n| fine_report::full_run_notes(state.project(), n))
        .unwrap_or_default();
    // A finished full run is kept also when the fine model then fails.
    if let Some(new) = new_full {
        let hash = study_inputs_hash(state.project(), study);
        match new.kind {
            FullRunKind::Own => {
                if let Some(hash) = hash {
                    state.keep_study_results(study, hash, new.results);
                }
            }
            FullRunKind::HighQuality => state.keep_high_quality(study, new.results),
        }
    }
    let results = out.result.map_err(|e| {
        let kept = out
            .message
            .as_ref()
            .map_or(String::new(), |m| format!("{m} "));
        format!("{kept}{e}")
    })?;
    let project = state.project();
    let text = fine_report::report_text(project, &results, criterion)
        .ok_or("That fine model does not exist.")?;
    let mut data = fine_report::report_data(project, &results, criterion)
        .ok_or("That fine model does not exist.")?;
    data["full_study_ran_first"] = json!(out.message);
    data["full_study_run_notes"] = json!(notes);
    state.keep_fine_results(results);
    let lead = out.message.map_or(String::new(), |m| format!("{m}\n"));
    let text = format!("{lead}{}{text}", fine_report::full_run_lines(&notes, &text));
    Ok((text, data))
}

// ---------------------------------------------------------------------------------------
// Definitions

pub(crate) fn model_schema() -> Value {
    json!({
        "description": "A fine model: its id (a number) or its name. See list_fine_models.",
        "oneOf": [{"type": "integer"}, {"type": "string"}],
    })
}

fn properties() -> Value {
    json!({
        "study": study_schema(),
        "name": {"type": "string", "description": "A name (default \"Fine model 1\", 2, ...)."},
        "centre": vector_schema("Middle of the box, with all of x, y, z (use with size)"),
        "size": vector_schema("Full lengths of the box along X, Y and Z, with all of x, y, z (use with centre)"),
        "corner1": vector_schema("One corner of the box, all of x, y, z (use with corner2, instead of centre and size)"),
        "corner2": vector_schema("The opposite corner of the box"),
        "around_faces": {"type": "array", "items": {"type": "integer"},
            "description": "Suggest the box round these faces of the part (see project_info), instead of typing it."},
        "around_hot_spot": {"type": "integer",
            "description": "Suggest the box round this von Mises hot spot of the full study (1 is the highest; see hot_spots). Needs current results: run_study first."},
        "quality": {"type": "string", "enum": ["draft", "high"], "description": "Element quality of the fine model (default high; draft is much less exact)."},
        "element_size": {"description": "\"auto\" (default, finer than the full study) or a length like {\"value\": 1, \"unit\": \"mm\"}."},
        "cut_limit_percent": {"type": "number", "description": "Limit of the cut check in % (default 5, at most 50). Raising it does not make the result better."},
    })
}

/// When to use a fine model and what to trust, for an AI reading the tool list.
const ABOUT: &str = "A fine model is a small box of a part with its own, much finer mesh, for \
    the stress at a detail (a fillet, a hole, a corner) that the full study mesh is too coarse \
    for, without refining the whole part. The cut faces of the box move as the full study moved \
    them. Loads and fixtures in the box apply automatically and are locked to the full study. \
    Only 3D studies with one solid part and no connectors; several fine models per study.";

pub(crate) fn definitions() -> Vec<Value> {
    let mut update = properties();
    if let Some(p) = update.as_object_mut() {
        p.insert("fine_model".into(), model_schema());
    }
    vec![
        tool(
            "add_fine_model",
            &format!(
                "Adds a fine model to a study. {ABOUT} Give the box in one way: centre and \
                 size, two corners, around_faces or around_hot_spot. The box must hold the \
                 detail with room round it and must not cover the whole part. One undo step. \
                 Run it with run_fine_model."
            ),
            properties(),
            &[],
        ),
        tool(
            "update_fine_model",
            "Changes or renames a fine model; what is not given stays. A change of the box or \
             mesh makes its results out of date; a new name or cut check limit does not. To \
             make the area larger after a failed cut check, give a larger \"size\". One undo \
             step.",
            update,
            &["fine_model"],
        ),
        tool(
            "delete_fine_model",
            "Deletes a fine model. One undo step.",
            json!({"study": study_schema(), "fine_model": model_schema()}),
            &["fine_model"],
        ),
        tool(
            "list_fine_models",
            "The fine models with their boxes, mesh, cut check limit and whether their results \
             are up to date. Changes nothing.",
            json!({"study": study_schema()}),
            &[],
        ),
        tool(
            "run_fine_model",
            &format!(
                "Meshes and solves a fine model; waits until it ends. {ABOUT} When the full \
                 study has no current results it runs first, and those become the study's \
                 results. A full study set to draft quality is run at high quality first, for \
                 the fine model only: the study's settings and own results do not change. The \
                 reply compares full study and fine model, and gives the cut check: how much \
                 the stress on the cut faces differs. A failed check means the cut is too \
                 close to a detail or the full study mesh is too coarse there. A passed check \
                 is not a proof that the result is right."
            ),
            json!({"study": study_schema(), "fine_model": model_schema(),
                "criterion": criterion_schema()}),
            &[],
        ),
        tool(
            "fine_results",
            "The report of the last run of a fine model again (table, cut check, loads and \
             fixtures, notes). Refused when out of date. Values at points and hot spots of a \
             fine model: give \"fine_model\" to sample_points, sample_path, hot_spots, \
             section_forces or result_component. Changes nothing.",
            json!({"study": study_schema(), "fine_model": model_schema(),
                "criterion": criterion_schema()}),
            &[],
        ),
    ]
}

fn criterion_schema() -> Value {
    json!({"type": "string", "enum": FosCriterion::ALL.map(FosCriterion::cli_name),
        "description": "The factor of safety criterion of the table (default von-mises)."})
}

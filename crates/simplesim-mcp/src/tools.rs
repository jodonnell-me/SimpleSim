//! The MCP tools. Each one reads its arguments, goes through `Session::apply` (one undo
//! step per call) and returns a plain-English message with structured data.

use crate::units::{quantity, shown, shown_vec, vector};
use serde_json::{Value, json};
use simplesim_core::assembly_edit::project_material;
use simplesim_core::cells::{cell_summary, shared_with};
use simplesim_core::file;
use simplesim_core::fine_model;
use simplesim_core::fine_results::FineOutcome;
use simplesim_core::materials::builtin_materials;
use simplesim_core::model::{
    Dimension, ElementOrder, FixtureKind, ForceDirection, ForceDistribution, FreeParts, LoadKind,
    Material, MaterialSource, MeshSettings, MeshSize, NormalIs, OrientationSource, Orthotropic,
    PartAxis, Project, RemoteConnection, StepFile, StudyStatus, Target,
};
use simplesim_core::run::{RunControl, RunResults, study_inputs_hash};
use simplesim_core::{
    Axis, CellKind, Command, DisplayUnits, FaceGroupId, FaceId, FineModelId, MaterialId,
    PartEdgeId, PartId, Quantity, Session, StudyId, Vec3,
};
use simplesim_solver::{FineModelResults, FullRunKind};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// What a tool returns: the message and the data, or a plain-English failure.
pub(crate) type ToolResult = Result<(String, Value), String>;

/// Everything the server remembers between calls.
pub(crate) struct State {
    session: Session,
    /// Where the project was last opened from or saved to.
    path: Option<PathBuf>,
    /// The last results of each study (by id) with the inputs they were made from.
    results: HashMap<u64, (String, RunResults)>,
    /// For each study set to draft: the last run at high quality made for its fine models.
    /// Never the study's results.
    high_quality: HashMap<u64, RunResults>,
    /// The last results of each fine model (by id).
    fine: HashMap<u64, FineModelResults>,
}

impl State {
    pub(crate) fn new() -> Self {
        Self {
            session: Session::new(Project::new("Untitled project")),
            path: None,
            results: HashMap::new(),
            high_quality: HashMap::new(),
            fine: HashMap::new(),
        }
    }

    /// A state holding `project` (tests).
    #[cfg(test)]
    pub(crate) fn with_project(project: Project) -> Self {
        let mut state = Self::new();
        state.replace_project(project, None);
        state
    }

    /// The session (tests).
    #[cfg(test)]
    pub(crate) fn session(&self) -> &Session {
        &self.session
    }

    pub(crate) fn replace_project(&mut self, project: Project, path: Option<PathBuf>) {
        self.session = Session::new(project);
        self.path = path;
        self.results.clear();
        self.high_quality.clear();
        self.fine.clear();
    }

    /// The study's last results and its kept high-quality run, current or not.
    pub(crate) fn full_runs(&self, study: StudyId) -> (Option<&RunResults>, Option<&RunResults>) {
        (
            self.results.get(&study.0).map(|(_, r)| r),
            self.high_quality.get(&study.0),
        )
    }

    /// Keeps `results` as the study's results, made from the inputs `hash`.
    pub(crate) fn keep_study_results(&mut self, study: StudyId, hash: String, results: RunResults) {
        self.results.insert(study.0, (hash, results));
    }

    pub(crate) fn keep_high_quality(&mut self, study: StudyId, results: RunResults) {
        self.high_quality.insert(study.0, results);
    }

    pub(crate) fn keep_fine_results(&mut self, results: FineModelResults) {
        self.fine.insert(results.model.0, results);
    }

    pub(crate) fn project(&self) -> &Project {
        self.session.project()
    }

    pub(crate) fn units(&self) -> DisplayUnits {
        self.project().display_units
    }

    /// The last results of `study`, or the plain-English reason there are none that
    /// match the study as it is now.
    pub(crate) fn fresh_results(&self, study: StudyId) -> Result<&RunResults, String> {
        let (hash, results) = self.results.get(&study.0).ok_or_else(|| {
            "This study has no results yet. Run it first with run_study.".to_string()
        })?;
        let now = study_inputs_hash(self.project(), study).unwrap_or_default();
        if *hash != now {
            return Err(
                "The study changed after its last run, so those results are out of date. \
                 Run it again with run_study."
                    .into(),
            );
        }
        Ok(results)
    }
}

/// The results of a fine model as the report tools read them, wherever they are kept: by
/// the headless server, the command line or the window.
#[derive(Debug, Clone, Copy)]
pub struct FineResultsRef<'a> {
    /// The fine model.
    pub model: FineModelId,
    /// The fields on the fine mesh.
    pub results: &'a RunResults,
    /// Loads and fixtures, cut check, table and notes.
    pub outcome: &'a FineOutcome,
    /// Which full run drove it.
    pub full_run: FullRunKind,
    /// `RunResults::inputs_hash` of that full run.
    pub full_inputs_hash: &'a str,
}

impl<'a> From<&'a FineModelResults> for FineResultsRef<'a> {
    fn from(r: &'a FineModelResults) -> Self {
        Self {
            model: r.model,
            results: &r.results,
            outcome: &r.outcome,
            full_run: r.full_run,
            full_inputs_hash: &r.full_inputs_hash,
        }
    }
}

/// What the read tools need: the project and the results of its studies. The headless
/// [`State`] and the app's live host both provide it.
pub(crate) trait Reader {
    /// The project.
    fn project(&self) -> &Project;
    /// The last results of `study` if they match the study as it is now, else the
    /// plain-English reason there are none.
    fn fresh_results(&self, study: StudyId) -> Result<&RunResults, String>;
    /// True if `study` has results (current or not).
    fn has_results(&self, study: StudyId) -> bool;
    /// The last results of the fine model `id`, current or not.
    fn stored_fine_results(&self, id: FineModelId) -> Option<FineResultsRef<'_>>;
    /// A kept run at high quality of a study set to draft, for the study as it is now.
    fn fresh_high_quality(&self, _study: StudyId) -> Option<&RunResults> {
        None
    }
    /// The last results of a fine model and whether they are current.
    fn fine_results(&self, id: FineModelId) -> Option<(FineResultsRef<'_>, bool)> {
        self.stored_fine_results(id).map(|r| {
            let current = fine_model::results_are_current(self.project(), id, r.results);
            (r, current)
        })
    }
    /// The results of a fine model if they are current, else why there are none.
    fn fresh_fine_results(&self, id: FineModelId) -> Result<FineResultsRef<'_>, String> {
        match self.fine_results(id) {
            Some((r, true)) => Ok(r),
            Some((_, false)) => Err("The fine model or its full study changed after the last \
                 run, so those results are out of date. Run it again (run_fine_model; it runs \
                 the full study first when needed)."
                .into()),
            None => Err("This fine model has no results yet. Run it with run_fine_model.".into()),
        }
    }
    /// The project's file, if it has one.
    fn file(&self) -> Option<String>;
    /// Whether undo and redo have something to do.
    fn can_undo_redo(&self) -> (bool, bool);
    /// The project's display units.
    fn units(&self) -> DisplayUnits {
        self.project().display_units
    }
}

impl Reader for State {
    fn project(&self) -> &Project {
        self.session.project()
    }
    fn fresh_results(&self, study: StudyId) -> Result<&RunResults, String> {
        State::fresh_results(self, study)
    }
    fn has_results(&self, study: StudyId) -> bool {
        self.results.contains_key(&study.0)
    }
    fn stored_fine_results(&self, id: FineModelId) -> Option<FineResultsRef<'_>> {
        self.fine.get(&id.0).map(FineResultsRef::from)
    }
    fn fresh_high_quality(&self, study: StudyId) -> Option<&RunResults> {
        let project = self.session.project();
        if !fine_model::full_study_is_draft(project, study) {
            return None;
        }
        let run = self.high_quality.get(&study.0)?;
        let copy = fine_model::at_high_quality(project, study)?;
        (study_inputs_hash(&copy, study).as_ref() == Some(&run.inputs_hash)).then_some(run)
    }
    fn file(&self) -> Option<String> {
        self.path.as_ref().map(|x| x.display().to_string())
    }
    fn can_undo_redo(&self) -> (bool, bool) {
        (self.session.can_undo(), self.session.can_redo())
    }
}

// ---------------------------------------------------------------------------------------
// Definitions

pub(crate) fn tool(name: &str, description: &str, properties: Value, required: &[&str]) -> Value {
    json!({
        "name": name,
        "description": description,
        "inputSchema": {
            "type": "object",
            "properties": properties,
            "required": required,
        },
    })
}

pub(crate) fn quantity_schema(what: &str) -> Value {
    json!({
        "type": "object",
        "description": format!("{what}, with its unit, e.g. {{\"value\": 50, \"unit\": \"mm\"}}."),
        "properties": {"value": {"type": "number"}, "unit": {"type": "string"}},
        "required": ["value", "unit"],
    })
}

pub(crate) fn vector_schema(what: &str) -> Value {
    json!({
        "type": "object",
        "description": format!("{what}: x, y, z (missing ones are 0) and one unit, e.g. {{\"x\": 0, \"y\": 0, \"z\": -500, \"unit\": \"N\"}}."),
        "properties": {
            "x": {"type": "number"}, "y": {"type": "number"},
            "z": {"type": "number"}, "unit": {"type": "string"},
        },
        "required": ["unit"],
    })
}

pub(crate) fn study_schema() -> Value {
    json!({
        "description": "The study: its id (a number) or its name. May be left out when the project has one study.",
        "oneOf": [{"type": "integer"}, {"type": "string"}],
    })
}

fn cell_schema() -> Value {
    json!({
        "type": "string",
        "enum": ["geometry", "material", "mesh", "fixtures", "loads"],
        "description": "Which cell.",
    })
}

fn cell_pair_properties() -> Value {
    json!({
        "from": {"description": "The study to take the cell from: its id or its name.",
            "oneOf": [{"type": "integer"}, {"type": "string"}]},
        "to": {"description": "The study that gets it: its id or its name.",
            "oneOf": [{"type": "integer"}, {"type": "string"}]},
        "cell": cell_schema(),
    })
}

fn target_properties() -> Value {
    json!({
        "study": study_schema(),
        "name": {"type": "string", "description": "A name for the work tree (optional)."},
        "faces": {"type": "array", "items": {"type": "integer"},
            "description": "Face numbers of one part of the study (see project_info)."},
        "face_group": {"type": "integer", "description": "A face group id, instead of faces."},
        "part": {"description": "The part the face or edge numbers are on (name or id). Needed when the study has several parts.",
            "oneOf": [{"type": "integer"}, {"type": "string"}]},
    })
}

/// The arguments of a load or fixture on a frame of beams.
fn frame_properties() -> Value {
    json!({
        "frame": {"description": "A set of beams (\"frame\"; name or id), with beams or points instead of faces.",
            "oneOf": [{"type": "integer"}, {"type": "string"}]},
        "beams": {"type": "array", "items": {"type": "integer"},
            "description": "Beam numbers of the frame: the load or fixture is along their whole length."},
        "points": {"type": "array", "items": {"type": "integer"},
            "description": "Point numbers of the frame."},
    })
}

/// The tool list for `tools/list`.
pub(crate) fn definitions() -> Vec<Value> {
    let mut fixture = target_properties();
    merge(
        &mut fixture,
        json!({
            "kind": {"type": "string", "enum": ["fixed", "roller", "hinge", "displacement", "elastic", "cylindrical"],
                "description": "Fixed holds the faces still; roller lets them slide in their plane; hinge lets a round face turn about its axis (3D, round faces only); displacement moves them by a set amount; elastic is a spring support; cylindrical holds a round face radially, round its axis and along it, each free, fixed or a given movement (3D)."},
            "stiffness_per_area": {"type": "object",
                "description": "Spring stiffness per area (kind elastic), with a unit: {\"value\": 2, \"unit\": \"N/mm3\"}. Units: N/mm3, lbf/in3, N/m3.",
                "properties": {"value": {"type": "number"}, "unit": {"type": "string"}},
                "required": ["value", "unit"]},
            "stiffness_total": {"type": "object",
                "description": "Total spring stiffness for all the faces (kind elastic, instead of stiffness_per_area), with a unit: {\"value\": 800, \"unit\": \"N/mm\"}. It is stored per area, divided by the total face area. Units: N/mm, N/m, lbf/in.",
                "properties": {"value": {"type": "number"}, "unit": {"type": "string"}},
                "required": ["value", "unit"]},
            "edges": {"type": "array", "items": {"type": "integer"},
                "description": "Edge numbers of the study's 3D part (see project_info), instead of faces: a support along a line. Only kinds fixed and displacement can hold edges."},
            "x": quantity_schema("Displacement in X (kind displacement only)"),
            "y": quantity_schema("Displacement in Y (kind displacement only)"),
            "z": quantity_schema("Displacement in Z (kind displacement only)"),
        }),
    );
    merge(&mut fixture, crate::format7::fixture_properties());
    merge(&mut fixture, frame_properties());
    let mut load = target_properties();
    merge(
        &mut load,
        json!({
            "kind": {"type": "string", "enum": ["force", "pressure", "gravity", "torque", "bearing", "remote", "force_per_area", "centrifugal"]},
            "torque": quantity_schema("The torque value (kind torque), positive; use reverse to turn it the other way. Units: N*mm, N*m, lbf*in"),
            "axis": json!({"type": "object",
                "description": "The torque axis (kind torque): {\"from_face\": true} takes the axis of the picked round face; or {\"direction\": \"x\"|\"y\"|\"z\", \"point\": {\"x\": 0, \"y\": 0, \"z\": 0, \"unit\": \"mm\"}} for a line along X, Y or Z through the point."}),
            "reverse": {"type": "boolean", "description": "Kind torque: turn the other way."},
            "bearing": vector_schema("The bearing force (kind bearing), pushed as a cosine shape over the half of the hole facing it"),
            "force": vector_schema("The force (kind force or remote)"),
            "normal": quantity_schema("A force along the face normal, positive pushes into the face (kind force, instead of force)"),
            "distribution": {"type": "string", "enum": ["total", "per_face"],
                "description": "Kind force: share the value between the faces (total, default) or apply it to each face."},
            "pressure": quantity_schema("The pressure, positive pushes into the face (kind pressure)"),
            "acceleration": vector_schema("The acceleration (kind gravity; default 1 g down, -Z)"),
            "point": vector_schema("Kind remote: the point the force, moment and mass act at"),
            "moment": vector_schema("Kind remote: the moment about the point (optional), e.g. unit \"N*mm\""),
            "mass": quantity_schema("Kind remote: a mass at the point (optional)"),
            "connection": {"type": "string", "enum": ["rigid", "flexible"],
                "description": "Kind remote: how the point is joined to the faces. Rigid (default) keeps the faces from deforming; flexible lets them deform."},
        }),
    );
    merge(&mut load, crate::format7::load_properties());
    merge(&mut load, frame_properties());
    merge(
        &mut load,
        json!({"edges": {"type": "array", "items": {"type": "integer"},
            "description": "Edge numbers of a part calculated as a shell, instead of faces: a force (with a direction) or torque along them."}}),
    );
    let material_properties = json!({
        "name": {"type": "string"},
        "youngs_modulus": quantity_schema("Young's modulus (not needed with orthotropic: E1 is used)"),
        "poisson_ratio": {"type": "number", "description": "Poisson's ratio (not needed with orthotropic: nu12 is used)."},
        "density": quantity_schema("Density"),
        "yield_strength": quantity_schema("Yield strength (optional)"),
        "ultimate_strength": quantity_schema("Ultimate strength (optional)"),
        "compressive_strength": quantity_schema("Compressive strength (optional)"),
        "orthotropic": {"type": "object",
            "description": "Optional: a material that is stiffer in one direction (wood, 3D-printed parts). Directions 1, 2, 3 are set per study with set_material_orientation.",
            "properties": {
                "e1": quantity_schema("Stiffness in direction 1 (E1)"),
                "e2": quantity_schema("Stiffness in direction 2 (E2)"),
                "e3": quantity_schema("Stiffness in direction 3 (E3)"),
                "g12": quantity_schema("Shear modulus in the 1-2 plane (G12)"),
                "g13": quantity_schema("Shear modulus in the 1-3 plane (G13)"),
                "g23": quantity_schema("Shear modulus in the 2-3 plane (G23)"),
                "nu12": {"type": "number"}, "nu13": {"type": "number"}, "nu23": {"type": "number"},
            },
            "required": ["e1", "e2", "e3", "g12", "g13", "g23", "nu12", "nu13", "nu23"]},
    });
    let axis = json!({"type": "string", "enum": ["x", "y", "z"]});
    let mut defs = vec![
        tool(
            "project_new",
            "Starts a new empty project. The project in memory is replaced.",
            json!({"name": {"type": "string"}}),
            &[],
        ),
        tool(
            "project_open",
            "Opens a .ssim project file. The project in memory is replaced.",
            json!({"path": {"type": "string"}}),
            &["path"],
        ),
        tool(
            "project_save",
            "Saves the project. Without a path it saves to the file it was opened from or last saved to.",
            json!({"path": {"type": "string"}}),
            &[],
        ),
        tool(
            "project_info",
            "Describes the project: parts with their faces (kind, area, centre), studies, cells, sections, edge groups and problems. Numbers are in the project's display units.",
            json!({}),
            &[],
        ),
        tool(
            "import_part",
            "Reads a STEP or IGES file as a part. If the project has no study yet, it also makes one static study for the part.",
            json!({"path": {"type": "string"}, "name": {"type": "string"}}),
            &["path"],
        ),
        tool(
            "apply_command",
            "Applies any SimpleSim command given as JSON (the same JSON as in simplesim-cli run scripts), for example {\"command\": \"new_study\", ...}. One undo step.",
            json!({"command": {"type": "object"}}),
            &["command"],
        ),
        tool("undo", "Undoes the last change.", json!({}), &[]),
        tool("redo", "Redoes the last undone change.", json!({}), &[]),
        tool(
            "add_fixture",
            "Adds a support to a study. Pick faces (or a face group), or edges of the 3D part for a support along a line (fixed or displacement only).",
            fixture,
            &["kind"],
        ),
        tool(
            "add_load",
            "Adds a load to a study. Force and pressure need faces (or a face group); gravity acts on the whole part.",
            load,
            &["kind"],
        ),
        tool(
            "set_material",
            "Chooses the material of a study: a built-in one by name (library), one already in the project (material_id), or a new one you describe (custom).",
            json!({
                "study": study_schema(),
                "library": {"type": "string", "description": "Name of a built-in material, e.g. \"Steel\"."},
                "material_id": {"type": "integer"},
                "custom": {"type": "object", "description": "A new material.",
                    "properties": material_properties.clone(),
                    "required": ["name", "density"]},
            }),
            &[],
        ),
        tool(
            "update_material",
            "Replaces the values of a material already in the project (every study using it needs a re-run). Give all its values, as for set_material's custom. One undo step.",
            json!({
                "material_id": {"type": "integer"},
                "material": {"type": "object", "description": "The new values.",
                    "properties": material_properties,
                    "required": ["name", "density"]},
            }),
            &["material_id", "material"],
        ),
        tool(
            "set_material_orientation",
            "Sets which way the material directions 1, 2, 3 point in a study's material cell (shared by the studies linked to it). Only matters for an orthotropic material. Source part_axes: direction 1 along an axis and the layers stacked along another (default: 1 along X, layers in Z). Source edge: direction 1 along a straight edge direction, layers along an axis. Source face: the normal of a flat face of the study's part is direction 1 or 3, and an axis gives the other. Axes are the part's own (as in its CAD file) and turn with the part; an edge direction is given as the edge lies now. One undo step.",
            json!({
                "study": study_schema(),
                "source": {"type": "string", "enum": ["part_axes", "edge", "face"]},
                "direction1": axis.clone(),
                "stacked": axis.clone(),
                "edge_direction": {"type": "object", "description": "Source edge: the edge direction, x, y, z (no unit).",
                    "properties": {"x": {"type": "number"}, "y": {"type": "number"}, "z": {"type": "number"}}},
                "face": {"type": "integer", "description": "Source face: a flat face number of the part."},
                "part": {"description": "Several parts: the part that gets these directions (and that the face is on).",
                    "oneOf": [{"type": "integer"}, {"type": "string"}]},
                "normal_is": {"type": "string", "enum": ["direction1", "direction3"],
                    "description": "Source face: which direction the face normal gives (default direction3, layers stacked along the normal)."},
                "other": axis,
            }),
            &["source"],
        ),
        tool(
            "set_solver_settings",
            "Sets what a run of a study does when its fixtures do not stop the part from moving freely: stop and say what is missing (default), soft springs or inertia relief. The last two let the run finish, but the results then depend on an assumption, not on real supports. One undo step.",
            json!({
                "study": study_schema(),
                "free_parts": {"type": "string", "enum": ["stop", "soft_springs", "inertia_relief"]},
            }),
            &["free_parts"],
        ),
        tool(
            "set_mesh",
            "Sets the mesh of a study: draft (linear) or high quality (quadratic) elements, and the size (a length, or \"auto\"). Parts calculated as shells have high-quality elements unless shell_quality is draft.",
            json!({
                "study": study_schema(),
                "quality": {"type": "string", "enum": ["draft", "high"], "description": "Elements of the solids."},
                "shell_quality": {"type": "string", "enum": ["draft", "high"], "description": "Elements of the parts calculated as shells."},
                "size": {"description": "\"auto\" or a length like {\"value\": 5, \"unit\": \"mm\"}."},
            }),
            &[],
        ),
        tool(
            "link_cell",
            "Makes a study share a cell (geometry, material, mesh, fixtures or loads) of another study: change one and both change. The material can be shared between any studies; the other cells only between studies of the same kind (both 3D or both 2D, and for 2D fixtures and loads the same 2D shape). One undo step.",
            cell_pair_properties(),
            &["from", "to", "cell"],
        ),
        tool(
            "copy_cell",
            "Gives a study its own independent copy of a cell of another study (not for geometry: use link_cell). Same rules as link_cell. One undo step.",
            cell_pair_properties(),
            &["from", "to", "cell"],
        ),
        tool(
            "unlink_cell",
            "Gives a study its own copy of a cell it shares with other studies. Refused if the cell is not shared. One undo step.",
            json!({"study": study_schema(), "cell": cell_schema()}),
            &["cell"],
        ),
        tool(
            "duplicate_study",
            "Adds a study like another one (same kind, part and 2D shape) with independent copies of its material, mesh, fixtures and loads. It needs a run. One undo step.",
            json!({"study": study_schema(), "name": {"type": "string", "description": "Name of the new study."}}),
            &["name"],
        ),
        tool(
            "run_study",
            "Meshes and solves a study. This waits until the run ends. The results are kept for results_summary (they are not saved in the project file).",
            json!({"study": study_schema()}),
            &[],
        ),
        tool(
            "run_design_study",
            "Runs a design study: the base study once for each value of the varied setting, one after another (this waits until all runs end). Records the table (max von Mises, max displacement, min factor of safety, pass when the smallest von Mises factor of safety, yield strength divided by von Mises stress, is at least 1; values in mm, N, MPa) in the project as one undo step; the runs' results are not kept. A failing run shows in its row and the rest go on.",
            json!({"design_study": {"description": "The design study's id or name."}}),
            &["design_study"],
        ),
        tool(
            "results_summary",
            "The main results of the last run of a study: maximum von Mises stress, maximum displacement, factor of safety and the solve checks. With \"fine_model\" it gives the report of that fine model instead (as fine_results).",
            json!({"study": study_schema(), "fine_model": crate::fine_tools::model_schema()}),
            &[],
        ),
    ];
    defs.push(crate::report_tool::definition());
    defs.extend(crate::format7::definitions());
    defs.extend(crate::assembly_tools::definitions());
    defs.extend(crate::thin_tools::definitions());
    defs.push(crate::thin_report::definition());
    defs.extend(crate::query::definitions());
    defs.extend(crate::splits_tools::definitions());
    defs.extend(crate::fine_tools::definitions());
    defs
}

fn merge(into: &mut Value, more: Value) {
    if let (Some(a), Value::Object(b)) = (into.as_object_mut(), more) {
        a.extend(b);
    }
}

/// Runs one tool. `args` is a JSON object. After a change (and after opening a project) the
/// automatic joints are found again, as in the window. A call that only reads changes
/// nothing.
pub(crate) fn call(state: &mut State, name: &str, args: &Value) -> ToolResult {
    let before = state.session.last_step();
    let (mut text, mut data) = dispatch(state, name, args)?;
    // A new or redone step has a higher number; undo goes back to a lower one.
    if name != "project_open" && state.session.last_step() <= before {
        return Ok((text, data));
    }
    let problems = crate::assembly_tools::refresh_joints(&mut state.session);
    if !problems.is_empty() {
        for p in &problems {
            text.push(' ');
            text.push_str(p);
        }
        data["joint_problems"] = json!(problems);
    }
    Ok((text, data))
}

fn dispatch(state: &mut State, name: &str, args: &Value) -> ToolResult {
    match name {
        "list_bodies" => crate::assembly_tools::list_bodies(state.project(), args, Path::new("")),
        "list_cad_items" => crate::thin_tools::list_cad_items(args, Path::new("")),
        "list_joints" => crate::thin_tools::list_joints(state.project(), args),
        "beam_results" => crate::thin_report::beam_results(&*state, args),
        other if crate::thin_tools::is_tool(other) => {
            crate::thin_tools::run(&mut state.session, other, args, Path::new(""))
        }
        other if crate::assembly_tools::is_tool(other) => {
            crate::assembly_tools::run(&mut state.session, other, args, Path::new(""))
        }
        "project_new" => project_new(state, args),
        "project_open" => project_open(state, args),
        "project_save" => project_save(state, args),
        "project_info" => Ok(project_info(&*state)),
        "import_part" => import_part(state, args),
        "apply_command" => apply_command(state, args),
        "undo" => undo(state),
        "redo" => redo(state),
        "add_fixture" => add_fixture(state, args),
        "add_load" => add_load(state, args),
        "set_material" => set_material(state, args),
        "update_material" => update_material(state, args),
        "set_material_orientation" => set_material_orientation(state, args),
        "set_solver_settings" => set_solver_settings(state, args),
        "set_mesh" => set_mesh(state, args),
        "link_cell" => cell_pair(state, args, true),
        "copy_cell" => cell_pair(state, args, false),
        "unlink_cell" => unlink_cell(state, args),
        "duplicate_study" => duplicate_study(state, args),
        "run_study" => run_study(state, args),
        "run_design_study" => run_design_study(state, args),
        "results_summary" => results_summary(&*state, args),
        "add_coordinate_system" => {
            let c = crate::format7::coordinate_system_command(state.project(), args)?;
            applied(state, c)
        }
        "add_design_study" => {
            let c = crate::format7::design_study_command(state.project(), args)?;
            applied(state, c)
        }
        "write_report" => crate::report_tool::call(state, args),
        "set_report_settings" => {
            let c = crate::format7::report_command(state.project(), args)?;
            applied(state, c)
        }
        "list_splits" => Ok(list_splits(state.project())),
        "list_fine_models" => crate::fine_tools::list(&*state, args),
        "fine_results" => crate::fine_tools::results(&*state, args),
        "run_fine_model" => crate::fine_tools::run_tool(state, args),
        other if crate::fine_tools::CHANGING.contains(&other) => {
            let (command, notes) = crate::fine_tools::command(&*state, other, args, true)?;
            let (mut text, mut json) = applied(state, command)?;
            for line in &notes {
                text.push(' ');
                text.push_str(line);
            }
            json["notes"] = json!(notes);
            Ok((text, json))
        }
        other if crate::splits_tools::CHANGING.contains(&other) => {
            let command = crate::splits_tools::command(state.project(), other, args)?;
            let lost = crate::splits::needs_picking(state.project(), &command);
            let (mut text, mut json) = applied(state, command)?;
            for line in &lost {
                text.push(' ');
                text.push_str(line);
            }
            json["needs_picking"] = json!(lost);
            Ok((text, json))
        }
        other => crate::query::call(&*state, other, args)
            .unwrap_or_else(|| Err(format!("Unknown tool '{other}'."))),
    }
}

// ---------------------------------------------------------------------------------------
// Argument helpers

/// The `list_splits` reply.
pub(crate) fn list_splits(project: &Project) -> (String, Value) {
    let text = crate::splits::text(project);
    let text = if text.is_empty() {
        "Nothing is split.".to_string()
    } else {
        text
    };
    (text, crate::splits::json(project))
}

fn optional_str<'a>(args: &'a Value, key: &str) -> Result<Option<&'a str>, String> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => Ok(Some(s)),
        Some(_) => Err(format!("\"{key}\" must be text.")),
    }
}

pub(crate) fn required_str<'a>(args: &'a Value, key: &str) -> Result<&'a str, String> {
    optional_str(args, key)?.ok_or_else(|| format!("\"{key}\" is missing."))
}

pub(crate) fn present<'a>(args: &'a Value, key: &str) -> Option<&'a Value> {
    args.get(key).filter(|v| !v.is_null())
}

fn command_error(e: simplesim_core::CommandError) -> String {
    e.to_string()
}

/// Finds the study named by `args["study"]` (an id or a name); with no `study` given,
/// the project's only study.
pub(crate) fn study_id(project: &Project, args: &Value) -> Result<StudyId, String> {
    study_id_at(project, args, "study")
}

/// Like [`study_id`] but reads the study from `args[key]`.
fn study_id_at(project: &Project, args: &Value, key: &str) -> Result<StudyId, String> {
    match present(args, key) {
        Some(Value::Number(n)) => {
            let id = n
                .as_u64()
                .ok_or_else(|| format!("\"{key}\" must be a whole number or a name."))?;
            project
                .study(StudyId(id))
                .map(|s| s.id)
                .ok_or_else(|| format!("There is no study with id {id}."))
        }
        Some(Value::String(name)) => {
            let found: Vec<_> = project.studies.iter().filter(|s| &s.name == name).collect();
            match found.as_slice() {
                [one] => Ok(one.id),
                [] => Err(format!("This project has no study called '{name}'.")),
                _ => Err(format!(
                    "More than one study is called '{name}'. Use the study id instead."
                )),
            }
        }
        Some(_) => Err(format!("\"{key}\" must be a whole number or a name.")),
        None if key != "study" => Err(format!("\"{key}\" is missing.")),
        None => match project.studies.as_slice() {
            [one] => Ok(one.id),
            [] => Err("This project has no study yet. Import a part first.".into()),
            _ => Err("This project has several studies. Say which one with \"study\".".into()),
        },
    }
}

/// The target of a fixture or load: the faces (or face group) given in `args`.
fn face_target(project: &Project, study: StudyId, args: &Value) -> Result<Target, String> {
    if let Some(target) = crate::thin_tools::frame_target(project, args)? {
        return Ok(target);
    }
    // Edges of a shell; core refuses a load on the edges of a solid.
    if let Some(list) = present(args, "edges") {
        return edge_target(project, study, args, list);
    }
    if let Some(group) = present(args, "face_group") {
        let id = group
            .as_u64()
            .ok_or_else(|| "\"face_group\" must be a whole number.".to_string())?;
        return Ok(Target::FaceGroup {
            group: FaceGroupId(id),
        });
    }
    let part = crate::assembly_tools::study_part(project, study, args)?;
    let list = present(args, "faces")
        .and_then(Value::as_array)
        .ok_or_else(|| "Say which faces with \"faces\" (see project_info).".to_string())?;
    let faces = list
        .iter()
        .map(|v| {
            v.as_u64()
                .and_then(|n| u32::try_from(n).ok())
                .map(FaceId)
                .ok_or_else(|| "\"faces\" must be a list of whole face numbers.".to_string())
        })
        .collect::<Result<Vec<_>, _>>()?;
    if faces.is_empty() {
        return Err("\"faces\" is empty. Pick at least one face.".into());
    }
    Ok(Target::Faces { part, faces })
}

/// The CAD edges of the study's 3D part a fixture holds (`"edges"`), refused with
/// faces or a face group as well (a fixture holds faces or edges, not both).
fn edge_target(
    project: &Project,
    study: StudyId,
    args: &Value,
    list: &Value,
) -> Result<Target, String> {
    if present(args, "faces").is_some() || present(args, "face_group").is_some() {
        return Err(
            "Give either \"edges\" or faces, not both. Add a second one for the other.".into(),
        );
    }
    let part = crate::assembly_tools::study_part(project, study, args)?;
    let edges = list
        .as_array()
        .ok_or_else(|| "\"edges\" must be a list of whole edge numbers.".to_string())?
        .iter()
        .map(|v| {
            v.as_u64()
                .and_then(|n| u32::try_from(n).ok())
                .map(PartEdgeId)
                .ok_or_else(|| "\"edges\" must be a list of whole edge numbers.".to_string())
        })
        .collect::<Result<Vec<_>, _>>()?;
    if edges.is_empty() {
        return Err("\"edges\" is empty. Pick at least one edge.".into());
    }
    Ok(Target::PartEdges { part, edges })
}

// ---------------------------------------------------------------------------------------
// Project tools

fn project_new(state: &mut State, args: &Value) -> ToolResult {
    let name = optional_str(args, "name")?.unwrap_or("Untitled project");
    state.replace_project(Project::new(name), None);
    Ok((
        format!("Started a new project '{name}'."),
        json!({"name": name}),
    ))
}

fn project_open(state: &mut State, args: &Value) -> ToolResult {
    let path = PathBuf::from(required_str(args, "path")?);
    let project = file::open(&path).map_err(|e| e.to_string())?;
    let name = project.name.clone();
    state.replace_project(project, Some(path.clone()));
    Ok((
        format!("Opened '{name}' from {}.", path.display()),
        json!({"name": name, "path": path.display().to_string()}),
    ))
}

fn project_save(state: &mut State, args: &Value) -> ToolResult {
    let path = match optional_str(args, "path")? {
        Some(p) => PathBuf::from(p),
        None => state
            .path
            .clone()
            .ok_or_else(|| "This project has no file yet. Give a \"path\".".to_string())?,
    };
    file::save(state.project(), &path).map_err(|e| e.to_string())?;
    state.session.mark_saved();
    state.path = Some(path.clone());
    Ok((
        format!("Saved the project to {}.", path.display()),
        json!({"path": path.display().to_string()}),
    ))
}

/// The `project_info` reply.
pub(crate) fn project_info(state: &dyn Reader) -> (String, Value) {
    let p = state.project();
    let u = p.display_units;
    let parts: Vec<Value> = p
        .parts
        .iter()
        .map(|part| {
            let faces: Vec<Value> = part
                .faces
                .iter()
                .map(|f| {
                    json!({
                        "id": f.id.0,
                        "kind": format!("{:?}", f.kind).to_lowercase(),
                        "area": shown(u, Quantity::Area, f.area),
                        "centroid": shown_vec(u, Quantity::Length, [f.centroid.x, f.centroid.y, f.centroid.z]),
                        "normal": f.normal.map(|n| json!({"x": n.x, "y": n.y, "z": n.z})),
                        "radius": f.radius.map(|r| shown(u, Quantity::Length, r)),
                    })
                })
                .collect();
            let edges: Vec<Value> = part
                .edges
                .iter()
                .map(|e| {
                    json!({
                        "id": e.id.0,
                        "kind": format!("{:?}", e.kind).to_lowercase(),
                        "length": shown(u, Quantity::Length, e.length),
                        "start": shown_vec(u, Quantity::Length, e.start.to_array()),
                        "end": shown_vec(u, Quantity::Length, e.end.to_array()),
                        "midpoint": shown_vec(u, Quantity::Length, e.midpoint.to_array()),
                        "circle": e.circle.map(|c| json!({
                            "centre": shown_vec(u, Quantity::Length, c.centre.to_array()),
                            "radius": shown(u, Quantity::Length, c.radius)})),
                    })
                })
                .collect();
            json!({"id": part.id.0, "name": part.name, "file": part.step.file_name,
                "faces": faces, "edges": edges,
                "body": part.body.as_ref().map(|b| b.index),
                "placement": part.placement.as_ref().map(|_| {
                    let (moved, turned) = part.typed_place();
                    json!({"moved": shown_vec(u, Quantity::Length, moved.to_array()),
                        "turned": {"x": turned[0], "y": turned[1], "z": turned[2]}})
                })})
        })
        .collect();
    let studies: Vec<Value> = p
        .studies
        .iter()
        .map(|s| {
            let material = p
                .material_cell(s.material_cell)
                .and_then(|c| c.material)
                .and_then(|id| p.material(id))
                .map(|m| json!({"id": m.id.0, "name": m.name, "orthotropic": m.orthotropic.is_some()}));
            let orientation = p
                .material_cell(s.material_cell)
                .and_then(|c| serde_json::to_value(&c.orientation).ok())
                .unwrap_or(Value::Null);
            // As they point now, for every part with an orthotropic material.
            let directions: Vec<Value> = s
                .parts()
                .into_iter()
                .filter(|id| {
                    p.part_material(s, *id)
                        .is_some_and(|(m, _)| m.orthotropic.is_some())
                })
                .filter_map(|id| Some((id, p.part_directions(s, id)?)))
                .map(|(id, o)| {
                    let v = |d: simplesim_core::Vec3| json!({"x": d.x, "y": d.y, "z": d.z});
                    json!({"part": id.0, "direction1": v(o.direction1),
                        "direction2": v(o.direction2), "direction3": v(o.direction3)})
                })
                .collect();
            let fixtures: Vec<Value> = p
                .fixture_cell(s.fixture_cell)
                .map(|c| {
                    c.fixtures
                        .iter()
                        .map(|f| {
                            json!({"id": f.id.0, "name": f.name, "suppressed": f.suppressed,
                                "target": serde_json::to_value(&f.target).unwrap_or(Value::Null),
                                "kind": serde_json::to_value(&f.kind).unwrap_or(Value::Null)})
                        })
                        .collect()
                })
                .unwrap_or_default();
            let loads: Vec<Value> = p
                .load_cell(s.load_cell)
                .map(|c| {
                    c.loads
                        .iter()
                        .map(|l| {
                            json!({"id": l.id.0, "name": l.name, "suppressed": l.suppressed,
                                "target": serde_json::to_value(&l.target).unwrap_or(Value::Null),
                                "kind": serde_json::to_value(&l.kind).unwrap_or(Value::Null)})
                        })
                        .collect()
                })
                .unwrap_or_default();
            let mesh = p.mesh_cell(s.mesh_cell).map(|c| {
                json!({
                    "quality": match c.settings.element {
                        ElementOrder::Linear => "draft",
                        ElementOrder::Quadratic => "high",
                    },
                    "size": match c.settings.size {
                        MeshSize::Auto => json!("auto"),
                        MeshSize::Value { size } => shown(u, Quantity::Length, size),
                    },
                })
            });
            let cell_info: serde_json::Map<String, Value> = [
                ("geometry", CellKind::Geometry),
                ("material", CellKind::Material),
                ("mesh", CellKind::Mesh),
                ("fixtures", CellKind::Fixtures),
                ("loads", CellKind::Loads),
            ]
            .into_iter()
            .map(|(name, kind)| {
                let shared: Vec<u64> = shared_with(p, s.id, kind).iter().map(|x| x.0).collect();
                (
                    name.to_string(),
                    json!({"summary": cell_summary(p, s.id, kind), "shared_with": shared}),
                )
            })
            .collect();
            let fine_models: Vec<Value> = s
                .fine_models
                .iter()
                .map(|f| crate::fine_report::model_data(u, s, f))
                .collect();
            let mut info = json!({
                "id": s.id.0, "name": s.name, "fine_models": fine_models,
                "cell_info": cell_info,
                "dimension": dimension_name(&s.dimension),
                "part": s.part.map(|id| id.0),
                "section": s.section.map(|id| id.0),
                "status": status_name(s.status),
                "material": material, "material_orientation": orientation,
                "material_directions_now": directions, "mesh": mesh,
                "free_parts": serde_json::to_value(s.solver_settings.free_parts).unwrap_or(Value::Null),
                "fixtures": fixtures, "loads": loads,
                "has_results": state.has_results(s.id),
                "cells": {
                    "material": s.material_cell.0, "mesh": s.mesh_cell.0,
                    "fixture": s.fixture_cell.0, "load": s.load_cell.0,
                },
            });
            if let (Some(a), Value::Object(b)) = (
                info.as_object_mut(),
                crate::assembly_report::study_data(p, s),
            ) {
                a.extend(b);
            }
            info
        })
        .collect();
    let named = |items: Vec<(u64, &str)>| -> Vec<Value> {
        items
            .into_iter()
            .map(|(id, name)| json!({"id": id, "name": name}))
            .collect()
    };
    let cells = json!({
        "material": named(p.material_cells.iter().map(|c| (c.id.0, c.name.as_str())).collect()),
        "mesh": named(p.mesh_cells.iter().map(|c| (c.id.0, c.name.as_str())).collect()),
        "fixture": named(p.fixture_cells.iter().map(|c| (c.id.0, c.name.as_str())).collect()),
        "load": named(p.load_cells.iter().map(|c| (c.id.0, c.name.as_str())).collect()),
    });
    let sections: Vec<Value> = p
        .sections
        .iter()
        .map(|s| json!({"id": s.id.0, "name": s.name, "part": s.part.0}))
        .collect();
    let edge_groups: Vec<Value> = p
        .edge_groups
        .iter()
        .map(|g| json!({"id": g.id.0, "name": g.name, "section": g.section.0}))
        .collect();
    let face_groups: Vec<Value> = p
        .face_groups
        .iter()
        .map(|g| {
            json!({"id": g.id.0, "name": g.name, "part": g.part.0,
                "faces": g.faces.iter().map(|f| f.0).collect::<Vec<_>>()})
        })
        .collect();
    let materials: Vec<Value> = p
        .materials
        .iter()
        .map(|m| json!({"id": m.id.0, "name": m.name}))
        .collect();
    let problems: Vec<String> = p.validate().into_iter().map(|x| x.message).collect();
    let mut data = json!({
        "name": p.name,
        "display_units": units_name(u),
        "file": state.file(),
        "can_undo": state.can_undo_redo().0,
        "can_redo": state.can_undo_redo().1,
        "parts": parts, "studies": studies, "materials": materials,
        "face_groups": face_groups, "cells": cells,
        "sections": sections, "edge_groups": edge_groups,
        "problems": problems,
    });
    crate::thin_report::add_project_data(p, &mut data);
    (
        format!(
            "Project '{}': {} part(s), {} study(ies).",
            p.name,
            p.parts.len(),
            p.studies.len()
        ),
        data,
    )
}

pub(crate) fn units_name(units: DisplayUnits) -> &'static str {
    match units {
        DisplayUnits::MmNMpa => "mm, N, MPa",
        DisplayUnits::Ips => "inch, pound-force, psi",
        DisplayUnits::Si => "m, N, Pa",
    }
}

fn dimension_name(dimension: &Dimension) -> &'static str {
    match dimension {
        Dimension::Solid3d => "3D solid",
        Dimension::PlaneStress { .. } => "2D plane stress",
        Dimension::PlaneStrain => "2D plane strain",
        Dimension::Axisymmetric => "2D axisymmetric",
    }
}

fn status_name(status: StudyStatus) -> &'static str {
    match status {
        StudyStatus::UpToDate => "up to date",
        StudyStatus::NeedsReRun => "needs re-run",
        StudyStatus::Running => "running",
        StudyStatus::Failed => "last run failed",
    }
}

fn import_part(state: &mut State, args: &Value) -> ToolResult {
    let path = Path::new(required_str(args, "path")?);
    let bytes =
        std::fs::read(path).map_err(|e| format!("Could not read {}: {e}", path.display()))?;
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("part.step")
        .to_string();
    let name = match optional_str(args, "name")? {
        Some(n) => n.to_string(),
        None => path
            .file_stem()
            .and_then(|n| n.to_str())
            .filter(|n| !n.is_empty())
            .unwrap_or("Part")
            .to_string(),
    };
    let imported = simplesim_mesh::import_cad(&file_name, &bytes).map_err(|e| e.to_string())?;
    let face_count = imported.faces.len();
    let make_study = state.project().studies.is_empty();
    let (part, study) = state
        .session
        .apply_group(format!("Import part '{name}'"), |group| {
            let part = group
                .apply(Command::AddPart {
                    name: name.clone(),
                    step: StepFile::new(file_name.clone(), bytes.clone()),
                    faces: imported.faces.clone(),
                    edges: imported.edges.clone(),
                })?
                .created
                .first()
                .copied()
                .ok_or_else(|| {
                    simplesim_core::CommandError::Rejected("The part was not added.".into())
                })?;
            let study = if make_study {
                group
                    .apply(Command::NewStudy {
                        name: "Study 1".into(),
                        dimension: Dimension::Solid3d,
                        part: Some(PartId(part)),
                        section: None,
                    })?
                    .created
                    .first()
                    .copied()
            } else {
                None
            };
            Ok((part, study))
        })
        .map_err(command_error)?;
    let note = if study.is_some() {
        " and made 'Study 1'"
    } else {
        ""
    };
    Ok((
        format!("Imported '{name}' ({face_count} faces){note}. See project_info for the faces."),
        json!({"part": part, "study": study, "faces": face_count}),
    ))
}

/// The command given to `apply_command` as JSON (a part cannot be added this way).
pub(crate) fn parse_command(args: &Value) -> Result<Command, String> {
    let command = present(args, "command")
        .ok_or_else(|| "\"command\" is missing. Give a command as a JSON object.".to_string())?;
    let command: Command = serde_json::from_value(command.clone())
        .map_err(|e| format!("That is not a known command: {e}"))?;
    if matches!(command, Command::AddPart { .. }) {
        return Err(
            "A part cannot be added from JSON because its CAD file is missing. \
                    Use import_part instead."
                .into(),
        );
    }
    crate::splits::refuse_written_pieces(&command, "add_split_line or add_split_point")?;
    if matches!(command, Command::ReplacePartGeometry { .. }) {
        return Err(
            "A part's CAD file cannot be replaced from JSON because the new file is \
             missing. Use simplesim-cli reimport or the app instead."
                .into(),
        );
    }
    if let Some(why) = command.refused_from_json() {
        return Err(why);
    }
    Ok(command)
}

fn apply_command(state: &mut State, args: &Value) -> ToolResult {
    let command = parse_command(args)?;
    applied(state, command)
}

/// Applies one command and shapes the reply.
fn applied(state: &mut State, command: Command) -> ToolResult {
    let outcome = state.session.apply(command).map_err(command_error)?;
    let mut text = format!("Done: {}.", outcome.description);
    for note in &outcome.notes {
        text.push(' ');
        text.push_str(note);
    }
    Ok((
        text,
        json!({"description": outcome.description, "created": outcome.created,
            "notes": outcome.notes}),
    ))
}

fn undo(state: &mut State) -> ToolResult {
    match state.session.undo() {
        Some(d) => Ok((format!("Undid: {d}."), json!({"description": d}))),
        None => Err("There is nothing to undo.".into()),
    }
}

fn redo(state: &mut State) -> ToolResult {
    match state.session.redo() {
        Some(d) => Ok((format!("Redid: {d}."), json!({"description": d}))),
        None => Err("There is nothing to redo.".into()),
    }
}

// ---------------------------------------------------------------------------------------
// Typed helpers

/// The command `add_fixture` applies (and the app's `add_fixture` suggests).
pub(crate) fn fixture_command(project: &Project, args: &Value) -> Result<Command, String> {
    let study = study_id(project, args)?;
    let target = match present(args, "edges") {
        Some(list) => edge_target(project, study, args, list)?,
        None => face_target(project, study, args)?,
    };
    let kind_name = required_str(args, "kind")?;
    let kind = match kind_name {
        "fixed" => FixtureKind::Fixed,
        "roller" => FixtureKind::Roller,
        "hinge" => FixtureKind::Hinge,
        "displacement" => {
            let axis = |key: &str| -> Result<Option<f64>, String> {
                present(args, key)
                    .map(|v| quantity(v, Quantity::Length, &format!("the displacement {key}")))
                    .transpose()
            };
            let (x, y, z) = (axis("x")?, axis("y")?, axis("z")?);
            if x.is_none() && y.is_none() && z.is_none() {
                return Err("A displacement needs at least one of x, y or z.".into());
            }
            FixtureKind::Displacement {
                x,
                y,
                z,
                system: crate::format7::system_arg(project, args)?,
            }
        }
        "cylindrical" => crate::format7::cylindrical(args)?,
        "elastic" => {
            match (
                present(args, "stiffness_per_area"),
                present(args, "stiffness_total"),
            ) {
                (Some(_), Some(_)) => {
                    return Err(
                        "Give either \"stiffness_per_area\" or \"stiffness_total\", not both."
                            .into(),
                    );
                }
                (Some(v), None) => {
                    let k = stiffness(v, StiffnessKind::PerArea, "the stiffness per area")?;
                    positive(k, "stiffness per area")?;
                    FixtureKind::Elastic {
                        stiffness_per_area: k,
                    }
                }
                (None, Some(v)) => {
                    let k = stiffness(v, StiffnessKind::Total, "the total stiffness")?;
                    positive(k, "total stiffness")?;
                    let area = target_area(project, &target)?;
                    FixtureKind::Elastic {
                        stiffness_per_area: k / area,
                    }
                }
                (None, None) => {
                    return Err("An elastic support needs \"stiffness_per_area\" or \
                         \"stiffness_total\" (value and unit)."
                        .into());
                }
            }
        }
        other => {
            return Err(format!(
                "Unknown fixture kind '{other}'. Use fixed, roller, hinge, displacement, elastic or cylindrical."
            ));
        }
    };
    let name = optional_str(args, "name")?.map_or_else(
        || default_fixture_name(kind_name).to_string(),
        str::to_string,
    );
    Ok(Command::AddFixture {
        study,
        name,
        target,
        kind,
    })
}

fn add_fixture(state: &mut State, args: &Value) -> ToolResult {
    let command = fixture_command(state.project(), args)?;
    applied(state, command)
}

fn default_fixture_name(kind: &str) -> &'static str {
    match kind {
        "roller" => "Roller support",
        "hinge" => "Hinge",
        "displacement" => "Set movement",
        "elastic" => "Spring",
        "cylindrical" => "Cylindrical fixture",
        _ => "Fixed support",
    }
}

/// The command `add_load` applies.
pub(crate) fn load_command(project: &Project, args: &Value) -> Result<Command, String> {
    let study = study_id(project, args)?;
    let kind_name = required_str(args, "kind")?;
    let (target, kind, default_name) = match kind_name {
        "force" => {
            let direction = match (present(args, "force"), present(args, "normal")) {
                (Some(_), Some(_)) => {
                    return Err("Give either \"force\" or \"normal\", not both.".into());
                }
                (Some(v), None) => ForceDirection::Vector {
                    force: vector(v, Quantity::Force, "the force")?,
                    system: crate::format7::system_arg(project, args)?,
                },
                (None, Some(v)) => ForceDirection::Normal {
                    magnitude: quantity(v, Quantity::Force, "the normal force")?,
                },
                (None, None) => {
                    return Err("A force needs \"force\" (x, y, z, unit) or \"normal\".".into());
                }
            };
            let distribution = match optional_str(args, "distribution")? {
                None | Some("total") => ForceDistribution::Total,
                Some("per_face") => ForceDistribution::PerFace,
                Some(other) => {
                    return Err(format!(
                        "Unknown distribution '{other}'. Use total or per_face."
                    ));
                }
            };
            (
                face_target(project, study, args)?,
                LoadKind::Force {
                    direction,
                    distribution,
                },
                "Force",
            )
        }
        "pressure" => (
            face_target(project, study, args)?,
            LoadKind::Pressure {
                value: crate::format7::magnitude_arg(project, args, "pressure", "pressure")?,
            },
            "Pressure",
        ),
        "force_per_area" => {
            let value =
                crate::format7::magnitude_arg(project, args, "force_per_area", "force per area")?;
            let direction = match crate::format7::direction_arg(args, "direction")? {
                None => simplesim_core::AreaDirection::Normal,
                Some(direction) => simplesim_core::AreaDirection::Vector {
                    direction,
                    system: crate::format7::system_arg(project, args)?,
                },
            };
            (
                face_target(project, study, args)?,
                LoadKind::ForcePerArea { value, direction },
                "Force per area",
            )
        }
        "centrifugal" => {
            let rpm = args
                .get("rpm")
                .and_then(Value::as_f64)
                .filter(|v| v.is_finite())
                .ok_or_else(|| "A centrifugal load needs \"rpm\" (a number).".to_string())?;
            let angular_acceleration = match present(args, "angular_acceleration") {
                None => 0.0,
                Some(v) => v.as_f64().filter(|v| v.is_finite()).ok_or_else(|| {
                    "\"angular_acceleration\" must be a number (rad/s²).".to_string()
                })?,
            };
            (
                Target::Body,
                LoadKind::Centrifugal {
                    rpm,
                    axis: crate::format7::spin_axis(project, study, args)?,
                    angular_acceleration,
                },
                "Spinning",
            )
        }
        "gravity" => {
            let kind = match present(args, "acceleration") {
                Some(v) => LoadKind::Gravity {
                    acceleration: vector(v, Quantity::Acceleration, "the acceleration")?,
                },
                None => LoadKind::standard_gravity(),
            };
            (Target::Body, kind, "Gravity")
        }
        "torque" => {
            let v = present(args, "torque")
                .ok_or_else(|| "A torque load needs \"torque\" (value, unit).".to_string())?;
            let value = quantity(v, Quantity::Moment, "the torque")?;
            if value <= 0.0 {
                return Err("The torque must be above zero. Use \"reverse\": true to turn it the other way.".into());
            }
            let target = face_target(project, study, args)?;
            let mut axis = torque_axis(project, &target, args)?;
            if args
                .get("reverse")
                .and_then(Value::as_bool)
                .unwrap_or(false)
            {
                let d = axis.direction;
                axis.direction = Vec3::new(-d.x, -d.y, -d.z);
            }
            (target, LoadKind::Torque { value, axis }, "Torque")
        }
        "bearing" => {
            let v = present(args, "bearing")
                .ok_or_else(|| "A bearing load needs \"bearing\" (x, y, z, unit).".to_string())?;
            let force = vector(v, Quantity::Force, "the bearing force")?;
            if force.length() == 0.0 {
                return Err("The bearing force must not be zero.".into());
            }
            (
                face_target(project, study, args)?,
                LoadKind::Bearing { force },
                "Bearing",
            )
        }
        "remote" => {
            let point = present(args, "point")
                .ok_or_else(|| "A remote load needs \"point\" (x, y, z, unit).".to_string())?;
            let point = vector(point, Quantity::Length, "the point")?;
            let force = present(args, "force")
                .map(|v| vector(v, Quantity::Force, "the force"))
                .transpose()?
                .unwrap_or_default();
            let moment = present(args, "moment")
                .map(|v| vector(v, Quantity::Moment, "the moment"))
                .transpose()?
                .unwrap_or_default();
            let mass = present(args, "mass")
                .map(|v| quantity(v, Quantity::Mass, "the mass"))
                .transpose()?;
            let connection = match optional_str(args, "connection")? {
                None | Some("rigid") => RemoteConnection::Rigid,
                Some("flexible") => RemoteConnection::Flexible,
                Some(other) => {
                    return Err(format!(
                        "Unknown connection '{other}'. Use rigid or flexible."
                    ));
                }
            };
            (
                face_target(project, study, args)?,
                LoadKind::Remote {
                    point,
                    force,
                    moment,
                    mass,
                    connection,
                },
                "Remote load",
            )
        }
        other => {
            return Err(format!(
                "Unknown load kind '{other}'. Use force, pressure, gravity, torque, bearing, remote, force_per_area or centrifugal \
                 (other loads: use apply_command)."
            ));
        }
    };
    let name = optional_str(args, "name")?
        .unwrap_or(default_name)
        .to_string();
    Ok(Command::AddLoad {
        study,
        name,
        target,
        kind,
    })
}

fn add_load(state: &mut State, args: &Value) -> ToolResult {
    let command = load_command(state.project(), args)?;
    applied(state, command)
}

/// Which stiffness a value is.
enum StiffnessKind {
    /// Force per length, per area.
    PerArea,
    /// Force per length.
    Total,
}

/// Reads a stiffness with its unit and returns it in N/mm³ or N/mm.
fn stiffness(v: &Value, kind: StiffnessKind, what: &str) -> Result<f64, String> {
    let (units, example): (&[(&str, f64)], &str) = match kind {
        StiffnessKind::PerArea => (
            &[
                ("N/mm3", 1.0),
                ("N/mm^3", 1.0),
                ("N/mm³", 1.0),
                ("lbf/in3", 4.4482216152605 / 25.4_f64.powi(3)),
                ("lbf/in^3", 4.4482216152605 / 25.4_f64.powi(3)),
                ("lbf/in³", 4.4482216152605 / 25.4_f64.powi(3)),
                ("N/m3", 1e-9),
                ("N/m^3", 1e-9),
                ("N/m³", 1e-9),
            ],
            "N/mm3, lbf/in3, N/m3",
        ),
        StiffnessKind::Total => (
            &[
                ("N/mm", 1.0),
                ("lbf/in", 4.4482216152605 / 25.4),
                ("N/m", 1e-3),
            ],
            "N/mm, lbf/in, N/m",
        ),
    };
    let obj = v.as_object().ok_or_else(|| {
        format!(
            "Give {what} like {{\"value\": 1, \"unit\": \"{}\"}}.",
            example.split(',').next().unwrap_or("")
        )
    })?;
    let value = obj
        .get("value")
        .and_then(Value::as_f64)
        .filter(|v| v.is_finite())
        .ok_or_else(|| format!("The \"value\" of {what} is missing or is not a number."))?;
    let unit = obj
        .get("unit")
        .and_then(Value::as_str)
        .ok_or_else(|| format!("The \"unit\" of {what} is missing. Use one of: {example}."))?;
    let factor = units
        .iter()
        .find(|(u, _)| *u == unit)
        .map(|(_, f)| *f)
        .ok_or_else(|| format!("The unit '{unit}' does not fit {what}. Use one of: {example}."))?;
    Ok(value * factor)
}

fn positive(value: f64, what: &str) -> Result<(), String> {
    if value > 0.0 {
        Ok(())
    } else {
        Err(format!("The {what} must be above zero."))
    }
}

/// The total area (mm²) of the faces a target covers.
fn target_area(project: &Project, target: &Target) -> Result<f64, String> {
    let (part, ids): (PartId, Vec<FaceId>) = match target {
        Target::Faces { part, faces } => (*part, faces.clone()),
        Target::FaceGroup { group } => {
            let g = project
                .face_group(*group)
                .ok_or_else(|| "That face group does not exist.".to_string())?;
            (g.part, g.faces.clone())
        }
        _ => return Err("A total stiffness needs faces.".into()),
    };
    let area: f64 = project
        .part(part)
        .map(|p| {
            p.faces
                .iter()
                .filter(|f| ids.contains(&f.id))
                .map(|f| f.area)
                .sum()
        })
        .unwrap_or(0.0);
    if area > 0.0 {
        Ok(area)
    } else {
        Err("The faces have no area to share the stiffness over.".into())
    }
}

/// The axis of a torque from the `axis` argument.
fn torque_axis(project: &Project, target: &Target, args: &Value) -> Result<Axis, String> {
    let spec = present(args, "axis").ok_or_else(|| {
        "A torque needs \"axis\": {\"from_face\": true} or {\"direction\": \"z\", \"point\": {...}}."
            .to_string()
    })?;
    if spec.get("from_face").and_then(Value::as_bool) == Some(true) {
        let (part, ids): (PartId, Vec<FaceId>) = match target {
            Target::Faces { part, faces } => (*part, faces.clone()),
            Target::FaceGroup { group } => {
                let g = project
                    .face_group(*group)
                    .ok_or_else(|| "That face group does not exist.".to_string())?;
                (g.part, g.faces.clone())
            }
            _ => return Err("The axis from a face needs faces.".into()),
        };
        let faces: Vec<&simplesim_core::Face> = project
            .part(part)
            .map(|p| p.faces.iter().filter(|f| ids.contains(&f.id)).collect())
            .unwrap_or_default();
        if let Some(flat) = faces
            .iter()
            .find(|f| f.kind != simplesim_core::FaceKind::Cylinder || f.axis.is_none())
        {
            return Err(format!(
                "Face {} is not round, so it has no axis. Pick round faces only, or give \
                 \"direction\" and \"point\" instead.",
                flat.id.0
            ));
        }
        let axes: Vec<Axis> = faces.iter().filter_map(|f| f.axis).collect();
        let axis = axes
            .first()
            .copied()
            .ok_or_else(|| "Pick a round face for the axis.".to_string())?;
        let direction = axis
            .direction
            .normalized()
            .ok_or_else(|| "The round face has no usable axis.".to_string())?;
        for other in &axes[1..] {
            let same_way = other
                .direction
                .normalized()
                .is_some_and(|d| d.cross(direction).length() < 1e-6);
            let offset = other.origin.minus(axis.origin);
            if !same_way || offset.cross(direction).length() > 1e-3 {
                return Err(
                    "The round faces do not share one axis. Pick faces of one hole \
                     or give \"direction\" and \"point\" instead."
                        .into(),
                );
            }
        }
        return Ok(Axis {
            origin: axis.origin,
            direction,
        });
    }
    let direction = match spec.get("direction").and_then(Value::as_str) {
        Some("x" | "X") => Vec3::new(1.0, 0.0, 0.0),
        Some("y" | "Y") => Vec3::new(0.0, 1.0, 0.0),
        Some("z" | "Z") => Vec3::new(0.0, 0.0, 1.0),
        _ => {
            return Err("The axis \"direction\" must be \"x\", \"y\" or \"z\".".into());
        }
    };
    let origin = match spec.get("point").filter(|v| !v.is_null()) {
        Some(p) => vector(p, Quantity::Length, "the axis point")?,
        None => Vec3::new(0.0, 0.0, 0.0),
    };
    Ok(Axis { origin, direction })
}

/// What `set_material` does: point the study at a material already in the project, or
/// add a new one (built-in or custom) and point the study at it.
pub(crate) enum MaterialChoice {
    /// One command: `SetStudyMaterial` with an existing material.
    Existing(Command),
    /// Add `material`, then set it on `study` (one undo step).
    New {
        /// The study.
        study: StudyId,
        /// The material to add.
        material: Material,
    },
}

/// Reads the arguments of `set_material`.
pub(crate) fn material_choice(project: &Project, args: &Value) -> Result<MaterialChoice, String> {
    let study = study_id(project, args)?;
    let chosen = [
        present(args, "library").is_some(),
        present(args, "material_id").is_some(),
        present(args, "custom").is_some(),
    ];
    if chosen.iter().filter(|c| **c).count() != 1 {
        return Err("Give exactly one of \"library\", \"material_id\" or \"custom\".".into());
    }
    if let Some(id) = present(args, "material_id") {
        let id = id
            .as_u64()
            .ok_or_else(|| "\"material_id\" must be a whole number.".to_string())?;
        return Ok(MaterialChoice::Existing(Command::SetStudyMaterial {
            study,
            material: Some(MaterialId(id)),
        }));
    }
    let material = if let Some(name) = optional_str(args, "library")? {
        find_builtin(name)?
    } else {
        custom_material(present(args, "custom").unwrap_or(&Value::Null))?
    };
    Ok(MaterialChoice::New { study, material })
}

/// The undo label of adding and setting a new material.
pub(crate) fn set_material_label(material: &Material) -> String {
    format!("Set material to '{}'", material.name)
}

fn set_material(state: &mut State, args: &Value) -> ToolResult {
    let (study, material) = match material_choice(state.project(), args)? {
        MaterialChoice::Existing(command) => return applied(state, command),
        MaterialChoice::New { study, material } => (study, material),
    };
    let label = set_material_label(&material);
    state
        .session
        .apply_group(label.clone(), |group| {
            let (id, _) = project_material(group, &material)?;
            group.apply(Command::SetStudyMaterial {
                study,
                material: Some(id),
            })?;
            Ok(id.0)
        })
        .map(|id| (format!("Done: {label}."), json!({"material": id})))
        .map_err(command_error)
}

/// Finds a built-in material by name: an exact match (any letter case), else the one
/// material whose name contains the text. Several matches is an error listing them.
pub(crate) fn find_builtin(name: &str) -> Result<Material, String> {
    let library = builtin_materials();
    let wanted = name.trim().to_lowercase();
    if let Some((_, m)) = library
        .iter()
        .find(|(_, m)| m.name.to_lowercase() == wanted)
    {
        return Ok(m.clone());
    }
    let found: Vec<&Material> = library
        .iter()
        .map(|(_, m)| m)
        .filter(|m| !wanted.is_empty() && m.name.to_lowercase().contains(&wanted))
        .collect();
    match found.as_slice() {
        [one] => Ok((*one).clone()),
        [] => {
            let names: Vec<&str> = library.iter().map(|(_, m)| m.name.as_str()).collect();
            Err(format!(
                "There is no built-in material called '{name}'. The built-in materials are: {}.",
                names.join("; ")
            ))
        }
        many => {
            let names: Vec<&str> = many.iter().map(|m| m.name.as_str()).collect();
            Err(format!(
                "'{name}' fits more than one built-in material: {}. Give the full name.",
                names.join("; ")
            ))
        }
    }
}

pub(crate) fn custom_material(v: &Value) -> Result<Material, String> {
    let obj = v
        .as_object()
        .ok_or_else(|| "\"custom\" must be an object.".to_string())?;
    let get = |key: &str| obj.get(key).filter(|v| !v.is_null());
    let name = get("name")
        .and_then(Value::as_str)
        .ok_or_else(|| "The material needs a \"name\".".to_string())?
        .to_string();
    let need = |key: &str| get(key).ok_or_else(|| format!("The material needs \"{key}\"."));
    let orthotropic = get("orthotropic").map(orthotropic_values).transpose()?;
    let (youngs_modulus, poisson_ratio) = match &orthotropic {
        Some(o) => (o.e1, o.nu12),
        None => (
            quantity(need("youngs_modulus")?, Quantity::Stress, "Young's modulus")?,
            need("poisson_ratio")?
                .as_f64()
                .ok_or_else(|| "\"poisson_ratio\" must be a number.".to_string())?,
        ),
    };
    let density = quantity(need("density")?, Quantity::Density, "the density")?;
    let strength = |key: &str, what: &str| {
        get(key)
            .map(|v| quantity(v, Quantity::Stress, what))
            .transpose()
    };
    Ok(Material {
        orthotropic,
        id: MaterialId(0),
        name,
        youngs_modulus,
        poisson_ratio,
        density,
        yield_strength: strength("yield_strength", "the yield strength")?,
        ultimate_strength: strength("ultimate_strength", "the ultimate strength")?,
        compressive_strength: strength("compressive_strength", "the compressive strength")?,
        notes: String::new(),
        source: MaterialSource::User,
    })
}

/// Reads the nine orthotropic values: E1..E3 and G12..G23 with units, ν12..ν23 numbers.
fn orthotropic_values(v: &Value) -> Result<Orthotropic, String> {
    let obj = v
        .as_object()
        .ok_or_else(|| "\"orthotropic\" must be an object.".to_string())?;
    let modulus = |key: &str| -> Result<f64, String> {
        let v = obj
            .get(key)
            .filter(|v| !v.is_null())
            .ok_or_else(|| format!("The orthotropic values need \"{key}\"."))?;
        quantity(v, Quantity::Stress, key)
    };
    let ratio = |key: &str| -> Result<f64, String> {
        obj.get(key)
            .and_then(Value::as_f64)
            .ok_or_else(|| format!("The orthotropic values need \"{key}\" (a number)."))
    };
    Ok(Orthotropic {
        e1: modulus("e1")?,
        e2: modulus("e2")?,
        e3: modulus("e3")?,
        g12: modulus("g12")?,
        g13: modulus("g13")?,
        g23: modulus("g23")?,
        nu12: ratio("nu12")?,
        nu13: ratio("nu13")?,
        nu23: ratio("nu23")?,
    })
}

/// The command `update_material` applies.
pub(crate) fn update_material_command(project: &Project, args: &Value) -> Result<Command, String> {
    let id = present(args, "material_id")
        .and_then(Value::as_u64)
        .ok_or_else(|| "\"material_id\" must be a whole number.".to_string())?;
    let id = MaterialId(id);
    let old = project
        .material(id)
        .ok_or_else(|| format!("There is no material with id {}.", id.0))?;
    let source = old.source.clone();
    let notes = old.notes.clone();
    let mut material = custom_material(present(args, "material").unwrap_or(&Value::Null))?;
    material.source = source;
    material.notes = notes;
    Ok(Command::UpdateMaterial { id, material })
}

fn update_material(state: &mut State, args: &Value) -> ToolResult {
    let command = update_material_command(state.project(), args)?;
    applied(state, command)
}

fn part_axis(args: &Value, key: &str, default: PartAxis) -> Result<PartAxis, String> {
    match optional_str(args, key)? {
        None => Ok(default),
        Some("x" | "X") => Ok(PartAxis::X),
        Some("y" | "Y") => Ok(PartAxis::Y),
        Some("z" | "Z") => Ok(PartAxis::Z),
        Some(other) => Err(format!(
            "Unknown axis '{other}' for \"{key}\". Use x, y or z."
        )),
    }
}

/// The command `set_material_orientation` applies.
pub(crate) fn orientation_command(project: &Project, args: &Value) -> Result<Command, String> {
    let study = study_id(project, args)?;
    let s = project
        .study(study)
        .ok_or_else(|| format!("There is no study with id {}.", study.0))?;
    let cell = s.material_cell;
    // The part a face or an edge is on, and, with "part", the part that gets the
    // directions of its own.
    let own_part = present(args, "part")
        .map(|_| crate::assembly_tools::study_part(project, study, args))
        .transpose()?;
    let orientation = match required_str(args, "source")? {
        "part_axes" => OrientationSource::PartAxes {
            direction1: part_axis(args, "direction1", PartAxis::X)?,
            stacked: part_axis(args, "stacked", PartAxis::Z)?,
        },
        "edge" => {
            // Which part's own axes an edge direction is stored in must be clear.
            let part = Some(crate::assembly_tools::study_part(project, study, args)?);
            let d = present(args, "edge_direction")
                .and_then(Value::as_object)
                .ok_or_else(|| "Source edge needs \"edge_direction\" (x, y, z).".to_string())?;
            let c = |k: &str| -> Result<f64, String> {
                d.get(k)
                    .and_then(Value::as_f64)
                    .filter(|v| v.is_finite())
                    .ok_or_else(|| {
                        format!("\"edge_direction\" needs \"{k}\" as a number (give x, y and z).")
                    })
            };
            let now = simplesim_core::Vec3::new(c("x")?, c("y")?, c("z")?);
            // Given as the edge lies now; stored in the part's own axes.
            let stands = part.and_then(|id| project.part(id));
            OrientationSource::Edge {
                direction: stands.map_or(now, |p| p.own_direction(now)),
                stacked: part_axis(args, "stacked", PartAxis::Z)?,
            }
        }
        "face" => {
            let part = crate::assembly_tools::study_part(project, study, args)?;
            let face = present(args, "face")
                .and_then(Value::as_u64)
                .and_then(|n| u32::try_from(n).ok())
                .ok_or_else(|| "Source face needs \"face\" (a face number).".to_string())?;
            let normal_is = match optional_str(args, "normal_is")? {
                None | Some("direction3") => NormalIs::Direction3,
                Some("direction1") => NormalIs::Direction1,
                Some(other) => {
                    return Err(format!(
                        "Unknown \"normal_is\" '{other}'. Use direction1 or direction3."
                    ));
                }
            };
            let default_other = match normal_is {
                NormalIs::Direction3 => PartAxis::X,
                NormalIs::Direction1 => PartAxis::Z,
            };
            OrientationSource::Face {
                part,
                face: Some(FaceId(face)),
                normal_is,
                other: part_axis(args, "other", default_other)?,
            }
        }
        other => {
            return Err(format!(
                "Unknown source '{other}'. Use part_axes, edge or face."
            ));
        }
    };
    Ok(match own_part {
        Some(part) => {
            let (material, _) = project
                .part_material(s, part)
                .ok_or_else(|| "Choose a material for the part or the study first.".to_string())?;
            Command::SetPartMaterial {
                study,
                part,
                material: Some(material.id),
                orientation: Some(orientation),
            }
        }
        None => Command::SetMaterialOrientation { cell, orientation },
    })
}

fn set_material_orientation(state: &mut State, args: &Value) -> ToolResult {
    let command = orientation_command(state.project(), args)?;
    let (message, mut data) = applied(state, command)?;
    let project = state.project();
    let study = study_id(project, args)?;
    // As they point now, on the given part (or the study's first).
    let part = match present(args, "part") {
        Some(v) => Some(crate::assembly_tools::part_named(project, v)?),
        None => project.study(study).and_then(|s| s.part),
    };
    let now = project
        .study(study)
        .zip(part)
        .and_then(|(s, id)| project.part_directions(s, id));
    if let Some(o) = now
        && let Some(obj) = data.as_object_mut()
    {
        let v = |d: simplesim_core::Vec3| json!({"x": d.x, "y": d.y, "z": d.z});
        obj.insert(
            "directions".into(),
            json!({"direction1": v(o.direction1), "direction2": v(o.direction2), "direction3": v(o.direction3)}),
        );
    }
    Ok((message, data))
}

/// The command `set_solver_settings` applies.
pub(crate) fn solver_settings_command(project: &Project, args: &Value) -> Result<Command, String> {
    let study = study_id(project, args)?;
    let mut settings = project
        .study(study)
        .map(|s| s.solver_settings.clone())
        .unwrap_or_default();
    settings.free_parts = match required_str(args, "free_parts")? {
        "stop" => FreeParts::Stop,
        "soft_springs" => FreeParts::SoftSprings,
        "inertia_relief" => FreeParts::InertiaRelief,
        other => {
            return Err(format!(
                "Unknown setting '{other}'. Use stop, soft_springs or inertia_relief."
            ));
        }
    };
    Ok(Command::SetSolverSettings { study, settings })
}

fn set_solver_settings(state: &mut State, args: &Value) -> ToolResult {
    let command = solver_settings_command(state.project(), args)?;
    applied(state, command)
}

/// The command `set_mesh` applies.
pub(crate) fn mesh_command(project: &Project, args: &Value) -> Result<Command, String> {
    let study = study_id(project, args)?;
    let current: MeshSettings = project
        .study(study)
        .and_then(|s| project.mesh_cell(s.mesh_cell))
        .map(|c| c.settings.clone())
        .ok_or_else(|| "The study has no mesh settings.".to_string())?;
    let mut settings = current;
    if let Some(q) = optional_str(args, "quality")? {
        settings.element = match q {
            "draft" => ElementOrder::Linear,
            "high" => ElementOrder::Quadratic,
            other => return Err(format!("Unknown quality '{other}'. Use draft or high.")),
        };
    }
    if let Some(q) = optional_str(args, "shell_quality")? {
        settings.draft_shells = match q {
            "draft" => true,
            "high" => false,
            other => return Err(format!("Unknown quality '{other}'. Use draft or high.")),
        };
    }
    match present(args, "size") {
        None => {}
        Some(Value::String(s)) if s == "auto" => settings.size = MeshSize::Auto,
        Some(v) => {
            let size = quantity(v, Quantity::Length, "the element size")?;
            if size <= 0.0 {
                return Err("The element size must be more than 0.".into());
            }
            settings.size = MeshSize::Value { size };
        }
    }
    Ok(Command::SetMeshSettings { study, settings })
}

fn set_mesh(state: &mut State, args: &Value) -> ToolResult {
    let command = mesh_command(state.project(), args)?;
    applied(state, command)
}

// ---------------------------------------------------------------------------------------
// Cells and duplicate study

fn cell_kind(args: &Value) -> Result<CellKind, String> {
    match required_str(args, "cell")? {
        "geometry" => Ok(CellKind::Geometry),
        "material" => Ok(CellKind::Material),
        "mesh" => Ok(CellKind::Mesh),
        "fixtures" => Ok(CellKind::Fixtures),
        "loads" => Ok(CellKind::Loads),
        other => Err(format!(
            "Unknown cell '{other}'. Use geometry, material, mesh, fixtures or loads."
        )),
    }
}

/// The command `link_cell` (`link` true) or `copy_cell` applies.
pub(crate) fn cell_pair_command(
    project: &Project,
    args: &Value,
    link: bool,
) -> Result<Command, String> {
    let from = study_id_at(project, args, "from")?;
    let to = study_id_at(project, args, "to")?;
    let cell = cell_kind(args)?;
    let command = if link {
        Command::LinkCell {
            from_study: from,
            to_study: to,
            cell,
        }
    } else {
        Command::CopyCell {
            from_study: from,
            to_study: to,
            cell,
        }
    };
    Ok(command)
}

/// `link_cell` (`link` true) or `copy_cell`.
fn cell_pair(state: &mut State, args: &Value, link: bool) -> ToolResult {
    let command = cell_pair_command(state.project(), args, link)?;
    applied(state, command)
}

/// The command `unlink_cell` applies.
pub(crate) fn unlink_cell_command(project: &Project, args: &Value) -> Result<Command, String> {
    let study = study_id(project, args)?;
    let cell = cell_kind(args)?;
    Ok(Command::UnlinkCell { study, cell })
}

fn unlink_cell(state: &mut State, args: &Value) -> ToolResult {
    let command = unlink_cell_command(state.project(), args)?;
    applied(state, command)
}

/// The command `duplicate_study` applies.
pub(crate) fn duplicate_study_command(project: &Project, args: &Value) -> Result<Command, String> {
    let study = study_id(project, args)?;
    let name = required_str(args, "name")?.to_string();
    Ok(Command::DuplicateStudy { study, name })
}

fn duplicate_study(state: &mut State, args: &Value) -> ToolResult {
    let command = duplicate_study_command(state.project(), args)?;
    applied(state, command)
}

// ---------------------------------------------------------------------------------------
// Run and results

fn run_study(state: &mut State, args: &Value) -> ToolResult {
    let study = study_id(state.project(), args)?;
    let control = RunControl::new();
    let results = crate::design_run::solve_study(state.project(), study, &control)
        .map_err(|e| e.to_string())?;
    let hash = study_inputs_hash(state.project(), study).unwrap_or_default();
    let summary = summarize(state.units(), state.project(), study, &results);
    state.results.insert(study.0, (hash, results));
    Ok(("The study ran. ".to_string() + &headline(&summary), summary))
}

fn run_design_study(state: &mut State, args: &Value) -> ToolResult {
    let id = crate::design_run::find_design_study(state.project(), args)?;
    let control = RunControl::new();
    let rows = crate::design_run::run_table(state.project(), id, &control)?;
    let (text, json_rows) = (
        crate::design_run::table_text(state.project(), id, &rows),
        crate::design_run::rows_json(state.project(), id, &rows),
    );
    // The table is recorded as one undo step (the runs' results are not kept).
    state
        .session
        .apply_group("Run design study", |g| {
            for (index, row) in rows.iter().enumerate() {
                g.apply(Command::RecordDesignRow {
                    id,
                    index,
                    row: row.clone(),
                })?;
            }
            Ok(())
        })
        .map_err(command_error)?;
    let project = state.project();
    let note = project
        .design_study(id)
        .and_then(|ds| simplesim_core::design_table::adaptive_off_note(project, ds));
    Ok((text, json!({"rows": json_rows, "note": note})))
}

/// The `results_summary` reply.
pub(crate) fn results_summary(state: &dyn Reader, args: &Value) -> ToolResult {
    if present(args, "fine_model").is_some() {
        let (text, data) = crate::fine_tools::results(state, args)?;
        return Ok((format!("Read from the fine model. {text}"), data));
    }
    let study = study_id(state.project(), args)?;
    let results = state.fresh_results(study)?;
    let summary = summarize(state.units(), state.project(), study, results);
    Ok((headline(&summary), summary))
}

fn headline(summary: &Value) -> String {
    let get = |k: &str| {
        let v = &summary[k];
        format!(
            "{} {}",
            v["value"]
                .as_f64()
                .map_or("?".to_string(), |x| format!("{x:.6}")),
            v["unit"].as_str().unwrap_or("")
        )
    };
    let mut text = format!(
        "Maximum von Mises stress {}; maximum displacement {}.",
        get("max_von_mises"),
        get("max_displacement")
    );
    for w in summary["warnings"].as_array().into_iter().flatten() {
        text.push_str(" WARNING: ");
        text.push_str(w.as_str().unwrap_or_default());
    }
    for m in summary["adaptive"]["messages"]
        .as_array()
        .into_iter()
        .flatten()
    {
        text.push(' ');
        text.push_str(m.as_str().unwrap_or_default());
    }
    text
}

fn summarize(units: DisplayUnits, project: &Project, study: StudyId, r: &RunResults) -> Value {
    let max = |v: &[f64]| v.iter().copied().fold(0.0_f64, f64::max);
    let mesh = &r.mesh;
    let (fos, fos_note) = match r.lowest_factor_of_safety() {
        Some(min) => {
            if min.is_finite() {
                (
                    json!(min),
                    "Minimum factor of safety (yield strength / von Mises).",
                )
            } else {
                (
                    Value::Null,
                    "No limit: there is no stress anywhere in the part.",
                )
            }
        }
        None => (
            Value::Null,
            "Not available: the material has no yield strength.",
        ),
    };
    let checks: Vec<Value> = r
        .checks
        .lines()
        .into_iter()
        .map(|l| json!({"ok": l.ok, "text": l.text}))
        .collect();
    let name = project.study(study).map(|s| s.name.clone());
    // Per fixture: force and moment about the origin (2D: same rules as the total).
    let reactions: Vec<Value> = r
        .reactions
        .iter()
        .map(|x| {
            let mut row = json!({
                "fixture": x.fixture.0,
                "name": x.name,
                "force": shown_vec(units, Quantity::Force, x.force),
                "moment_about_origin": shown_vec(units, Quantity::Moment, x.moment),
            });
            // In the fixture's own directions (issue #301).
            match x.own {
                Some(simplesim_core::run::OwnReaction::Axes { system, force }) => {
                    row["own_directions"] = json!({
                        "coordinate_system": system.0,
                        "force": shown_vec(units, Quantity::Force, force),
                    });
                }
                Some(simplesim_core::run::OwnReaction::Cylindrical {
                    radial,
                    torque,
                    axial,
                }) => {
                    row["own_directions"] = json!({
                        "radial_force": shown(units, Quantity::Force, radial),
                        "torque_about_axis": shown(units, Quantity::Moment, torque),
                        "axial_force": shown(units, Quantity::Force, axial),
                    });
                }
                None => {}
            }
            row
        })
        .collect();
    // The passes of adaptive meshing; null when it is off.
    let adaptive = r.adaptive.as_ref().map(|a| {
        let passes: Vec<Value> = a
            .passes
            .iter()
            .map(|p| {
                json!({
                    "pass": p.pass,
                    "nodes": p.nodes,
                    "elements": p.elements,
                    "unknowns": p.equations,
                    "estimated_error_percent": p.error_percent,
                    "estimated_error_percent_with_nothing_left_out": p.error_percent_all,
                    "error_at_highest_stress_percent": p.peak_error_percent,
                    "max_von_mises": shown(units, Quantity::Stress, p.max_von_mises),
                    "max_displacement": shown(units, Quantity::Length, p.max_displacement),
                    "seconds": p.seconds,
                })
            })
            .collect();
        json!({
            "target_reached": a.reached_target(),
            "maximum_stress_is_reliable": !a.maximum_is_unreliable(),
            "stop_reason": a.stop_text(units),
            "sharp_corners": a.sharp_corners.iter().map(|c| json!({
                "message": c.message(units),
                "position_mm": {"x": c.position[0], "y": c.position[1], "z": c.position[2]},
            })).collect::<Vec<_>>(),
            "messages": a.messages(units),
            "passes": passes,
        })
    });
    let assembly =
        (r.assembly.as_deref()).map(|a| crate::assembly_report::results_data(project, a));
    let thin = (r.thin.as_deref()).map(|t| crate::thin_report::results_data(project, t));
    let mut out = json!({
        "study": {"id": study.0, "name": name},
        "assembly": assembly,
        "adaptive": adaptive,
        "mesh": {
            "element": mesh.element_name(),
            "elements": mesh.element_count(),
            "nodes": mesh.nodes.len(),
            "notes": mesh.notes,
        },
        "max_von_mises": shown(units, Quantity::Stress, r.highest_von_mises()),
        "max_displacement": shown(units, Quantity::Length, max(&r.displacement_magnitude())),
        "min_factor_of_safety": {"value": fos, "note": fos_note},
        "applied_total": shown_vec(units, Quantity::Force, r.applied_total),
        "reaction_total": shown_vec(units, Quantity::Force, r.reaction_total),
        "reactions": reactions,
        "max_equivalent_strain": {
            "value": max(&r.equivalent_strain()),
            "unit": "none",
            "note": "Von Mises equivalent strain sqrt(2/3 e':e') (no unit); strains use engineering shears.",
        },
        "checks": checks,
        "all_checks_ok": r.checks.all_ok(),
        "mesh_seconds": r.mesh_seconds,
        "solve_seconds": r.solve_seconds,
    });
    if let Some(note) = r.units_note(units) {
        out["units_note"] = json!(note);
    }
    // Studies of solids only reply as before.
    if let Some(thin) = thin {
        out["warnings"] = thin["warnings"].clone();
        out["shells_and_beams"] = thin;
    }
    out
}

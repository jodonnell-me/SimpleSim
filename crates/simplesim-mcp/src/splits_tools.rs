//! The MCP tools for split lines, split points and adaptive meshing (issue #333). Each
//! builds one core Command.

use crate::splits;
use crate::tools::{present, required_str, study_id, study_schema, tool};
use crate::units::quantity;
use serde_json::{Value, json};
use simplesim_core::split::{SplitLineKind, SplitPointPlace};
use simplesim_core::{AdaptiveSettings, Command, Project, Quantity};

/// The tools that change the project.
pub(crate) const CHANGING: [&str; 7] = [
    "add_split_line",
    "update_split_line",
    "add_split_point",
    "update_split_point",
    "delete_split",
    "set_adaptive_meshing",
    "set_design_study_adaptive",
];

pub(crate) fn definitions() -> Vec<Value> {
    let kind_schema = json!({"type": "object", "description":
        "How to divide: {\"type\": \"plane\", \"faces\": [3], \"plane\": {\"type\": \"axis\", \"axis\": \"x\", \"position\": 40}} (or a plane parallel to a flat face: {\"type\": \"parallel\", \"to\": 2, \"distance\": 10}); {\"type\": \"circle\", \"face\": 3, \"centre\": {\"x\": 0, \"y\": 0, \"z\": 0}, \"diameter\": 20}; {\"type\": \"line\", \"face\": 3, \"from\": {x,y,z}, \"to\": {x,y,z}}; {\"type\": \"offset\", \"face\": 3, \"edge\": 5, \"distance\": 10}."});
    let place_schema = json!({"type": "object", "description":
        "Where on the edge of the 2D shape: {\"edge\": 2, \"from\": \"start\"|\"end\", \"at\": {\"type\": \"distance\", \"distance\": 10}} or \"at\": {\"type\": \"percent\", \"percent\": 25}."});
    let unit = json!({"type": "string",
        "description": "The unit of the lengths given: mm (default), cm, m or in."});
    let pieces = "Give only the split: SimpleSim works out the pieces. Loads and fixtures on a divided face stay on all its pieces; list_splits gives the pieces' ids. One undo step.";
    vec![
        tool(
            "add_split_line",
            &format!(
                "Divides faces of a part, so that a load or fixture can act on a part of a face. The shape does not change. {pieces}"
            ),
            json!({"part": {"type": "integer", "description": "May be left out with one part."},
                   "name": {"type": "string"}, "kind": kind_schema, "length_unit": unit}),
            &["kind"],
        ),
        tool(
            "update_split_line",
            &format!("Changes a split line. {pieces}"),
            json!({"id": {"type": "integer"}, "kind": kind_schema, "length_unit": unit}),
            &["id", "kind"],
        ),
        tool(
            "add_split_point",
            &format!("Divides an edge of a 2D shape at a point. {pieces}"),
            json!({"section": {"type": "integer", "description": "May be left out with one 2D shape."},
                   "name": {"type": "string"}, "place": place_schema, "length_unit": unit}),
            &["place"],
        ),
        tool(
            "update_split_point",
            &format!("Moves a split point. {pieces}"),
            json!({"id": {"type": "integer"}, "place": place_schema, "length_unit": unit}),
            &["id", "place"],
        ),
        tool(
            "delete_split",
            "Deletes a split line or split point. One undo step.",
            json!({"id": {"type": "integer"}}),
            &["id"],
        ),
        tool(
            "list_splits",
            "The split lines and split points, and every piece with its id, area or length, centre and the face or edge it is a piece of (mm, mm²). Changes nothing.",
            json!({}),
            &[],
        ),
        tool(
            "set_adaptive_meshing",
            "Turns adaptive meshing of a study on or off: the run is repeated with a finer mesh where the estimated error is large, until the target error, the pass limit or the node limit. Turning it on also selects high quality elements. Read the passes, why it stopped and any sharp-corner notes with results_summary. One undo step.",
            json!({
                "study": study_schema(),
                "on": {"type": "boolean"},
                "target_percent": {"type": "number", "description": "Estimated overall error to reach, in % (default 5)."},
                "max_passes": {"type": "integer", "description": "Default 5."},
                "max_nodes": {"type": "integer", "description": "Default 300000."},
            }),
            &["on"],
        ),
        tool(
            "set_design_study_adaptive",
            "Sets whether each run of a design study uses adaptive meshing, when its study does (on at first). A change clears the table. One undo step.",
            json!({"design_study": {"description": "The design study's id or name."},
                   "on": {"type": "boolean"}}),
            &["design_study", "on"],
        ),
    ]
}

/// Turns the lengths of a split's arguments into mm.
fn to_mm(value: &mut Value, key: &str, factor: f64) {
    match value {
        Value::Object(map) => {
            for (k, v) in map {
                to_mm(v, k, factor);
            }
        }
        Value::Number(n) => {
            if matches!(key, "diameter" | "position" | "distance" | "x" | "y" | "z")
                && let Some(v) = n.as_f64()
            {
                *value = json!(v * factor);
            }
        }
        _ => {}
    }
}

/// `args[key]` with its lengths in mm.
fn in_mm(args: &Value, key: &str) -> Result<Value, String> {
    let mut value = present(args, key)
        .ok_or_else(|| format!("\"{key}\" is missing."))?
        .clone();
    if let Some(unit) = present(args, "length_unit") {
        let factor = quantity(
            &json!({"value": 1.0, "unit": unit}),
            Quantity::Length,
            "a length",
        )?;
        to_mm(&mut value, key, factor);
    }
    Ok(value)
}

fn kind(args: &Value) -> Result<SplitLineKind, String> {
    serde_json::from_value(in_mm(args, "kind")?)
        .map_err(|e| format!("\"kind\" is not understood: {e}."))
}

fn place(args: &Value) -> Result<SplitPointPlace, String> {
    serde_json::from_value(in_mm(args, "place")?)
        .map_err(|e| format!("\"place\" is not understood: {e}."))
}

fn id(args: &Value, key: &str) -> Result<Option<u64>, String> {
    match present(args, key) {
        None => Ok(None),
        Some(v) => v
            .as_u64()
            .map(Some)
            .ok_or_else(|| format!("\"{key}\" must be a whole number.")),
    }
}

fn name(args: &Value) -> Result<Option<&str>, String> {
    match present(args, "name") {
        None => Ok(None),
        Some(_) => required_str(args, "name").map(Some),
    }
}

fn switch(args: &Value) -> Result<bool, String> {
    present(args, "on")
        .and_then(Value::as_bool)
        .ok_or_else(|| "\"on\" must be true or false.".to_string())
}

fn adaptive(project: &Project, args: &Value) -> Result<Command, String> {
    let study = study_id(project, args)?;
    if !switch(args)? {
        return Ok(Command::SetAdaptiveMeshing {
            study,
            adaptive: None,
        });
    }
    let mut settings: AdaptiveSettings = project
        .study(study)
        .and_then(|s| project.mesh_cell(s.mesh_cell))
        .and_then(|c| c.settings.adaptive)
        .unwrap_or_default();
    if let Some(v) = present(args, "target_percent") {
        settings.target_percent = v.as_f64().ok_or("\"target_percent\" must be a number.")?;
    }
    if let Some(n) = id(args, "max_passes")? {
        settings.max_passes = n.try_into().map_err(|_| "\"max_passes\" is too large.")?;
    }
    if let Some(n) = id(args, "max_nodes")? {
        settings.max_nodes = n;
    }
    Ok(Command::SetAdaptiveMeshing {
        study,
        adaptive: Some(settings),
    })
}

/// The command of one of [`CHANGING`].
pub(crate) fn command(project: &Project, tool: &str, args: &Value) -> Result<Command, String> {
    let needed = |key: &str| id(args, key)?.ok_or_else(|| format!("\"{key}\" is missing."));
    match tool {
        "add_split_line" => {
            splits::add_line_command(project, id(args, "part")?, name(args)?, kind(args)?)
        }
        "update_split_line" => splits::update_line_command(project, needed("id")?, kind(args)?),
        "add_split_point" => {
            splits::add_point_command(project, id(args, "section")?, name(args)?, place(args)?)
        }
        "update_split_point" => splits::update_point_command(project, needed("id")?, place(args)?),
        "delete_split" => splits::delete_command(project, needed("id")?),
        "set_adaptive_meshing" => adaptive(project, args),
        "set_design_study_adaptive" => Ok(Command::SetDesignStudyAdaptive {
            id: crate::design_run::find_design_study(project, args)?,
            on: switch(args)?,
        }),
        other => Err(format!("Unknown tool '{other}'.")),
    }
}

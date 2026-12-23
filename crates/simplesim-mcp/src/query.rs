//! Results query tools (issue #156): read a result at points, along a path, the section
//! forces between two points and the hot spots. These are views of the last run: they
//! change nothing in the project (no command, no undo step). Every number carries its
//! unit; inside SimpleSim everything is mm, N, MPa.

use crate::tools::{
    Reader, ToolResult, present, quantity_schema, study_id, study_schema, tool, vector_schema,
};
use crate::units::{quantity, shown, shown_vec, vector};
use serde_json::{Value, json};
use simplesim_core::hot_spots::{Extreme, hot_spots};
use simplesim_core::model::Dimension;
use simplesim_core::results_sampling::{
    PathSpec, PointValue, ResultField, sample_path, sample_points,
};
use simplesim_core::run::RunResults;
use simplesim_core::section_forces::section_forces;
use simplesim_core::{DisplayUnits, Project, Quantity, StudyId};
use simplesim_report::convergence::{UNRELIABLE, unreliable_maximum};

fn field_schema() -> Value {
    let keys: Vec<&str> = ResultField::ALL.iter().map(|f| f.key()).collect();
    json!({
        "type": "string",
        "enum": keys,
        "description": "The result: von_mises (default), displacement, ux, uy, uz, sxx, syy, szz, sxy, syz, szx, p1, p2, p3, tresca, hoop (axisymmetric only) or factor_of_safety.",
    })
}

fn points_schema(what: &str) -> Value {
    json!({"type": "array", "items": vector_schema(what)})
}

/// The tools of this module, for `tools/list`.
pub(crate) fn definitions() -> Vec<Value> {
    let mut tools = vec![
        tool(
            "sample_points",
            "Reads a result of the last run at points. A point outside the part has no value (null), never 0. A point just outside (up to 5 % of an element's size, e.g. on a curved face) gets the nearest element's value with near_boundary: true and a note. 2D studies: the point is taken into the 2D plane (axisymmetric: its distance from the axis). Changes nothing.",
            json!({
                "study": study_schema(),
                "field": field_schema(),
                "points": points_schema("A point"),
            }),
            &["points"],
        ),
        tool(
            "sample_path",
            "Reads a result of the last run along a straight line from start to end (or along a chain of points), with evenly spaced points; gives the distance along the path and the value. Points outside the part have no value (gaps), never 0; points just outside (up to 5 % of an element's size) get the nearest element's value with near_boundary: true. Changes nothing.",
            json!({
                "study": study_schema(),
                "field": field_schema(),
                "start": vector_schema("Start of the line"),
                "end": vector_schema("End of the line"),
                "points": points_schema("A corner of the path (instead of start and end)"),
                "count": {"type": "integer", "description": "Number of points, at least 2 (default 50)."},
            }),
            &[],
        ),
        tool(
            "section_forces",
            "Cuts the part at evenly spaced stations from start to end, each cut square to the line, and gives the force and moment carried across each cut: axial force (positive = tension), two shear forces, torque and two bending moments about the cut's centre, in the cut's axes (axis_2 is world Z made square to the line, or world X for a vertical line; axis_1 = axis_2 x line). These are what the part beyond the cut puts on the part before it. 2D: only axial force, in-plane shear (shear_1) and in-plane bending (bending_2); plane strain gives values per 1 mm of thickness; axisymmetric studies are refused. The forces come from the averaged nodal stress, so a force that statics says is zero (e.g. the axial force of a pure-bending cut) shows a small value: recovery error that falls as the mesh gets finer. Changes nothing.",
            json!({
                "study": study_schema(),
                "start": vector_schema("Start point"),
                "end": vector_schema("End point"),
                "stations": {"type": "integer", "description": "Number of cuts, both ends included (default 11)."},
            }),
            &["start", "end"],
        ),
        tool(
            "result_component",
            "Reads a displacement or stress component of the last run along the axes of a coordinate system (the global axes, or a local one given by its id), or in cylindrical form about the system's Z axis: radial (away from the axis), hoop (round it) and axial. Gives the smallest and largest value over the nodes with their positions, and the value at points if given (3D and plane studies; points are not read in axisymmetric studies). Changes nothing.",
            json!({
                "study": study_schema(),
                "quantity": {"type": "string", "enum": ["displacement", "stress"], "description": "Displacement or stress (default stress)."},
                "component": {"type": "string", "enum": ["x", "y", "z", "xy", "yz", "zx", "radial", "hoop", "axial"], "description": "Along x, y or z of the system; xy, yz, zx are shear stresses (stress only); radial, hoop and axial are about the system's Z axis."},
                "coordinate_system": {"type": "integer", "description": "The id of a local coordinate system (default: the global axes; cylindrical components then turn about global Z through the origin)."},
                "points": points_schema("A point"),
            }),
            &["component"],
        ),
        tool(
            "hot_spots",
            "Finds the highest values of a result (lowest for the factor of safety), at least a distance apart (default 5 % of the part size), with their position and the nearest face (3D) or edge (2D). Sorted hottest first. Changes nothing.",
            json!({
                "study": study_schema(),
                "field": field_schema(),
                "count": {"type": "integer", "description": "How many hot spots (default 5)."},
                "separation": quantity_schema("The smallest distance between hot spots"),
                "smallest": {"type": "boolean", "description": "Look for the lowest values instead of the highest (default: true for factor_of_safety, false otherwise)."},
            }),
            &[],
        ),
    ];
    for t in &mut tools {
        t["inputSchema"]["properties"]["fine_model"] = crate::fine_tools::model_schema();
        let text = t["description"].as_str().unwrap_or_default().to_string();
        t["description"] = json!(format!(
            "{text} With \"fine_model\" it reads that fine model's last run (its area only) instead of the full study; the reply's read_from says which was read."
        ));
    }
    tools
}

/// Runs one tool of this module; `None` if `name` is not one of them.
pub(crate) fn call(state: &dyn Reader, name: &str, args: &Value) -> Option<ToolResult> {
    let reply = match name {
        "sample_points" => tool_sample_points(state, args),
        "sample_path" => tool_sample_path(state, args),
        "section_forces" => tool_section_forces(state, args),
        "hot_spots" => tool_hot_spots(state, args),
        "result_component" => tool_result_component(state, args),
        _ => return None,
    };
    Some(say_what_was_read(state, name, args, reply))
}

/// The study a query is about: the fine model's when one is named.
fn query_study(project: &Project, args: &Value) -> Result<StudyId, String> {
    if present(args, "fine_model").is_none() {
        return study_id(project, args);
    }
    let id = crate::fine_tools::model_arg(project, args)?;
    let (study, _) = project
        .fine_model(id)
        .ok_or("That fine model does not exist.")?;
    Ok(study.id)
}

/// The results a query reads: those of the fine model `args["fine_model"]`, else those of
/// the full study.
fn read_results<'a>(
    state: &'a dyn Reader,
    study: StudyId,
    args: &Value,
) -> Result<&'a RunResults, String> {
    match present(args, "fine_model") {
        None => state.fresh_results(study),
        Some(_) => {
            let id = crate::fine_tools::model_arg(state.project(), args)?;
            Ok(state.fresh_fine_results(id)?.results)
        }
    }
}

/// Says in the reply what was read.
fn say_what_was_read(
    state: &dyn Reader,
    name: &str,
    args: &Value,
    reply: ToolResult,
) -> ToolResult {
    let (mut message, mut data) = reply?;
    if present(args, "fine_model").is_none() {
        data["read_from"] = json!("full study");
        return Ok((message, data));
    }
    let project = state.project();
    let id = crate::fine_tools::model_arg(project, args)?;
    let results = state.fresh_fine_results(id)?;
    let (_, model) = project
        .fine_model(id)
        .ok_or("That fine model does not exist.")?;
    message = format!(
        "Read from fine model '{}' (only its area; not the full study). {message}",
        model.name
    );
    data["read_from"] = json!({"fine_model": {"id": id.0, "name": model.name}});
    let area = if name == "section_forces" {
        "A cut of a fine model carries only the part of the cross-section inside its area."
    } else {
        "Places outside the fine area have no value here."
    };
    let notes: Vec<String> = std::iter::once(area.to_string())
        .chain(results.outcome.numbers.near_cut_note())
        .chain(results.outcome.cut_check.reference_note())
        .chain(results.outcome.cut_check.warning(model))
        .collect();
    for note in &notes {
        message.push(' ');
        message.push_str(note);
    }
    data["fine_model_notes"] = json!(notes);
    Ok((message, data))
}

fn field_arg(args: &Value) -> Result<ResultField, String> {
    match present(args, "field") {
        None => Ok(ResultField::VonMises),
        Some(Value::String(key)) => ResultField::from_key(key).ok_or_else(|| {
            let keys: Vec<&str> = ResultField::ALL.iter().map(|f| f.key()).collect();
            format!("Unknown result '{key}'. Use one of: {}.", keys.join(", "))
        }),
        Some(_) => Err("\"field\" must be text, e.g. \"von_mises\".".into()),
    }
}

fn count_arg(args: &Value, key: &str, default: usize) -> Result<usize, String> {
    match present(args, key) {
        None => Ok(default),
        Some(v) => v
            .as_u64()
            .and_then(|n| usize::try_from(n).ok())
            .ok_or_else(|| format!("\"{key}\" must be a whole number.")),
    }
}

fn point_list(args: &Value, key: &str) -> Result<Option<Vec<[f64; 3]>>, String> {
    let Some(list) = present(args, key) else {
        return Ok(None);
    };
    let list = list
        .as_array()
        .ok_or_else(|| format!("\"{key}\" must be a list of points."))?;
    list.iter()
        .map(|p| vector(p, Quantity::Length, "a point").map(|v| v.to_array()))
        .collect::<Result<Vec<_>, _>>()
        .map(Some)
}

fn point_arg(args: &Value, key: &str, what: &str) -> Result<[f64; 3], String> {
    let v = present(args, key).ok_or_else(|| format!("\"{key}\" is missing."))?;
    Ok(vector(v, Quantity::Length, what)?.to_array())
}

/// A field value in display units; a value that is not finite is `null` with a note.
fn field_value(units: DisplayUnits, field: ResultField, v: f64) -> Value {
    let unit = field.quantity().map_or("", |q| units.unit_label(q));
    if v.is_infinite() {
        return json!({"value": null, "unit": unit, "note": "No limit: there is no stress here."});
    }
    if v.is_nan() {
        return json!({"value": null, "unit": unit, "note": "Not a number."});
    }
    match field.quantity() {
        Some(q) => shown(units, q, v),
        None => json!({"value": v, "unit": ""}),
    }
}

/// One sample row: `value` (null outside the part) and `near_boundary` (true when the
/// point is just outside and the value is the nearest element's), with a note then.
fn sample_row(
    units: DisplayUnits,
    field: ResultField,
    mut row: Value,
    v: Option<PointValue>,
) -> Value {
    match v {
        None => {
            row["value"] = Value::Null;
            row["near_boundary"] = json!(false);
            row["note"] = json!("Outside the part.");
        }
        Some(v) => {
            row["value"] = field_value(units, field, v.value);
            row["near_boundary"] = json!(!v.inside);
            if !v.inside {
                row["note"] = json!("Just outside the part; value taken from the nearest element.");
            }
        }
    }
    row
}

/// Adds the line about a sharp corner to a reply whose values follow the stress
/// (`follows`) of a result with a maximum that is not reliable.
fn with_reliability(
    (mut message, mut data): (String, Value),
    results: &RunResults,
    follows: bool,
) -> (String, Value) {
    if follows && unreliable_maximum(results) {
        message = format!("{message} {UNRELIABLE}.");
        data["reliability"] = json!(UNRELIABLE);
    }
    (message, data)
}

/// True for the fields that follow the stress: not displacement, not the error estimate.
fn follows_stress(field: ResultField) -> bool {
    !matches!(
        field,
        ResultField::Displacement
            | ResultField::DisplacementX
            | ResultField::DisplacementY
            | ResultField::DisplacementZ
            | ResultField::ErrorEstimate
    )
}

fn tool_sample_points(state: &dyn Reader, args: &Value) -> ToolResult {
    let study = query_study(state.project(), args)?;
    let field = field_arg(args)?;
    let points = point_list(args, "points")?
        .filter(|p| !p.is_empty())
        .ok_or_else(|| "Give the points with \"points\".".to_string())?;
    let results = read_results(state, study, args)?;
    let units = state.units();
    let values = sample_points(results, field, &points)?;
    let outside = values.iter().filter(|v| v.is_none()).count();
    let near = values.iter().flatten().filter(|v| !v.inside).count();
    let samples: Vec<Value> = points
        .iter()
        .zip(&values)
        .map(|(p, v)| {
            sample_row(
                units,
                field,
                json!({"point": shown_vec(units, Quantity::Length, *p)}),
                *v,
            )
        })
        .collect();
    let message = format!(
        "{} at {} point(s); {} outside the part; {} just outside (value taken from the nearest element).",
        field.label(),
        points.len(),
        outside,
        near
    );
    let reply = (
        message,
        json!({"field": field.key(), "label": field.label(), "samples": samples}),
    );
    Ok(with_reliability(reply, results, follows_stress(field)))
}

fn tool_sample_path(state: &dyn Reader, args: &Value) -> ToolResult {
    let study = query_study(state.project(), args)?;
    let field = field_arg(args)?;
    let count = count_arg(args, "count", 50)?;
    let path = match point_list(args, "points")? {
        Some(points) => PathSpec::Polyline { points, count },
        None => PathSpec::Line {
            a: point_arg(args, "start", "the start")?,
            b: point_arg(args, "end", "the end")?,
            count,
        },
    };
    let results = read_results(state, study, args)?;
    let units = state.units();
    let samples = sample_path(results, field, &path)?;
    let gaps = samples.iter().filter(|s| s.value.is_none()).count();
    let near = samples
        .iter()
        .filter(|s| s.value.is_some_and(|v| !v.inside))
        .count();
    let rows: Vec<Value> = samples
        .iter()
        .map(|s| {
            sample_row(
                units,
                field,
                json!({
                    "distance": shown(units, Quantity::Length, s.distance),
                    "point": shown_vec(units, Quantity::Length, s.point),
                }),
                s.value,
            )
        })
        .collect();
    let message = format!(
        "{} along the path at {} points; {} outside the part (gaps); {} just outside (value taken from the nearest element).",
        field.label(),
        samples.len(),
        gaps,
        near
    );
    let reply = (
        message,
        json!({"field": field.key(), "label": field.label(), "samples": rows}),
    );
    Ok(with_reliability(reply, results, follows_stress(field)))
}

fn tool_section_forces(state: &dyn Reader, args: &Value) -> ToolResult {
    let study = query_study(state.project(), args)?;
    let a = point_arg(args, "start", "the start")?;
    let b = point_arg(args, "end", "the end")?;
    let stations = count_arg(args, "stations", 11)?;
    let results = read_results(state, study, args)?;
    let units = state.units();
    let note = match results.dimension {
        Dimension::PlaneStrain => Some("Plane strain: forces and moments per 1 mm of thickness."),
        Dimension::PlaneStress { .. } => {
            Some("Plane stress: forces and moments of the whole plate thickness.")
        }
        _ => None,
    };
    let cuts = section_forces(results, a, b, stations)?;
    let force = |v: f64| shown(units, Quantity::Force, v);
    let moment = |v: f64| shown(units, Quantity::Moment, v);
    let rows: Vec<Value> = cuts
        .iter()
        .map(|st| {
            let base = json!({
                "distance": shown(units, Quantity::Length, st.distance),
                "point": shown_vec(units, Quantity::Length, st.point),
            });
            let Some(f) = st.forces else {
                let mut row = base;
                row["cut"] = json!(false);
                row["note"] = json!("The cut does not cross the part here.");
                return row;
            };
            let mut row = base;
            row["cut"] = json!(true);
            row["area"] = shown(units, Quantity::Area, f.area);
            row["centroid"] = shown_vec(units, Quantity::Length, f.centroid);
            row["normal"] = json!(f.normal);
            row["axis_1"] = json!(f.axis_1);
            row["axis_2"] = json!(f.axis_2);
            row["axial"] = force(f.axial);
            row["shear_1"] = force(f.shear_1);
            row["shear_2"] = f.shear_2.map_or(Value::Null, force);
            row["torque"] = f.torque.map_or(Value::Null, moment);
            row["bending_1"] = f.bending_1.map_or(Value::Null, moment);
            row["bending_2"] = moment(f.bending_2);
            row
        })
        .collect();
    let missing = cuts.iter().filter(|s| s.forces.is_none()).count();
    let message = format!(
        "Section forces at {} station(s); {} do not cross the part.",
        cuts.len(),
        missing
    );
    Ok((message, json!({"stations": rows, "note": note})))
}

fn tool_hot_spots(state: &dyn Reader, args: &Value) -> ToolResult {
    let study = query_study(state.project(), args)?;
    let field = field_arg(args)?;
    let count = count_arg(args, "count", 5)?;
    let separation = match present(args, "separation") {
        Some(v) => Some(quantity(v, Quantity::Length, "the separation")?),
        None => None,
    };
    let smallest = match present(args, "smallest") {
        None => field == ResultField::FactorOfSafety,
        Some(Value::Bool(b)) => *b,
        Some(_) => return Err("\"smallest\" must be true or false.".into()),
    };
    let results = read_results(state, study, args)?;
    let units = state.units();
    let values = field.values(results)?;
    let extreme = if smallest {
        Extreme::Smallest
    } else {
        Extreme::Largest
    };
    let spots = hot_spots(&results.mesh, &values, count, separation, extreme)?;
    let rows: Vec<Value> = spots
        .iter()
        .map(|h| {
            json!({
                "value": field_value(units, field, h.value),
                "point": shown_vec(units, Quantity::Length, h.point),
                "node": h.node,
                "part": h.part.map(|p| p.0),
                "part_name": h.part.map(|p| state.project().part_name(p)),
                "face": h.face.map(|f| f.0),
                "edge": h.edge.map(|e| e.0),
                "distance_to_boundary": shown(units, Quantity::Length, h.distance_to_boundary),
            })
        })
        .collect();
    let message = format!(
        "{} {} hot spot(s) of {}.",
        spots.len(),
        if smallest { "lowest" } else { "highest" },
        field.label()
    );
    let reply = (
        message,
        json!({"field": field.key(), "label": field.label(), "hot_spots": rows}),
    );
    Ok(with_reliability(reply, results, follows_stress(field)))
}

/// The `result_component` reply (issue #301): a component in a coordinate system, read
/// with `simplesim_core::result_components`.
fn tool_result_component(state: &dyn Reader, args: &Value) -> ToolResult {
    use simplesim_core::report::{Component, ComponentQuantity, ResultComponent};
    use simplesim_core::result_components::{
        component_label, component_quantity, component_values,
    };
    let project = state.project();
    let study = query_study(project, args)?;
    let quantity = match present(args, "quantity") {
        None => ComponentQuantity::Stress,
        Some(Value::String(q)) if q == "stress" => ComponentQuantity::Stress,
        Some(Value::String(q)) if q == "displacement" => ComponentQuantity::Displacement,
        Some(_) => return Err("\"quantity\" must be \"displacement\" or \"stress\".".into()),
    };
    let component = match present(args, "component").and_then(Value::as_str) {
        Some("x") => Component::X,
        Some("y") => Component::Y,
        Some("z") => Component::Z,
        Some("xy") => Component::Xy,
        Some("yz") => Component::Yz,
        Some("zx") => Component::Zx,
        Some("radial") => Component::Radial,
        Some("hoop") => Component::Hoop,
        Some("axial") => Component::Axial,
        _ => {
            return Err(
                "\"component\" must be one of x, y, z, xy, yz, zx, radial, hoop, axial.".into(),
            );
        }
    };
    let system = crate::format7::system_arg(project, args)?;
    let rc = ResultComponent {
        quantity,
        component,
        system,
    };
    let points = point_list(args, "points")?.unwrap_or_default();
    let results = read_results(state, study, args)?;
    if !points.is_empty() && results.dimension == Dimension::Axisymmetric {
        return Err(
            "Points are not read for a result component in an axisymmetric study; leave \"points\" out to get the smallest and largest values."
                .into(),
        );
    }
    let values = component_values(project, results, &rc)?;
    let units = state.units();
    let q = component_quantity(&rc);
    let system_name = system
        .and_then(|id| project.coordinate_system(id))
        .map(|c| c.name.as_str());
    let label = component_label(&rc, system_name);
    let extreme = |pick_max: bool| -> Value {
        let best = values
            .iter()
            .enumerate()
            .fold(None, |acc: Option<(usize, f64)>, (i, &v)| match acc {
                Some((_, b)) if (pick_max && v <= b) || (!pick_max && v >= b) => acc,
                _ if v.is_finite() => Some((i, v)),
                _ => acc,
            });
        match best {
            Some((i, v)) => json!({
                "value": shown(units, q, v),
                "point": shown_vec(units, Quantity::Length, results.mesh.nodes[i]),
            }),
            None => Value::Null,
        }
    };
    let locator = simplesim_core::results_sampling::Locator::new(&results.mesh, &results.dimension);
    let samples: Vec<Value> = points
        .iter()
        .map(|p| {
            let v = locator.locate(*p).map(|loc| PointValue {
                value: loc.value(&values),
                inside: loc.inside,
            });
            let mut row = json!({"point": shown_vec(units, Quantity::Length, *p)});
            match v {
                None => {
                    row["value"] = Value::Null;
                    row["near_boundary"] = json!(false);
                    row["note"] = json!("Outside the part.");
                }
                Some(v) => {
                    row["value"] = shown(units, q, v.value);
                    row["near_boundary"] = json!(!v.inside);
                }
            }
            row
        })
        .collect();
    let (min, max) = (extreme(false), extreme(true));
    let message = format!("{label}: smallest and largest values over the nodes.");
    let reply = (
        message,
        json!({"label": label, "min": min, "max": max, "samples": samples}),
    );
    Ok(with_reliability(
        reply,
        results,
        quantity != ComponentQuantity::Displacement,
    ))
}

#[cfg(test)]
mod reliability_tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use simplesim_core::adaptive::{
        AdaptiveOutcome, AdaptiveStop, SharpCorner, SharpEvidence, SharpKind,
    };
    use simplesim_core::run::FeMesh;
    use simplesim_core::{AdaptiveSettings, Project, StudyId};
    use std::sync::Arc;

    struct Fake(Project, RunResults);

    impl Reader for Fake {
        fn stored_fine_results(
            &self,
            _: simplesim_core::FineModelId,
        ) -> Option<crate::tools::FineResultsRef<'_>> {
            None
        }
        fn project(&self) -> &Project {
            &self.0
        }
        fn fresh_results(&self, _: StudyId) -> Result<&RunResults, String> {
            Ok(&self.1)
        }
        fn has_results(&self, _: StudyId) -> bool {
            true
        }
        fn file(&self) -> Option<String> {
            None
        }
        fn can_undo_redo(&self) -> (bool, bool) {
            (false, false)
        }
    }

    /// One tet with a sharp corner of the shape.
    fn state() -> Fake {
        let mut session = simplesim_core::Session::new(Project::new("T"));
        session
            .apply(simplesim_core::Command::NewStudy {
                name: "S".into(),
                dimension: Dimension::Solid3d,
                part: None,
                section: None,
            })
            .unwrap();
        let project = session.project().clone();
        let study = project.studies[0].id;
        let nodes = vec![
            [0.0, 0.0, 0.0],
            [4.0, 0.0, 0.0],
            [0.0, 4.0, 0.0],
            [0.0, 0.0, 4.0],
        ];
        let corner = SharpCorner {
            kind: SharpKind::InsideCorner,
            evidence: SharpEvidence::Shape,
            position: [4.0, 0.0, 0.0],
            pieces: Vec::new(),
            radius: 0.5,
            part_edges: Vec::new(),
            edges: Vec::new(),
        };
        let results = RunResults {
            adaptive: Some(Box::new(AdaptiveOutcome {
                settings: AdaptiveSettings::default(),
                passes: Vec::new(),
                stop: AdaptiveStop::PassLimit,
                sharp_corners: vec![corner],
                left_out: Vec::new(),
                left_out_areas: Vec::new(),
                held_by_min_size: None,
                beams_left_out: 0,
            })),
            error_estimate: None,
            strain: Vec::new(),
            reactions: Vec::new(),
            dimension: Dimension::Solid3d,
            study,
            inputs_hash: String::new(),
            mesh: Arc::new(FeMesh {
                nodes,
                tets: vec![[0, 1, 2, 3]],
                ..Default::default()
            }),
            displacement: vec![[0.0; 3]; 4],
            stress: vec![[1.0, 0.0, 0.0, 0.0, 0.0, 0.0]; 4],
            von_mises: vec![1.0, 2.0, 3.0, 4.0],
            yield_strength: Some(250.0),
            ultimate_strength: None,
            compressive_strength: None,
            reaction_total: [0.0; 3],
            applied_total: [0.0; 3],
            checks: Default::default(),
            mesh_seconds: 0.0,
            solve_seconds: 0.0,
            assembly: None,
            thin: None,
        };
        Fake(project, results)
    }

    #[test]
    fn replies_that_follow_the_stress_say_it_is_not_reliable() {
        let state = state();
        let study = state.1.study.0;
        let point = json!({"x": 0.5, "y": 0.5, "z": 0.5, "unit": "mm"});
        let end = json!({"x": 1.0, "y": 0.5, "z": 0.5, "unit": "mm"});
        let ask = |name: &str, mut args: Value| {
            args["study"] = json!(study);
            call(&state, name, &args).unwrap().unwrap()
        };
        for (name, stress, movement) in [
            (
                "sample_points",
                json!({"field": "von_mises", "points": [point]}),
                json!({"field": "displacement", "points": [point]}),
            ),
            (
                "sample_path",
                json!({"field": "von_mises", "start": point, "end": end}),
                json!({"field": "displacement", "start": point, "end": end}),
            ),
            (
                "hot_spots",
                json!({"field": "von_mises"}),
                json!({"field": "displacement"}),
            ),
            (
                "result_component",
                json!({"component": "x"}),
                json!({"component": "x", "quantity": "displacement"}),
            ),
        ] {
            let (message, data) = ask(name, stress);
            assert_eq!(data["reliability"], json!(UNRELIABLE), "{name}");
            assert!(message.contains(UNRELIABLE), "{name}: {message}");
            let (message, data) = ask(name, movement);
            assert!(data["reliability"].is_null(), "{name}");
            assert!(!message.contains(UNRELIABLE), "{name}: {message}");
        }
    }
}

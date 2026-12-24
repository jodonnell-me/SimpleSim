//! Tool pieces for SimpleSim 0.9.2 (file format 7): local coordinate systems, loads by
//! equation, force per area, the centrifugal load, the cylindrical fixture, design
//! studies and the report settings. Every tool builds core Commands (one undo step).

use crate::strict::{no_empty_lists, only_keys};
use crate::tools::{present, study_id, study_schema, tool};
use crate::units::quantity;
use serde_json::{Value, json};
use simplesim_core::coords::CsDefinition;
use simplesim_core::cross_section::SectionSize;
use simplesim_core::design::{DesignParameter, DesignValues, FixtureField, LoadField, MAX_RUNS};
use simplesim_core::report::{ReportPlot, ReportSettings};
use simplesim_core::{
    Command, CrossSectionId, CsId, FaceId, FixtureId, LoadId, Magnitude, MaterialId, Movement,
    PartAxis, PartEdgeId, PartId, Project, Quantity, SpinAxis, StudyId, Vec3,
};

/// Extra properties of `add_fixture` for the cylindrical fixture and local systems.
pub(crate) fn fixture_properties() -> Value {
    let movement = |what: &str, unit: &str| {
        json!({
            "description": format!("Kind cylindrical: {what}: \"free\", \"fixed\" or a movement like {{\"value\": 0.1, \"unit\": \"{unit}\"}}."),
        })
    };
    json!({
        "radial": movement("radial movement", "mm"),
        "tangential": movement("movement round the axis (degrees)", "deg"),
        "axial": movement("movement along the axis", "mm"),
        "coordinate_system": {"type": "integer",
            "description": "Kind displacement: the id of a local coordinate system whose x, y, z axes the movements are along (default: global)."},
    })
}

/// Extra properties of `add_load` for loads by equation, force per area and the
/// centrifugal load.
pub(crate) fn load_properties() -> Value {
    json!({
        "equation": {"type": "string",
            "description": "Kind pressure or force_per_area, instead of a number: an equation of x, y, z and r (mm) giving the value in MPa (N/mm²), e.g. \"0.1 + 0.02*z\". Operators + - * / ^, brackets, pi, sin cos tan (radians) sqrt abs exp ln min max."},
        "coordinate_system": {"type": "integer",
            "description": "The id of a local coordinate system: the equation's x, y, z, r are in it, and a force or force_per_area direction is along its axes (default: global)."},
        "force_per_area": crate::tools::quantity_schema("Kind force_per_area: the force per area, e.g. {\"value\": 0.2, \"unit\": \"MPa\"}"),
        "direction": {"type": "object",
            "description": "Kind force_per_area: the direction x, y, z (no unit; default: into the face along its normal).",
            "properties": {"x": {"type": "number"}, "y": {"type": "number"}, "z": {"type": "number"}}},
        "rpm": {"type": "number", "description": "Kind centrifugal: the speed in revolutions per minute."},
        "spin_axis": {"type": "object",
            "description": "Kind centrifugal: the axis: {\"face\": 12} (a round face of the study's part), {\"edge\": 7} (a round edge), {\"global\": \"x\"|\"y\"|\"z\"} or {\"coordinate_system\": 3} (its Z axis)."},
        "angular_acceleration": {"type": "number",
            "description": "Kind centrifugal: angular acceleration in rad/s² (optional, default 0)."},
    })
}

/// The tools for coordinate systems, design studies and the report.
pub(crate) fn definitions() -> Vec<Value> {
    let point = crate::tools::vector_schema("A point");
    vec![
        tool(
            "add_coordinate_system",
            "Adds a local coordinate system (your own X, Y, Z axes) for loads, fixtures and results. Give either three points (origin, x_point on +X, xy_point in the XY plane on the +Y side), or a face and an edge of the study's part (Z = the flat face's normal or the round face's axis, X along the edge), or a typed origin and angles (degrees: turn about global X, then Y, then Z). One undo step.",
            json!({
                "name": {"type": "string"},
                "study": study_schema(),
                "origin": point.clone(),
                "x_point": point.clone(),
                "xy_point": point,
                "face": {"type": "integer"},
                "edge": {"type": "integer"},
                "angles": {"type": "object", "description": "Degrees about global X, Y, Z: {\"x\": 0, \"y\": 0, \"z\": 45}.",
                    "properties": {"x": {"type": "number"}, "y": {"type": "number"}, "z": {"type": "number"}}},
            }),
            &["name"],
        ),
        tool(
            "add_design_study",
            "Adds a design study: one setting of a study run over a range of values (the runs are made later). Setting: {\"load\": id, \"field\": \"size\"|\"angular_acceleration\"}, {\"fixture\": id, \"field\": \"x\"|\"y\"|\"z\"|\"stiffness\"|\"radial\"|\"tangential\"|\"axial\"}, {\"thickness_of\": part id} (a part calculated as a shell; with \"faces\": [numbers] only those), {\"cross_section\": id, \"field\": \"diameter\"|\"height\"|\"width\"|\"side\"|\"wall\"|\"web\"|\"flange\"|\"thickness\"} (a size of beams; side = height and width together), \"material\" or \"mesh_size\". Values in mm, N, MPa, N*mm, rpm, multiples of g, degrees as the setting needs: {\"from\": 100, \"to\": 500, \"steps\": 5} (steps = number of runs) or {\"list\": [100, 200, 450]}; materials: {\"materials\": [ids]}. One undo step.",
            json!({
                "name": {"type": "string"},
                "study": study_schema(),
                "setting": {"description": "What is varied (see the tool description)."},
                "values": {"type": "object", "description": "The values (see the tool description)."},
            }),
            &["name", "setting", "values"],
        ),
        tool(
            "set_report_settings",
            "Sets the PDF report's title, author, company, notes and plots (von_mises, displacement, factor_of_safety, tresca, principal1, principal2, principal3, equivalent_strain, error_estimate). Missing texts are kept. One undo step.",
            json!({
                "title": {"type": "string"},
                "author": {"type": "string"},
                "company": {"type": "string"},
                "notes": {"type": "string"},
                "plots": {"type": "array", "items": {"type": "string"}},
            }),
            &[],
        ),
    ]
}

/// The coordinate system named by `args["coordinate_system"]`, if given.
pub(crate) fn system_arg(project: &Project, args: &Value) -> Result<Option<CsId>, String> {
    match present(args, "coordinate_system") {
        None => Ok(None),
        Some(v) => {
            let id = v.as_u64().ok_or_else(|| {
                "\"coordinate_system\" must be a whole number (its id).".to_string()
            })?;
            project
                .coordinate_system(CsId(id))
                .map(|c| Some(c.id))
                .ok_or_else(|| format!("There is no coordinate system with id {id}."))
        }
    }
}

/// A pressure or force per area: `args["equation"]` (text) or `args[key]` (a value with
/// its unit).
pub(crate) fn magnitude_arg(
    project: &Project,
    args: &Value,
    key: &str,
    what: &str,
) -> Result<Magnitude, String> {
    let system = system_arg(project, args)?;
    match (present(args, "equation"), present(args, key)) {
        (Some(_), Some(_)) => Err(format!("Give either \"{key}\" or \"equation\", not both.")),
        (Some(Value::String(text)), None) => {
            simplesim_core::expr::Expr::parse(text).map_err(|e| e.message)?;
            Ok(Magnitude::Equation {
                text: text.clone(),
                system,
            })
        }
        (Some(_), None) => Err("\"equation\" must be text, e.g. \"0.1 + 0.02*z\".".into()),
        (None, Some(v)) => Ok(Magnitude::Value(quantity(v, Quantity::Stress, what)?)),
        (None, None) => Err(format!(
            "A {what} needs \"{key}\" (value, unit) or \"equation\"."
        )),
    }
}

/// One direction of a cylindrical fixture.
fn movement(args: &Value, key: &str, degrees: bool) -> Result<Movement, String> {
    match present(args, key) {
        None => Ok(Movement::Free),
        Some(Value::String(s)) if s == "free" => Ok(Movement::Free),
        Some(Value::String(s)) if s == "fixed" => Ok(Movement::Fixed),
        Some(v @ Value::Object(o)) => {
            if degrees {
                let unit = o.get("unit").and_then(Value::as_str).unwrap_or("");
                if !matches!(unit, "deg" | "degree" | "degrees" | "°") {
                    return Err(format!(
                        "\"{key}\" is an angle: give it like {{\"value\": 2, \"unit\": \"deg\"}}."
                    ));
                }
                let value = o
                    .get("value")
                    .and_then(Value::as_f64)
                    .filter(|v| v.is_finite())
                    .ok_or_else(|| format!("\"{key}\" needs a number \"value\"."))?;
                Ok(Movement::Given { value })
            } else {
                Ok(Movement::Given {
                    value: quantity(v, Quantity::Length, &format!("the {key} movement"))?,
                })
            }
        }
        Some(_) => Err(format!(
            "\"{key}\" must be \"free\", \"fixed\" or a movement with its unit."
        )),
    }
}

/// The cylindrical fixture kind from `args`.
pub(crate) fn cylindrical(args: &Value) -> Result<simplesim_core::FixtureKind, String> {
    Ok(simplesim_core::FixtureKind::Cylindrical {
        radial: movement(args, "radial", false)?,
        tangential: movement(args, "tangential", true)?,
        axial: movement(args, "axial", false)?,
    })
}

/// The spin axis of a centrifugal load from `args["spin_axis"]`.
pub(crate) fn spin_axis(
    project: &Project,
    study: StudyId,
    args: &Value,
) -> Result<SpinAxis, String> {
    let spec = present(args, "spin_axis").ok_or_else(|| {
        "A centrifugal load needs \"spin_axis\": {\"face\": n}, {\"edge\": n}, {\"global\": \"z\"} or {\"coordinate_system\": id}.".to_string()
    })?;
    // With several parts: "part" in "spin_axis", or beside it.
    let part = || {
        let at = if present(spec, "part").is_some() {
            spec
        } else {
            args
        };
        crate::assembly_tools::study_part(project, study, at)
    };
    let number = |v: &Value, key: &str| {
        v.as_u64()
            .and_then(|n| u32::try_from(n).ok())
            .ok_or_else(|| format!("\"{key}\" must be a whole number."))
    };
    if let Some(v) = present(spec, "face") {
        return Ok(SpinAxis::Face {
            part: part()?,
            face: FaceId(number(v, "face")?),
        });
    }
    if let Some(v) = present(spec, "edge") {
        return Ok(SpinAxis::Edge {
            part: part()?,
            edge: PartEdgeId(number(v, "edge")?),
        });
    }
    if let Some(v) = present(spec, "global") {
        let axis = match v.as_str() {
            Some("x" | "X") => PartAxis::X,
            Some("y" | "Y") => PartAxis::Y,
            Some("z" | "Z") => PartAxis::Z,
            _ => return Err("\"global\" must be \"x\", \"y\" or \"z\".".into()),
        };
        return Ok(SpinAxis::Global { axis });
    }
    if present(spec, "coordinate_system").is_some() {
        let system = system_arg(project, spec)?
            .ok_or_else(|| "\"coordinate_system\" is missing.".to_string())?;
        return Ok(SpinAxis::System { system });
    }
    Err("\"spin_axis\" needs \"face\", \"edge\", \"global\" or \"coordinate_system\".".into())
}

/// A direction (no unit) from `args[key]`, if given.
pub(crate) fn direction_arg(args: &Value, key: &str) -> Result<Option<Vec3>, String> {
    let Some(v) = present(args, key) else {
        return Ok(None);
    };
    let o = v
        .as_object()
        .ok_or_else(|| format!("\"{key}\" must be {{\"x\": .., \"y\": .., \"z\": ..}}."))?;
    let c = |k: &str| match o.get(k).filter(|v| !v.is_null()) {
        None => Ok(0.0),
        Some(v) => (v.as_f64()).ok_or_else(|| format!("\"{key}\": \"{k}\" is not a number.")),
    };
    let d = Vec3::new(c("x")?, c("y")?, c("z")?);
    if d.normalized().is_none() {
        return Err(format!("\"{key}\" must not be zero."));
    }
    Ok(Some(d))
}

/// The command `add_coordinate_system` applies.
pub(crate) fn coordinate_system_command(
    project: &Project,
    args: &Value,
) -> Result<Command, String> {
    let name = crate::tools::required_str(args, "name")?.to_string();
    let length = |key: &str| -> Result<Option<Vec3>, String> {
        present(args, key)
            .map(|v| crate::units::vector(v, Quantity::Length, &format!("the {key}")))
            .transpose()
    };
    let definition =
        if let (Some(face), Some(edge)) = (present(args, "face"), present(args, "edge")) {
            let study = study_id(project, args)?;
            let part = crate::assembly_tools::study_part(project, study, args)?;
            let n = |v: &Value, k: &str| {
                v.as_u64()
                    .and_then(|n| u32::try_from(n).ok())
                    .ok_or_else(|| format!("\"{k}\" must be a whole number."))
            };
            CsDefinition::FaceEdge {
                part,
                face: FaceId(n(face, "face")?),
                edge: PartEdgeId(n(edge, "edge")?),
            }
        } else if let Some(angles) = present(args, "angles") {
            let a = |k: &str| angles.get(k).and_then(Value::as_f64).unwrap_or(0.0);
            CsDefinition::Typed {
                origin: length("origin")?.unwrap_or_default(),
                angles_deg: [a("x"), a("y"), a("z")],
            }
        } else {
            match (length("origin")?, length("x_point")?, length("xy_point")?) {
                (Some(origin), Some(x_point), Some(xy_point)) => CsDefinition::ThreePoints {
                    origin,
                    x_point,
                    xy_point,
                },
                _ => {
                    return Err(
                        "Give origin, x_point and xy_point; or face and edge; or angles \
                     (with an optional origin)."
                            .into(),
                    );
                }
            }
        };
    Ok(Command::AddCoordinateSystem { name, definition })
}

/// The command `add_design_study` applies.
pub(crate) fn design_study_command(project: &Project, args: &Value) -> Result<Command, String> {
    let name = crate::tools::required_str(args, "name")?.to_string();
    let study = study_id(project, args)?;
    let setting = present(args, "setting").ok_or("\"setting\" is missing.")?;
    let id = |v: &Value, key: &str| {
        v.as_u64()
            .ok_or_else(|| format!("\"{key}\" must be a whole number (an id)."))
    };
    let field = setting
        .get("field")
        .and_then(Value::as_str)
        .unwrap_or("size");
    let parameter = match setting {
        Value::String(s) if s == "material" => DesignParameter::Material,
        Value::String(s) if s == "mesh_size" => DesignParameter::MeshSize,
        Value::Object(o) if o.contains_key("load") => DesignParameter::Load {
            load: LoadId(id(&o["load"], "load")?),
            field: match field {
                "size" => LoadField::Size,
                "angular_acceleration" => LoadField::AngularAcceleration,
                other => {
                    return Err(format!(
                        "Unknown load field '{other}'. Use size or angular_acceleration."
                    ));
                }
            },
        },
        Value::Object(o) if o.contains_key("fixture") => DesignParameter::Fixture {
            fixture: FixtureId(id(&o["fixture"], "fixture")?),
            field: match field {
                "x" => FixtureField::X,
                "y" => FixtureField::Y,
                "z" => FixtureField::Z,
                "stiffness" => FixtureField::Stiffness,
                "radial" => FixtureField::Radial,
                "tangential" => FixtureField::Tangential,
                "axial" => FixtureField::Axial,
                other => {
                    return Err(format!(
                        "Unknown fixture field '{other}'. Use x, y, z, stiffness, radial, tangential or axial."
                    ));
                }
            },
        },
        Value::Object(o) if o.contains_key("thickness_of") => {
            only_keys(
                setting,
                "The setting {\"thickness_of\"}",
                &["thickness_of", "faces"],
            )?;
            no_empty_lists(setting, &["faces"])?;
            let faces = match present(setting, "faces") {
                None => None,
                Some(v) => {
                    let list = v
                        .as_array()
                        .ok_or("\"faces\" must be a list of face numbers.")?;
                    let number = |v: &Value| v.as_u64().and_then(|n| u32::try_from(n).ok());
                    let faces: Option<Vec<FaceId>> =
                        list.iter().map(|v| number(v).map(FaceId)).collect();
                    Some(faces.ok_or("\"faces\" must hold face numbers.")?)
                }
            };
            DesignParameter::Thickness {
                part: PartId(id(&o["thickness_of"], "thickness_of")?),
                faces,
            }
        }
        Value::Object(o) if o.contains_key("cross_section") => {
            only_keys(
                setting,
                "The setting {\"cross_section\"}",
                &["cross_section", "field"],
            )?;
            let known = || SectionSize::ALL.map(SectionSize::key).join(", ");
            let size = (o.get("field").and_then(Value::as_str))
                .ok_or_else(|| format!("\"field\" is missing. Use one of: {}.", known()))?;
            DesignParameter::CrossSection {
                cross_section: CrossSectionId(id(&o["cross_section"], "cross_section")?),
                size: (SectionSize::ALL.into_iter().find(|s| s.key() == size))
                    .ok_or_else(|| format!("Unknown size '{size}'. Use one of: {}.", known()))?,
            }
        }
        _ => {
            return Err("\"setting\" must be {\"load\": id}, {\"fixture\": id}, {\"thickness_of\": part id}, {\"cross_section\": id}, \"material\" or \"mesh_size\".".into());
        }
    };
    let v = present(args, "values").ok_or("\"values\" is missing.")?;
    if matches!(
        parameter,
        DesignParameter::Thickness { .. } | DesignParameter::CrossSection { .. }
    ) {
        let keys: &[&str] = match present(v, "list") {
            Some(_) => &["list"],
            None => &["from", "to", "steps"],
        };
        only_keys(v, "\"values\" (numbers in mm)", keys)?;
        no_empty_lists(v, &["list"])?;
    }
    let numbers = |list: &Value| -> Result<Vec<f64>, String> {
        list.as_array()
            .ok_or("the list must be a list of numbers")?
            .iter()
            .map(|n| {
                n.as_f64()
                    .ok_or_else(|| "the list must hold numbers only".to_string())
            })
            .collect()
    };
    let values = if let Some(list) = present(v, "materials") {
        let ids = list
            .as_array()
            .ok_or("\"materials\" must be a list of material ids.")?
            .iter()
            .map(|n| {
                n.as_u64()
                    .map(MaterialId)
                    .ok_or("\"materials\" must hold ids.")
            })
            .collect::<Result<Vec<_>, _>>()?;
        DesignValues::Materials { materials: ids }
    } else if let Some(list) = present(v, "list") {
        DesignValues::List {
            values: numbers(list)?,
        }
    } else {
        let n = |k: &str| present(v, k).and_then(Value::as_f64);
        match (
            n("from"),
            n("to"),
            present(v, "steps").and_then(Value::as_u64),
        ) {
            (Some(from), Some(to), Some(steps)) => DesignValues::Range {
                from,
                to,
                steps: u32::try_from(steps).unwrap_or(u32::MAX),
            },
            _ => {
                return Err(format!(
                    "\"values\" needs from, to and steps (2 to {MAX_RUNS} runs), a \"list\", or \"materials\"."
                ));
            }
        }
    };
    Ok(Command::AddDesignStudy {
        name,
        study,
        parameter,
        values,
    })
}

/// The command `set_report_settings` applies.
pub(crate) fn report_command(project: &Project, args: &Value) -> Result<Command, String> {
    let mut settings: ReportSettings = project.report.clone();
    let text = |key: &str, into: &mut String| -> Result<(), String> {
        match present(args, key) {
            None => Ok(()),
            Some(Value::String(s)) => {
                *into = s.clone();
                Ok(())
            }
            Some(_) => Err(format!("\"{key}\" must be text.")),
        }
    };
    text("title", &mut settings.title)?;
    text("author", &mut settings.author)?;
    text("company", &mut settings.company)?;
    text("notes", &mut settings.notes)?;
    if let Some(list) = present(args, "plots") {
        let names = list
            .as_array()
            .ok_or("\"plots\" must be a list of names.")?;
        settings.plots = names
            .iter()
            .map(|n| match n.as_str() {
                Some("von_mises") => Ok(ReportPlot::VonMises),
                Some("displacement") => Ok(ReportPlot::Displacement),
                Some("factor_of_safety") => Ok(ReportPlot::FactorOfSafety),
                Some("tresca") => Ok(ReportPlot::Tresca),
                Some("principal1") => Ok(ReportPlot::Principal1),
                Some("principal2") => Ok(ReportPlot::Principal2),
                Some("principal3") => Ok(ReportPlot::Principal3),
                Some("equivalent_strain") => Ok(ReportPlot::EquivalentStrain),
                Some("error_estimate") => Ok(ReportPlot::ErrorEstimate),
                _ => Err(format!(
                    "Unknown plot {n}. Use von_mises, displacement, factor_of_safety, tresca, \
                     principal1, principal2, principal3, equivalent_strain or error_estimate \
                     (component plots: use apply_command)."
                )),
            })
            .collect::<Result<Vec<_>, _>>()?;
    }
    Ok(Command::SetReportSettings { settings })
}

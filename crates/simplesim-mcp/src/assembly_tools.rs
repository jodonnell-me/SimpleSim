//! The tools for studies with several parts (0.9.4): bodies, parts of a study, where a part
//! is, materials per part, the gap that counts as touching, joints, connectors and replacing
//! a CAD file. The command line runs the same functions for its script steps of the same
//! names, so both give the same commands from the same JSON.
//!
//! [`commands`] turns a tool call into core commands (nothing is changed), [`run`] applies
//! them as one undo step. [`refresh_joints`] finds the automatic joints again after any
//! change, as the window does.

use std::path::{Path, PathBuf};

use crate::newer_tools::{measure_again, replace_one};
use serde_json::{Value, json};
use simplesim_core::assembly::{
    Bolt, BoltEnd, BoltSize, BoltStrength, ConnectorKind, JointKind, Pin, RigidLink, Spring,
    Tightening, joints_current,
};
use simplesim_core::assembly_edit::{add_parts_to_study, material_plan};
use simplesim_core::fasteners::{FRICTION_FACTOR, MetricSize, StrengthClass};
use simplesim_core::{
    Command, ConnectorId, FaceGroupId, FaceId, JointId, MaterialId, Part, PartEdgeId, PartId,
    Project, Quantity, Session, StepFile, StudyId, Target,
};
use simplesim_mesh::NewerFile;

use crate::tools::{
    custom_material, find_builtin, present, required_str, study_id, study_schema, tool,
};
use crate::units::{quantity, shown, shown_vec, vector};

/// The tools that only change what is already in the project (the live server offers them
/// as suggestions).
pub(crate) const CHANGING: [&str; 9] = [
    "set_study_parts",
    "place_part",
    "face_to_face",
    "set_part_material",
    "set_gap_limit",
    "add_joint",
    "update_joint",
    "add_connector",
    "update_connector",
];

/// True for the names [`run`] handles: also the script steps of the command line.
pub fn is_tool(name: &str) -> bool {
    CHANGING.contains(&name) || matches!(name, "import_bodies" | "replace_part")
}

/// Finds the automatic joints again where a change made them out of date, and adds them to
/// the newest undo step. Gives the problems in plain English (normally none).
pub fn refresh_joints(session: &mut Session) -> Vec<String> {
    let project = session.project();
    if (project.studies.iter()).all(|s| joints_current(project, s.id)) {
        return Vec::new();
    }
    let step = session.last_step();
    match simplesim_mesh::with_joints(session.project(), Vec::new()) {
        Ok(update) => match session.append_to_step(step, update.commands) {
            Ok(_) => update.problems,
            Err(e) => vec![format!("The joints could not be stored. {e}")],
        },
        Err(e) => vec![e.to_string()],
    }
}

/// A part by its number or name.
pub fn part_named(project: &Project, v: &Value) -> Result<PartId, String> {
    let found = match v {
        Value::Number(n) => n.as_u64().and_then(|n| project.part(PartId(n))),
        Value::String(name) => {
            let all: Vec<&Part> = project.parts.iter().filter(|p| &p.name == name).collect();
            if all.len() > 1 {
                return Err(format!(
                    "More than one part is called '{name}'. Use the part id instead."
                ));
            }
            all.first().copied()
        }
        _ => None,
    };
    found
        .map(|p| p.id)
        .ok_or_else(|| format!("This project has no part {v}."))
}

/// The part of `study` that face and edge numbers of a call are on: `"part"`, or the only
/// part of the study.
pub(crate) fn study_part(
    project: &Project,
    study: StudyId,
    args: &Value,
) -> Result<PartId, String> {
    let s = project
        .study(study)
        .ok_or_else(|| format!("There is no study with id {}.", study.0))?;
    let parts = s.parts();
    let names = || {
        let list: Vec<String> = parts
            .iter()
            .filter_map(|id| project.part(*id).map(|p| format!("'{}'", p.name)))
            .collect();
        list.join(", ")
    };
    match present(args, "part") {
        Some(v) => {
            let id = part_named(project, v)?;
            if !parts.contains(&id) {
                return Err(format!(
                    "That part is not in study '{}'. Its parts are {}.",
                    s.name,
                    names()
                ));
            }
            Ok(id)
        }
        None => match parts.as_slice() {
            [one] => Ok(*one),
            [] => Err("The study has no part yet. Import a part first.".into()),
            _ => Err(format!(
                "This study has several parts ({}). Face and edge numbers start again on each \
                 part: say which one with \"part\" (a name or id).",
                names()
            )),
        },
    }
}

fn number(v: &Value, what: &str) -> Result<u64, String> {
    v.as_u64()
        .ok_or_else(|| format!("\"{what}\" must be a whole number."))
}

fn small(v: &Value, what: &str) -> Result<u32, String> {
    number(v, what)
        .and_then(|n| u32::try_from(n).map_err(|_| format!("\"{what}\" must be a whole number.")))
}

fn need<'a>(args: &'a Value, key: &str) -> Result<&'a Value, String> {
    present(args, key).ok_or_else(|| format!("\"{key}\" is missing."))
}

fn flag(args: &Value, key: &str) -> Result<bool, String> {
    match present(args, key) {
        None => Ok(false),
        Some(v) => v
            .as_bool()
            .ok_or_else(|| format!("\"{key}\" must be true or false.")),
    }
}

fn length(args: &Value, key: &str) -> Result<Option<f64>, String> {
    present(args, key)
        .map(|v| quantity(v, Quantity::Length, &format!("the {key}")))
        .transpose()
}

/// `{"face_group": id}` or `{"part": .., "faces": [..]}`.
pub(crate) fn faces_pick(project: &Project, v: &Value, what: &str) -> Result<Target, String> {
    if let Some(g) = present(v, "face_group") {
        return Ok(Target::FaceGroup {
            group: FaceGroupId(number(g, "face_group")?),
        });
    }
    let how = || format!("\"{what}\" needs \"part\" and \"faces\" (or \"face_group\").");
    let part = part_named(project, present(v, "part").ok_or_else(how)?)?;
    let faces = (present(v, "faces").and_then(Value::as_array))
        .ok_or_else(how)?
        .iter()
        .map(|f| small(f, "faces").map(FaceId))
        .collect::<Result<Vec<_>, _>>()?;
    let known = project.part(part);
    if faces.is_empty() {
        return Err(format!(
            "\"faces\" of \"{what}\" is empty. Pick at least one face."
        ));
    }
    if let Some(bad) = faces
        .iter()
        .find(|f| known.is_none_or(|p| p.face(**f).is_none()))
    {
        return Err(format!(
            "'{}' has no face {}.",
            project.part_name(part),
            bad.0
        ));
    }
    Ok(Target::Faces { part, faces })
}

/// The round edge of a bolt's head or nut: `{"part": .., "edge": n}` or `{"part": ..,
/// "circle_at": {x, y, z, unit}}` (the round edge with its centre there). The other arcs
/// of the same circle are taken along.
fn round_pick(project: &Project, v: &Value, what: &str) -> Result<Target, String> {
    let how = || format!("\"{what}\" needs \"part\" and \"edge\" or \"circle_at\".");
    let id = part_named(project, present(v, "part").ok_or_else(how)?)?;
    let part = project.part(id).ok_or_else(how)?;
    let edge = if let Some(at) = present(v, "circle_at") {
        let at = vector(at, Quantity::Length, "the circle centre")?;
        (part.edges.iter())
            .filter_map(|e| Some((e.id, e.circle?.centre.minus(at).length())))
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .filter(|(_, d)| *d <= 0.1)
            .map(|(e, _)| e)
            .ok_or_else(|| format!("'{}' has no round edge with its centre there.", part.name))?
    } else {
        PartEdgeId(small(present(v, "edge").ok_or_else(how)?, "edge")?)
    };
    let edges = simplesim_core::bolt_holes::round_edge(part, edge)
        .ok_or_else(|| format!("Edge {} of '{}' is not a round edge.", edge.0, part.name))?;
    Ok(Target::PartEdges { part: id, edges })
}

/// A material of the call (`library`, `material_id` or `custom`): the command that adds it
/// when the project does not have it, and its id. `None` when none is given.
pub(crate) fn material_pick(
    project: &Project,
    args: &Value,
) -> Result<Option<(Vec<Command>, MaterialId)>, String> {
    let given = [
        present(args, "library").is_some(),
        present(args, "material_id").is_some(),
        present(args, "custom").is_some(),
    ];
    if given.iter().filter(|c| **c).count() > 1 {
        return Err("Give only one of \"library\", \"material_id\" or \"custom\".".into());
    }
    if let Some(id) = present(args, "material_id") {
        let id = MaterialId(number(id, "material_id")?);
        if project.material(id).is_none() {
            return Err(format!("This project has no material with id {}.", id.0));
        }
        return Ok(Some((Vec::new(), id)));
    }
    let material = if let Some(v) = present(args, "library") {
        find_builtin(v.as_str().ok_or("\"library\" must be text.")?)?
    } else if let Some(v) = present(args, "custom") {
        custom_material(v)?
    } else {
        return Ok(None);
    };
    let plan = material_plan(project, &material);
    Ok(Some((plan.add.into_iter().collect(), plan.id)))
}

fn joint_kind(args: &Value) -> Result<Option<JointKind>, String> {
    Ok(match present(args, "type").map(|v| v.as_str()) {
        None => None,
        Some(Some("bonded")) => Some(JointKind::Bonded),
        Some(Some("sliding")) => Some(JointKind::Sliding),
        Some(Some("not_joined")) => Some(JointKind::NotJoined),
        Some(_) => return Err("\"type\" must be bonded, sliding or not_joined.".into()),
    })
}

/// `"gap_limit"`: a length, `"default"` (the study's) or left out (`None`).
fn gap_of(args: &Value) -> Result<Option<Option<f64>>, String> {
    match present(args, "gap_limit") {
        None => Ok(None),
        Some(Value::String(s)) if s == "default" => Ok(Some(None)),
        Some(_) => Ok(Some(length(args, "gap_limit")?)),
    }
}

fn named_id(args: &Value, key: &str, names: &[(u64, &str)], what: &str) -> Result<u64, String> {
    let v = need(args, key)?;
    let found: Vec<u64> = match v {
        Value::Number(n) => (names.iter())
            .filter(|(id, _)| Some(*id) == n.as_u64())
            .map(|x| x.0)
            .collect(),
        Value::String(name) => (names.iter())
            .filter(|(_, n)| n == name)
            .map(|x| x.0)
            .collect(),
        _ => Vec::new(),
    };
    match found.as_slice() {
        [one] => Ok(*one),
        [] => Err(format!("This project has no {what} {v}.")),
        _ => Err(format!("More than one {what} is called {v}. Use its id.")),
    }
}

/// The stiffness of a spring along or across its line, in N/mm.
fn spring_stiffness(args: &Value, key: &str) -> Result<Option<f64>, String> {
    let Some(v) = present(args, key) else {
        return Ok(None);
    };
    let value = (v.get("value").and_then(Value::as_f64))
        .ok_or_else(|| format!("\"{key}\" needs a value and a unit."))?;
    let unit = v.get("unit").and_then(Value::as_str).unwrap_or("");
    let (force, long) = unit.split_once('/').unwrap_or((unit, ""));
    let force = quantity(
        &json!({"value": value, "unit": force}),
        Quantity::Force,
        key,
    );
    let long = quantity(&json!({"value": 1, "unit": long}), Quantity::Length, key);
    match (force, long) {
        (Ok(f), Ok(l)) => Ok(Some(f / l)),
        _ => Err(format!("\"{key}\" takes the units N/mm, N/m and lbf/in.")),
    }
}

/// Turning stiffness in N·mm per radian.
fn turning_stiffness(args: &Value) -> Result<Option<f64>, String> {
    let Some(v) = present(args, "turning_stiffness") else {
        return Ok(None);
    };
    let unit = v.get("unit").and_then(Value::as_str).unwrap_or("");
    let moment = unit
        .strip_suffix("/rad")
        .ok_or("\"turning_stiffness\" takes the units N*mm/rad, N*m/rad and lbf*in/rad.")?;
    let v = json!({"value": v.get("value"), "unit": moment});
    quantity(&v, Quantity::Moment, "the turning stiffness").map(Some)
}

fn spring(project: &Project, args: &Value) -> Result<ConnectorKind, String> {
    let direction = crate::format7::direction_arg(args, "direction")?;
    Ok(ConnectorKind::Spring(Spring {
        a: faces_pick(project, need(args, "a")?, "a")?,
        b: present(args, "b")
            .map(|v| faces_pick(project, v, "b"))
            .transpose()?,
        stiffness: spring_stiffness(args, "stiffness")?.ok_or("\"stiffness\" is missing.")?,
        sideways_stiffness: spring_stiffness(args, "sideways_stiffness")?.unwrap_or(0.0),
        turning_stiffness: turning_stiffness(args)?.unwrap_or(0.0),
        start_force: present(args, "start_force")
            .map(|v| quantity(v, Quantity::Force, "the start force"))
            .transpose()?
            .unwrap_or(0.0),
        direction,
    }))
}

fn pin(project: &Project, args: &Value, extra: &mut Vec<Command>) -> Result<ConnectorKind, String> {
    let holes = (need(args, "holes")?.as_array())
        .ok_or("\"holes\" must be a list, one entry per part.")?
        .iter()
        .map(|h| {
            // A hole in a sheet has no wall: it is given by its round edge.
            if present(h, "edge").is_some() || present(h, "circle_at").is_some() {
                round_pick(project, h, "holes")
            } else {
                faces_pick(project, h, "holes")
            }
        })
        .collect::<Result<Vec<_>, _>>()?;
    let material = material_pick(project, args)?.map(|(add, id)| {
        extra.extend(add);
        id
    });
    Ok(ConnectorKind::Pin(Pin {
        holes,
        diameter: length(args, "diameter")?,
        material,
        stiff: flag(args, "stiff")?,
        hold_turning: flag(args, "hold_turning")?,
        hold_sliding: flag(args, "hold_sliding")?,
    }))
}

fn bolt(
    project: &Project,
    args: &Value,
    extra: &mut Vec<Command>,
) -> Result<ConnectorKind, String> {
    let head = round_pick(project, need(args, "head")?, "head")?;
    let end = match (present(args, "nut"), present(args, "thread")) {
        (Some(v), None) => BoltEnd::Nut {
            edge: round_pick(project, v, "nut")?,
        },
        (None, Some(v)) => BoltEnd::Thread {
            hole: faces_pick(project, v, "thread")?,
        },
        _ => return Err("A bolt needs \"nut\" (a round edge) or \"thread\" (faces).".into()),
    };
    let size = match present(args, "size") {
        None => {
            let fits = simplesim_core::bolt_holes::suggested_size(project, &head)
                .ok_or("\"size\" is missing.")?;
            BoltSize::Metric { m: fits.m }
        }
        Some(Value::String(name)) => {
            let m = (name
                .trim()
                .trim_start_matches(['M', 'm'])
                .parse::<u32>()
                .ok())
            .filter(|m| MetricSize::find(*m).is_some())
            .ok_or_else(|| format!("'{name}' is not a metric coarse size such as M8."))?;
            BoltSize::Metric { m }
        }
        Some(v) => BoltSize::Custom {
            diameter: length(v, "diameter")?.ok_or("\"size\" needs a \"diameter\".")?,
            head_diameter: length(v, "head_diameter")?,
            stress_area: present(v, "stress_area_mm2")
                .map(|a| a.as_f64().ok_or("\"stress_area_mm2\" must be a number."))
                .transpose()?,
        },
    };
    let strength = match present(args, "strength") {
        Some(Value::String(class)) => BoltStrength::Class {
            class: serde_json::from_value::<StrengthClass>(json!(class))
                .map_err(|_| format!("'{class}' is not a strength class such as 8.8."))?,
        },
        Some(v) => {
            let (add, material) = material_pick(project, v)?
                .ok_or("\"strength\" needs a class such as \"8.8\", or a material.")?;
            extra.extend(add);
            BoltStrength::Material { material }
        }
        None => return Err("\"strength\" is missing (a class such as \"8.8\").".into()),
    };
    let tightening = match present(args, "tightening") {
        None => Tightening::None,
        Some(Value::String(s)) if s == "none" => Tightening::None,
        Some(v) => match (present(v, "force"), present(v, "torque")) {
            (Some(f), None) => Tightening::Force {
                force: quantity(f, Quantity::Force, "the tightening force")?,
            },
            (None, Some(t)) => Tightening::Torque {
                torque: quantity(t, Quantity::Moment, "the tightening torque")?,
                friction_factor: match present(v, "friction_factor") {
                    None => FRICTION_FACTOR,
                    Some(k) => k.as_f64().ok_or("\"friction_factor\" must be a number.")?,
                },
            },
            _ => return Err("\"tightening\" is \"none\", a force or a torque.".into()),
        },
    };
    Ok(ConnectorKind::Bolt(Bolt {
        head,
        end,
        size,
        strength,
        tightening,
    }))
}

/// The kind of a connector call and the commands that must come before it.
fn connector_kind(
    project: &Project,
    args: &Value,
) -> Result<(Vec<Command>, ConnectorKind), String> {
    let mut extra = Vec::new();
    let kind = match required_str(args, "kind")? {
        "rigid_link" => ConnectorKind::RigidLink(RigidLink {
            a: faces_pick(project, need(args, "a")?, "a")?,
            b: faces_pick(project, need(args, "b")?, "b")?,
        }),
        "spring" => spring(project, args)?,
        "pin" => pin(project, args, &mut extra)?,
        "bolt" => bolt(project, args, &mut extra)?,
        other => {
            return Err(format!(
                "Unknown connector '{other}'. Use rigid_link, spring, pin or bolt."
            ));
        }
    };
    Ok((extra, kind))
}

fn place(project: &Project, args: &Value) -> Result<Command, String> {
    let id = part_named(project, need(args, "part")?)?;
    let part = project.part(id).ok_or("The part is not in the project.")?;
    if flag(args, "reset")? {
        return Ok(Command::SetPartPlacement {
            part: id,
            placement: None,
        });
    }
    let (mut moved, mut angles) = part.typed_place();
    if let Some(v) = present(args, "moved") {
        moved = vector(v, Quantity::Length, "the movement")?;
    }
    if let Some(v) = present(args, "turned") {
        let o = v
            .as_object()
            .ok_or("\"turned\" is {\"x\": .., \"y\": .., \"z\": ..} in degrees.")?;
        // An angle left out stays as it is.
        for (key, value) in o {
            let k = ["x", "y", "z"]
                .iter()
                .position(|a| a == key)
                .ok_or_else(|| format!("\"turned\" takes x, y and z, not \"{key}\"."))?;
            if !value.is_null() {
                angles[k] = (value.as_f64())
                    .ok_or_else(|| format!("\"turned\": \"{key}\" is not a number."))?;
            }
        }
    }
    Ok(Command::SetPartPlacement {
        part: id,
        placement: part.place_typed(moved, angles),
    })
}

fn face_to_face(project: &Project, args: &Value) -> Result<Command, String> {
    let face = |part_key: &str, face_key: &str| {
        let id = part_named(project, need(args, part_key)?)?;
        let part = project.part(id).ok_or("The part is not in the project.")?;
        let n = small(need(args, face_key)?, face_key)?;
        let face = part
            .face(FaceId(n))
            .ok_or_else(|| format!("'{}' has no face {n}.", part.name))?;
        Ok::<_, String>((part, face))
    };
    let (part, moving) = face("part", "face")?;
    let (onto, fixed) = face("onto_part", "onto_face")?;
    if part.id == onto.id {
        return Err("Pick a face of another part to put it against.".into());
    }
    let placement = part.placement.unwrap_or_default().put_face_on(
        moving,
        fixed,
        flag(args, "same_way")?,
        length(args, "gap")?.unwrap_or(0.0),
    )?;
    Ok(Command::SetPartPlacement {
        part: part.id,
        placement: (!placement.is_identity()).then_some(placement),
    })
}

/// The commands of one of the changing tools. Nothing is changed.
pub(crate) fn commands(
    project: &Project,
    name: &str,
    args: &Value,
) -> Result<Vec<Command>, String> {
    Ok(match name {
        "set_study_parts" => {
            let study = study_id(project, args)?;
            let parts = (need(args, "parts")?.as_array())
                .ok_or("\"parts\" must be a list of part names or ids.")?
                .iter()
                .map(|p| part_named(project, p))
                .collect::<Result<Vec<_>, _>>()?;
            vec![Command::SetStudyParts { study, parts }]
        }
        "place_part" => vec![place(project, args)?],
        "face_to_face" => vec![face_to_face(project, args)?],
        "set_part_material" => {
            let study = study_id(project, args)?;
            let part = part_named(project, need(args, "part")?)?;
            let picked = material_pick(project, args)?;
            let back = flag(args, "use_study_material")?;
            if picked.is_some() == back {
                return Err(
                    "Give a material (\"library\", \"material_id\" or \"custom\") or \
                     \"use_study_material\": true."
                        .into(),
                );
            }
            let (mut out, material) = match picked {
                Some((add, id)) => (add, Some(id)),
                None => (Vec::new(), None),
            };
            out.push(Command::SetPartMaterial {
                study,
                part,
                material,
                orientation: None,
            });
            out
        }
        "set_gap_limit" => {
            let study = study_id(project, args)?;
            let gap_limit =
                gap_of(args)?.ok_or("\"gap_limit\" is missing: a length, or \"default\".")?;
            vec![Command::SetGapLimit { study, gap_limit }]
        }
        "add_joint" => vec![Command::AddJoint {
            study: study_id(project, args)?,
            name: match present(args, "name") {
                Some(v) => v.as_str().ok_or("\"name\" must be text.")?.to_string(),
                None => String::new(),
            },
            a: crate::thin_tools::joint_pick(project, need(args, "a")?, "a")?,
            b: crate::thin_tools::joint_pick(project, need(args, "b")?, "b")?,
            kind: joint_kind(args)?.unwrap_or_default(),
            gap_limit: gap_of(args)?.flatten(),
        }],
        "update_joint" => {
            let all: Vec<(u64, &str)> = (project.studies.iter())
                .flat_map(|s| &s.assembly.joints)
                .map(|j| (j.id.0, j.name.as_str()))
                .collect();
            let id = JointId(named_id(args, "joint", &all, "joint")?);
            let (_, old) = project.joint(id).ok_or("That joint does not exist.")?;
            let pick = |key: &str, old: &Target| match present(args, key) {
                Some(v) => crate::thin_tools::joint_pick(project, v, key),
                None => Ok(old.clone()),
            };
            vec![Command::UpdateJoint {
                id,
                name: match present(args, "name") {
                    Some(v) => v.as_str().ok_or("\"name\" must be text.")?.to_string(),
                    None => old.name.clone(),
                },
                a: pick("a", &old.a)?,
                b: pick("b", &old.b)?,
                kind: joint_kind(args)?.unwrap_or(old.kind),
                gap_limit: gap_of(args)?.unwrap_or(old.gap_limit),
            }]
        }
        "add_connector" => {
            let study = study_id(project, args)?;
            let (mut out, kind) = connector_kind(project, args)?;
            let name = match present(args, "name") {
                Some(v) => v.as_str().ok_or("\"name\" must be text.")?.to_string(),
                None => {
                    let mut noun = kind.noun().to_string();
                    if let Some(first) = noun.get_mut(0..1) {
                        first.make_ascii_uppercase();
                    }
                    let n = (project.studies.iter())
                        .flat_map(|s| &s.assembly.connectors)
                        .count();
                    format!("{noun} {}", n + 1)
                }
            };
            out.push(Command::AddConnector { study, name, kind });
            out
        }
        "update_connector" => {
            let all: Vec<(u64, &str)> = (project.studies.iter())
                .flat_map(|s| &s.assembly.connectors)
                .map(|c| (c.id.0, c.name.as_str()))
                .collect();
            let id = ConnectorId(named_id(args, "connector", &all, "connector")?);
            let (_, old) = project
                .connector(id)
                .ok_or("That connector does not exist.")?;
            let (mut out, kind) = match present(args, "kind") {
                Some(_) => connector_kind(project, args)?,
                None => (Vec::new(), old.kind.clone()),
            };
            let new_name = match present(args, "name") {
                Some(v) => v.as_str().ok_or("\"name\" must be text.")?.to_string(),
                None => old.name.clone(),
            };
            out.push(Command::UpdateConnector {
                id,
                name: new_name,
                kind,
            });
            out
        }
        other => return Err(format!("Unknown tool '{other}'.")),
    })
}

fn read_file(args: &Value, base: &Path) -> Result<(PathBuf, String, Vec<u8>), String> {
    let path = base.join(required_str(args, "path")?);
    let bytes =
        std::fs::read(&path).map_err(|e| format!("Could not read {}: {e}", path.display()))?;
    let file_name = (path.file_name().and_then(|n| n.to_str()))
        .unwrap_or("part.step")
        .to_string();
    Ok((path, file_name, bytes))
}

/// The `list_bodies` reply: the solid bodies of a CAD file.
pub(crate) fn list_bodies(
    project: &Project,
    args: &Value,
    base: &Path,
) -> Result<(String, Value), String> {
    let (_, file_name, bytes) = read_file(args, base)?;
    let bodies = simplesim_mesh::read_bodies(&file_name, &bytes).map_err(|e| e.to_string())?;
    let u = project.display_units;
    let rows: Vec<Value> = bodies
        .iter()
        .map(|b| {
            json!({"body": b.index, "name": b.label(), "faces": b.part.faces.len(),
                "centre": shown_vec(u, Quantity::Length, b.centre.to_array()),
                "size": shown_vec(u, Quantity::Length, b.size),
                "volume": shown(u, Quantity::Volume, b.volume)})
        })
        .collect();
    let lines: Vec<String> = bodies
        .iter()
        .map(|b| format!("{}: {}", b.index, b.label()))
        .collect();
    Ok((
        format!(
            "{} has {} solid bodies ({}).",
            file_name,
            bodies.len(),
            lines.join(", ")
        ),
        json!({"bodies": rows}),
    ))
}

/// Adds bodies of a CAD file as parts (`"bodies"`: their numbers or names, all when left
/// out) and gives them to the study, beside the parts it has. One undo step.
fn import_bodies(
    session: &mut Session,
    args: &Value,
    base: &Path,
) -> Result<(String, Value), String> {
    let (_, file_name, bytes) = read_file(args, base)?;
    let bodies = simplesim_mesh::read_bodies(&file_name, &bytes).map_err(|e| e.to_string())?;
    let ticked: Vec<u32> = match present(args, "bodies") {
        None => bodies.iter().map(|b| b.index).collect(),
        Some(v) => (v.as_array())
            .ok_or("\"bodies\" must be a list of body numbers or names (see list_bodies).")?
            .iter()
            .map(|x| {
                (bodies.iter())
                    .find(|b| {
                        x.as_u64() == Some(u64::from(b.index))
                            || x.as_str().is_some_and(|s| s == b.label())
                    })
                    .map(|b| b.index)
                    .ok_or_else(|| format!("'{file_name}' has no body {x}."))
            })
            .collect::<Result<_, _>>()?,
    };
    let project = session.project();
    let mut new = simplesim_mesh::new_bodies(project, &file_name, &bodies, &ticked);
    if new.is_empty() {
        return Err("No body was chosen.".into());
    }
    if let (Some(name), [only]) = (present(args, "name"), new.as_mut_slice()) {
        only.name = name.as_str().ok_or("\"name\" must be text.")?.to_string();
    }
    let study = if present(args, "study").is_some() || project.studies.len() == 1 {
        Some(study_id(project, args)?)
    } else {
        None
    };
    let make_study = project.studies.is_empty();
    let flat = study
        .and_then(|id| project.study(id))
        .is_some_and(|s| s.dimension.is_2d());
    if flat && (new.len() > 1 || present(args, "study").is_none()) {
        return Err(
            "A 2D study works with one part only. Say which 3D study gets the parts, \
             or import into a project without a 2D study."
                .into(),
        );
    }
    let names: Vec<String> = new.iter().map(|b| format!("'{}'", b.name)).collect();
    let step = StepFile::new(file_name.clone(), bytes);
    let label = format!("Import {} from '{file_name}'", names.join(", "));
    let (parts, study) = session
        .apply_group(label, |g| {
            let added = g.apply(Command::AddBodies {
                step,
                bodies: new,
                studies: Vec::new(),
            })?;
            let parts: Vec<PartId> = added.created.into_iter().map(PartId).collect();
            let study = if make_study {
                let made = g.apply(Command::NewStudy {
                    name: "Study 1".into(),
                    dimension: simplesim_core::model::Dimension::Solid3d,
                    part: None,
                    section: None,
                })?;
                made.created.first().map(|i| StudyId(*i))
            } else {
                study
            };
            if let Some(study) = study {
                add_parts_to_study(g, study, &parts)?;
            }
            Ok((parts, study))
        })
        .map_err(|e| e.to_string())?;
    let ids: Vec<u64> = parts.iter().map(|p| p.0).collect();
    let note = match study.and_then(|id| session.project().study(id)) {
        Some(s) => format!(" They are parts of study '{}'.", s.name),
        None => " No study has them yet: use set_study_parts.".into(),
    };
    Ok((
        format!(
            "Imported {}.{note} See project_info for the faces.",
            names.join(", ")
        ),
        json!({"parts": ids, "study": study.map(|s| s.0), "created": ids}),
    ))
}

/// Replaces the CAD file of a part (and of the other parts of the same file) with a newer
/// one. `"bodies"`: `[{"part": .., "body": n or null}]` says which body each part becomes,
/// where the file has several and it is not clear. One undo step.
fn replace_part(
    session: &mut Session,
    args: &Value,
    base: &Path,
) -> Result<(String, Value), String> {
    let (_, file_name, bytes) = read_file(args, base)?;
    let project = session.project();
    let part = match present(args, "part") {
        Some(v) => part_named(project, v)?,
        None => match project.parts.as_slice() {
            [only] => only.id,
            [] if !project.frames.is_empty() => {
                return Err(
                    "The project has no part. To replace the lines of a frame of beams, use \
                     replace_frame."
                        .into(),
                );
            }
            [] => return Err("The project has no part.".into()),
            _ => return Err("The project has several parts. Say which one with \"part\".".into()),
        },
    };
    // Read as the window reads it. Saying bodies always matches body by body.
    let mut update = if present(args, "bodies").is_some() {
        simplesim_mesh::replace_file(project, part, &file_name, &bytes)
            .map_err(|e| e.to_string())?
    } else {
        match simplesim_mesh::read_newer_file(project, part, &file_name, &bytes)? {
            NewerFile::One(new) => {
                let done = replace_one(session, part, &file_name, bytes, *new)?;
                let mut lines = vec![format!("{}:", done.part_name)];
                lines.extend(done.lines);
                return Ok((
                    format!("Done: {}. {}", done.description, lines.join(" ")),
                    json!({"description": done.description, "created": [], "report": lines}),
                ));
            }
            NewerFile::Bodies(update) => *update,
        }
    };
    let mut choices = Vec::new();
    if let Some(v) = present(args, "bodies") {
        for row in v
            .as_array()
            .ok_or("\"bodies\" is a list of {\"part\": .., \"body\": n}.")?
        {
            let id = part_named(project, need(row, "part")?)?;
            if !update.parts.iter().any(|r| r.part == id) {
                return Err(format!(
                    "'{}' is not made from the same CAD file.",
                    project.part_name(id)
                ));
            }
            let body = match row.get("body") {
                None => return Err("Each entry of \"bodies\" needs \"body\": n or null.".into()),
                Some(Value::Null) => None,
                Some(n) => {
                    let n = small(n, "body")?;
                    if !update.bodies.iter().any(|b| b.index == n) {
                        return Err(format!("'{file_name}' has no body {n}."));
                    }
                    Some(n)
                }
            };
            choices.push((id, body));
        }
    }
    for (id, body) in &choices {
        update.choose(project, *id, *body);
    }
    let open: Vec<String> = (update.unclear.iter())
        .filter(|p| update.choice(**p).is_none() && !choices.iter().any(|c| c.0 == **p))
        .map(|p| project.part_name(*p))
        .collect();
    if !open.is_empty() {
        let list: Vec<String> = (update.bodies.iter())
            .map(|b| format!("{}: {}", b.index, b.label()))
            .collect();
        return Err(format!(
            "It is not clear which body of '{file_name}' these parts become: {}. Say it with \
             \"bodies\": [{{\"part\": .., \"body\": n or null}}]. The bodies are {}.",
            open.join(", "),
            list.join(", ")
        ));
    }
    let studies: Vec<StudyId> = (project.studies.iter())
        .filter(|s| !s.dimension.is_2d() && update.parts.iter().any(|r| s.has_part(r.part)))
        .map(|s| s.id)
        .collect();
    let report = update.report(project)?;
    let mut lines = Vec::new();
    for (id, r) in &report.matched {
        lines.push(format!("{}:", project.part_name(*id)));
        lines.extend(r.lines());
    }
    let before = project.clone();
    let command = update.command(studies);
    let (outcome, notes) = session
        .apply_group(command.describe_in(&before), |g| {
            let outcome = g.apply(command)?;
            let notes = measure_again(g, &before);
            Ok((outcome, notes))
        })
        .map_err(|e| e.to_string())?;
    lines.extend(notes);
    Ok((
        format!("Done: {}. {}", outcome.description, lines.join(" ")),
        json!({"description": outcome.description, "created": outcome.created,
            "report": lines}),
    ))
}

/// The data `project_info` gives for `project`: every part, face, edge, study, joint and
/// connector with its number.
pub fn project_data(project: Project) -> Value {
    let mut state = crate::tools::State::new();
    state.replace_project(project, None);
    crate::tools::project_info(&state).1
}

/// Runs one tool of [`is_tool`] on `session` as one undo step: the reply text and data.
/// File paths in `args` are read relative to `base`. The joints are not found here: call
/// [`refresh_joints`] after it.
pub fn run(
    session: &mut Session,
    name: &str,
    args: &Value,
    base: &Path,
) -> Result<(String, Value), String> {
    match name {
        "import_bodies" => import_bodies(session, args, base),
        "replace_part" => replace_part(session, args, base),
        _ => {
            let commands = commands(session.project(), name, args)?;
            let label = (commands.last())
                .map(|c| c.describe_in(session.project()))
                .unwrap_or_default();
            let outcomes = session
                .apply_group(label.clone(), |g| {
                    (commands.into_iter())
                        .map(|c| g.apply(c))
                        .collect::<Result<Vec<_>, _>>()
                })
                .map_err(|e| e.to_string())?;
            let description = (outcomes.last()).map_or(label, |o| o.description.clone());
            let created: Vec<u64> = outcomes.into_iter().flat_map(|o| o.created).collect();
            Ok((
                format!("Done: {description}."),
                json!({"description": description, "created": created}),
            ))
        }
    }
}

fn pick_schema(what: &str) -> Value {
    json!({
        "type": "object",
        "description": format!("{what}: {{\"part\": name or id, \"faces\": [numbers of that part]}} or {{\"face_group\": id}}."),
    })
}

fn part_schema(what: &str) -> Value {
    json!({"description": what, "oneOf": [{"type": "integer"}, {"type": "string"}]})
}

fn connector_properties() -> Value {
    json!({
        "name": {"type": "string"},
        "kind": {"type": "string", "enum": ["rigid_link", "spring", "pin", "bolt"]},
        "a": pick_schema("Rigid link and spring: one end (faces, also on a shell)"),
        "b": pick_schema("Rigid link: the other end. Spring: the other end, left out for the ground"),
        "stiffness": {"type": "object", "description": "Spring: {\"value\", \"unit\"} in N/mm, N/m or lbf/in along its line."},
        "sideways_stiffness": {"type": "object"},
        "turning_stiffness": {"type": "object", "description": "N*mm/rad, N*m/rad or lbf*in/rad."},
        "start_force": {"type": "object", "description": "Force in the spring before any load."},
        "direction": {"type": "object", "description": "Spring line {x, y, z}; needed for a spring to the ground (it points from the part to the ground)."},
        "holes": {"type": "array", "items": {"type": "object"}, "description": "Pin: the holes, at least two: the round faces {part, faces} of a solid, or in a part calculated as a shell the round edge {part, edge} or {part, circle_at}."},
        "diameter": {"type": "object", "description": "Pin: diameter; the smallest hole's when left out."},
        "library": {"type": "string", "description": "Pin: its material (or material_id or custom)."},
        "material_id": {"type": "integer"},
        "custom": {"type": "object"},
        "stiff": {"type": "boolean", "description": "Pin: fully stiff."},
        "hold_turning": {"type": "boolean"},
        "hold_sliding": {"type": "boolean"},
        "head": {"type": "object", "description": "Bolt: the round edge under the head, {part, edge} or {part, circle_at: {x, y, z, unit}}."},
        "nut": {"type": "object", "description": "Bolt with a nut: the round edge under the nut, as head."},
        "thread": pick_schema("Bolt into a threaded hole: its round faces (instead of nut)"),
        "size": {"description": "\"M8\" or {diameter, head_diameter, stress_area_mm2}; the metric size that fits the hole when left out."},
        "strength": {"description": "\"8.8\" (strength class) or {\"material_id\"|\"library\"|\"custom\": ..}."},
        "tightening": {"description": "\"none\" (default), {\"force\": {value, unit}} or {\"torque\": {value, unit}, \"friction_factor\": 0.2}. A torque gives the force only to about +/-25 to 30 %."},
    })
}

/// The tool list of this module.
pub(crate) fn definitions() -> Vec<Value> {
    let merge = |a: Value, b: Value| {
        let mut a = a;
        if let (Some(a), Value::Object(b)) = (a.as_object_mut(), b) {
            a.extend(b);
        }
        a
    };
    let joint = json!({
        "name": {"type": "string"},
        "a": pick_schema("The faces on one part (of shells and beams also {\"part\", \"edges\"} or {\"frame\", \"beams\"|\"points\"})"),
        "b": pick_schema("The faces on the other part (or edges, as a)"),
        "type": {"type": "string", "enum": ["bonded", "sliding", "not_joined"]},
        "gap_limit": {"description": "The gap that counts as touching for this joint: a length, or \"default\"."},
    });
    vec![
        tool(
            "list_bodies",
            "Reads a STEP or IGES file and lists its solid bodies (number, name, size). Changes nothing.",
            json!({"path": {"type": "string"}}),
            &["path"],
        ),
        tool(
            "import_bodies",
            "Imports bodies of a STEP or IGES file as parts (all of them when \"bodies\" is left out) and adds them to the study beside its parts (makes Study 1 when the project has none). Joints between touching parts are found. One undo step.",
            json!({"path": {"type": "string"},
                "bodies": {"type": "array", "description": "Body numbers or names (see list_bodies)."},
                "name": {"type": "string", "description": "Name, when one body is imported."},
                "study": study_schema()}),
            &["path"],
        ),
        tool(
            "set_study_parts",
            "Sets all the parts of a 3D study, the first one first. One undo step.",
            json!({"study": study_schema(), "parts": {"type": "array", "description": "Part names or ids."}}),
            &["parts"],
        ),
        tool(
            "place_part",
            "Places a part by typed values: how far its middle is moved from where its CAD file has it, and how far it is turned about it. A value left out stays. One undo step.",
            json!({"part": part_schema("The part."),
                "moved": {"type": "object", "description": "{x, y, z, unit}."},
                "turned": {"type": "object", "description": "{x, y, z} in degrees; an angle left out is not changed."},
                "reset": {"type": "boolean", "description": "Back to the place in the CAD file."}}),
            &["part"],
        ),
        tool(
            "face_to_face",
            "Moves a part so that one of its faces meets a face of another part: two flat faces against each other (with a gap, or facing the same way), or two round faces on one axis. One undo step.",
            json!({"part": part_schema("The part that moves."), "face": {"type": "integer"},
                "onto_part": part_schema("The part that stays."), "onto_face": {"type": "integer"},
                "same_way": {"type": "boolean"}, "gap": {"type": "object", "description": "{value, unit}."}}),
            &["part", "face", "onto_part", "onto_face"],
        ),
        tool(
            "set_part_material",
            "Gives one part of a study its own material (library, material_id or custom; a project material with the same name and values is used again), or the study's again (use_study_material). One undo step.",
            json!({"study": study_schema(), "part": part_schema("The part."),
                "library": {"type": "string"}, "material_id": {"type": "integer"},
                "custom": {"type": "object"}, "use_study_material": {"type": "boolean"}}),
            &["part"],
        ),
        tool(
            "set_gap_limit",
            "Sets the gap that still counts as touching for a study's automatic joints: a length, or \"default\". One undo step.",
            json!({"study": study_schema(), "gap_limit": {"description": "{value, unit} or \"default\"."}}),
            &["gap_limit"],
        ),
        tool(
            "add_joint",
            "Adds a joint between picked faces of two parts. (Touching parts get bonded joints by themselves.) One undo step.",
            merge(json!({"study": study_schema()}), joint.clone()),
            &["a", "b"],
        ),
        tool(
            "update_joint",
            "Changes a joint (id or name): type, name, faces or gap. Switch it off with apply_command set_suppressed, delete it with apply_command delete. One undo step.",
            merge(json!({"joint": {"description": "Id or name."}}), joint),
            &["joint"],
        ),
        tool(
            "add_connector",
            "Adds a rigid link, spring, pin or bolt between parts. Limits: no contact; a bolt or pin check is not a check to a design code; stresses near holes are not reliable. One undo step.",
            merge(json!({"study": study_schema()}), connector_properties()),
            &["kind"],
        ),
        tool(
            "update_connector",
            "Changes a connector (id or name): its name alone, or its kind with all the fields of that kind. Delete it with apply_command delete. One undo step.",
            merge(
                json!({"connector": {"description": "Id or name."}}),
                connector_properties(),
            ),
            &["connector"],
        ),
        tool(
            "replace_part",
            "Replaces the CAD file of a part (and of the other parts from the same file) with a newer one, keeping fixtures, loads and joints where the faces are found. Where it is not clear which body a part becomes, say it with \"bodies\". One undo step.",
            json!({"path": {"type": "string"}, "part": part_schema("Any part made from the old file."),
                "bodies": {"type": "array", "description": "[{\"part\": .., \"body\": n or null}]."}}),
            &["path"],
        ),
    ]
}

//! The tools for shells and beams (0.9.6, issue #373): CAD files with surfaces and lines,
//! shells from faces, frames of beams, cross-sections and joints. The command line runs the
//! same functions for its script steps of the same names, so both give the same commands from
//! the same JSON.
//!
//! [`plan`] turns a tool call into core commands (nothing is changed), [`run`] applies them as
//! one undo step. Loads and fixtures on shells and beams go through `add_load` and
//! `add_fixture`, with [`target_of`].

use std::path::Path;

use serde_json::{Value, json};
use simplesim_core::assembly_edit::add_parts_to_study;
use simplesim_core::beams::{Beam, BeamFrame, BeamPoint};
use simplesim_core::cross_section::SectionShape;
use simplesim_core::model::Dimension;
use simplesim_core::run::RunControl;
use simplesim_core::shell::{ShellFace, SurfacePosition};
use simplesim_core::{
    BeamId, BeamPointId, Command, CrossSectionId, DisplayUnits, FaceGroupId, FaceId, FrameId,
    JointId, Part, PartId, Project, Quantity, Session, StepFile, StudyId, Target, Vec3,
};
use simplesim_mesh::PickedShell;

use crate::assembly_tools::{material_pick, part_named};
use crate::strict::{no_empty_lists, only_keys, tool_keys};
use crate::tools::{
    present, quantity_schema, required_str, study_id, study_schema, tool, vector_schema,
};
use crate::units::{quantity, shown, vector};

/// The tools that only change what is already in the project (the live server offers them as
/// suggestions).
pub(crate) const CHANGING: [&str; 13] = [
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

/// True for the names [`run`] handles: also the script steps of the command line.
pub fn is_tool(name: &str) -> bool {
    CHANGING.contains(&name) || matches!(name, "import_cad" | "replace_frame")
}

/// Refuses arguments the tool `name` of this module would not read.
pub(crate) fn check_call(name: &str, args: &Value) -> Result<(), String> {
    let all = definitions();
    let own = (all.iter().cloned())
        .chain([crate::thin_report::definition()])
        .find(|d| d["name"] == name);
    match own {
        Some(def) => tool_keys(&def, args)?,
        None => return Err(format!("Unknown tool '{name}'.")),
    }
    // No solid bodies of a file is a choice, and no frames clears a study.
    no_empty_lists(args, &["faces", "beams", "points", "edges"])
}

/// What a changing tool comes to: its commands and what the user should know.
pub(crate) struct Plan {
    /// The commands, to apply as one undo step.
    pub commands: Vec<Command>,
    /// Sentences about what was measured or numbered.
    pub notes: Vec<String>,
    /// Extra data for the reply.
    pub data: Value,
}

impl Plan {
    fn one(command: Command) -> Self {
        Self {
            commands: vec![command],
            notes: Vec::new(),
            data: json!({}),
        }
    }
}

fn need<'a>(args: &'a Value, key: &str) -> Result<&'a Value, String> {
    present(args, key).ok_or_else(|| format!("\"{key}\" is missing."))
}

fn text<'a>(v: &'a Value, key: &str) -> Result<&'a str, String> {
    v.as_str().ok_or_else(|| format!("\"{key}\" must be text."))
}

fn number(v: &Value, key: &str) -> Result<u32, String> {
    v.as_u64()
        .and_then(|n| u32::try_from(n).ok())
        .ok_or_else(|| format!("\"{key}\" must be a whole number."))
}

fn numbers(args: &Value, key: &str) -> Result<Option<Vec<u32>>, String> {
    let Some(v) = present(args, key) else {
        return Ok(None);
    };
    v.as_array()
        .ok_or_else(|| format!("\"{key}\" must be a list of whole numbers."))?
        .iter()
        .map(|n| number(n, key))
        .collect::<Result<_, _>>()
        .map(Some)
}

fn truth(args: &Value, key: &str) -> Result<Option<bool>, String> {
    present(args, key)
        .map(|v| {
            v.as_bool()
                .ok_or_else(|| format!("\"{key}\" must be true or false."))
        })
        .transpose()
}

fn named<T>(
    all: &[T],
    v: &Value,
    what: &str,
    id: impl Fn(&T) -> u64,
    name: impl Fn(&T) -> &str,
) -> Result<u64, String> {
    let found: Vec<u64> = all
        .iter()
        .filter(|x: &&T| match v {
            Value::Number(n) => Some(id(x)) == n.as_u64(),
            Value::String(s) => name(x) == s,
            _ => false,
        })
        .map(&id)
        .collect();
    match found.as_slice() {
        [one] => Ok(*one),
        [] => Err(format!("This project has no {what} {v}.")),
        _ => Err(format!("More than one {what} is called {v}. Use its id.")),
    }
}

/// A frame by its id or name; the only one when `"frame"` is left out.
pub(crate) fn frame_of<'a>(project: &'a Project, args: &Value) -> Result<&'a BeamFrame, String> {
    let id = match present(args, "frame") {
        Some(v) => FrameId(named(&project.frames, v, "frame", |f| f.id.0, |f| &f.name)?),
        None => match project.frames.as_slice() {
            [one] => one.id,
            [] => return Err("This project has no frame of beams.".into()),
            _ => {
                return Err("The project has several frames. Say which one with \"frame\".".into());
            }
        },
    };
    project
        .frame(id)
        .ok_or_else(|| "That frame does not exist.".to_string())
}

fn section_of(project: &Project, v: &Value) -> Result<CrossSectionId, String> {
    named(
        &project.cross_sections,
        v,
        "cross-section",
        |s| s.id.0,
        |s| &s.name,
    )
    .map(CrossSectionId)
}

/// The beams or points of a frame (`"frame"` with `"beams"` or `"points"`); `None` when the
/// call names neither.
pub(crate) fn frame_target(project: &Project, args: &Value) -> Result<Option<Target>, String> {
    let beams = numbers(args, "beams")?;
    let points = numbers(args, "points")?;
    if present(args, "frame").is_none() && beams.is_none() && points.is_none() {
        return Ok(None);
    }
    if present(args, "faces").is_some()
        || present(args, "face_group").is_some()
        || present(args, "edges").is_some()
    {
        return Err("Give either beams or points of a frame, or faces or edges, not both.".into());
    }
    let frame = frame_of(project, args)?.id;
    Ok(Some(match (beams, points) {
        (Some(b), None) if !b.is_empty() => Target::Beams {
            frame,
            beams: b.into_iter().map(BeamId).collect(),
        },
        (None, Some(p)) if !p.is_empty() => Target::BeamPoints {
            frame,
            points: p.into_iter().map(BeamPointId).collect(),
        },
        _ => return Err("On a frame, give \"beams\" or \"points\" (their numbers).".into()),
    }))
}

/// One side of a joint: faces of a part, edges of a shell, or beams or points of a frame.
pub(crate) fn joint_pick(project: &Project, v: &Value, what: &str) -> Result<Target, String> {
    if let Some(t) = frame_target(project, v)? {
        only_keys(
            v,
            &format!("Side \"{what}\" of a joint"),
            &["frame", "beams", "points"],
        )?;
        return Ok(t);
    }
    if let Some(edges) = numbers(v, "edges")? {
        if present(v, "faces").is_some() || present(v, "face_group").is_some() {
            return Err(format!(
                "\"{what}\" has both \"edges\" and faces. A side of a joint is on one of the two: \
                 add a second joint for the other."
            ));
        }
        only_keys(
            v,
            &format!("Side \"{what}\" of a joint"),
            &["part", "edges"],
        )?;
        let part = part_named(project, need(v, "part")?)?;
        if edges.is_empty() {
            return Err(format!("\"edges\" of \"{what}\" is empty."));
        }
        return Ok(Target::PartEdges {
            part,
            edges: edges.into_iter().map(simplesim_core::PartEdgeId).collect(),
        });
    }
    crate::assembly_tools::faces_pick(project, v, what)
}

pub(crate) fn read_bytes(args: &Value, base: &Path) -> Result<(String, Vec<u8>), String> {
    let path = base.join(required_str(args, "path")?);
    let bytes =
        std::fs::read(&path).map_err(|e| format!("Could not read {}: {e}", path.display()))?;
    let name = (path.file_name().and_then(|n| n.to_str()))
        .unwrap_or("part.step")
        .to_string();
    Ok((name, bytes))
}

/// The `list_cad_items` reply: the solid bodies, surfaces and lines of a CAD file.
pub(crate) fn list_cad_items(args: &Value, base: &Path) -> Result<(String, Value), String> {
    check_call("list_cad_items", args)?;
    let (file_name, bytes) = read_bytes(args, base)?;
    let cad = simplesim_mesh::read_cad(&file_name, &bytes).map_err(|e| e.to_string())?;
    let mut notes = cad.notes.clone();
    notes.extend(cad.lines.iter().flat_map(|l| l.notes.clone()));
    let items: Vec<Value> = (cad.items().into_iter())
        .map(|i| {
            let kind = match i.kind {
                simplesim_mesh::CadItemKind::Solid(n) => json!({"kind": "solid", "body": n}),
                simplesim_mesh::CadItemKind::Surfaces => json!({"kind": "surfaces"}),
                simplesim_mesh::CadItemKind::Lines => json!({"kind": "lines"}),
            };
            let mut row = kind;
            row["name"] = json!(i.label);
            row["detail"] = json!(i.detail);
            row["imported_unless_you_choose"] = json!(i.ticked);
            row
        })
        .collect();
    let list: Vec<String> = (cad.items().into_iter())
        .map(|i| format!("{} ({})", i.label, i.detail))
        .collect();
    let mut message = format!("{file_name} holds: {}.", list.join("; "));
    for n in &notes {
        message.push(' ');
        message.push_str(n);
    }
    Ok((message, json!({"items": items, "notes": notes})))
}

/// The study that a new part or frame joins: the one named, else the only one.
fn study_for_new(project: &Project, args: &Value) -> Result<Option<StudyId>, String> {
    if present(args, "study").is_some() || project.studies.len() == 1 {
        study_id(project, args).map(Some)
    } else {
        Ok(None)
    }
}

fn new_study_command() -> Command {
    Command::NewStudy {
        name: "Study 1".into(),
        dimension: Dimension::Solid3d,
        part: None,
        section: None,
    }
}

fn where_note(project: &Project, study: Option<StudyId>) -> String {
    match study.and_then(|id| project.study(id)) {
        Some(s) => format!("They are in study '{}'.", s.name),
        None => "No study has them yet: use set_study_parts and set_study_frames.".into(),
    }
}

/// Imports the solids, surfaces and lines of a CAD file, as one undo step.
fn import_cad(session: &mut Session, args: &Value, base: &Path) -> Result<(String, Value), String> {
    let (file_name, bytes) = read_bytes(args, base)?;
    let cad = simplesim_mesh::read_cad(&file_name, &bytes).map_err(|e| e.to_string())?;
    let has_solids = !cad.bodies.is_empty();
    let ticked: Vec<u32> = match present(args, "bodies") {
        None => cad.bodies.iter().map(|b| b.index).collect(),
        Some(v) => (v.as_array())
            .ok_or("\"bodies\" must be a list of body numbers or names (see list_cad_items).")?
            .iter()
            .map(|x| {
                (cad.bodies.iter())
                    .find(|b| {
                        x.as_u64() == Some(u64::from(b.index))
                            || x.as_str().is_some_and(|s| s == b.label())
                    })
                    .map(|b| b.index)
                    .ok_or_else(|| format!("'{file_name}' has no body {x}."))
            })
            .collect::<Result<_, _>>()?,
    };
    let want = |key: &str, there: bool| -> Result<bool, String> {
        match truth(args, key)? {
            Some(true) if !there => Err(format!("'{file_name}' has no {key}.")),
            Some(x) => Ok(x),
            None => Ok(there && !has_solids),
        }
    };
    let surfaces = want("surfaces", cad.surfaces.is_some())?;
    let lines = want("lines", cad.lines.is_some())?;
    let project = session.project();
    let mut bodies = simplesim_mesh::new_bodies(project, &file_name, &cad.bodies, &ticked);
    let things = bodies.len() + usize::from(surfaces) + usize::from(lines);
    if things == 0 {
        return Err("Nothing was chosen to import.".into());
    }
    let stem = Path::new(&file_name)
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "Part".into());
    let given = present(args, "name")
        .map(|v| text(v, "name").map(str::to_string))
        .transpose()?;
    if let (Some(name), [only], false, false) = (&given, bodies.as_mut_slice(), surfaces, lines) {
        only.name = name.clone();
    }
    // One thing alone takes the name of the file; beside others it says what it is.
    let name_of = |what: &str| {
        let base = given.clone().unwrap_or_else(|| stem.clone());
        if things == 1 {
            base
        } else {
            format!("{base} {what}")
        }
    };
    let surface_name = name_of("surfaces");
    let frame_name = name_of("lines");
    let study = study_for_new(project, args)?;
    let make_study = project.studies.is_empty();
    let step = StepFile::new(file_name.clone(), bytes);
    let mut notes = cad.notes.clone();
    if lines && let Some(l) = &cad.lines {
        notes.extend(l.notes.clone());
    }
    let label = format!("Import from '{file_name}'");
    let (parts, frames, study) = session
        .apply_group(label, |g| {
            let mut parts: Vec<PartId> = Vec::new();
            let mut frames = Vec::new();
            let study = if make_study {
                let made = g.apply(new_study_command())?;
                made.created.first().map(|i| StudyId(*i))
            } else {
                study
            };
            let studies: Vec<StudyId> = study.into_iter().collect();
            if !bodies.is_empty() {
                let added = g.apply(Command::AddBodies {
                    step: step.clone(),
                    bodies,
                    studies: Vec::new(),
                })?;
                parts.extend(added.created.iter().map(|i| PartId(*i)));
                if let Some(study) = study {
                    add_parts_to_study(g, study, &parts)?;
                }
            }
            if let (true, Some(x)) = (surfaces, &cad.surfaces) {
                let added = g.apply(x.add_part(&surface_name, step.clone(), studies.clone()))?;
                parts.extend(added.created.iter().map(|i| PartId(*i)));
            }
            if let (true, Some(x)) = (lines, &cad.lines) {
                let added = g.apply(x.add_frame(&frame_name, step.clone(), studies.clone()))?;
                frames.extend(added.created.iter().copied());
            }
            Ok((parts, frames, study))
        })
        .map_err(|e| e.to_string())?;
    let project = session.project();
    let mut names: Vec<String> = parts
        .iter()
        .map(|p| format!("part '{}'", project.part_name(*p)))
        .collect();
    names.extend(
        (frames.iter())
            .filter_map(|f| project.frame(FrameId(*f)))
            .map(|f| format!("frame '{}' of {} beams", f.name, f.beams.len())),
    );
    let mut message = format!(
        "Imported {}. {}",
        names.join(", "),
        where_note(project, study)
    );
    if surfaces {
        message.push_str(" The surfaces need a thickness: use set_shell.");
    }
    if lines {
        message.push_str(" The beams need a cross-section: use add_cross_section and set_beams.");
    }
    for n in &notes {
        message.push(' ');
        message.push_str(n);
    }
    let ids: Vec<u64> = parts.iter().map(|p| p.0).collect();
    let created: Vec<u64> = ids.iter().chain(&frames).copied().collect();
    Ok((
        message,
        json!({"parts": ids, "frames": frames, "study": study.map(|s| s.0),
            "notes": notes, "created": created}),
    ))
}

fn only_part(project: &Project, args: &Value) -> Result<PartId, String> {
    match present(args, "part") {
        Some(v) => part_named(project, v),
        None => match project.parts.as_slice() {
            [only] => Ok(only.id),
            [] => Err("The project has no part.".into()),
            _ => Err("The project has several parts. Say which one with \"part\".".into()),
        },
    }
}

fn thickness_arg(args: &Value) -> Result<Option<Option<f64>>, String> {
    match present(args, "thickness") {
        None => Ok(None),
        Some(Value::String(s)) if s == "measured" => Ok(Some(None)),
        Some(v) => {
            only_keys(v, "\"thickness\"", &["value", "unit"])?;
            let t = quantity(v, Quantity::Length, "the thickness")?;
            if t <= 0.0 {
                return Err("The thickness must be more than 0.".into());
            }
            Ok(Some(Some(t)))
        }
    }
}

fn shell_faces_data(project: &Project, faces: &[ShellFace]) -> Value {
    let u = project.display_units;
    let len = |v: Option<f64>| v.map(|t| shown(u, Quantity::Length, t));
    Value::Array(
        faces
            .iter()
            .map(|f| {
                json!({"face": f.face.0, "measured": len(f.measured), "typed": len(f.typed),
                    "thickness_used": len(f.thickness())})
            })
            .collect(),
    )
}

/// What `make_shell` needs measured, apart from the planning, so that the window can measure
/// away from its own thread.
#[derive(Debug)]
pub(crate) struct ShellRequest {
    /// The part as it is now.
    pub part: Part,
    faces: Vec<FaceId>,
    typed: Option<Option<f64>>,
    units: DisplayUnits,
}

impl ShellRequest {
    /// Measures the faces (needs the CAD reader, and waits for it).
    pub(crate) fn measure(&self) -> Result<PickedShell, String> {
        simplesim_mesh::pick_shell(&self.part, &self.faces, self.units, &RunControl::new())
            .map_err(|e| e.to_string())
    }
}

/// Reads the arguments of `make_shell`. Quick: nothing is measured.
pub(crate) fn shell_request(project: &Project, args: &Value) -> Result<ShellRequest, String> {
    check_call("make_shell", args)?;
    let id = only_part(project, args)?;
    let part = project.part(id).ok_or("That part does not exist.")?;
    if part
        .shell
        .as_ref()
        .is_some_and(|s| s.source == simplesim_core::ShellSource::SurfaceFile)
    {
        return Err(format!(
            "Part '{}' comes from a file with surfaces, so it is a shell already. Use set_shell \
             to type its thickness.",
            part.name
        ));
    }
    let faces: Vec<FaceId> = match present(args, "face_group") {
        Some(g) => {
            let g = FaceGroupId(u64::from(number(g, "face_group")?));
            let group = project
                .face_group(g)
                .filter(|x| x.part == id)
                .ok_or("That face group is not on this part.")?;
            group.faces.clone()
        }
        None => numbers(args, "faces")?
            .ok_or("Say which faces with \"faces\" (see project_info).")?
            .into_iter()
            .map(FaceId)
            .collect(),
    };
    if let Some(bad) = faces.iter().find(|f| part.face(**f).is_none()) {
        return Err(format!("'{}' has no face {}.", part.name, bad.0));
    }
    Ok(ShellRequest {
        part: part.clone(),
        faces,
        typed: thickness_arg(args)?,
        units: project.display_units,
    })
}

/// The command of `make_shell` once the faces are measured.
pub(crate) fn shell_plan(
    project: &Project,
    request: &ShellRequest,
    picked: PickedShell,
) -> Result<Plan, String> {
    let (part, id, typed) = (&request.part, request.part.id, request.typed);
    let old = part.shell.clone();
    let shell_faces: Vec<ShellFace> = (picked.faces.iter())
        .map(|f| {
            let before = old.as_ref().and_then(|s| s.face(f.face));
            ShellFace {
                typed: typed.unwrap_or_else(|| before.and_then(|b| b.typed)),
                ..*f
            }
        })
        .collect();
    let u = project.display_units;
    let mut notes: Vec<String> = shell_faces
        .iter()
        .filter_map(|f| {
            let text = |t| u.value_text(Quantity::Length, t);
            let measured = f.measured.map(|t| format!("{} (measured)", text(t)));
            let typed = f.typed.map(|t| format!("{} (typed)", text(t)));
            Some(format!("Face {}: {}.", f.face.0, typed.or(measured)?))
        })
        .collect();
    notes.extend(picked.notes.iter().cloned());
    let data = json!({"faces": shell_faces_data(project, &shell_faces),
        "thickness_notes": picked.notes});
    changes_something(
        project,
        Plan {
            commands: vec![Command::SetPartShell {
                part: id,
                faces: shell_faces,
                edges: picked.edges,
            }],
            notes,
            data,
        },
    )
}

/// `set_shell`: thickness and position of faces that are in the shell already.
fn set_shell(project: &Project, args: &Value) -> Result<Plan, String> {
    let id = only_part(project, args)?;
    let part = project.part(id).ok_or("That part does not exist.")?;
    let shell = part.shell.as_ref().ok_or_else(|| {
        format!(
            "Part '{}' is a solid. Make it a shell first with make_shell.",
            part.name
        )
    })?;
    let chosen = numbers(args, "faces")?;
    if let Some(bad) = chosen
        .iter()
        .flatten()
        .find(|f| shell.face(FaceId(**f)).is_none())
    {
        return Err(format!(
            "Face {bad} is not in the shell of '{}'.",
            part.name
        ));
    }
    let thickness = thickness_arg(args)?;
    let position = match present(args, "position") {
        None => None,
        Some(v) => Some(match v.as_str() {
            Some("middle") => SurfacePosition::Middle,
            Some("top") => SurfacePosition::Top,
            Some("bottom") => SurfacePosition::Bottom,
            _ => return Err("\"position\" must be middle, top or bottom.".into()),
        }),
    };
    if thickness.is_none() && position.is_none() {
        return Err("Give \"thickness\" or \"position\".".into());
    }
    let faces: Vec<ShellFace> = (shell.faces.iter())
        .map(|f| {
            if chosen.as_ref().is_some_and(|c| !c.contains(&f.face.0)) {
                return *f;
            }
            ShellFace {
                typed: thickness.unwrap_or(f.typed),
                position: position.map_or(f.position, Some),
                ..*f
            }
        })
        .collect();
    let data = json!({"faces": shell_faces_data(project, &faces)});
    Ok(Plan {
        commands: vec![Command::SetPartShell {
            part: id,
            faces,
            edges: shell.edges.clone(),
        }],
        notes: Vec::new(),
        data,
    })
}

fn points_list(args: &Value, key: &str) -> Result<Vec<Vec3>, String> {
    let Some(v) = present(args, key) else {
        return Ok(Vec::new());
    };
    v.as_array()
        .ok_or_else(|| format!("\"{key}\" must be a list of points."))?
        .iter()
        .map(|p| point(p, &["x", "y", "z", "unit"]))
        .collect()
}

/// A point with only these keys and at least one of x, y and z (one left out is 0).
fn point(p: &Value, keys: &[&str]) -> Result<Vec3, String> {
    only_keys(p, "A point", keys)?;
    if ["x", "y", "z"].iter().all(|k| present(p, k).is_none()) {
        return Err("A point needs \"x\", \"y\" or \"z\".".into());
    }
    vector(p, Quantity::Length, "a point")
}

/// The beams of `"beams": [[a, b], ...]` (point numbers).
fn pairs(args: &Value) -> Result<Option<Vec<(BeamPointId, BeamPointId)>>, String> {
    let Some(v) = present(args, "beams") else {
        return Ok(None);
    };
    let how = "\"beams\" must be a list of pairs of point numbers, e.g. [[1, 2], [2, 3]].";
    v.as_array()
        .ok_or(how)?
        .iter()
        .map(|pair| match pair.as_array().map(Vec::as_slice) {
            Some([a, b]) => Ok((
                BeamPointId(number(a, "beams")?),
                BeamPointId(number(b, "beams")?),
            )),
            _ => Err(how.to_string()),
        })
        .collect::<Result<_, _>>()
        .map(Some)
}

fn optional_section(project: &Project, args: &Value) -> Result<Option<CrossSectionId>, String> {
    present(args, "section")
        .map(|v| section_of(project, v))
        .transpose()
}

/// The frame of `add_frame`, without its studies.
fn new_frame(project: &Project, args: &Value) -> Result<(Command, Vec<String>), String> {
    let positions = points_list(args, "points")?;
    if positions.len() < 2 {
        return Err("A frame needs \"points\": at least two places.".into());
    }
    let points: Vec<BeamPoint> = (1_u32..)
        .zip(&positions)
        .map(|(i, p)| BeamPoint {
            id: BeamPointId(i),
            position: *p,
        })
        .collect();
    let joined = pairs(args)?.unwrap_or_else(|| {
        (points.windows(2))
            .map(|w| (w[0].id, w[1].id))
            .collect::<Vec<_>>()
    });
    let section = optional_section(project, args)?;
    let beams: Vec<Beam> = (1_u32..)
        .zip(joined)
        .map(|(i, (a, b))| Beam {
            section,
            ..Beam::new(BeamId(i), a, b)
        })
        .collect();
    let name = match present(args, "name") {
        Some(v) => text(v, "name")?.to_string(),
        None => format!("Frame {}", project.frames.len() + 1),
    };
    let note = format!(
        "Points are numbered 1 to {} as given, beams 1 to {}.",
        points.len(),
        beams.len()
    );
    let studies = study_for_new(project, args)?.into_iter().collect();
    Ok((
        Command::AddFrame {
            name,
            points,
            beams,
            source: None,
            studies,
        },
        vec![note],
    ))
}

fn add_beams(project: &Project, args: &Value) -> Result<Plan, String> {
    let frame = frame_of(project, args)?;
    let first = frame.next_point().0;
    let points: Vec<BeamPoint> = (first..)
        .zip(points_list(args, "points")?)
        .map(|(i, position)| BeamPoint {
            id: BeamPointId(i),
            position,
        })
        .collect();
    let section = optional_section(project, args)?;
    let beams: Vec<Beam> = (frame.next_beam().0..)
        .zip(pairs(args)?.unwrap_or_default())
        .map(|(i, (a, b))| Beam {
            section,
            ..Beam::new(BeamId(i), a, b)
        })
        .collect();
    if points.is_empty() && beams.is_empty() {
        return Err("Give \"points\" or \"beams\" to add.".into());
    }
    let new_points: Vec<u32> = points.iter().map(|p| p.id.0).collect();
    let new_beams: Vec<u32> = beams.iter().map(|b| b.id.0).collect();
    let note = format!("New points {new_points:?}, new beams {new_beams:?}.");
    Ok(Plan {
        data: json!({"points": new_points, "beams": new_beams}),
        notes: vec![note],
        commands: vec![Command::AddBeams {
            frame: frame.id,
            points,
            beams,
        }],
    })
}

fn move_points(project: &Project, args: &Value) -> Result<Plan, String> {
    let frame = frame_of(project, args)?;
    let points = need(args, "points")?
        .as_array()
        .ok_or("\"points\" must be a list of {\"id\", \"x\", \"y\", \"z\", \"unit\"}.")?
        .iter()
        .map(|p| {
            let id = BeamPointId(number(need(p, "id")?, "id")?);
            let old = frame
                .point(id)
                .ok_or_else(|| format!("Frame '{}' has no point {}.", frame.name, id.0))?;
            // A part left out stays where it is.
            let new = point(p, &["id", "x", "y", "z", "unit"])?.to_array();
            let mut at = old.position.to_array();
            for (k, key) in ["x", "y", "z"].into_iter().enumerate() {
                if present(p, key).is_some() {
                    at[k] = new[k];
                }
            }
            Ok(BeamPoint {
                id,
                position: Vec3::new(at[0], at[1], at[2]),
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    Ok(Plan::one(Command::MoveBeamPoints {
        frame: frame.id,
        points,
    }))
}

fn set_beams(project: &Project, args: &Value) -> Result<Plan, String> {
    let frame = frame_of(project, args)?;
    let chosen = numbers(args, "beams")?;
    if let Some(bad) = chosen
        .iter()
        .flatten()
        .find(|b| frame.beam(BeamId(**b)).is_none())
    {
        return Err(format!("Frame '{}' has no beam {bad}.", frame.name));
    }
    let section = optional_section(project, args)?;
    let direction = match present(args, "direction") {
        None => None,
        Some(Value::String(s)) if s == "default" => Some(None),
        Some(v) => {
            only_keys(v, "\"direction\"", &["x", "y", "z"])?;
            if ["x", "y", "z"].iter().all(|k| v.get(k).is_none()) {
                return Err("\"direction\" needs \"x\", \"y\" or \"z\", or \"default\".".into());
            }
            let c = |key: &str| {
                v.get(key).map_or(Ok(0.0), |x| {
                    x.as_f64()
                        .ok_or_else(|| format!("\"direction\": \"{key}\" is not a number."))
                })
            };
            Some(Some(Vec3::new(c("x")?, c("y")?, c("z")?)))
        }
    };
    let (hinge_a, hinge_b) = (truth(args, "hinge_a")?, truth(args, "hinge_b")?);
    let end = |key: &str| -> Result<Option<BeamPointId>, String> {
        present(args, key)
            .map(|v| number(v, key).map(BeamPointId))
            .transpose()
    };
    let (a, b) = (end("a")?, end("b")?);
    if (a.is_some() || b.is_some()) && chosen.as_ref().is_none_or(|c| c.len() != 1) {
        return Err("To give a beam other ends, name that one beam in \"beams\".".into());
    }
    if section.is_none()
        && direction.is_none()
        && hinge_a.is_none()
        && hinge_b.is_none()
        && a.is_none()
        && b.is_none()
    {
        return Err(
            "Give \"section\", \"direction\", \"hinge_a\", \"hinge_b\", \"a\" or \"b\".".into(),
        );
    }
    let beams: Vec<Beam> = (frame.beams.iter())
        .filter(|x| chosen.as_ref().is_none_or(|c| c.contains(&x.id.0)))
        .map(|x| Beam {
            a: a.unwrap_or(x.a),
            b: b.unwrap_or(x.b),
            section: section.or(x.section),
            direction: direction.unwrap_or(x.direction),
            hinge_a: hinge_a.unwrap_or(x.hinge_a),
            hinge_b: hinge_b.unwrap_or(x.hinge_b),
            ..*x
        })
        .collect();
    Ok(Plan::one(Command::UpdateBeams {
        frame: frame.id,
        beams,
    }))
}

fn delete_beams(project: &Project, args: &Value) -> Result<Plan, String> {
    let frame = frame_of(project, args)?;
    let beams: Vec<BeamId> = (numbers(args, "beams")?.unwrap_or_default().into_iter())
        .map(BeamId)
        .collect();
    let points: Vec<BeamPointId> = (numbers(args, "points")?.unwrap_or_default().into_iter())
        .map(BeamPointId)
        .collect();
    let all = present(args, "all").and_then(Value::as_bool) == Some(true);
    if beams.is_empty() && points.is_empty() && !all {
        return Err("Give \"beams\" or \"points\" to delete, or \"all\": true.".into());
    }
    // A number that is not there refuses the whole call, also when everything else goes.
    if let Some(id) = beams.iter().find(|id| frame.beam(**id).is_none()) {
        return Err(format!(
            "Beams '{}' have no beam {}. Nothing was changed.",
            frame.name, id.0
        ));
    }
    if let Some(id) = points.iter().find(|id| frame.point(**id).is_none()) {
        return Err(format!(
            "Beams '{}' have no point {}. Nothing was changed.",
            frame.name, id.0
        ));
    }
    // With no line left, the whole set of beams goes, out of its studies too.
    let every = !frame.beams.is_empty() && frame.beams.iter().all(|b| beams.contains(&b.id));
    if all || every {
        return Ok(Plan::one(Command::DeleteFrame { frame: frame.id }));
    }
    Ok(Plan::one(Command::DeleteBeams {
        frame: frame.id,
        beams,
        points,
    }))
}

/// The kind and sizes of a cross-section: `{"type": "rectangle", "height": 20, "width": 10,
/// "unit": "mm"}`.
fn shape(args: &Value) -> Result<SectionShape, String> {
    let v = need(args, "shape")?;
    let kind = text(need(v, "type")?, "type")?;
    let unit = v.get("unit").and_then(Value::as_str);
    let sizes: Option<&[&str]> = match kind {
        "round_bar" => Some(&["diameter"]),
        "round_tube" => Some(&["diameter", "wall"]),
        "rectangle" => Some(&["height", "width"]),
        "rectangular_tube" => Some(&["height", "width", "wall"]),
        "i_section" | "channel" | "t_section" => Some(&["height", "width", "web", "flange"]),
        "angle" => Some(&["height", "width", "thickness"]),
        _ => None,
    };
    if let Some(sizes) = sizes {
        let keys: Vec<&str> = ["type", "unit"].iter().chain(sizes).copied().collect();
        only_keys(v, &format!("A {kind} shape"), &keys)?;
    }
    let size = |key: &str| -> Result<f64, String> {
        let value = need(v, key)?;
        match unit {
            Some(unit) => quantity(
                &json!({"value": value, "unit": unit}),
                Quantity::Length,
                key,
            ),
            None => Err("\"shape\" needs a \"unit\", e.g. \"mm\".".into()),
        }
    };
    Ok(match kind {
        "round_bar" => SectionShape::RoundBar {
            diameter: size("diameter")?,
        },
        "round_tube" => SectionShape::RoundTube {
            diameter: size("diameter")?,
            wall: size("wall")?,
        },
        "rectangle" => SectionShape::Rectangle {
            height: size("height")?,
            width: size("width")?,
        },
        "rectangular_tube" => SectionShape::RectangularTube {
            height: size("height")?,
            width: size("width")?,
            wall: size("wall")?,
        },
        "i_section" => SectionShape::ISection {
            height: size("height")?,
            width: size("width")?,
            web: size("web")?,
            flange: size("flange")?,
        },
        "channel" => SectionShape::Channel {
            height: size("height")?,
            width: size("width")?,
            web: size("web")?,
            flange: size("flange")?,
        },
        "angle" => SectionShape::Angle {
            height: size("height")?,
            width: size("width")?,
            thickness: size("thickness")?,
        },
        "t_section" => SectionShape::TSection {
            height: size("height")?,
            width: size("width")?,
            web: size("web")?,
            flange: size("flange")?,
        },
        other => {
            return Err(format!(
                "Unknown cross-section '{other}'. Use round_bar, round_tube, rectangle, \
                 rectangular_tube, i_section, channel, angle or t_section."
            ));
        }
    })
}

/// The commands of one of the [`CHANGING`] tools. Nothing is changed.
pub(crate) fn plan(project: &Project, name: &str, args: &Value) -> Result<Plan, String> {
    if name == "make_shell" {
        let request = shell_request(project, args)?;
        let picked = request.measure()?;
        return shell_plan(project, &request, picked);
    }
    check_call(name, args)?;
    let mut plan = match name {
        "set_shell" => set_shell(project, args)?,
        "set_part_solid" => Plan::one(Command::SetPartSolid {
            part: only_part(project, args)?,
        }),
        "add_frame" => {
            let (command, notes) = new_frame(project, args)?;
            Plan {
                commands: vec![command],
                notes,
                data: json!({}),
            }
        }
        "add_beams" => add_beams(project, args)?,
        "move_beam_points" => move_points(project, args)?,
        "set_beams" => set_beams(project, args)?,
        "delete_beams" => delete_beams(project, args)?,
        "add_cross_section" => Plan::one(Command::AddCrossSection {
            name: match present(args, "name") {
                Some(v) => text(v, "name")?.to_string(),
                None => format!("Cross-section {}", project.cross_sections.len() + 1),
            },
            shape: shape(args)?,
        }),
        "update_cross_section" => Plan::one(Command::UpdateCrossSection {
            id: section_of(project, need(args, "section")?)?,
            shape: shape(args)?,
        }),
        "set_study_frames" => {
            let study = study_id(project, args)?;
            let frames = need(args, "frames")?
                .as_array()
                .ok_or("\"frames\" must be a list of frame names or ids.")?
                .iter()
                .map(|v| frame_of(project, &json!({"frame": v})).map(|f| f.id))
                .collect::<Result<Vec<_>, _>>()?;
            Plan::one(Command::SetStudyFrames { study, frames })
        }
        "set_frame_material" => {
            let study = study_id(project, args)?;
            let frame = frame_of(project, args)?.id;
            let picked = material_pick(project, args)?;
            let back = truth(args, "use_study_material")?.unwrap_or(false);
            if picked.is_some() == back {
                return Err(
                    "Give a material (\"library\", \"material_id\" or \"custom\") or \
                     \"use_study_material\": true."
                        .into(),
                );
            }
            let (mut commands, material) = match picked {
                Some((add, id)) => (add, Some(id)),
                None => (Vec::new(), None),
            };
            commands.push(Command::SetFrameMaterial {
                study,
                frame,
                material,
            });
            Plan {
                commands,
                notes: Vec::new(),
                data: json!({}),
            }
        }
        "switch_joint" => {
            let all: Vec<(u64, &str)> = (project.studies.iter())
                .flat_map(|s| &s.assembly.joints)
                .map(|j| (j.id.0, j.name.as_str()))
                .collect();
            let id = JointId(named(
                &all,
                need(args, "joint")?,
                "joint",
                |j| j.0,
                |j| j.1,
            )?);
            let on = truth(args, "on")?.ok_or("\"on\" is missing: true or false.")?;
            Plan::one(Command::SetSuppressed {
                id: id.0,
                suppressed: !on,
            })
        }
        other => return Err(format!("Unknown tool '{other}'.")),
    };
    // A frame in a project without a study gets one, as an imported part does.
    if name == "add_frame" && project.studies.is_empty() {
        add_study(project, &mut plan)?;
    }
    changes_something(project, plan)
}

/// Puts "Study 1" before the new frame of `plan`, and the frame into it.
fn add_study(project: &Project, plan: &mut Plan) -> Result<(), String> {
    let new = new_study_command();
    let mut trial = Session::new(project.clone());
    let made = trial.apply(new.clone()).map_err(|e| e.to_string())?;
    for command in &mut plan.commands {
        if let Command::AddFrame { studies, .. } = command {
            studies.extend(made.created.first().map(|i| StudyId(*i)));
        }
    }
    plan.commands.insert(0, new);
    Ok(())
}

/// Refuses a plan that would leave the project as it is, so no empty undo step is made. A plan
/// that core refuses passes: applying it says why.
fn changes_something(project: &Project, plan: Plan) -> Result<Plan, String> {
    let mut trial = Session::new(project.clone());
    let applied = trial.apply_group("trial", |g| {
        for command in &plan.commands {
            g.apply(command.clone())?;
        }
        Ok(())
    });
    let mut after = trial.project().clone();
    // A run's state is no change the user asked for.
    for (now, before) in after.studies.iter_mut().zip(&project.studies) {
        now.status = before.status;
    }
    if applied.is_ok() && after == *project {
        return Err("Nothing would change: it is that way already.".into());
    }
    Ok(plan)
}

/// Runs one tool of [`is_tool`] on `session` as one undo step: the reply text and data. File
/// paths in `args` are read relative to `base`. The joints are not found here: call
/// [`crate::assembly_tools::refresh_joints`] after it.
pub fn run(
    session: &mut Session,
    name: &str,
    args: &Value,
    base: &Path,
) -> Result<(String, Value), String> {
    if name == "import_cad" {
        check_call(name, args)?;
        return import_cad(session, args, base);
    }
    if name == "replace_frame" {
        check_call(name, args)?;
        return crate::newer_tools::replace_frame(session, args, base);
    }
    let mut plan = plan(session.project(), name, args)?;
    let label = (plan.commands.last())
        .map(|c| c.describe_in(session.project()))
        .unwrap_or_default();
    let commands = std::mem::take(&mut plan.commands);
    // The new study's number is not among what the caller asked to make.
    let studies = usize::from(matches!(commands.first(), Some(Command::NewStudy { .. })));
    let outcomes = session
        .apply_group(label.clone(), |g| {
            (commands.into_iter())
                .map(|c| g.apply(c))
                .collect::<Result<Vec<_>, _>>()
        })
        .map_err(|e| e.to_string())?;
    let description = (outcomes.last()).map_or(label, |o| o.description.clone());
    let created: Vec<u64> = (outcomes.iter().skip(studies))
        .flat_map(|o| o.created.clone())
        .collect();
    let mut notes = plan.notes;
    notes.extend(outcomes.into_iter().flat_map(|o| o.notes));
    let mut message = format!("Done: {description}.");
    for n in &notes {
        message.push(' ');
        message.push_str(n);
    }
    let mut data = plan.data;
    data["description"] = json!(description);
    data["created"] = json!(created);
    data["notes"] = json!(notes);
    Ok((message, data))
}

/// The `list_joints` reply.
pub(crate) fn list_joints(project: &Project, args: &Value) -> Result<(String, Value), String> {
    check_call("list_joints", args)?;
    let id = study_id(project, args)?;
    let study = project.study(id).ok_or("That study does not exist.")?;
    let data = crate::assembly_report::study_data(project, study);
    let joints = data["joints"].clone();
    let lines: Vec<String> = (study.assembly.joints.iter())
        .map(|j| {
            format!(
                "{}: {} ({}{})",
                j.id.0,
                j.name,
                j.kind.label(),
                if j.suppressed { ", switched off" } else { "" }
            )
        })
        .collect();
    let message = if lines.is_empty() {
        format!("Study '{}' has no joints.", study.name)
    } else {
        format!("Study '{}' joints: {}.", study.name, lines.join("; "))
    };
    Ok((message, json!({"joints": joints})))
}

fn frame_schema() -> Value {
    json!({"description": "The set of beams (\"frame\"): id or name. May be left out when there is one.",
        "oneOf": [{"type": "integer"}, {"type": "string"}]})
}

fn part_schema() -> Value {
    json!({"description": "The part: id or name. May be left out when there is one.",
        "oneOf": [{"type": "integer"}, {"type": "string"}]})
}

fn number_list(what: &str) -> Value {
    json!({"type": "array", "items": {"type": "integer"}, "description": what})
}

fn section_ref() -> Value {
    json!({"description": "A cross-section: id or name (add_cross_section).",
        "oneOf": [{"type": "integer"}, {"type": "string"}]})
}

fn shape_schema() -> Value {
    json!({"type": "object",
        "description": "Kind and sizes with one unit, e.g. {\"type\": \"rectangle\", \"height\": 20, \"width\": 10, \"unit\": \"mm\"}. Types and sizes: round_bar (diameter); round_tube (diameter, wall); rectangle (height, width); rectangular_tube (height, width, wall); i_section, channel, t_section (height, width, web, flange); angle (height, width, thickness). Height is along the beam's y axis, width along z.",
        "properties": {"type": {"type": "string"}, "unit": {"type": "string"}},
        "required": ["type", "unit"]})
}

fn pairs_schema() -> Value {
    json!({"type": "array", "items": {"type": "array", "items": {"type": "integer"}},
        "description": "Beams as pairs of point numbers, e.g. [[1, 2], [2, 3]]."})
}

/// The tool list of this module.
pub(crate) fn definitions() -> Vec<Value> {
    let points = json!({"type": "array", "items": vector_schema("A point")});
    vec![
        tool(
            "list_cad_items",
            "Reads a STEP or IGES file and lists everything in it: solid bodies, loose surfaces (calculated as a shell) and loose lines (calculated as beams). Changes nothing.",
            json!({"path": {"type": "string"}}),
            &["path"],
        ),
        tool(
            "import_cad",
            "Imports a STEP or IGES file with surfaces or lines (also with solids): surfaces become a part calculated as a shell (their thickness is typed with set_shell), lines a set of beams (\"frame\"). When the file has solids, only they are imported unless surfaces or lines is true. Makes Study 1 when the project has none. One undo step. 3D studies only.",
            json!({"path": {"type": "string"},
                "bodies": {"type": "array", "description": "Solid body numbers or names (default: all)."},
                "surfaces": {"type": "boolean"}, "lines": {"type": "boolean"},
                "name": {"type": "string"}, "study": study_schema()}),
            &["path"],
        ),
        tool(
            "replace_frame",
            "Replaces the lines of a set of beams (\"frame\") that was read from a STEP or IGES file with those of a newer file; beams found again keep their cross-section, and loads and fixtures stay on them. The reply says what was found. One undo step.",
            json!({"path": {"type": "string"}, "frame": frame_schema()}),
            &["path"],
        ),
        tool(
            "make_shell",
            "Calculates faces of a thin solid as a shell, half the thickness below them. The thickness below each face is measured; where it cannot be, the reply says why and the face needs a typed thickness (thickness here, or set_shell). Give all the faces of the shell (one side of the sheet). One undo step.",
            json!({"part": part_schema(), "faces": number_list("Face numbers of the part."),
                "face_group": {"type": "integer"},
                "thickness": quantity_schema("Optional: a typed thickness for all these faces (wins over the measured one)")}),
            &[],
        ),
        tool(
            "set_shell",
            "Sets the thickness and the position of faces of a shell (all of them when faces is left out). One undo step.",
            json!({"part": part_schema(), "faces": number_list("Faces of the shell."),
                "thickness": {"description": "{value, unit}, or \"measured\" to go back to the measured one."},
                "position": {"type": "string", "enum": ["middle", "top", "bottom"],
                    "description": "Surface files only: the surface is the middle (default), top or bottom of the sheet. The top is the side the face's normal points to."}}),
            &[],
        ),
        tool(
            "set_part_solid",
            "Calculates a part as a solid again (not for a surface file). One undo step.",
            json!({"part": part_schema()}),
            &[],
        ),
        tool(
            "add_frame",
            "Draws a set of beams (\"frame\") from points. Without beams the points are joined one after the other. Makes Study 1 when the project has none. One undo step. 3D studies only.",
            json!({"name": {"type": "string"}, "points": points.clone(), "beams": pairs_schema(),
                "section": section_ref(), "study": study_schema()}),
            &["points"],
        ),
        tool(
            "add_beams",
            "Adds points and beams to a frame. New points get the numbers after the highest one, in order. One undo step.",
            json!({"frame": frame_schema(), "points": points, "beams": pairs_schema(),
                "section": section_ref()}),
            &[],
        ),
        tool(
            "move_beam_points",
            "Moves points of a frame. One undo step.",
            json!({"frame": frame_schema(), "points": {"type": "array", "items": {"type": "object"},
                "description": "[{\"id\": 2, \"x\": 0, \"y\": 0, \"z\": 100, \"unit\": \"mm\"}]; a part left out stays."}}),
            &["points"],
        ),
        tool(
            "set_beams",
            "Changes beams of a frame (all of them when beams is left out): cross-section, direction of the section, hinges at end a or b, or (one beam) its end points. One undo step.",
            json!({"frame": frame_schema(), "beams": number_list("Beam numbers."),
                "section": section_ref(),
                "direction": {"description": "{x, y, z} where the section's y axis points, or \"default\" (up; along X for an upright beam)."},
                "hinge_a": {"type": "boolean"}, "hinge_b": {"type": "boolean"},
                "a": {"type": "integer"}, "b": {"type": "integer"}}),
            &[],
        ),
        tool(
            "delete_beams",
            "Deletes beams and points of a frame. With all, or when no beam would be left, the whole set of beams is deleted and taken out of its studies; refused while a load, a fixture, a joint made by hand or a design study uses it. One undo step.",
            json!({"frame": frame_schema(), "beams": number_list("Beam numbers."),
                "points": number_list("Point numbers."), "all": {"type": "boolean"}}),
            &[],
        ),
        tool(
            "add_cross_section",
            "Adds a cross-section for beams. One undo step.",
            json!({"name": {"type": "string"}, "shape": shape_schema()}),
            &["shape"],
        ),
        tool(
            "update_cross_section",
            "Changes the kind or sizes of a cross-section, for every beam that has it. One undo step.",
            json!({"section": section_ref(), "shape": shape_schema()}),
            &["section", "shape"],
        ),
        tool(
            "set_study_frames",
            "Sets the frames of beams that a 3D study calculates, beside its parts. One undo step.",
            json!({"study": study_schema(), "frames": {"type": "array", "description": "Frame names or ids."}}),
            &["frames"],
        ),
        tool(
            "set_frame_material",
            "Gives one frame of a study its own material, or (use_study_material) the study's again. One undo step.",
            json!({"study": study_schema(), "frame": frame_schema(),
                "library": {"type": "string"}, "material_id": {"type": "integer"},
                "custom": {"type": "object"}, "use_study_material": {"type": "boolean"}}),
            &[],
        ),
        tool(
            "list_joints",
            "Lists the joints of a study: id, name, type, whether switched off and what they join. Changes nothing.",
            json!({"study": study_schema()}),
            &[],
        ),
        tool(
            "switch_joint",
            "Switches a joint off or on. One undo step.",
            json!({"joint": {"description": "The joint's id or name."}, "on": {"type": "boolean"}}),
            &["joint", "on"],
        ),
    ]
}

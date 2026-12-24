//! "Replace with a newer CAD file" without the window: the tool `replace_frame`, and what
//! `replace_part` and the command line's `reimport` share. The file is read as the window reads
//! it ([`simplesim_mesh::read_newer_file`]), and a shell made from a solid is measured again in
//! the same undo step.

use std::path::Path;

use serde_json::{Value, json};
use simplesim_core::session::Group;
use simplesim_core::{Command, FrameId, PartId, Project, Session, StepFile};
use simplesim_mesh::{NewPartFile, measure_shell, read_newer_lines, unmeasured_shell};

use crate::thin_tools::{frame_of, read_bytes};
use crate::tools::present;

/// Measures again, inside the undo step of a replacement, every shell from a solid whose
/// measurement the new file cleared (`before` is the project as it was). Says what came of it.
pub(crate) fn measure_again(g: &mut Group, before: &Project) -> Vec<String> {
    let cleared: Vec<_> = (g.project().parts.iter())
        .filter(|p| unmeasured_shell(p) && before.part(p.id) != Some(*p))
        .cloned()
        .collect();
    let units = before.display_units;
    let mut notes = Vec::new();
    for part in cleared {
        let measured = measure_shell(&part, units)
            .and_then(|c| g.apply(c).map(|_| ()).map_err(|e| e.to_string()));
        match measured {
            Ok(()) => {
                let Some(now) = g.project().part(part.id) else {
                    continue;
                };
                let faces: Vec<String> = (now.shell.iter().flat_map(|s| &s.faces))
                    .filter_map(|f| {
                        let t = f.thickness()?;
                        Some(format!(
                            "face {} {}",
                            f.face.0,
                            units.value_text(simplesim_core::Quantity::Length, t)
                        ))
                    })
                    .collect();
                if !faces.is_empty() {
                    notes.push(format!(
                        "The thickness of the shell of '{}' was measured again: {}.",
                        part.name,
                        faces.join(", ")
                    ));
                }
                notes.extend(simplesim_core::shell::problems(now));
            }
            Err(why) => notes.push(format!(
                "The thickness of the shell of '{}' could not be measured. {why} Type the \
                 thickness with set_shell.",
                part.name
            )),
        }
    }
    notes
}

/// What replacing one part's file did.
#[derive(Debug)]
pub struct Replaced {
    /// The name of the part.
    pub part_name: String,
    /// The re-import report and what was measured again, one sentence a line.
    pub lines: Vec<String>,
    /// The description of the undo step.
    pub description: String,
}

/// Replaces the CAD file of one part with `new`, as one undo step.
pub fn replace_one(
    session: &mut Session,
    part: PartId,
    file_name: &str,
    bytes: Vec<u8>,
    new: NewPartFile,
) -> Result<Replaced, String> {
    let before = session.project().clone();
    let step = StepFile::new(file_name, bytes);
    let mut report = simplesim_core::reimport::plan(
        &before,
        part,
        &step,
        &new.faces,
        &new.edges,
        &new.sections.updated(),
    )
    .ok_or("The part was not found.")?;
    report.kept_reasons = new.sections.kept;
    let command = Command::ReplacePartGeometry {
        part,
        step,
        faces: new.faces,
        edges: new.edges,
        sections: new.sections.edges,
    };
    let description = command.describe_in(&before);
    let notes = session
        .apply_group(description.clone(), |g| {
            g.apply(command)?;
            Ok(measure_again(g, &before))
        })
        .map_err(|e| e.to_string())?;
    let mut lines = report.lines();
    lines.extend(notes);
    Ok(Replaced {
        part_name: report.part_name,
        lines,
        description,
    })
}

/// The frame whose file is replaced: the one named, else the only one read from a file.
fn frame_from_file(project: &Project, args: &Value) -> Result<FrameId, String> {
    let named = match present(args, "frame") {
        Some(_) => Some(frame_of(project, args)?.id),
        None => None,
    };
    let from_file: Vec<FrameId> = (project.frames.iter())
        .filter(|f| f.source.is_some())
        .map(|f| f.id)
        .collect();
    let id = match (named, from_file.as_slice()) {
        (Some(id), _) | (None, &[id]) => id,
        (None, []) if project.frames.is_empty() => {
            return Err("This project has no frame of beams.".into());
        }
        (None, []) => return Err("No frame of this project was read from a CAD file.".into()),
        (None, _) => {
            return Err(
                "Several frames were read from files. Say which one with \"frame\".".into(),
            );
        }
    };
    let frame = project.frame(id).ok_or("That frame does not exist.")?;
    if frame.source.is_none() {
        return Err(format!(
            "Frame '{}' was drawn, not read from a CAD file, so it has no file to replace.",
            frame.name
        ));
    }
    Ok(frame.id)
}

/// `replace_frame`: the beams of a frame from the lines of a newer CAD file, as one undo step.
pub(crate) fn replace_frame(
    session: &mut Session,
    args: &Value,
    base: &Path,
) -> Result<(String, Value), String> {
    let frame = frame_from_file(session.project(), args)?;
    let (file_name, bytes) = read_bytes(args, base)?;
    let (file, notes) = read_newer_lines(&file_name, bytes)?;
    let mut lines = simplesim_core::beams::plan(session.project(), frame, &file)?.lines();
    lines.extend(notes);
    let outcome = session
        .apply(Command::ReplaceFrameFile { frame, file })
        .map_err(|e| e.to_string())?;
    lines.extend(outcome.notes);
    Ok((
        format!("Done: {}. {}", outcome.description, lines.join(" ")),
        json!({"description": outcome.description, "created": outcome.created,
            "report": lines}),
    ))
}

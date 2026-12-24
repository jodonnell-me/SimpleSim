//! "Replace with a newer CAD file": how the new file is read for a part or a frame of beams,
//! and how a shell made from a solid is measured again afterwards. The window, the command
//! line and MCP all use these, so that they do the same.

use simplesim_core::run::{DisplayMesh, RunControl};
use simplesim_core::{
    Command, DisplayUnits, Face, NewFrameFile, Part, PartEdge, PartId, Project, ShellFace,
    ShellSource, StepFile,
};

use crate::bodies::{solid_parts_of_file, surfaces_left};
use crate::{
    BodiesUpdate, MeshError, SectionUpdates, pick_shell, read_bodies, read_cad, reimport_sections,
    replace_file,
};

/// The new geometry of one part, for `Command::ReplacePartGeometry`.
#[derive(Debug)]
pub struct NewPartFile {
    /// The new file's faces.
    pub faces: Vec<Face>,
    /// The new file's CAD edges.
    pub edges: Vec<PartEdge>,
    /// The new display mesh.
    pub display: DisplayMesh,
    /// New edges of the part's sections, and the sections that keep their old shape.
    pub sections: SectionUpdates,
}

/// What a newer file holds for a part.
#[derive(Debug)]
pub enum NewerFile {
    /// One part is replaced: a file with one body, or the surfaces of a surface part.
    One(Box<NewPartFile>),
    /// Several bodies, old or new: each part of the old file with its body in the new one.
    Bodies(Box<BodiesUpdate>),
}

fn not_read(file_name: &str, error: MeshError) -> String {
    format!("Could not import '{file_name}'. {error}")
}

/// Reads a newer CAD file for `part`: surfaces for a part from a file with surfaces, else
/// its solid bodies. Failures are plain English.
pub fn read_newer_file(
    project: &Project,
    part: PartId,
    file_name: &str,
    bytes: &[u8],
) -> Result<NewerFile, String> {
    let failed = |e| not_read(file_name, e);
    let shell = project.part(part).and_then(|p| p.shell.as_ref());
    if shell.is_some_and(|s| s.source == ShellSource::SurfaceFile) {
        let cad = read_cad(file_name, bytes).map_err(failed)?;
        let Some(found) = cad.surfaces else {
            return Err(format!(
                "Could not use '{file_name}'. It has no surfaces, and the part is calculated as \
                 a shell of surfaces."
            ));
        };
        return Ok(NewerFile::One(Box::new(NewPartFile {
            faces: found.part.faces,
            edges: found.part.edges,
            display: found.part.display,
            sections: SectionUpdates::default(),
        })));
    }
    let mut bodies = read_bodies(file_name, bytes).map_err(failed)?;
    // A part of a file with several bodies, or a new file with several: match the bodies.
    let assembly = bodies.len() > 1
        || project.part(part).is_some_and(|p| p.body.is_some())
        || solid_parts_of_file(project, part).len() > 1;
    if assembly {
        let update = replace_file(project, part, file_name, bytes).map_err(failed)?;
        return Ok(NewerFile::Bodies(Box::new(update)));
    }
    let Some(imported) = bodies.pop().map(|b| b.part) else {
        return Err(format!(
            "Could not read '{file_name}'. It has no solid body."
        ));
    };
    let step = StepFile::new(file_name, bytes.to_vec());
    let mut sections = reimport_sections(project, part, &step, &imported.faces);
    sections.kept.extend(surfaces_left(project, part));
    Ok(NewerFile::One(Box::new(NewPartFile {
        faces: imported.faces,
        edges: imported.edges,
        display: imported.display,
        sections,
    })))
}

/// Reads the lines of a newer CAD file for a frame of beams, with the notes about them, for
/// `Command::ReplaceFrameFile`.
pub fn read_newer_lines(
    file_name: &str,
    bytes: Vec<u8>,
) -> Result<(NewFrameFile, Vec<String>), String> {
    let cad = read_cad(file_name, &bytes).map_err(|e| not_read(file_name, e))?;
    let Some(lines) = cad.lines else {
        return Err(format!(
            "Could not use '{file_name}'. It has no lines for beams."
        ));
    };
    let notes = cad.notes.into_iter().chain(lines.notes.clone()).collect();
    Ok((lines.new_file(StepFile::new(file_name, bytes)), notes))
}

/// True for a shell made from faces of a solid that has no edges stored: its thickness is
/// not measured (a replaced CAD file clears it).
pub fn unmeasured_shell(part: &Part) -> bool {
    (part.shell.as_ref()).is_some_and(|s| {
        s.source == ShellSource::SolidFaces && s.edges.is_empty() && !s.faces.is_empty()
    })
}

/// Measures the faces of `part`'s shell and gives the command that stores the result. Typed
/// values and positions stay.
pub fn measure_shell(part: &Part, units: DisplayUnits) -> Result<Command, String> {
    let shell = part.shell.as_ref().ok_or("The part has no shell.")?;
    let faces: Vec<_> = shell.faces.iter().map(|f| f.face).collect();
    let picked =
        pick_shell(part, &faces, units, &RunControl::default()).map_err(|e| e.to_string())?;
    let faces = (shell.faces.iter())
        .map(|f| {
            let measured = picked.faces.iter().find(|x| x.face == f.face);
            ShellFace {
                measured: measured.and_then(|m| m.measured),
                ..*f
            }
        })
        .collect();
    Ok(Command::SetPartShell {
        part: part.id,
        faces,
        edges: picked.edges,
    })
}

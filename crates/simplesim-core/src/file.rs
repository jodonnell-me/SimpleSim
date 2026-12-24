//! Saving and opening `.ssim` project files.
//!
//! A `.ssim` file is a zip archive:
//!
//! ```text
//! project.json          pretty-printed JSON of the `Project` (always the first entry)
//! parts/<part-id>.step  the embedded STEP file of each part (parts made from the same
//!                       file: stored once, with the first of them)
//! frames/<frame-id>.step  the embedded CAD file of each frame read from one (unless a part
//!                       or an earlier frame has the same file)
//! runs/...              reserved for later (mesh and results); ignored when opening
//! ```
//!
//! Camera and window layout are not saved. Values inside are always mm, N, MPa.
//!
//! # Saving
//! [`save`] builds the whole archive in memory, writes it to a temporary file in the
//! same folder, flushes it to disk and renames it over the target. If anything fails the
//! temporary file is removed and an existing target is left exactly as it was.
//!
//! # Opening and format versions
//! [`open`] reads `project.json` as loose JSON first, so older files can be upgraded
//! before they are turned into a [`Project`]. Files from a newer SimpleSim are refused
//! with [`FileError::TooNew`]. Every embedded STEP file is checked against the size and
//! SHA-256 stored in `project.json`; a mismatch is an error, never a silent load.
//!
//! # How to change the file format (CLAUDE.md rule 10)
//! 1. Bump [`FORMAT_VERSION`] in `model.rs` from N to N+1.
//! 2. Add `fn migrate_vN_to_vN1(value: Value) -> Result<Value, FileError>` here that edits
//!    the JSON of a version-N project into version N+1 (including setting
//!    `format_version`), and add one arm for it in [`migrate`].
//! 3. Commit a sample file saved by the old version in `tests/data/` (the existing
//!    `format_v1_sample.ssim` stays) and add a test that opens it and checks key values.
//!
//! Version history:
//! - 1: first version.
//! - 2: sections store their edges (`Section::edges`); v1 sections get an empty list.
//! - 3: materials store a compressive strength (`Material::compressive_strength`); v2
//!   materials get `null` (not known).
//! - 4: orthotropic materials (`Material::orthotropic`, v3: `null`), material directions
//!   per material cell (`MaterialCell::orientation`, v3: direction 1 along X, 3 along
//!   Z), a remote load's connection (`LoadKind::Remote::connection`, v3: rigid) and
//!   the solver setting for parts without enough fixtures (`SolverSettings::free_parts`,
//!   v3: stop; left out of the file while it is "stop").
//! - 5: parts store their CAD edges (`Part::edges`, v4: an empty list, "not known") and
//!   fixtures may hold CAD edges of a 3D part (`Target::PartEdges`, a support along a
//!   line; a v4 file has none).
//! - 6: the direction and colour of each link between study cells (`Project::links`,
//!   [`crate::links`]). A v5 file has none; its shared cells get links by the stable rule
//!   (in study order, each study linked from the study before it), see
//!   `docs/DATA_MODEL.md`.
//! - 7: SimpleSim 0.9.2. Local coordinate systems (`Project::coordinate_systems`),
//!   design studies (`Project::design_studies`) and report settings
//!   (`Project::report`); a v6 file has none (empty lists, default report). New kinds
//!   (force per area, centrifugal load, cylindrical fixture), a pressure or force per
//!   area may be an equation, and forces and set movements may name a coordinate system
//!   (left out of the file while global, so a v6 load reads and hashes the same). Round
//!   CAD edges may store their circle (`PartEdge::circle`, left out when not known).
//! - 8: a design study's table rows keep the fingerprint of the inputs they were run
//!   from (`DesignRow::inputs_hash`); a v7 row has none.
//! - 9: SimpleSim 0.9.3. Split lines of a part and split points of a section
//!   (`Part::split_lines`, `Section::split_points`, with `division`, see
//!   [`crate::split`]), adaptive meshing (`MeshSettings::adaptive`) and its switch in a
//!   design study (`DesignStudy::adaptive_in_each_run`). A v8 file has none: no splits,
//!   adaptive meshing off, the switch on. All are left out of the file in that state,
//!   so the fingerprints of a v8 file's studies do not change.
//! - 10: SimpleSim 0.9.4, assemblies. Parts that are one body of a file with several
//!   (`Part::body`), moved parts (`Part::placement`, `Part::file_geometry`), and for a
//!   study more parts, joints, connectors and a gap limit (`Study::assembly`), own
//!   materials of parts (`MaterialCell::own`). A v9 file has none; all are left out of the
//!   file in that state, so the fingerprints of a v9 file's studies do not change. The
//!   parts of one CAD file share one `parts/` entry.
//! - 11: SimpleSim 0.9.5. Fine models of a study (`Study::fine_models`, see
//!   [`crate::fine_model`]). A v10 file has none; an empty list is left out of the file, and
//!   the fingerprints of studies never depend on it.
//! - 12: SimpleSim 0.9.6, shells and beams. Parts calculated as a shell (`Part::shell`),
//!   frames of beams (`Project::frames`) and their cross-sections
//!   (`Project::cross_sections`), and for a study its frames (`Assembly::frames`), own
//!   materials of frames (`MaterialCell::own_frames`), draft shell elements
//!   (`MeshSettings::draft_shells`), joints of edges and beams with their length and
//!   distance (`JointFacts`), design studies of a thickness or a size of a cross-section
//!   (`DesignParameter::Thickness`, `CrossSection`) and the note of their rows
//!   (`DesignRow::note`). A v11 file has none; all are left out of the file in that
//!   state, so the fingerprints of a v11 file's studies do not change.

use crate::model::{FORMAT_VERSION, Project, StepFile};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::fs::{self, File, OpenOptions};
use std::io::{Cursor, Read, Write};
use std::path::{Path, PathBuf};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

const PROJECT_ENTRY: &str = "project.json";

/// Everything that can go wrong saving or opening a project file.
#[derive(Debug, thiserror::Error)]
pub enum FileError {
    /// The disk refused a read or write.
    #[error("Could not access the file '{}': {source}", path.display())]
    Io {
        /// The file or folder involved.
        path: PathBuf,
        /// The underlying error.
        #[source]
        source: std::io::Error,
    },
    /// The file is not a zip archive, or has no `project.json`.
    #[error("This is not a SimpleSim project file ({0}).")]
    NotASimpleSimFile(String),
    /// The file was saved by a newer SimpleSim.
    #[error(
        "This project was saved by a newer version of SimpleSim (file version {found}). Please update SimpleSim to open it."
    )]
    TooNew {
        /// The version number found in the file.
        found: u32,
    },
    /// The file is broken: missing pieces, wrong checksum, unreadable contents.
    #[error("{0}")]
    Damaged(String),
    /// The file is readable but the project in it is not consistent.
    #[error("This project file has problems: {}", .0.join("; "))]
    Invalid(Vec<String>),
    /// The project data could not be read or written as JSON.
    #[error("The project data could not be read: {0}")]
    Json(#[from] serde_json::Error),
}

fn io_err(path: &Path) -> impl FnOnce(std::io::Error) -> FileError + '_ {
    move |source| FileError::Io {
        path: path.to_path_buf(),
        source,
    }
}

fn zip_write_err(e: zip::result::ZipError) -> FileError {
    FileError::Damaged(format!("The project could not be packed into a file: {e}"))
}

fn step_entry(id: u64) -> String {
    format!("parts/{id}.step")
}

fn frame_entry(id: u64) -> String {
    format!("frames/{id}.step")
}

/// Every embedded CAD file, with its place in the archive and who has it.
fn steps(project: &Project) -> impl Iterator<Item = (String, String, &StepFile)> {
    let parts =
        (project.parts.iter()).map(|x| (step_entry(x.id.0), format!("part '{}'", x.name), &x.step));
    let frames = (project.frames.iter()).filter_map(|x| {
        let step = &x.source.as_ref()?.step;
        Some((frame_entry(x.id.0), format!("beams '{}'", x.name), step))
    });
    parts.chain(frames)
}

/// As [`steps`], for filling in the contents.
fn steps_mut(project: &mut Project) -> impl Iterator<Item = (String, String, &mut StepFile)> {
    let parts = (project.parts.iter_mut()).map(|x| {
        (
            step_entry(x.id.0),
            format!("part '{}'", x.name),
            &mut x.step,
        )
    });
    let frames = (project.frames.iter_mut()).filter_map(|x| {
        let step = &mut x.source.as_mut()?.step;
        Some((frame_entry(x.id.0), format!("beams '{}'", x.name), step))
    });
    parts.chain(frames)
}

/// Checks a project can be written: it must be valid and every STEP file must match its
/// recorded size and checksum.
fn check_savable(project: &Project) -> Result<(), FileError> {
    let problems = project.validate();
    if !problems.is_empty() {
        return Err(FileError::Invalid(
            problems.into_iter().map(|p| p.message).collect(),
        ));
    }
    for (_, who, step) in steps(project) {
        check_step(&who, &step.bytes, step.size_bytes, &step.sha256)?;
    }
    Ok(())
}

fn check_step(who: &str, bytes: &[u8], size: u64, sha256: &str) -> Result<(), FileError> {
    let hash = format!("{:x}", Sha256::digest(bytes));
    if bytes.len() as u64 != size || !hash.eq_ignore_ascii_case(sha256) {
        return Err(FileError::Damaged(format!(
            "The embedded CAD file for {who} is damaged (its checksum does not match)."
        )));
    }
    Ok(())
}

/// Packs a project into the bytes of a `.ssim` file. Refuses invalid projects.
pub fn to_bytes(project: &Project) -> Result<Vec<u8>, FileError> {
    check_savable(project)?;
    let json = serde_json::to_vec_pretty(project)?;
    let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    zip.start_file(PROJECT_ENTRY, opts).map_err(zip_write_err)?;
    zip.write_all(&json).map_err(|e| {
        FileError::Damaged(format!("The project could not be packed into a file: {e}"))
    })?;
    let mut stored: Vec<&str> = Vec::new();
    for (entry, _, step) in steps(project) {
        // `check_savable` made sure that the same checksum is the same file.
        if stored.contains(&step.sha256.as_str()) {
            continue;
        }
        stored.push(&step.sha256);
        zip.start_file(entry, opts).map_err(zip_write_err)?;
        zip.write_all(&step.bytes).map_err(|e| {
            FileError::Damaged(format!("The project could not be packed into a file: {e}"))
        })?;
    }
    let cursor = zip.finish().map_err(zip_write_err)?;
    Ok(cursor.into_inner())
}

/// Saves a project to `path` crash-safely (temporary file, flush, atomic rename).
///
/// On any error the existing file at `path`, if any, is left untouched and no temporary
/// file is left behind.
pub fn save(project: &Project, path: &Path) -> Result<(), FileError> {
    let bytes = to_bytes(project)?;
    let dir = match path.parent() {
        Some(d) if !d.as_os_str().is_empty() => d.to_path_buf(),
        _ => PathBuf::from("."),
    };
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "project.ssim".to_owned());
    let tmp = dir.join(format!(".{name}.tmp-{}", std::process::id()));

    let result = write_and_replace(&tmp, path, &bytes);
    if result.is_err() {
        // Best effort: the temporary file may not exist if creating it failed.
        let _ = fs::remove_file(&tmp);
    }
    result
}

fn write_and_replace(tmp: &Path, target: &Path, bytes: &[u8]) -> Result<(), FileError> {
    let mut f = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .open(tmp)
        .map_err(io_err(tmp))?;
    f.write_all(bytes).map_err(io_err(tmp))?;
    f.flush().map_err(io_err(tmp))?;
    f.sync_all().map_err(io_err(tmp))?;
    drop(f);
    fs::rename(tmp, target).map_err(io_err(target))
}

/// Opens a `.ssim` file.
pub fn open(path: &Path) -> Result<Project, FileError> {
    let mut bytes = Vec::new();
    File::open(path)
        .and_then(|mut f| f.read_to_end(&mut bytes))
        .map_err(io_err(path))?;
    from_bytes(&bytes)
}

/// Reads a project from the bytes of a `.ssim` file.
pub fn from_bytes(bytes: &[u8]) -> Result<Project, FileError> {
    let mut archive = ZipArchive::new(Cursor::new(bytes))
        .map_err(|e| FileError::NotASimpleSimFile(e.to_string()))?;

    let json = {
        let mut entry = archive
            .by_name(PROJECT_ENTRY)
            .map_err(|_| FileError::NotASimpleSimFile("there is no project.json inside".into()))?;
        let mut buf = Vec::new();
        entry
            .read_to_end(&mut buf)
            .map_err(|e| FileError::Damaged(format!("project.json could not be read: {e}")))?;
        buf
    };
    let value: Value = serde_json::from_slice(&json)?;
    let version = value
        .get("format_version")
        .and_then(Value::as_u64)
        .ok_or_else(|| FileError::Damaged("The project file has no format version.".into()))?;
    let version = u32::try_from(version).unwrap_or(u32::MAX);
    if version > FORMAT_VERSION {
        return Err(FileError::TooNew { found: version });
    }
    let value = migrate(value, version)?;
    let mut project: Project = serde_json::from_value(value)?;
    if version < 6 {
        // A file from before version 6 has no link directions: its shared cells get
        // links by the stable rule of `links::reconcile`. Shared cells and results are
        // not changed.
        crate::links::reconcile(&mut project);
    } else {
        // A version 6 file keeps its links as saved; only links that do not match the
        // shared cells (a hand-edited file) are dropped, as they could not be drawn.
        crate::links::drop_stale(&mut project);
    }

    let mut read: Vec<(String, std::sync::Arc<Vec<u8>>)> = Vec::new();
    for (entry_name, who, step) in steps_mut(&mut project) {
        if let Some((_, bytes)) = read.iter().find(|(sha, _)| *sha == step.sha256) {
            check_step(&who, bytes, step.size_bytes, &step.sha256)?;
            step.bytes = bytes.clone();
            continue;
        }
        let mut entry = archive.by_name(&entry_name).map_err(|_| {
            FileError::Damaged(format!(
                "The embedded CAD file for {who} is missing from the project file."
            ))
        })?;
        // Never read more than the project says the file should hold.
        let mut buf = Vec::new();
        (&mut entry)
            .take(step.size_bytes.saturating_add(1))
            .read_to_end(&mut buf)
            .map_err(|_| {
                FileError::Damaged(format!(
                    "The embedded CAD file for {who} is damaged (it could not be read)."
                ))
            })?;
        check_step(&who, &buf, step.size_bytes, &step.sha256)?;
        step.bytes = std::sync::Arc::new(buf);
        read.push((step.sha256.clone(), step.bytes.clone()));
    }

    let problems = project.validate();
    if !problems.is_empty() {
        return Err(FileError::Invalid(
            problems.into_iter().map(|p| p.message).collect(),
        ));
    }
    Ok(project)
}

/// Upgrades project JSON from format version `from` to [`FORMAT_VERSION`], one step at a
/// time.
fn migrate(mut value: Value, from: u32) -> Result<Value, FileError> {
    let mut version = from;
    while version < FORMAT_VERSION {
        value = migrate_one_step(value, version)?;
        version += 1;
    }
    Ok(value)
}

/// Upgrades project JSON from `version` to `version + 1`. Add one arm per format bump.
fn migrate_one_step(value: Value, version: u32) -> Result<Value, FileError> {
    match version {
        1 => migrate_v1_to_v2(value),
        2 => migrate_v2_to_v3(value),
        3 => migrate_v3_to_v4(value),
        4 => migrate_v4_to_v5(value),
        5 => migrate_v5_to_v6(value),
        6 => migrate_v6_to_v7(value),
        7 => migrate_v7_to_v8(value),
        8 => migrate_v8_to_v9(value),
        9 => migrate_v9_to_v10(value),
        10 => migrate_v10_to_v11(value),
        11 => migrate_v11_to_v12(value),
        other => Err(FileError::Damaged(format!(
            "This project file (version {other}) is too old to be upgraded."
        ))),
    }
}

/// Version 2 stores the edges of each 2D section. Version 1 files did not, so every
/// section gets an empty edge list ("not known yet"); the app works the edges out again
/// from the part when the section is next updated.
fn migrate_v1_to_v2(mut value: Value) -> Result<Value, FileError> {
    let obj = value
        .as_object_mut()
        .ok_or_else(|| FileError::Damaged("The project data is not a JSON object.".into()))?;
    if let Some(sections) = obj.get_mut("sections").and_then(Value::as_array_mut) {
        for section in sections {
            let s = section.as_object_mut().ok_or_else(|| {
                FileError::Damaged("A section in the project file could not be read.".into())
            })?;
            s.entry("edges").or_insert_with(|| Value::Array(Vec::new()));
        }
    }
    obj.insert("format_version".into(), Value::from(2u32));
    Ok(value)
}

/// Version 3 stores a compressive strength for each material (for the brittle
/// factor-of-safety criteria). Version 2 files had none, so every material gets `null`
/// ("not known"); nothing is guessed.
fn migrate_v2_to_v3(mut value: Value) -> Result<Value, FileError> {
    let obj = value
        .as_object_mut()
        .ok_or_else(|| FileError::Damaged("The project data is not a JSON object.".into()))?;
    if let Some(materials) = obj.get_mut("materials").and_then(Value::as_array_mut) {
        for material in materials {
            let m = material.as_object_mut().ok_or_else(|| {
                FileError::Damaged("A material in the project file could not be read.".into())
            })?;
            m.entry("compressive_strength").or_insert(Value::Null);
        }
    }
    obj.insert("format_version".into(), Value::from(3u32));
    Ok(value)
}

/// Version 4 adds orthotropic materials, material directions, a remote load's
/// connection and the "parts without enough fixtures" solver setting. A version 3 file
/// had none of these, so every material gets `orthotropic: null` (same in every
/// direction), every material cell the default directions (direction 1 along X, 3 along
/// Z), every remote load a rigid connection, and every study's solver settings stay as
/// they are (a missing `free_parts` means "stop", the old behaviour). Nothing else
/// changes, so results are the same as before.
fn migrate_v3_to_v4(mut value: Value) -> Result<Value, FileError> {
    let default_orientation = serde_json::to_value(crate::model::MaterialOrientation::default())?;
    let obj = value
        .as_object_mut()
        .ok_or_else(|| FileError::Damaged("The project data is not a JSON object.".into()))?;
    if let Some(materials) = obj.get_mut("materials").and_then(Value::as_array_mut) {
        for material in materials {
            let m = material.as_object_mut().ok_or_else(|| {
                FileError::Damaged("A material in the project file could not be read.".into())
            })?;
            m.entry("orthotropic").or_insert(Value::Null);
        }
    }
    if let Some(cells) = obj.get_mut("material_cells").and_then(Value::as_array_mut) {
        for cell in cells {
            let c = cell.as_object_mut().ok_or_else(|| {
                FileError::Damaged("A material cell in the project file could not be read.".into())
            })?;
            c.entry("orientation")
                .or_insert_with(|| default_orientation.clone());
        }
    }
    if let Some(cells) = obj.get_mut("load_cells").and_then(Value::as_array_mut) {
        for cell in cells {
            let Some(loads) = cell.get_mut("loads").and_then(Value::as_array_mut) else {
                continue;
            };
            for load in loads {
                let Some(kind) = load.get_mut("kind").and_then(Value::as_object_mut) else {
                    continue;
                };
                if kind.get("type").and_then(Value::as_str) == Some("remote") {
                    kind.entry("connection")
                        .or_insert_with(|| Value::from("rigid"));
                }
            }
        }
    }
    obj.insert("format_version".into(), Value::from(4u32));
    Ok(value)
}

/// Version 5 stores the CAD edges of each part (for supports along a line). A version 4
/// file had none, so every part gets an empty edge list ("not known"); they are filled
/// in the next time the part's CAD file is replaced. No target of a version 4 file is on
/// edges of a 3D part, so nothing else changes and results are the same as before.
fn migrate_v4_to_v5(mut value: Value) -> Result<Value, FileError> {
    let obj = value
        .as_object_mut()
        .ok_or_else(|| FileError::Damaged("The project data is not a JSON object.".into()))?;
    if let Some(parts) = obj.get_mut("parts").and_then(Value::as_array_mut) {
        for part in parts {
            let p = part.as_object_mut().ok_or_else(|| {
                FileError::Damaged("A part in the project file could not be read.".into())
            })?;
            p.entry("edges").or_insert_with(|| Value::Array(Vec::new()));
        }
    }
    obj.insert("format_version".into(), Value::from(5u32));
    Ok(value)
}

/// Version 6 records which study each shared cell was linked from and to, and the
/// colour of the link (`Project::links`). A version 5 file did not, so it gets an empty
/// list here; [`from_bytes`] then fills it by the stable rule of
/// [`crate::links::reconcile`] (in study order, each study sharing a cell is linked from
/// the study before it). Which cells are shared does not change, so results are the same.
fn migrate_v5_to_v6(mut value: Value) -> Result<Value, FileError> {
    let obj = value
        .as_object_mut()
        .ok_or_else(|| FileError::Damaged("The project data is not a JSON object.".into()))?;
    obj.entry("links")
        .or_insert_with(|| Value::Array(Vec::new()));
    obj.insert("format_version".into(), Value::from(6u32));
    Ok(value)
}

/// Version 7 (SimpleSim 0.9.2) adds local coordinate systems, design studies and report
/// settings to the project. A version 6 file had none, so it gets empty lists and the
/// default report settings (no texts; von Mises, displacement and factor of safety).
/// Everything a version 6 file holds keeps its meaning: a pressure's number stays a
/// plain number (a [`crate::model::Magnitude::Value`]), forces and set movements without
/// a coordinate system are along the global axes, as before. So results are the same.
fn migrate_v6_to_v7(mut value: Value) -> Result<Value, FileError> {
    let report = serde_json::to_value(crate::report::ReportSettings::default())?;
    let obj = value
        .as_object_mut()
        .ok_or_else(|| FileError::Damaged("The project data is not a JSON object.".into()))?;
    obj.entry("coordinate_systems")
        .or_insert_with(|| Value::Array(Vec::new()));
    obj.entry("design_studies")
        .or_insert_with(|| Value::Array(Vec::new()));
    obj.entry("report").or_insert(report);
    obj.insert("format_version".into(), Value::from(7u32));
    Ok(value)
}

/// Version 8 (SimpleSim 0.9.2) stores with each design study table row the fingerprint of
/// the base study's inputs the run was made from (`DesignRow::inputs_hash`), so a table
/// whose study changed afterwards can be shown as out of date. A version 7 row has none:
/// without a fingerprint a finished row reads as out of date until it is run again. Nothing
/// else changes.
fn migrate_v7_to_v8(mut value: Value) -> Result<Value, FileError> {
    let obj = value
        .as_object_mut()
        .ok_or_else(|| FileError::Damaged("The project data is not a JSON object.".into()))?;
    obj.insert("format_version".into(), Value::from(8u32));
    Ok(value)
}

/// Version 9 (SimpleSim 0.9.3) adds split lines, split points and adaptive meshing. A
/// version 8 file has none of them, which is what an absent entry means, so only the
/// version number changes (and with it no study's fingerprint).
fn migrate_v8_to_v9(mut value: Value) -> Result<Value, FileError> {
    let obj = value
        .as_object_mut()
        .ok_or_else(|| FileError::Damaged("The project data is not a JSON object.".into()))?;
    obj.insert("format_version".into(), Value::from(9u32));
    Ok(value)
}

/// Version 10 (SimpleSim 0.9.4) adds assemblies: bodies of a file, moved parts, more parts,
/// joints and connectors of a study, own materials of parts. A version 9 file has none of
/// them, which is what an absent entry means, so only the version number changes (and with
/// it no study's fingerprint).
fn migrate_v9_to_v10(mut value: Value) -> Result<Value, FileError> {
    let obj = value
        .as_object_mut()
        .ok_or_else(|| FileError::Damaged("The project data is not a JSON object.".into()))?;
    obj.insert("format_version".into(), Value::from(10u32));
    Ok(value)
}

/// Version 11 (SimpleSim 0.9.5) adds fine models to studies. A version 10 file has none,
/// which is what an absent entry means, so only the version number changes (and with it no
/// study's fingerprint).
fn migrate_v10_to_v11(mut value: Value) -> Result<Value, FileError> {
    let obj = value
        .as_object_mut()
        .ok_or_else(|| FileError::Damaged("The project data is not a JSON object.".into()))?;
    obj.insert("format_version".into(), Value::from(11u32));
    Ok(value)
}

/// Version 12 (SimpleSim 0.9.6) adds shells and beams: parts calculated as a shell, frames,
/// cross-sections, joints of edges and beams. A version 11 file has none of them, which is
/// what an absent entry means, so only the version number changes (and with it no study's
/// fingerprint).
fn migrate_v11_to_v12(mut value: Value) -> Result<Value, FileError> {
    let obj = value
        .as_object_mut()
        .ok_or_else(|| FileError::Damaged("The project data is not a JSON object.".into()))?;
    obj.insert("format_version".into(), Value::from(12u32));
    Ok(value)
}

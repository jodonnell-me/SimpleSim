//! Headless SimpleSim command line: create, inspect and change `.ssim` projects.
//!
//! All the logic is here so it can be tested; `main.rs` only calls [`run`]. Every change
//! goes through [`simplesim_core::Session::apply`], so the command line has no features
//! the GUI lacks (CLAUDE.md rule 3). No arguments are parsed by a library.

mod cells;
mod design;
mod examples;
mod fine;
mod report;
mod results;
mod two_d;

use serde::Deserialize;
use serde_json::Value;
use simplesim_core::file::{self, FileError};
use simplesim_core::model::{Dimension, Project, StepFile, StudyStatus};
use simplesim_core::run::RunResults;
use simplesim_core::split::{SplitLineKind, SplitPointPlace};
use simplesim_core::stress::FosCriterion;
use simplesim_core::{Command, DisplayUnits, Session};
use std::io::Write;
use std::path::{Path, PathBuf};

/// The version of this command line, from Cargo.
const VERSION: &str = env!("CARGO_PKG_VERSION");

/// The usage text, shown by `help`, with no arguments, and after a usage error.
pub const USAGE: &str = "\
Usage:
  simplesim-cli new <file.ssim> [--name <project name>]
  simplesim-cli info <file.ssim> [--json yes]
      --json yes prints every part, face, edge, joint and connector with its number
  simplesim-cli run <file.ssim> <script.json> [--out <other.ssim>]
      a script is a list of commands and steps; splits are the steps add_split_line,
      add_split_point, update_split_line, update_split_point and delete_split (mm);
      info lists the pieces. set_adaptive_meshing and set_design_study_adaptive are commands
      several parts: the steps import_bodies, set_study_parts, place_part, face_to_face,
      set_part_material, set_gap_limit, add_joint, update_joint, add_connector,
      update_connector and replace_part take the arguments of the AI tools of the same name
      (docs/MCP.md), with paths from the script's folder
      shells and beams (3D only): the steps import_cad, make_shell, set_shell, set_part_solid,
      add_frame, add_beams, move_beam_points, set_beams, delete_beams, add_cross_section,
      update_cross_section, set_study_frames, set_frame_material and switch_joint, likewise;
      loads and fixtures on shells and beams are the commands add_load and add_fixture
  simplesim-cli bodies <part.step|part.iges>
      lists the solid bodies of a CAD file, and its loose surfaces and lines
  simplesim-cli import <part.step|part.iges> <file.ssim> [--bodies <n,n,...>]
      a file with several bodies gives one part each (all of them without --bodies); a file
      without a solid gives a shell (its surfaces) and a frame of beams (its lines)
  simplesim-cli reimport <file.ssim> [--part <part name or id> | --frame <frame name or id>] <new.step|new.iges>
      [--body <part>=<n or none> ...]  (which body of the new file a part becomes)
  simplesim-cli solve <file.ssim> [--study <study name>] [--criterion <name>]
      criterion for the factor of safety: von-mises (default), tresca,
      mohr-coulomb or max-normal
  simplesim-cli design <file.ssim> <design study name> [--csv <out.csv>]
      runs a design study (the base study once per value) and prints its table;
      --csv also writes it as a CSV file. The project file is not changed.
  simplesim-cli fine list <file.ssim> [--study <study name>]
  simplesim-cli fine add <file.ssim> [--study <name>] [--name <fine model name>] <box>
      [--quality draft|high] [--mesh-size <length|auto>] [--limit <percent>]
      adds a fine model: a small box of the part with its own fine mesh, for the stress at
      a detail. Lengths are in the project's display units. <box> is one of:
        --centre X,Y,Z --size X,Y,Z   (size: full lengths along X, Y and Z)
        --corners X,Y,Z:X,Y,Z         (two opposite corners)
        --faces N,N                   (suggested round these faces)
        --hot-spot N                  (suggested round hot spot N of the study, 1 is the
                                      highest; the study is run to find it)
      only 3D studies with one solid part and no connectors; quality high, size automatic and
      cut check limit 5 % unless given
  simplesim-cli fine change <file.ssim> <fine model> [the options of fine add]
      --name renames; with --centre or --size alone the other stays
  simplesim-cli fine rename <file.ssim> <fine model> <new name> [--study <name>]
  simplesim-cli fine delete <file.ssim> <fine model> [--study <name>]
  simplesim-cli fine run <file.ssim> <fine model> [--study <name>] [--criterion <name>]
      [--vtu <out.vtu>] [--csv <out.csv>]
      runs the full study first (at high quality if it is set to draft), then the fine
      model, and prints the comparison, the cut check (the difference between full study
      and fine model on the cut faces; a pass is not a proof), the loads and fixtures
      (locked: change them in the full study), the forces and the notes. Nothing is saved.
  simplesim-cli results <file.ssim> [--study <study name>] [--field <name>] [--count <n>]
      <point:X,Y,Z | path:X,Y,Z:X,Y,Z[:...] | section:X,Y,Z:X,Y,Z | hot-spots> ...
      solves, then prints a result at points, along a path (--count points,
      default 50), the section forces between two points (--count cuts,
      default 11) or the hot spots (--count, default 5). Points in mm.
      Fields: von_mises (default), displacement, ux, uy, uz, sxx, syy, szz,
      sxy, syz, szx, p1, p2, p3, tresca, hoop, factor_of_safety
      beam:<frame>:<number> prints the forces and highest stress along a beam (display units)
      component:<displacement|stress>:<x|y|z|xy|yz|zx|radial|hoop|axial>[:<system id>]
      prints the smallest and largest value of that component along a coordinate
      system's axes (radial, hoop, axial: about its Z axis; default global axes)
  simplesim-cli section <file.ssim> <section name or number>
      lists the edges of a 2D shape (numbers for scripts)
  simplesim-cli export <file.ssim> [--study <study name>] [--vtu <out.vtu>] [--csv <out.csv>]
      [--criterion <name>]  (factor of safety criterion, as for solve)
  simplesim-cli report <file.ssim> <out.pdf> [--study <study name>] [--logo <file.png|file.jpg>]
      solves the study and writes a PDF report: set-up, mesh, results, solve checks, design
      study and notes. With the simplesim program next to this tool it has pictures too.
  simplesim-cli measure <file.ssim> [list] [face:N|edge:N|corner:N ...] [--study <study name>]
      [--part <part name or id>]  (needed for a study of several parts)
  simplesim-cli examples build <out-dir> [--source <examples-source-folder>]
      makes the example projects (examples.json and one .ssim each) from the
      scripts and STEP files in the source folder (default: the repository's
      crates/simplesim-cli/examples)
  simplesim-cli gmsh
  simplesim-cli mcp
  simplesim-cli --version | help";

/// Why the command line stopped early.
enum CliError {
    /// The arguments were wrong. Exit code 2, with the usage text.
    Usage(String),
    /// A command or a file failed. Exit code 1; nothing was saved.
    Failed(String),
}

/// One step of a script: a core command or a command-line step.
enum Step {
    /// A core [`Command`] as serialized by serde (boxed: commands can be large).
    Core(Box<Command>),
    /// Reads a STEP file (path relative to the script's folder) and adds it as a part.
    Import {
        /// Part name.
        name: String,
        /// File path, relative to the script's folder.
        path: String,
    },
    /// Adds a material of the built-in library, by its exact name.
    LibraryMaterial {
        /// The library name, such as "Aluminium 6061-T6".
        name: String,
    },
    /// Adds a support on a CAD edge of a 3D part, found by its geometry (not by number).
    PartEdgeFixture(Box<PartEdgeFixtureStep>),
    /// Cuts the 2D shape from a part and adds the section and a 2D study (one undo step).
    NewStudy2d(Box<two_d::NewStudy2dStep>),
    /// A split line or split point: its pieces are worked out when the step runs.
    Split(Box<CliStep>),
    /// A cell step: link, copy, unlink or duplicate study.
    Cell(cells::CellStep),
    /// Undoes the last change.
    Undo,
    /// Redoes the last undone change.
    Redo,
    /// A step of the AI tools for several parts, with the tool's arguments.
    Tool {
        /// The tool.
        name: String,
        /// Its arguments.
        args: Value,
    },
}

/// The steps that only the command line understands (they have a `"step"` key).
#[derive(Deserialize)]
#[serde(tag = "step", rename_all = "snake_case")]
enum CliStep {
    ImportStep {
        name: String,
        path: String,
    },
    #[serde(rename = "new_study_2d")]
    NewStudy2d(two_d::NewStudy2dStep),
    AddLibraryMaterial {
        name: String,
    },
    AddPartEdgeFixture(PartEdgeFixtureStep),
    AddSplitLine {
        #[serde(default)]
        part: Option<u64>,
        #[serde(default)]
        name: Option<String>,
        kind: SplitLineKind,
    },
    UpdateSplitLine {
        id: u64,
        kind: SplitLineKind,
    },
    AddSplitPoint {
        #[serde(default)]
        section: Option<u64>,
        #[serde(default)]
        name: Option<String>,
        place: SplitPointPlace,
    },
    UpdateSplitPoint {
        id: u64,
        place: SplitPointPlace,
    },
    DeleteSplit {
        id: u64,
    },
    Undo,
    Redo,
}

/// Runs the command line.
///
/// `args` are the arguments after the program name. Returns the exit code: `0` on
/// success, `1` when a command or file failed (nothing was saved), `2` on a usage error.
/// Normal output goes to `out`; errors, in plain English, go to `err`.
pub fn run(args: &[String], out: &mut impl Write, err: &mut impl Write) -> i32 {
    match dispatch(args, out) {
        Ok(()) => 0,
        Err(CliError::Usage(message)) => {
            let _ = writeln!(err, "{message}\n\n{USAGE}");
            2
        }
        Err(CliError::Failed(message)) => {
            let _ = writeln!(err, "{message}");
            1
        }
    }
}

fn dispatch(args: &[String], out: &mut impl Write) -> Result<(), CliError> {
    let Some((command, rest)) = args.split_first() else {
        return show_usage(out);
    };
    match command.as_str() {
        "help" | "--help" | "-h" => show_usage(out),
        "--version" => writeln!(out, "simplesim-cli {VERSION}").map_err(output_error),
        "new" => cmd_new(rest, out),
        "info" => cmd_info(rest, out),
        "run" => cmd_run(rest, out),
        "bodies" => cmd_bodies(rest, out),
        "import" => cmd_import(rest, out),
        "reimport" => cmd_reimport(rest, out),
        "examples" => examples::cmd_examples(rest, out),
        "gmsh" => cmd_gmsh(out),
        "solve" => cmd_solve(rest, out),
        "design" => design::cmd_design(rest, out),
        "fine" => fine::cmd_fine(rest, out),
        "results" => cmd_results(rest, out),
        "measure" => cmd_measure(rest, out),
        "section" => cmd_section(rest, out),
        "export" => cmd_export(rest, out),
        "report" => report::cmd_report(rest, out),
        "mcp" => cmd_mcp(rest),
        other => Err(CliError::Usage(format!("Unknown command '{other}'."))),
    }
}

fn show_usage(out: &mut impl Write) -> Result<(), CliError> {
    writeln!(out, "{USAGE}").map_err(output_error)
}

fn output_error(error: std::io::Error) -> CliError {
    CliError::Failed(format!("Could not write the output: {error}"))
}

fn file_error(error: FileError) -> CliError {
    CliError::Failed(error.to_string())
}

/// Splits `args` into positional arguments and the value of `flag` (if given).
/// Any other `--` option is a usage error.
fn split_args(
    args: &[String],
    flag: Option<&str>,
) -> Result<(Vec<String>, Option<String>), CliError> {
    let flags: Vec<&str> = flag.into_iter().collect();
    let (positional, mut values) = split_flags(args, &flags)?;
    Ok((positional, values.pop().flatten()))
}

/// Splits `args` into positional arguments and the value of each of `flags` (in the
/// same order, `None` when not given). Any other `--` option is a usage error.
fn split_flags(
    args: &[String],
    flags: &[&str],
) -> Result<(Vec<String>, Vec<Option<String>>), CliError> {
    let mut positional = Vec::new();
    let mut values = vec![None; flags.len()];
    let mut rest = args.iter();
    while let Some(arg) = rest.next() {
        if let Some(i) = flags.iter().position(|f| *f == arg.as_str()) {
            let Some(next) = rest.next() else {
                return Err(CliError::Usage(format!("{arg} needs a value.")));
            };
            values[i] = Some(next.clone());
        } else if arg.starts_with("--") {
            return Err(CliError::Usage(format!("Unknown option '{arg}'.")));
        } else {
            positional.push(arg.clone());
        }
    }
    Ok((positional, values))
}

fn cmd_new(args: &[String], out: &mut impl Write) -> Result<(), CliError> {
    let (positional, name) = split_args(args, Some("--name"))?;
    let [path] = positional.as_slice() else {
        return Err(CliError::Usage(
            "new needs one file name, e.g. simplesim-cli new my-part.ssim".into(),
        ));
    };
    let path = Path::new(path);
    if path.exists() {
        return Err(CliError::Failed(format!(
            "File already exists: {}",
            path.display()
        )));
    }
    let name = name.unwrap_or_else(|| {
        path.file_stem()
            .and_then(|stem| stem.to_str())
            .filter(|stem| !stem.is_empty())
            .unwrap_or("Untitled project")
            .to_string()
    });
    file::save(&Project::new(name.clone()), path).map_err(file_error)?;
    writeln!(out, "Created {} (project '{name}')", path.display()).map_err(output_error)
}

/// `import <part> <file.ssim>`: reads a STEP/IGES part through Gmsh (faces and all),
/// makes a new project with that part and one static study, and saves it.
fn cmd_import(args: &[String], out: &mut impl Write) -> Result<(), CliError> {
    let (positional, chosen) = split_args(args, Some("--bodies"))?;
    let [part_path, project_path] = positional.as_slice() else {
        return Err(CliError::Usage(
            "import needs a CAD file and a project file, e.g. simplesim-cli import bracket.step bracket.ssim"
                .into(),
        ));
    };
    let part_path = Path::new(part_path);
    let project_path = Path::new(project_path);
    if project_path.exists() {
        return Err(CliError::Failed(format!(
            "File already exists: {}",
            project_path.display()
        )));
    }
    let bytes = std::fs::read(part_path)
        .map_err(|e| CliError::Failed(format!("Could not read {}: {e}", part_path.display())))?;
    let file_name = part_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("part.step")
        .to_string();
    let name = part_path
        .file_stem()
        .and_then(|n| n.to_str())
        .filter(|n| !n.is_empty())
        .unwrap_or("Part")
        .to_string();
    let bodies = simplesim_mesh::read_bodies(&file_name, &bytes);
    // A file without a solid body: surfaces become a shell, lines a frame of beams.
    if chosen.is_none()
        && bodies.is_err()
        && simplesim_mesh::read_cad(&file_name, &bytes).is_ok_and(|c| c.bodies.is_empty())
    {
        return import_thin(part_path, project_path, &name, out);
    }
    let several = chosen.is_some() || bodies.is_ok_and(|b| b.len() > 1);
    if several {
        return import_several(part_path, project_path, chosen.as_deref(), out);
    }
    let (imported, edges) = read_faces(&file_name, &bytes).map_err(CliError::Failed)?;
    let faces = imported.len();
    let mut session = Session::new(Project::new(name.clone()));
    let failed = |e: simplesim_core::CommandError| CliError::Failed(e.to_string());
    let part = session
        .apply(Command::AddPart {
            name: name.clone(),
            step: StepFile::new(file_name, bytes),
            faces: imported,
            edges,
        })
        .map_err(failed)?
        .created
        .first()
        .copied()
        .ok_or_else(|| CliError::Failed("The part was not added.".into()))?;
    session
        .apply(Command::NewStudy {
            name: "Study 1".into(),
            dimension: Dimension::Solid3d,
            part: Some(simplesim_core::PartId(part)),
            section: None,
        })
        .map_err(failed)?;
    file::save(session.project(), project_path).map_err(file_error)?;
    writeln!(
        out,
        "Imported {} ({faces} faces) into {}",
        part_path.display(),
        project_path.display()
    )
    .map_err(output_error)
}

/// `import` of a file with surfaces or lines and no solid body.
fn import_thin(
    part_path: &Path,
    project_path: &Path,
    name: &str,
    out: &mut impl Write,
) -> Result<(), CliError> {
    let args = serde_json::json!({"path": part_path.display().to_string()});
    let mut session = Session::new(Project::new(name));
    let (text, _) =
        simplesim_mcp::thin_tools::run(&mut session, "import_cad", &args, Path::new(""))
            .map_err(CliError::Failed)?;
    let problems = simplesim_mcp::assembly_tools::refresh_joints(&mut session);
    file::save(session.project(), project_path).map_err(file_error)?;
    writeln!(out, "{text}").map_err(output_error)?;
    for problem in problems {
        writeln!(out, "Note: {problem}").map_err(output_error)?;
    }
    writeln!(out, "Saved {}", project_path.display()).map_err(output_error)
}

/// `import` of a file with several bodies: one part each, in one study, with the joints
/// between touching parts.
fn import_several(
    part_path: &Path,
    project_path: &Path,
    chosen: Option<&str>,
    out: &mut impl Write,
) -> Result<(), CliError> {
    let name = part_path
        .file_stem()
        .and_then(|n| n.to_str())
        .unwrap_or("Project");
    let mut args = serde_json::json!({"path": part_path.display().to_string()});
    if let Some(list) = chosen {
        let numbers = list
            .split(',')
            .map(|n| n.trim().parse::<u32>())
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| CliError::Usage("--bodies takes numbers, e.g. 0,2.".into()))?;
        args["bodies"] = numbers.into();
    }
    let mut session = Session::new(Project::new(name));
    let (text, _) =
        simplesim_mcp::assembly_tools::run(&mut session, "import_bodies", &args, Path::new(""))
            .map_err(CliError::Failed)?;
    let problems = simplesim_mcp::assembly_tools::refresh_joints(&mut session);
    file::save(session.project(), project_path).map_err(file_error)?;
    writeln!(out, "{text}").map_err(output_error)?;
    for problem in problems {
        writeln!(out, "Note: {problem}").map_err(output_error)?;
    }
    writeln!(out, "Saved {}", project_path.display()).map_err(output_error)
}

/// `bodies <part.step>`: the solid bodies of a CAD file.
fn cmd_bodies(args: &[String], out: &mut impl Write) -> Result<(), CliError> {
    let (positional, _) = split_args(args, None)?;
    let [path] = positional.as_slice() else {
        return Err(CliError::Usage(
            "bodies needs one CAD file, e.g. simplesim-cli bodies assembly.step".into(),
        ));
    };
    let path = Path::new(path);
    let bytes = std::fs::read(path)
        .map_err(|e| CliError::Failed(format!("Could not read {}: {e}", path.display())))?;
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("part.step");
    let cad =
        simplesim_mesh::read_cad(file_name, &bytes).map_err(|e| CliError::Failed(e.to_string()))?;
    for b in &cad.bodies {
        writeln!(
            out,
            "{}: {} ({} faces)",
            b.index,
            b.label(),
            b.part.faces.len()
        )
        .map_err(output_error)?;
    }
    for item in cad.items() {
        if !matches!(item.kind, simplesim_mesh::CadItemKind::Solid(_)) {
            writeln!(out, "{}: {}", item.label, item.detail).map_err(output_error)?;
        }
    }
    for note in &cad.notes {
        writeln!(out, "Note: {note}").map_err(output_error)?;
    }
    Ok(())
}

/// `reimport <file.ssim> [--part <name or id>] <new.step>`: replaces a part's CAD file
/// with a newer version (`ReplacePartGeometry`), prints the re-import report (which
/// faces were found, what lost faces) and saves the project. `--part` may be left out
/// when the project has one part. Sections of the part get their new 2D shape
/// (`simplesim_mesh::reimport_sections`); one that cannot be updated keeps its old shape
/// and the report says why.
fn cmd_reimport(args: &[String], out: &mut impl Write) -> Result<(), CliError> {
    // `--body part=n` may come several times.
    let mut rest = Vec::new();
    let mut body_choices = Vec::new();
    let mut words = args.iter();
    while let Some(word) = words.next() {
        if word != "--body" {
            rest.push(word.clone());
            continue;
        }
        let bad = || CliError::Usage("--body needs <part>=<body number or none>.".into());
        let (part, body) = words
            .next()
            .and_then(|v| v.split_once('='))
            .ok_or_else(bad)?;
        let body = match body {
            "none" => Value::Null,
            n => n.parse::<u32>().map_err(|_| bad())?.into(),
        };
        body_choices.push(serde_json::json!({"part": part_value(part), "body": body}));
    }
    let (positional, mut values) = split_flags(&rest, &["--part", "--frame"])?;
    let (frame_arg, part_arg) = (values.pop().flatten(), values.pop().flatten());
    let [project_path, part_path] = positional.as_slice() else {
        return Err(CliError::Usage(
            "reimport needs a project file and the new CAD file, e.g. \
             simplesim-cli reimport bracket.ssim --part Bracket bracket-v2.step"
                .into(),
        ));
    };
    let project_path = Path::new(project_path);
    let part_path = Path::new(part_path);
    let project = file::open(project_path).map_err(file_error)?;
    let read = || {
        std::fs::read(part_path)
            .map_err(|e| CliError::Failed(format!("Could not read {}: {e}", part_path.display())))
    };
    let file_name = part_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("part.step")
        .to_string();
    // Beams read from a CAD file: named with --frame, or the only thing the new file can be for.
    let from_file = project.frames.iter().any(|f| f.source.is_some());
    let for_frame = frame_arg.is_some()
        || part_arg.is_none()
            && from_file
            && (project.parts.is_empty() || only_lines(&file_name, &read()?));
    if for_frame {
        if part_arg.is_some() {
            return Err(CliError::Usage("Give --part or --frame, not both.".into()));
        }
        let mut args = serde_json::json!({"path": part_path.display().to_string()});
        if let Some(frame) = frame_arg {
            args["frame"] = part_value(&frame);
        }
        let mut session = Session::new(project);
        return run_replace(&mut session, "replace_frame", &args, project_path, out);
    }
    let part = match part_arg {
        Some(want) => project
            .parts
            .iter()
            .find(|p| p.name == want || p.id.0.to_string() == want)
            .ok_or_else(|| CliError::Failed(format!("The project has no part named '{want}'.")))?,
        None => match project.parts.as_slice() {
            [only] => only,
            [] => return Err(CliError::Failed("The project has no part.".into())),
            _ => {
                return Err(CliError::Usage(
                    "The project has several parts. Say which one with --part <name>.".into(),
                ));
            }
        },
    };
    let part_id = part.id;
    let bytes = read()?;
    let new = match body_choices.is_empty() {
        true => Some(
            simplesim_mesh::read_newer_file(&project, part_id, &file_name, &bytes)
                .map_err(CliError::Failed)?,
        ),
        false => None,
    };
    let mut session = Session::new(project);
    let Some(simplesim_mesh::NewerFile::One(new)) = new else {
        // A file of several bodies, old or new, is matched body by body.
        let mut args = serde_json::json!({"path": part_path.display().to_string(),
            "part": part_id.0, "bodies": body_choices});
        if body_choices.is_empty()
            && let Some(o) = args.as_object_mut()
        {
            o.remove("bodies");
        }
        return run_replace(&mut session, "replace_part", &args, project_path, out);
    };
    let done =
        simplesim_mcp::newer_tools::replace_one(&mut session, part_id, &file_name, bytes, *new)
            .map_err(CliError::Failed)?;
    writeln!(
        out,
        "Re-importing part '{}' from {}:",
        done.part_name,
        part_path.display()
    )
    .map_err(output_error)?;
    for line in done.lines {
        writeln!(out, "  {line}").map_err(output_error)?;
    }
    save_replaced(&mut session, project_path, out)
}

/// True when the CAD file holds lines and nothing else.
fn only_lines(file_name: &str, bytes: &[u8]) -> bool {
    simplesim_mesh::read_cad(file_name, bytes)
        .is_ok_and(|c| c.lines.is_some() && c.bodies.is_empty() && c.surfaces.is_none())
}

/// Runs a replacing tool, prints its answer and saves.
fn run_replace(
    session: &mut Session,
    tool: &str,
    args: &Value,
    project_path: &Path,
    out: &mut impl Write,
) -> Result<(), CliError> {
    let run = if simplesim_mcp::thin_tools::is_tool(tool) {
        simplesim_mcp::thin_tools::run
    } else {
        simplesim_mcp::assembly_tools::run
    };
    let (text, _) = run(session, tool, args, Path::new("")).map_err(CliError::Failed)?;
    writeln!(out, "{text}").map_err(output_error)?;
    save_replaced(session, project_path, out)
}

/// Finds the joints again and saves after a replacement.
fn save_replaced(
    session: &mut Session,
    project_path: &Path,
    out: &mut impl Write,
) -> Result<(), CliError> {
    let problems = simplesim_mcp::assembly_tools::refresh_joints(session);
    file::save(session.project(), project_path).map_err(file_error)?;
    for problem in problems {
        writeln!(out, "Note: {problem}").map_err(output_error)?;
    }
    writeln!(out, "Saved {}", project_path.display()).map_err(output_error)
}

/// A part given on the command line: its number, else its name.
fn part_value(word: &str) -> Value {
    word.parse::<u64>()
        .map_or_else(|_| word.into(), Value::from)
}

/// Reads a STEP or IGES file through Gmsh and returns its faces and CAD edges. Used by
/// both `import` and a script's `import_step`, so both give the same faces. A failure is
/// plain English.
fn read_faces(
    file_name: &str,
    bytes: &[u8],
) -> Result<(Vec<simplesim_core::Face>, Vec<simplesim_core::PartEdge>), String> {
    simplesim_mesh::import_cad(file_name, bytes)
        .map(|imported| (imported.faces, imported.edges))
        .map_err(|e| e.to_string())
}

/// The factor-of-safety criterion named by `--criterion` (von Mises when none is given).
fn parse_criterion(name: Option<&str>) -> Result<FosCriterion, CliError> {
    match name {
        None => Ok(FosCriterion::default()),
        Some(name) => FosCriterion::from_cli_name(name).ok_or_else(|| {
            CliError::Usage(format!(
                "Unknown criterion '{name}'. Choose one of: {}.",
                FosCriterion::ALL.map(FosCriterion::cli_name).join(", ")
            ))
        }),
    }
}

/// `solve <file.ssim> [--study <name>] [--criterion <name>]`: meshes and solves a study
/// (the first one if no name is given) exactly as the app's Run button does, and prints
/// the main results, with the factor of safety by the chosen criterion (von Mises if none
/// is given). Results are not saved in the file.
fn cmd_solve(args: &[String], out: &mut impl Write) -> Result<(), CliError> {
    let (positional, mut values) = split_flags(args, &["--study", "--criterion"])?;
    let criterion_name = values.pop().flatten();
    let study_name = values.pop().flatten();
    let criterion = parse_criterion(criterion_name.as_deref())?;
    let [path] = positional.as_slice() else {
        return Err(CliError::Usage(
            "solve needs one project file, e.g. simplesim-cli solve bracket.ssim".into(),
        ));
    };
    let project = open_for_run(path)?;
    let study = match &study_name {
        Some(name) => project
            .studies
            .iter()
            .find(|s| &s.name == name)
            .ok_or_else(|| {
                CliError::Failed(format!("This project has no study called '{name}'."))
            })?,
        None => project
            .studies
            .first()
            .ok_or_else(|| CliError::Failed("This project has no study to solve.".into()))?,
    };
    let results = solve_study(&project, study)?;
    let mut text = results_text(&study.name, &results, criterion);
    if let Some(assembly) = results.assembly.as_deref() {
        text.push_str(&simplesim_mcp::assembly_report::results_lines(
            &project, assembly,
        ));
    }
    if let Some(thin) = results.thin.as_deref() {
        text.push_str(&simplesim_mcp::thin_report::results_lines(&project, thin));
    }
    if let Some(note) = results.units_note(project.display_units) {
        text.push_str(&format!("{note}\n"));
    }
    out.write_all(text.as_bytes()).map_err(output_error)
}

/// Opens a project to solve it, with the automatic joints found where the file has them
/// out of date (the file is not changed). A search that fails is reported by the run.
fn open_for_run(path: &str) -> Result<Project, CliError> {
    let mut session = Session::new(file::open(Path::new(path)).map_err(file_error)?);
    simplesim_mcp::assembly_tools::refresh_joints(&mut session);
    Ok(session.project().clone())
}

/// Meshes and solves `study` exactly as the app's Run button does.
fn solve_study(project: &Project, study: &simplesim_core::Study) -> Result<RunResults, CliError> {
    let control = simplesim_core::run::RunControl::new();
    simplesim_solver::adaptive::run(project, study.id, &simplesim_mesh::GmshMesher, &control)
        .map_err(|e| CliError::Failed(e.to_string()))
}

/// `results <file.ssim> [--study <name>] [--field <name>] [--count <n>] <query> ...`:
/// meshes and solves the study (the first one without `--study`), then prints each query
/// (see [`USAGE`]). Nothing is saved.
fn cmd_results(args: &[String], out: &mut impl Write) -> Result<(), CliError> {
    use simplesim_core::results_sampling::ResultField;
    let (positional, values) = split_flags(args, &["--study", "--field", "--count"])?;
    let [study_name, field_name, count] = [&values[0], &values[1], &values[2]];
    let field = match field_name {
        None => ResultField::VonMises,
        Some(key) => ResultField::from_key(key).ok_or_else(|| {
            let keys: Vec<&str> = ResultField::ALL.iter().map(|f| f.key()).collect();
            CliError::Usage(format!(
                "Unknown field '{key}'. Choose one of: {}.",
                keys.join(", ")
            ))
        })?,
    };
    let count =
        match count {
            None => None,
            Some(n) => Some(n.parse::<usize>().map_err(|_| {
                CliError::Usage(format!("--count needs a whole number, not '{n}'."))
            })?),
        };
    let Some((path, words)) = positional.split_first() else {
        return Err(CliError::Usage(
            "results needs a project file and a query, e.g. \
             simplesim-cli results bracket.ssim section:0,10,5:100,10,5"
                .into(),
        ));
    };
    if words.is_empty() {
        return Err(CliError::Usage(
            "results needs at least one query: point:X,Y,Z, path:X,Y,Z:X,Y,Z, \
             section:X,Y,Z:X,Y,Z or hot-spots."
                .into(),
        ));
    }
    let queries = words
        .iter()
        .map(|w| results::Query::parse(w))
        .collect::<Result<Vec<_>, _>>()
        .map_err(CliError::Usage)?;
    let project = open_for_run(path)?;
    let study = match study_name {
        Some(name) => project
            .studies
            .iter()
            .find(|s| &s.name == name)
            .ok_or_else(|| {
                CliError::Failed(format!("This project has no study called '{name}'."))
            })?,
        None => project
            .studies
            .first()
            .ok_or_else(|| CliError::Failed("This project has no study to solve.".into()))?,
    };
    let solved = solve_study(&project, study)?;
    let mut text = format!("Study: {}\n", study.name);
    for q in &queries {
        text +=
            &results::query_text(&project, &solved, field, count, q).map_err(CliError::Failed)?;
    }
    out.write_all(text.as_bytes()).map_err(output_error)
}

/// The passes of an adaptive run and what the user must know about them (mm, MPa).
fn adaptive_text(a: &simplesim_core::adaptive::AdaptiveOutcome) -> String {
    use std::fmt::Write as _;
    let mut text = String::from("Adaptive meshing:\n");
    for p in &a.passes {
        let _ = writeln!(
            text,
            "  Pass {}: {} nodes, {} elements, {} unknowns, estimated error {:.2} % \
             (at the highest stress {:.1} %), maximum von Mises stress {:.6} MPa, \
             maximum displacement {:.6e} mm, {:.1} s",
            p.pass,
            p.nodes,
            p.elements,
            p.equations,
            p.error_percent,
            p.peak_error_percent,
            p.max_von_mises,
            p.max_displacement,
            p.seconds
        );
    }
    for m in a.messages(DisplayUnits::MmNMpa) {
        let _ = writeln!(text, "  {m}");
    }
    text
}

/// The text `solve` prints for a finished run: mesh, times, peak stresses (von Mises,
/// principal P1 and P3, Tresca), the largest displacement, the smallest factor of safety
/// by `criterion` (or why it is not available), the load totals and the solve checks.
fn results_text(study_name: &str, results: &RunResults, criterion: FosCriterion) -> String {
    use std::fmt::Write as _;
    let max = |v: &[f64]| v.iter().copied().fold(0.0_f64, f64::max);
    let mesh = &results.mesh;
    let principal = results.principal_stresses();
    let p1 = principal
        .iter()
        .map(|p| p[0])
        .fold(f64::NEG_INFINITY, f64::max);
    let p3 = principal.iter().map(|p| p[2]).fold(f64::INFINITY, f64::min);
    let mut text = String::new();
    let _ = writeln!(text, "Study: {study_name}");
    let _ = writeln!(
        text,
        "Mesh: {} {} elements, {} nodes ({:.2} s)",
        mesh.element_count(),
        mesh.element_name(),
        mesh.nodes.len(),
        results.mesh_seconds
    );
    for note in &mesh.notes {
        let _ = writeln!(text, "Note: {note}");
    }
    let _ = writeln!(text, "Solve time: {:.2} s", results.solve_seconds);
    if let Some(adaptive) = &results.adaptive {
        text += &adaptive_text(adaptive);
    }
    let _ = writeln!(
        text,
        "Maximum von Mises stress: {:.6} MPa",
        results.highest_von_mises()
    );
    if p1.is_finite() && p3.is_finite() {
        let _ = writeln!(text, "Largest principal stress P1: {p1:.6} MPa");
        let _ = writeln!(text, "Smallest principal stress P3: {p3:.6} MPa");
    }
    let _ = writeln!(
        text,
        "Maximum Tresca stress (P1 \u{2212} P3): {:.6} MPa",
        max(&results.tresca())
    );
    if let Some(hoop) = results.hoop_stress() {
        let top = hoop.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        let _ = writeln!(text, "Maximum hoop stress: {top:.6} MPa");
    }
    let _ = writeln!(
        text,
        "Maximum displacement: {:.6e} mm",
        max(&results.displacement_magnitude())
    );
    let _ = writeln!(
        text,
        "Maximum equivalent strain: {:.6e}",
        max(&results.equivalent_strain())
    );
    match results.factor_of_safety_by(criterion) {
        Ok(fos) => {
            let label = criterion.label();
            let mut min = fos.iter().copied().fold(f64::INFINITY, f64::min);
            if criterion == FosCriterion::VonMises {
                // Beams can have their lowest value between two nodes.
                min = results.lowest_factor_of_safety().unwrap_or(min);
            }
            if fos.iter().any(|v| v.is_nan()) {
                let _ = writeln!(
                    text,
                    "Minimum factor of safety ({label}): not available (some stresses are not numbers)"
                );
            } else if min.is_finite() {
                let _ = writeln!(text, "Minimum factor of safety ({label}): {min:.3}");
            } else {
                let _ = writeln!(
                    text,
                    "Minimum factor of safety ({label}): no limit (there is no stress anywhere that counts)"
                );
            }
        }
        Err(missing) => {
            let _ = writeln!(text, "Factor of safety: not available. {missing}");
        }
    }
    let [ax, ay, az] = results.applied_total;
    let [rx, ry, rz] = results.reaction_total;
    let _ = writeln!(text, "Applied load total: ({ax:.6}, {ay:.6}, {az:.6}) N");
    let _ = writeln!(text, "Reaction total: ({rx:.6}, {ry:.6}, {rz:.6}) N");
    if !results.reactions.is_empty() {
        let _ = writeln!(
            text,
            "Reactions by fixture (force in N; moment about the origin in N\u{b7}mm):"
        );
        for x in &results.reactions {
            let [fx, fy, fz] = x.force;
            let [mx, my, mz] = x.moment;
            let _ = writeln!(
                text,
                "  {}: force ({fx:.6}, {fy:.6}, {fz:.6}), moment ({mx:.6}, {my:.6}, {mz:.6})",
                x.name
            );
            // In the fixture's own directions (issue #301).
            match x.own {
                Some(simplesim_core::run::OwnReaction::Axes { system, force }) => {
                    let [a, b, c] = force;
                    let _ = writeln!(
                        text,
                        "    along the axes of coordinate system {}: ({a:.6}, {b:.6}, {c:.6}) N",
                        system.0
                    );
                }
                Some(simplesim_core::run::OwnReaction::Cylindrical {
                    radial,
                    torque,
                    axial,
                }) => {
                    let _ = writeln!(
                        text,
                        "    about its axis: radial {radial:.6} N, torque {torque:.6} N\u{b7}mm, axial {axial:.6} N"
                    );
                }
                None => {}
            }
        }
    }
    for line in results.checks.lines() {
        let _ = writeln!(text, "{}", line.text);
    }
    text
}

/// `export <file.ssim> [--study <name>] [--vtu <file>] [--csv <file>] [--criterion <name>]`:
/// meshes and solves the
/// study (the first one without `--study`), then writes the results to a VTU file (ParaView)
/// and/or a CSV file (one row per node, in the project's display units). Nothing is saved
/// in the project.
fn cmd_export(args: &[String], out: &mut impl Write) -> Result<(), CliError> {
    let mut positional = Vec::new();
    let (mut study_name, mut vtu, mut csv, mut criterion_name) = (None, None, None, None);
    let mut rest = args.iter();
    while let Some(arg) = rest.next() {
        let slot = match arg.as_str() {
            "--study" => &mut study_name,
            "--vtu" => &mut vtu,
            "--csv" => &mut csv,
            "--criterion" => &mut criterion_name,
            _ if arg.starts_with("--") => {
                return Err(CliError::Usage(format!("Unknown option '{arg}'.")));
            }
            _ => {
                positional.push(arg.clone());
                continue;
            }
        };
        let Some(value) = rest.next() else {
            return Err(CliError::Usage(format!("{arg} needs a value.")));
        };
        *slot = Some(value.clone());
    }
    let [path] = positional.as_slice() else {
        return Err(CliError::Usage(
            "export needs one project file, e.g. simplesim-cli export bracket.ssim --vtu out.vtu"
                .into(),
        ));
    };
    let criterion = parse_criterion(criterion_name.as_deref())?;
    if vtu.is_none() && csv.is_none() {
        return Err(CliError::Usage(
            "export needs --vtu <file> or --csv <file> (or both).".into(),
        ));
    }
    let project = open_for_run(path)?;
    let study = match &study_name {
        Some(name) => project
            .studies
            .iter()
            .find(|s| &s.name == name)
            .ok_or_else(|| {
                CliError::Failed(format!("This project has no study called '{name}'."))
            })?,
        None => project
            .studies
            .first()
            .ok_or_else(|| CliError::Failed("This project has no study to export.".into()))?,
    };
    let results = solve_study(&project, study)?;
    let failed = |e: simplesim_core::export::ExportError| CliError::Failed(e.to_string());
    let note = simplesim_core::export::fos_left_out_note(&results, criterion);
    if let Some(file) = &vtu {
        simplesim_core::export::write_vtu(&results, criterion, Path::new(file)).map_err(failed)?;
        writeln!(out, "Wrote {file} (VTU, for ParaView)").map_err(output_error)?;
    }
    if let Some(file) = &csv {
        simplesim_core::export::write_csv(
            &results,
            project.display_units,
            criterion,
            Path::new(file),
        )
        .map_err(failed)?;
        writeln!(out, "Wrote {file} (CSV, one row per node)").map_err(output_error)?;
    }
    if let Some(note) = note {
        writeln!(out, "Note: {note}").map_err(output_error)?;
    }
    Ok(())
}

/// `measure <file.ssim> [list] [face:N|edge:N|corner:N ...] [--study <name>]`: the Measure
/// tool without the window. Nothing picked: the whole part's volume, mass (from the
/// study's material), surface area and centre of mass. One pick: its area, perimeter,
/// length, radius or position. Two picks: also the shortest distance with its X/Y/Z parts,
/// the angle and the distance between centres. `list` prints every face, edge and corner
/// with its number. Values are in the project's display units; nothing is saved.
fn cmd_measure(args: &[String], out: &mut impl Write) -> Result<(), CliError> {
    use simplesim_mesh::Pick;
    let (positional, values) = split_flags(args, &["--study", "--part"])?;
    let [study_name, part_name] = [&values[0], &values[1]];
    let Some((path, words)) = positional.split_first() else {
        return Err(CliError::Usage(
            "measure needs a project file, e.g. simplesim-cli measure bracket.ssim face:3 face:5"
                .into(),
        ));
    };
    let project = file::open(Path::new(path)).map_err(file_error)?;
    let study = match study_name {
        Some(name) => Some(
            project
                .studies
                .iter()
                .find(|s| &s.name == name)
                .ok_or_else(|| {
                    CliError::Failed(format!("This project has no study called '{name}'."))
                })?,
        ),
        None => project.studies.first(),
    };
    let named = match part_name {
        Some(name) => Some(
            project
                .parts
                .iter()
                .find(|p| &p.name == name || &p.id.0.to_string() == name)
                .ok_or_else(|| {
                    CliError::Failed(format!("The project has no part named '{name}'."))
                })?,
        ),
        None if study.is_some_and(|s| s.parts().len() > 1) => {
            return Err(CliError::Failed(
                "This study has several parts. Say which one with --part <name>.".into(),
            ));
        }
        None => None,
    };
    let part = named
        .or_else(|| study.and_then(|s| s.part).and_then(|id| project.part(id)))
        .or_else(|| project.parts.first())
        .ok_or_else(|| CliError::Failed("This project has no part to measure.".into()))?;
    let density = study
        .and_then(|s| project.part_material(s, part.id))
        .map(|(m, _)| m.density);
    let units = project.display_units;
    let failed = |e: simplesim_mesh::MeshError| CliError::Failed(e.to_string());

    let mut picks = Vec::new();
    let mut list = false;
    for word in words {
        if word == "list" {
            list = true;
            continue;
        }
        let bad = || {
            CliError::Usage(format!(
                "'{word}' is not something to measure. Use face:N, edge:N or corner:N (see 'measure <file> list')."
            ))
        };
        let (kind, number) = word.split_once(':').ok_or_else(bad)?;
        let number: u32 = number.parse().map_err(|_| bad())?;
        picks.push(match kind {
            "face" => Pick::Face(simplesim_core::FaceId(number)),
            "edge" => Pick::Edge(number),
            "corner" | "vertex" => Pick::Vertex(number),
            _ => return Err(bad()),
        });
    }

    let mut text = String::new();
    {
        use std::fmt::Write as _;
        let _ = writeln!(text, "Part: {}", part.name);
        if list {
            let len =
                |v: f64| simplesim_mesh::with_unit(units, simplesim_core::Quantity::Length, v);
            let _ = writeln!(text, "Faces:");
            for f in part.faces.iter() {
                let _ = writeln!(
                    text,
                    "  face:{} ({}), area {}",
                    f.id.0,
                    simplesim_mesh::face_kind_words(f.kind),
                    simplesim_mesh::with_unit(units, simplesim_core::Quantity::Area, f.area)
                );
            }
            let topology = simplesim_mesh::topology(part).map_err(failed)?;
            let _ = writeln!(text, "Edges:");
            for e in &topology.edges {
                let _ = writeln!(
                    text,
                    "  edge:{} ({}), length {}",
                    e.id,
                    e.kind.words(),
                    len(e.length)
                );
            }
            let _ = writeln!(text, "Corners:");
            for v in &topology.vertices {
                let [x, y, z] = v.position.map(len);
                let _ = writeln!(text, "  corner:{} at ({x}, {y}, {z})", v.id);
            }
        }
        if !list || !picks.is_empty() {
            let measurement = simplesim_mesh::measure(part, &picks, density).map_err(failed)?;
            for section in measurement.sections(units) {
                let _ = writeln!(text, "{}:", section.heading);
                for row in section.rows {
                    let _ = writeln!(text, "  {}: {}", row.label, row.value);
                }
            }
        }
    }
    out.write_all(text.as_bytes()).map_err(output_error)
}

/// `section <file.ssim> <section>`: lists the edges of a 2D shape (number, shape, length,
/// middle) so scripts can name them. Nothing is changed or saved.
fn cmd_section(args: &[String], out: &mut impl Write) -> Result<(), CliError> {
    let (positional, _) = split_args(args, None)?;
    let [path, name] = positional.as_slice() else {
        return Err(CliError::Usage(
            "section needs a project file and a section, e.g. simplesim-cli section tube.ssim Wall"
                .into(),
        ));
    };
    let project = file::open(Path::new(path)).map_err(file_error)?;
    let section = two_d::find_section(&project, name).map_err(CliError::Failed)?;
    let text = format!(
        "Section: {}\nEdges:\n{}",
        section.name,
        two_d::edge_lines(section, project.display_units, "  ")
    );
    out.write_all(text.as_bytes()).map_err(output_error)
}

/// `mcp`: runs the headless MCP server. Reads one JSON-RPC message per line from standard
/// input and writes one reply per line to standard output until the input ends. Only
/// replies go to standard output (the CAD kernel's own messages are moved to standard
/// error), and nothing listens on the network.
fn cmd_mcp(args: &[String]) -> Result<(), CliError> {
    let (positional, _) = split_args(args, None)?;
    if !positional.is_empty() {
        return Err(CliError::Usage(
            "mcp takes no arguments: simplesim-cli mcp".into(),
        ));
    }
    let replies = simplesim_mesh::reserve_stdout().map_err(CliError::Failed)?;
    let stdin = std::io::stdin();
    simplesim_mcp::serve(stdin.lock(), std::io::BufWriter::new(replies))
        .map_err(|e| CliError::Failed(format!("The MCP session stopped: {e}")))
}

/// `gmsh`: says whether the Gmsh library was found, where, and its version.
fn cmd_gmsh(out: &mut impl Write) -> Result<(), CliError> {
    let path = simplesim_mesh::library_path().map_err(|e| CliError::Failed(e.to_string()))?;
    let version = simplesim_mesh::version().map_err(|e| CliError::Failed(e.to_string()))?;
    writeln!(out, "Gmsh {version} found at {}", path.display()).map_err(output_error)
}

fn cmd_info(args: &[String], out: &mut impl Write) -> Result<(), CliError> {
    let (positional, json) = split_args(args, Some("--json"))?;
    let [path] = positional.as_slice() else {
        return Err(CliError::Usage(
            "info needs one file, e.g. simplesim-cli info my-part.ssim".into(),
        ));
    };
    let project = file::open(Path::new(path)).map_err(file_error)?;
    if json.is_some() {
        let data = simplesim_mcp::assembly_tools::project_data(project);
        let text =
            serde_json::to_string_pretty(&data).map_err(|e| CliError::Failed(e.to_string()))?;
        return writeln!(out, "{text}").map_err(output_error);
    }
    out.write_all(summary(&project).as_bytes())
        .map_err(output_error)
}

/// The plain-English text shown by `info`.
fn summary(project: &Project) -> String {
    use std::fmt::Write as _;
    let mut text = String::new();
    let _ = writeln!(text, "Project: {}", project.name);
    let _ = writeln!(text, "Display units: {}", units_name(project.display_units));
    let _ = writeln!(text, "File version: {}", project.format_version);

    let _ = writeln!(text, "Parts:");
    if project.parts.is_empty() {
        let _ = writeln!(text, "  (none)");
    }
    for part in &project.parts {
        let _ = writeln!(
            text,
            "  {}: {} ({} faces, STEP file {})",
            part.id,
            part.name,
            part.faces.len(),
            part.step.file_name
        );
    }

    let _ = writeln!(text, "Materials:");
    if project.materials.is_empty() {
        let _ = writeln!(text, "  (none)");
    }
    for material in &project.materials {
        let _ = writeln!(text, "  {}: {}", material.id, material.name);
    }

    text.push_str(&two_d::info_lines(project));
    text.push_str(&simplesim_mcp::splits::text(project));

    let _ = writeln!(text, "Studies:");
    if project.studies.is_empty() {
        let _ = writeln!(text, "  (none)");
    }
    for study in &project.studies {
        let part = study
            .part
            .and_then(|id| project.part(id))
            .map_or_else(|| "none chosen".to_string(), |p| format!("'{}'", p.name));
        let material = project
            .material_cell(study.material_cell)
            .and_then(|cell| cell.material)
            .and_then(|id| project.material(id))
            .map_or_else(|| "none chosen".to_string(), |m| format!("'{}'", m.name));
        let fixtures = project
            .fixture_cell(study.fixture_cell)
            .map_or(0, |cell| cell.fixtures.len());
        let loads = project
            .load_cell(study.load_cell)
            .map_or(0, |cell| cell.loads.len());
        let _ = writeln!(text, "  {}: {}", study.id, study.name);
        let (part, material) = if study.is_assembly() {
            (format!("{} (listed below)", study.parts().len()), material)
        } else {
            (part, material)
        };
        let _ = writeln!(
            text,
            "     Type: {}. {}: {part}. Material: {material}.",
            dimension_name(&study.dimension),
            if study.parts().len() > 1 {
                "Parts"
            } else {
                "Part"
            }
        );
        text.push_str(&simplesim_mcp::assembly_report::info_lines(project, study));
        let _ = writeln!(
            text,
            "     Fixtures: {fixtures}. Loads: {loads}. Status: {}.",
            status_name(study.status)
        );
        if let Some(a) = project
            .mesh_cell(study.mesh_cell)
            .and_then(|c| c.settings.adaptive)
        {
            let _ = writeln!(
                text,
                "     Adaptive meshing: target error {} %, at most {} passes and {} nodes.",
                a.target_percent, a.max_passes, a.max_nodes
            );
        }
        text.push_str(&cells::info_lines(project, study.id));
    }
    let fine = simplesim_mcp::fine_report::list_lines(project, None, &|_| None);
    if !fine.is_empty() {
        let _ = writeln!(text, "Fine models:");
        for line in fine {
            let _ = writeln!(text, "  {line}");
        }
    }
    text.push_str(&simplesim_mcp::thin_report::info_lines(project));
    text.push_str(&format7_lines(project));

    let problems = project.validate();
    if problems.is_empty() {
        let _ = writeln!(text, "Problems: none");
    } else {
        let _ = writeln!(text, "Problems:");
        for problem in &problems {
            let _ = writeln!(text, "  - {}", problem.message);
        }
    }
    let warnings = project.warnings();
    if !warnings.is_empty() {
        let _ = writeln!(text, "Needs attention before running:");
        for warning in &warnings {
            let _ = writeln!(text, "  - {}", warning.message);
        }
    }
    text
}

/// The `info` lines for coordinate systems, design studies and the report (file
/// format 7). Nothing when the project has none of them and the report is untouched.
fn format7_lines(project: &Project) -> String {
    use simplesim_core::design::{DesignValue, RowState};
    use std::fmt::Write as _;
    let mut text = String::new();
    if !project.coordinate_systems.is_empty() {
        let _ = writeln!(text, "Coordinate systems:");
        for c in &project.coordinate_systems {
            let f = &c.frame;
            let v = |v: simplesim_core::Vec3| format!("({}, {}, {})", num(v.x), num(v.y), num(v.z));
            let _ = writeln!(
                text,
                "  {}: {} (origin {} mm, X {}, Y {}, Z {})",
                c.id,
                c.name,
                v(f.origin),
                v(f.x),
                v(f.y),
                v(f.z)
            );
        }
    }
    if !project.design_studies.is_empty() {
        let _ = writeln!(text, "Design studies:");
        for d in &project.design_studies {
            let study = project
                .study(d.study)
                .map_or_else(|| format!("study {}", d.study), |s| format!("'{}'", s.name));
            let done = d.table.iter().filter(|r| r.state == RowState::Done).count();
            let _ = writeln!(
                text,
                "  {}: {} (varies a setting of {study}; {} runs, {done} done{}; values in mm, N, MPa)",
                d.id,
                d.name,
                d.table.len(),
                if simplesim_core::design_table::is_out_of_date(project, d) {
                    "; OUT OF DATE, the study changed after the runs: run again"
                } else {
                    ""
                }
            );
            let study_adapts = project
                .study(d.study)
                .and_then(|s| project.mesh_cell(s.mesh_cell))
                .is_some_and(|c| c.settings.adaptive.is_some());
            if study_adapts {
                let _ = writeln!(
                    text,
                    "     Adaptive meshing in each run: {}.",
                    if d.adaptive_in_each_run { "on" } else { "off" }
                );
            }
            for (i, r) in d.table.iter().enumerate() {
                let value = match r.value {
                    DesignValue::Number { value } => num(value),
                    DesignValue::Material { material } => project
                        .material(material)
                        .map_or_else(|| format!("material {material}"), |m| m.name.clone()),
                };
                let state = match &r.state {
                    RowState::NotRun => "not run".to_string(),
                    RowState::Done => {
                        let o = |v: Option<f64>| v.map_or_else(|| "-".to_string(), num);
                        format!(
                            "max von Mises {} MPa, max displacement {} mm, min factor of safety {}{}{}",
                            o(r.max_von_mises),
                            o(r.max_displacement),
                            o(r.min_factor_of_safety),
                            match r.pass {
                                Some(true) => ", pass",
                                Some(false) => ", fail",
                                None => "",
                            },
                            if r.stress_unreliable {
                                format!(" ({})", simplesim_core::design_table::STRESS_UNRELIABLE)
                            } else {
                                String::new()
                            }
                        )
                    }
                    RowState::Failed { message } => format!("failed: {message}"),
                    RowState::Cancelled => "cancelled".to_string(),
                };
                let note = (r.note.as_ref()).map_or_else(String::new, |n| format!(" (note: {n})"));
                let _ = writeln!(text, "     run {}: {value}: {state}{note}", i + 1);
            }
        }
    }
    let r = &project.report;
    if *r != simplesim_core::ReportSettings::default() {
        let _ = writeln!(
            text,
            "Report: title '{}', author '{}', company '{}', {} plots",
            r.title,
            r.author,
            r.company,
            r.plots.len()
        );
    }
    text
}

/// A number with up to 6 decimals and no trailing zeros.
fn num(v: f64) -> String {
    let s = format!("{v:.6}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" || s.is_empty() {
        "0".into()
    } else {
        s.into()
    }
}

fn units_name(units: DisplayUnits) -> &'static str {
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

fn cmd_run(args: &[String], out: &mut impl Write) -> Result<(), CliError> {
    let (positional, out_path) = split_args(args, Some("--out"))?;
    let [input, script] = positional.as_slice() else {
        return Err(CliError::Usage(
            "run needs a project file and a script, e.g. simplesim-cli run my-part.ssim steps.json"
                .into(),
        ));
    };
    let input = Path::new(input);
    let script_path = Path::new(script);
    let steps = read_script(script_path)?;
    let script_dir = script_path.parent().unwrap_or_else(|| Path::new(""));

    let mut session = Session::new(file::open(input).map_err(file_error)?);
    for (index, step) in steps.into_iter().enumerate() {
        let number = index + 1;
        let (description, created) =
            apply_step(&mut session, step, script_dir).map_err(|message| {
                CliError::Failed(format!(
                    "error in step {number}: {message} Nothing was saved."
                ))
            })?;
        let ids = if created.is_empty() {
            String::new()
        } else {
            let list: Vec<String> = created.iter().map(u64::to_string).collect();
            format!(" (new ids: {})", list.join(", "))
        };
        writeln!(out, "ok: {description}{ids}").map_err(output_error)?;
        for problem in simplesim_mcp::assembly_tools::refresh_joints(&mut session) {
            writeln!(out, "  Note: {problem}").map_err(output_error)?;
        }
    }

    let target = out_path.map_or_else(|| input.to_path_buf(), PathBuf::from);
    file::save(session.project(), &target).map_err(file_error)?;
    writeln!(out, "Saved {}", target.display()).map_err(output_error)
}

/// Reads the script and checks every step before anything is run.
fn read_script(path: &Path) -> Result<Vec<Step>, CliError> {
    let text = std::fs::read_to_string(path).map_err(|error| {
        CliError::Failed(format!(
            "Could not read the script '{}': {error}",
            path.display()
        ))
    })?;
    let values: Vec<Value> = serde_json::from_str(&text).map_err(|error| {
        CliError::Failed(format!(
            "The script '{}' must be a JSON list of steps: {error}",
            path.display()
        ))
    })?;
    values
        .into_iter()
        .enumerate()
        .map(|(index, value)| {
            let number = index + 1;
            let step = parse_step(value).map_err(|reason| {
                CliError::Failed(format!("Step {number} is not a known command: {reason}"))
            })?;
            if let Step::Core(command) = &step
                && let Some(why) = command.refused_from_json()
            {
                return Err(CliError::Failed(format!(
                    "Step {number} cannot be used. {why} The step import_step reads a part's file."
                )));
            }
            Ok(step)
        })
        .collect()
}

fn parse_step(value: Value) -> Result<Step, String> {
    let step_name = value.get("step").and_then(Value::as_str).unwrap_or("");
    if matches!(
        step_name,
        "link_cell" | "copy_cell" | "unlink_cell" | "duplicate_study"
    ) {
        return serde_json::from_value::<cells::CellStep>(value)
            .map(Step::Cell)
            .map_err(|e| e.to_string());
    }
    if simplesim_mcp::assembly_tools::is_tool(step_name)
        || simplesim_mcp::thin_tools::is_tool(step_name)
    {
        return Ok(Step::Tool {
            name: step_name.to_string(),
            args: value,
        });
    }
    // Some commands have a field called "step" (a CAD file).
    if value.get("command").is_none() && value.get("step").is_some() {
        let step = serde_json::from_value::<CliStep>(value).map_err(|e| e.to_string())?;
        Ok(match step {
            CliStep::ImportStep { name, path } => Step::Import { name, path },
            CliStep::NewStudy2d(step) => Step::NewStudy2d(Box::new(step)),
            CliStep::AddLibraryMaterial { name } => Step::LibraryMaterial { name },
            CliStep::AddPartEdgeFixture(step) => Step::PartEdgeFixture(Box::new(step)),
            split @ (CliStep::AddSplitLine { .. }
            | CliStep::UpdateSplitLine { .. }
            | CliStep::AddSplitPoint { .. }
            | CliStep::UpdateSplitPoint { .. }
            | CliStep::DeleteSplit { .. }) => Step::Split(Box::new(split)),
            CliStep::Undo => Step::Undo,
            CliStep::Redo => Step::Redo,
        })
    } else {
        let command = serde_json::from_value::<Command>(value).map_err(|e| e.to_string())?;
        simplesim_mcp::splits::refuse_written_pieces(
            &command,
            "the steps add_split_line, add_split_point, delete_split",
        )?;
        Ok(Step::Core(Box::new(command)))
    }
}

/// The `add_part_edge_fixture` step: a fixed or prescribed-movement support along one CAD
/// edge of a 3D part. The edge is the curved edge lying on a plane that is farthest from
/// (or nearest to) a point, so a script needs no edge numbers:
///
/// ```json
/// { "step": "add_part_edge_fixture", "study": 3, "name": "No Z movement on the line EE'",
///   "part": 1,
///   "curved_on_plane": { "normal": {"x":0,"y":0,"z":1}, "offset": 0,
///                        "centre": {"x":0,"y":0,"z":0}, "farthest": true },
///   "kind": { "type": "displacement", "x": null, "y": null, "z": 0 } }
/// ```
#[derive(Debug, Deserialize)]
struct PartEdgeFixtureStep {
    study: u64,
    name: String,
    part: u64,
    curved_on_plane: CurvedOnPlane,
    kind: simplesim_core::FixtureKind,
}

/// How a script picks a curved edge on a plane.
#[derive(Debug, Deserialize)]
struct CurvedOnPlane {
    /// Unit normal of the plane.
    normal: simplesim_core::Vec3,
    /// Offset of the plane along the normal (mm).
    offset: f64,
    /// Reference point (mm).
    centre: simplesim_core::Vec3,
    /// The farthest such edge from `centre` (true) or the nearest (false).
    farthest: bool,
}

/// Edges lie on the plane when start, end and midpoint are within this distance (mm).
const EDGE_PLANE_TOLERANCE: f64 = 1e-3;

fn apply_part_edge_fixture(
    session: &mut Session,
    step: PartEdgeFixtureStep,
) -> Result<(String, Vec<u64>), String> {
    let part_id = simplesim_core::PartId(step.part);
    let part = session
        .project()
        .part(part_id)
        .ok_or_else(|| format!("There is no part with id {}.", step.part))?;
    let n = step.curved_on_plane.normal;
    let c = step.curved_on_plane.centre;
    let offset_of = |p: &simplesim_core::Vec3| p.x * n.x + p.y * n.y + p.z * n.z;
    let distance = |p: &simplesim_core::Vec3| {
        ((p.x - c.x).powi(2) + (p.y - c.y).powi(2) + (p.z - c.z).powi(2)).sqrt()
    };
    let mut best: Option<(simplesim_core::PartEdgeId, f64)> = None;
    for edge in part.edges.iter().filter(|e| {
        e.kind != simplesim_core::EdgeKind::Line
            && [&e.start, &e.end, &e.midpoint]
                .iter()
                .all(|p| (offset_of(p) - step.curved_on_plane.offset).abs() <= EDGE_PLANE_TOLERANCE)
    }) {
        let d = distance(&edge.midpoint);
        let better = best.is_none_or(|(_, b)| {
            if step.curved_on_plane.farthest {
                d > b
            } else {
                d < b
            }
        });
        if better {
            best = Some((edge.id, d));
        }
    }
    let (edge, _) = best.ok_or_else(|| {
        format!(
            "No curved edge of part {} lies on that plane. Import the file again, or check the plane.",
            step.part
        )
    })?;
    let outcome = session
        .apply(Command::AddFixture {
            study: simplesim_core::StudyId(step.study),
            name: step.name,
            target: simplesim_core::Target::PartEdges {
                part: part_id,
                edges: vec![edge],
            },
            kind: step.kind,
        })
        .map_err(|e| e.to_string())?;
    Ok((outcome.description, outcome.created))
}

/// Works out a split step's pieces and applies it. The description names every load or
/// fixture that will need faces or edges picked again.
fn apply_split(session: &mut Session, step: CliStep) -> Result<(String, Vec<u64>), String> {
    use simplesim_mcp::splits;
    let project = session.project();
    let command = match step {
        CliStep::AddSplitLine { part, name, kind } => {
            splits::add_line_command(project, part, name.as_deref(), kind)
        }
        CliStep::UpdateSplitLine { id, kind } => splits::update_line_command(project, id, kind),
        CliStep::AddSplitPoint {
            section,
            name,
            place,
        } => splits::add_point_command(project, section, name.as_deref(), place),
        CliStep::UpdateSplitPoint { id, place } => splits::update_point_command(project, id, place),
        CliStep::DeleteSplit { id } => splits::delete_command(project, id),
        _ => Err("This step is not a split.".into()),
    }?;
    let lost = splits::needs_picking(project, &command);
    let outcome = session.apply(command).map_err(|e| e.to_string())?;
    let lost: String = lost.iter().map(|l| format!("\n  Note: {l}")).collect();
    Ok((format!("{}{lost}", outcome.description), outcome.created))
}

/// Runs one step. Returns its description and the ids it created, or the reason it failed.
fn apply_step(
    session: &mut Session,
    step: Step,
    script_dir: &Path,
) -> Result<(String, Vec<u64>), String> {
    match step {
        Step::Core(command) => {
            let outcome = session.apply(*command).map_err(|e| e.to_string())?;
            let notes: String = (outcome.notes.iter())
                .map(|n| format!("\n  Note: {n}"))
                .collect();
            Ok((format!("{}{notes}", outcome.description), outcome.created))
        }
        Step::Import { name, path } => {
            let file_path = script_dir.join(&path);
            let bytes = std::fs::read(&file_path).map_err(|error| {
                format!(
                    "Could not read the STEP file '{}': {error}",
                    file_path.display()
                )
            })?;
            let file_name = Path::new(&path)
                .file_name()
                .map_or_else(|| path.clone(), |n| n.to_string_lossy().into_owned());
            let (faces, edges) = read_faces(&file_name, &bytes)?;
            let command = Command::AddPart {
                name,
                step: StepFile::new(file_name, bytes),
                faces,
                edges,
            };
            let outcome = session.apply(command).map_err(|e| e.to_string())?;
            Ok((outcome.description, outcome.created))
        }
        Step::LibraryMaterial { name } => {
            let material = simplesim_core::materials::builtin_materials()
                .into_iter()
                .map(|(_, material)| material)
                .find(|material| material.name == name)
                .ok_or_else(|| format!("The material library has no material called '{name}'."))?;
            let outcome = session
                .apply(Command::AddMaterial { material })
                .map_err(|e| e.to_string())?;
            Ok((outcome.description, outcome.created))
        }
        Step::PartEdgeFixture(step) => apply_part_edge_fixture(session, *step),
        Step::NewStudy2d(step) => {
            let (description, created, notes) = two_d::apply_new_study_2d(session, *step)?;
            let notes: String = notes.iter().map(|n| format!("\n  Note: {n}")).collect();
            Ok((format!("{description}{notes}"), created))
        }
        Step::Cell(step) => cells::apply(session, step),
        Step::Tool { name, args } => {
            let run = if simplesim_mcp::thin_tools::is_tool(&name) {
                simplesim_mcp::thin_tools::run
            } else {
                simplesim_mcp::assembly_tools::run
            };
            let (text, data) = run(session, &name, &args, script_dir)?;
            let created = (data["created"].as_array().into_iter().flatten())
                .filter_map(Value::as_u64)
                .collect();
            let text = text.strip_prefix("Done: ").unwrap_or(&text);
            Ok((text.trim_end_matches('.').to_string(), created))
        }
        Step::Split(step) => apply_split(session, *step),
        Step::Undo => session
            .undo()
            .map(|description| (format!("Undo: {description}"), Vec::new()))
            .ok_or_else(|| "There is nothing to undo.".to_string()),
        Step::Redo => session
            .redo()
            .map(|description| (format!("Redo: {description}"), Vec::new()))
            .ok_or_else(|| "There is nothing to redo.".to_string()),
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use simplesim_core::StudyId;
    use simplesim_core::run::{FeMesh, SolveChecks};
    use std::sync::Arc;

    /// One Tet4 with two loaded nodes: node 0 has σx = 80, σy = −40, τxy = 25
    /// (P1 = 85, P3 = −45, Tresca 130), the rest are unstressed.
    fn results(yield_strength: Option<f64>, compressive: Option<f64>) -> RunResults {
        let s = [80.0, -40.0, 0.0, 25.0, 0.0, 0.0];
        RunResults {
            error_estimate: None,
            adaptive: None,
            assembly: None,
            thin: None,
            strain: Vec::new(),
            reactions: Vec::new(),
            study: StudyId(1),
            dimension: Dimension::Solid3d,
            inputs_hash: String::new(),
            mesh: Arc::new(FeMesh {
                nodes: vec![
                    [0.0, 0.0, 0.0],
                    [1.0, 0.0, 0.0],
                    [0.0, 1.0, 0.0],
                    [0.0, 0.0, 1.0],
                ],
                tets: vec![[0, 1, 2, 3]],
                ..Default::default()
            }),
            displacement: vec![[0.0; 3]; 4],
            stress: vec![s, [0.0; 6], [0.0; 6], [0.0; 6]],
            von_mises: vec![simplesim_core::run::von_mises(&s), 0.0, 0.0, 0.0],
            yield_strength,
            ultimate_strength: Some(200.0),
            compressive_strength: compressive,
            reaction_total: [0.0; 3],
            applied_total: [0.0; 3],
            checks: SolveChecks::default(),
            mesh_seconds: 0.0,
            solve_seconds: 0.0,
        }
    }

    /// A run with soft springs or inertia relief always prints its check line (#157),
    /// not only when it warns.
    #[test]
    fn results_text_always_prints_the_free_parts_line() {
        let mut r = results(Some(260.0), None);
        r.checks.free_parts = Some(simplesim_core::run::FreePartsUsed::SoftSprings {
            spring_share: 1e-8,
            rigid_motion: 1e-9,
            elastic_motion: 0.02,
        });
        let text = results_text("Study 1", &r, FosCriterion::VonMises);
        assert!(
            text.contains(
                "\u{2713} Soft springs on \u{2014} results assume the part is held only by weak springs."
            ),
            "{text}"
        );
        r.checks.free_parts = None;
        assert!(!results_text("Study 1", &r, FosCriterion::VonMises).contains("Soft springs"));
    }

    #[test]
    fn results_text_prints_principal_tresca_and_the_chosen_criterion() {
        let r = results(Some(260.0), Some(800.0));
        let text = results_text("S", &r, FosCriterion::Tresca);
        assert!(
            text.contains("Largest principal stress P1: 85.000000 MPa"),
            "{text}"
        );
        assert!(
            text.contains("Smallest principal stress P3: -45.000000 MPa"),
            "{text}"
        );
        assert!(
            text.contains("Maximum Tresca stress (P1 \u{2212} P3): 130.000000 MPa"),
            "{text}"
        );
        assert!(
            text.contains("Minimum factor of safety (Max shear stress (Tresca)): 2.000"),
            "{text}"
        );
        // 1/n = 85/200 + 45/800 = 0.48125 → 2.078.
        let text = results_text("S", &r, FosCriterion::MohrCoulomb);
        assert!(
            text.contains("Minimum factor of safety (Mohr-Coulomb (brittle)): 2.078"),
            "{text}"
        );
    }

    #[test]
    fn results_text_says_which_strength_is_missing() {
        let r = results(None, None);
        let text = results_text("S", &r, FosCriterion::VonMises);
        assert!(
            text.contains("Factor of safety: not available. The factor of safety by \"Max von Mises stress\" needs a yield strength"),
            "{text}"
        );
        let text = results_text("S", &r, FosCriterion::MaxNormal);
        assert!(text.contains("needs a compressive strength"), "{text}");
    }

    #[test]
    fn unknown_criterion_is_a_usage_error() {
        let mut out = Vec::new();
        let mut err = Vec::new();
        let args: Vec<String> = ["solve", "x.ssim", "--criterion", "rankine"]
            .map(String::from)
            .to_vec();
        assert_eq!(run(&args, &mut out, &mut err), 2);
        let err = String::from_utf8(err).unwrap();
        assert!(
            err.contains("Unknown criterion 'rankine'. Choose one of: von-mises, tresca, mohr-coulomb, max-normal."),
            "{err}"
        );
    }
}

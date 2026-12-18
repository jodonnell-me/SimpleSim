//! Headless SimpleSim command line: create, inspect and change `.ssim` projects.
//!
//! All the logic is here so it can be tested; `main.rs` only calls [`run`]. Every change
//! goes through [`simplesim_core::Session::apply`], so the command line has no features
//! the GUI lacks (CLAUDE.md rule 3). No arguments are parsed by a library.

use serde::Deserialize;
use serde_json::Value;
use simplesim_core::file::{self, FileError};
use simplesim_core::model::{Dimension, Project, StepFile, StudyStatus};
use simplesim_core::{Command, DisplayUnits, Session};
use std::io::Write;
use std::path::{Path, PathBuf};

/// The version of this command line, from Cargo.
const VERSION: &str = env!("CARGO_PKG_VERSION");

/// The usage text, shown by `help`, with no arguments, and after a usage error.
pub const USAGE: &str = "\
Usage:
  simplesim-cli new <file.ssim> [--name <project name>]
  simplesim-cli info <file.ssim>
  simplesim-cli run <file.ssim> <script.json> [--out <other.ssim>]
  simplesim-cli import <part.step|part.iges> <file.ssim>
  simplesim-cli reimport <file.ssim> [--part <part name or id>] <new.step|new.iges>
  simplesim-cli solve <file.ssim> [--study <study name>]
  simplesim-cli measure <file.ssim> [list] [face:N|edge:N|corner:N ...] [--study <study name>]
  simplesim-cli gmsh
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
    /// Undoes the last change.
    Undo,
    /// Redoes the last undone change.
    Redo,
}

/// The steps that only the command line understands (they have a `"step"` key).
#[derive(Deserialize)]
#[serde(tag = "step", rename_all = "snake_case")]
enum CliStep {
    ImportStep { name: String, path: String },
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
        "import" => cmd_import(rest, out),
        "reimport" => cmd_reimport(rest, out),
        "gmsh" => cmd_gmsh(out),
        "solve" => cmd_solve(rest, out),
        "measure" => cmd_measure(rest, out),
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
    let mut positional = Vec::new();
    let mut value = None;
    let mut rest = args.iter();
    while let Some(arg) = rest.next() {
        match flag {
            Some(name) if arg.as_str() == name => {
                let Some(next) = rest.next() else {
                    return Err(CliError::Usage(format!("{name} needs a value.")));
                };
                value = Some(next.clone());
            }
            _ if arg.starts_with("--") => {
                return Err(CliError::Usage(format!("Unknown option '{arg}'.")));
            }
            _ => positional.push(arg.clone()),
        }
    }
    Ok((positional, value))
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
    let (positional, _) = split_args(args, None)?;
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
    let imported = read_faces(&file_name, &bytes).map_err(CliError::Failed)?;
    let faces = imported.len();
    let mut session = Session::new(Project::new(name.clone()));
    let failed = |e: simplesim_core::CommandError| CliError::Failed(e.to_string());
    let part = session
        .apply(Command::AddPart {
            name: name.clone(),
            step: StepFile::new(file_name, bytes),
            faces: imported,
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

/// `reimport <file.ssim> [--part <name or id>] <new.step>`: replaces a part's CAD file
/// with a newer version (`ReplacePartGeometry`), prints the re-import report (which
/// faces were found, what lost faces) and saves the project. `--part` may be left out
/// when the project has one part. Sections keep their 2D shape (their edges are not
/// recomputed here); the report says so.
fn cmd_reimport(args: &[String], out: &mut impl Write) -> Result<(), CliError> {
    let (positional, part_arg) = split_args(args, Some("--part"))?;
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
    let bytes = std::fs::read(part_path)
        .map_err(|e| CliError::Failed(format!("Could not read {}: {e}", part_path.display())))?;
    let file_name = part_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("part.step")
        .to_string();
    let faces = read_faces(&file_name, &bytes).map_err(CliError::Failed)?;
    let report = simplesim_core::reimport::plan(&project, part_id, &faces, &[])
        .ok_or_else(|| CliError::Failed("The part was not found.".into()))?;
    writeln!(
        out,
        "Re-importing part '{}' from {}:",
        report.part_name,
        part_path.display()
    )
    .map_err(output_error)?;
    for line in report.lines() {
        writeln!(out, "  {line}").map_err(output_error)?;
    }
    let mut session = Session::new(project);
    session
        .apply(Command::ReplacePartGeometry {
            part: part_id,
            step: StepFile::new(file_name, bytes),
            faces,
            sections: Vec::new(),
        })
        .map_err(|e| CliError::Failed(e.to_string()))?;
    file::save(session.project(), project_path).map_err(file_error)?;
    writeln!(out, "Saved {}", project_path.display()).map_err(output_error)
}

/// Reads a STEP or IGES file through Gmsh and returns its faces. Used by both `import` and
/// a script's `import_step`, so both give the same faces. A failure is plain English.
fn read_faces(file_name: &str, bytes: &[u8]) -> Result<Vec<simplesim_core::Face>, String> {
    simplesim_mesh::import_cad(file_name, bytes)
        .map(|imported| imported.faces)
        .map_err(|e| e.to_string())
}

/// `solve <file.ssim> [--study <name>]`: meshes and solves a study (the first one if no
/// name is given) exactly as the app's Run button does, and prints the main results.
/// Results are not saved in the file.
fn cmd_solve(args: &[String], out: &mut impl Write) -> Result<(), CliError> {
    let (positional, study_name) = split_args(args, Some("--study"))?;
    let [path] = positional.as_slice() else {
        return Err(CliError::Usage(
            "solve needs one project file, e.g. simplesim-cli solve bracket.ssim".into(),
        ));
    };
    let project = file::open(Path::new(path)).map_err(file_error)?;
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
    let control = simplesim_core::run::RunControl::new();
    let results = simplesim_solver::run_study(
        &project,
        study.id,
        |part, settings, ctl| {
            simplesim_mesh::mesh_part(part, settings, ctl).map_err(|e| e.to_string())
        },
        &control,
    )
    .map_err(|e| CliError::Failed(e.to_string()))?;
    let max = |v: &[f64]| v.iter().copied().fold(0.0_f64, f64::max);
    let mesh = &results.mesh;
    let mut text = String::new();
    {
        use std::fmt::Write as _;
        let _ = writeln!(text, "Study: {}", study.name);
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
        let _ = writeln!(
            text,
            "Maximum von Mises stress: {:.6} MPa",
            max(&results.von_mises)
        );
        let _ = writeln!(
            text,
            "Maximum displacement: {:.6e} mm",
            max(&results.displacement_magnitude())
        );
        match results.factor_of_safety() {
            Some(fos) => {
                let min = fos.iter().copied().fold(f64::INFINITY, f64::min);
                if min.is_finite() {
                    let _ = writeln!(text, "Minimum factor of safety: {min:.3}");
                } else {
                    let _ = writeln!(
                        text,
                        "Minimum factor of safety: no limit (there is no stress anywhere)"
                    );
                }
            }
            None => {
                let _ = writeln!(
                    text,
                    "Factor of safety: not available (the material has no yield strength)"
                );
            }
        }
        let [ax, ay, az] = results.applied_total;
        let [rx, ry, rz] = results.reaction_total;
        let _ = writeln!(text, "Applied load total: ({ax:.6}, {ay:.6}, {az:.6}) N");
        let _ = writeln!(text, "Reaction total: ({rx:.6}, {ry:.6}, {rz:.6}) N");
        for line in results.checks.lines() {
            let _ = writeln!(text, "{}", line.text);
        }
    }
    out.write_all(text.as_bytes()).map_err(output_error)
}

/// `measure <file.ssim> [list] [face:N|edge:N|corner:N ...] [--study <name>]`: the Measure
/// tool without the window. Nothing picked: the whole part's volume, mass (from the
/// study's material), surface area and centre of mass. One pick: its area, perimeter,
/// length, radius or position. Two picks: also the shortest distance with its X/Y/Z parts,
/// the angle and the distance between centres. `list` prints every face, edge and corner
/// with its number. Values are in the project's display units; nothing is saved.
fn cmd_measure(args: &[String], out: &mut impl Write) -> Result<(), CliError> {
    use simplesim_mesh::Pick;
    let (positional, study_name) = split_args(args, Some("--study"))?;
    let Some((path, words)) = positional.split_first() else {
        return Err(CliError::Usage(
            "measure needs a project file, e.g. simplesim-cli measure bracket.ssim face:3 face:5"
                .into(),
        ));
    };
    let project = file::open(Path::new(path)).map_err(file_error)?;
    let study = match &study_name {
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
    let part = study
        .and_then(|s| s.part)
        .and_then(|id| project.part(id))
        .or_else(|| project.parts.first())
        .ok_or_else(|| CliError::Failed("This project has no part to measure.".into()))?;
    let density = study
        .and_then(|s| project.material_cell(s.material_cell))
        .and_then(|cell| cell.material)
        .and_then(|id| project.material(id))
        .map(|m| m.density);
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

/// `gmsh`: says whether the Gmsh library was found, where, and its version.
fn cmd_gmsh(out: &mut impl Write) -> Result<(), CliError> {
    let path = simplesim_mesh::library_path().map_err(|e| CliError::Failed(e.to_string()))?;
    let version = simplesim_mesh::version().map_err(|e| CliError::Failed(e.to_string()))?;
    writeln!(out, "Gmsh {version} found at {}", path.display()).map_err(output_error)
}

fn cmd_info(args: &[String], out: &mut impl Write) -> Result<(), CliError> {
    let (positional, _) = split_args(args, None)?;
    let [path] = positional.as_slice() else {
        return Err(CliError::Usage(
            "info needs one file, e.g. simplesim-cli info my-part.ssim".into(),
        ));
    };
    let project = file::open(Path::new(path)).map_err(file_error)?;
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
        let _ = writeln!(
            text,
            "     Type: {}. Part: {part}. Material: {material}.",
            dimension_name(&study.dimension)
        );
        let _ = writeln!(
            text,
            "     Fixtures: {fixtures}. Loads: {loads}. Status: {}.",
            status_name(study.status)
        );
    }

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
            parse_step(value).map_err(|reason| {
                CliError::Failed(format!(
                    "Step {} is not a known command: {reason}",
                    index + 1
                ))
            })
        })
        .collect()
}

fn parse_step(value: Value) -> Result<Step, String> {
    if value.get("step").is_some() {
        let step = serde_json::from_value::<CliStep>(value).map_err(|e| e.to_string())?;
        Ok(match step {
            CliStep::ImportStep { name, path } => Step::Import { name, path },
            CliStep::Undo => Step::Undo,
            CliStep::Redo => Step::Redo,
        })
    } else {
        serde_json::from_value::<Command>(value)
            .map(|c| Step::Core(Box::new(c)))
            .map_err(|e| e.to_string())
    }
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
            Ok((outcome.description, outcome.created))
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
            let faces = read_faces(&file_name, &bytes)?;
            let command = Command::AddPart {
                name,
                step: StepFile::new(file_name, bytes),
                faces,
            };
            let outcome = session.apply(command).map_err(|e| e.to_string())?;
            Ok((outcome.description, outcome.created))
        }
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

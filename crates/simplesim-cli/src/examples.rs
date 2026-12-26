//! `simplesim-cli examples build <out-dir>`: makes the twelve example projects
//! (milestone 8, the bolted bracket of 0.9.4 and the fine model of 0.9.5 and the shell and beam examples of 0.9.6) and their list `examples.json`.
//!
//! Each example is a script in `examples/scripts/<id>.json` (the same steps `run`
//! understands) that imports a STEP file kept in the repository, picks a material from the
//! built-in library and adds the study, mesh settings, fixtures and loads. The project name
//! is the example's title. Running the build twice gives identical files. The pictures are
//! made separately, with `simplesim --screenshot --run`.

use super::{CliError, Step, apply_step, file_error, output_error, read_script, split_flags};
use simplesim_core::examples::{Example, ExampleKind, MANIFEST_FILE};
use simplesim_core::{Command, Project, Session, file};
use std::io::Write;
use std::path::{Path, PathBuf};

/// One example: the manifest row's text and the script that builds it.
struct Recipe {
    id: &'static str,
    title: &'static str,
    summary: &'static str,
    kind: ExampleKind,
}

/// The examples, in the order the Start page shows them.
const RECIPES: [Recipe; 12] = [
    Recipe {
        id: "bracket",
        title: "Bracket",
        summary: "An L-shaped steel bracket, fixed at its base and pushed down on one pad.",
        kind: ExampleKind::Solid3d,
    },
    Recipe {
        id: "plate-with-hole",
        title: "Plate with a hole",
        summary: "A steel plate with a round hole, held at one end and pulled at the other.",
        kind: ExampleKind::Solid3d,
    },
    Recipe {
        id: "shaft-torsion",
        title: "Shaft in torsion",
        summary: "A round steel shaft held at one end and twisted at the other.",
        kind: ExampleKind::Solid3d,
    },
    Recipe {
        id: "pressure-tube",
        title: "Pressure tube",
        summary: "A thick steel tube with pressure inside the bore.",
        kind: ExampleKind::Solid3d,
    },
    Recipe {
        id: "two-study-compare",
        title: "Steel or aluminium",
        summary: "The same bracket in steel and in aluminium, ready for Compare.",
        kind: ExampleKind::Compare,
    },
    Recipe {
        id: "nafems-le10",
        title: "NAFEMS LE10 thick plate",
        summary: "The thick elliptic plate of the NAFEMS test LE10, pressed down by 1 MPa on its top face.",
        kind: ExampleKind::Solid3d,
    },
    Recipe {
        id: "plate-2d",
        title: "Plate with a hole (flat)",
        summary: "The same plate as a flat 2D study (plane stress): fast, with the same stress peak.",
        kind: ExampleKind::PlaneStress,
    },
    Recipe {
        id: "vessel-axisymmetric",
        title: "Pressure vessel (spun)",
        summary: "A round vessel with a domed end, drawn as one wall section spun around its axis.",
        kind: ExampleKind::Axisymmetric,
    },
    Recipe {
        id: "bolted-bracket",
        title: "Bolted bracket",
        summary: "A steel bracket held on an aluminium plate by two M8 bolts, and pulled sideways.",
        kind: ExampleKind::Solid3d,
    },
    Recipe {
        id: "plate-fine-model",
        title: "Look closer at a hole",
        summary: "The plate with a hole, with a fine model: a much finer mesh at one side of the hole.",
        kind: ExampleKind::Solid3d,
    },
    Recipe {
        id: "sheet-bracket",
        title: "Sheet metal bracket",
        summary: "A bent bracket of 2 mm steel, calculated as a shell and pushed sideways at the top.",
        kind: ExampleKind::Solid3d,
    },
    Recipe {
        id: "tube-frame",
        title: "Small tube frame",
        summary: "A stand of square steel tubes, calculated as beams, with a weight on top.",
        kind: ExampleKind::Solid3d,
    },
];

/// The source folder used when `--source` is not given: the repository's own folder.
fn default_source() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("examples")
}

/// `examples build <out-dir> [--source <folder>]`.
pub(super) fn cmd_examples(args: &[String], out: &mut impl Write) -> Result<(), CliError> {
    let Some((sub, rest)) = args.split_first() else {
        return Err(CliError::Usage(
            "examples needs a subcommand, e.g. simplesim-cli examples build examples".into(),
        ));
    };
    if sub != "build" {
        return Err(CliError::Usage(format!(
            "Unknown examples command '{sub}'. Use: examples build <out-dir>."
        )));
    }
    let (positional, values) = split_flags(rest, &["--source"])?;
    let [out_dir] = positional.as_slice() else {
        return Err(CliError::Usage(
            "examples build needs one output folder, e.g. simplesim-cli examples build examples"
                .into(),
        ));
    };
    let source = values
        .into_iter()
        .next()
        .flatten()
        .map_or_else(default_source, PathBuf::from);
    build_all(&source, Path::new(out_dir), out)
}

/// Builds every example into `out_dir` and writes the list.
fn build_all(source: &Path, out_dir: &Path, out: &mut impl Write) -> Result<(), CliError> {
    std::fs::create_dir_all(out_dir).map_err(|error| {
        CliError::Failed(format!(
            "Could not make the folder '{}': {error}",
            out_dir.display()
        ))
    })?;
    let mut rows = Vec::new();
    for recipe in &RECIPES {
        let project = build_one(source, recipe)?;
        let row = Example {
            id: recipe.id.to_string(),
            title: recipe.title.to_string(),
            summary: recipe.summary.to_string(),
            file: format!("{}.ssim", recipe.id),
            picture: format!("{}.png", recipe.id),
            kind: recipe.kind,
        };
        let target = out_dir.join(&row.file);
        file::save(&project, &target).map_err(file_error)?;
        writeln!(out, "Built {}", target.display()).map_err(output_error)?;
        rows.push(row);
    }
    let mut text = serde_json::to_string_pretty(&rows)
        .map_err(|error| CliError::Failed(format!("Could not write the list: {error}")))?;
    text.push('\n');
    let list = out_dir.join(MANIFEST_FILE);
    std::fs::write(&list, text).map_err(|error| {
        CliError::Failed(format!("Could not write '{}': {error}", list.display()))
    })?;
    writeln!(out, "Wrote {}", list.display()).map_err(output_error)
}

/// Runs one example's script on a new project named after the example.
fn build_one(source: &Path, recipe: &Recipe) -> Result<Project, CliError> {
    let scripts = source.join("scripts");
    let script = scripts.join(format!("{}.json", recipe.id));
    let steps = read_script(&script)?;
    let mut session = Session::new(Project::new(recipe.title.to_string()));
    let named = Step::Core(Box::new(Command::SetProjectName {
        name: recipe.title.to_string(),
    }));
    for (index, step) in std::iter::once(named).chain(steps).enumerate() {
        apply_step(&mut session, step, &scripts).map_err(|message| {
            CliError::Failed(format!(
                "error in step {index} of the example '{}': {message}",
                recipe.id
            ))
        })?;
        // Joints of touching parts are found, as in the app.
        let problems = simplesim_mcp::assembly_tools::refresh_joints(&mut session);
        if let Some(problem) = problems.first() {
            return Err(CliError::Failed(format!(
                "error in step {index} of the example '{}': {problem}",
                recipe.id
            )));
        }
    }
    Ok(session.project().clone())
}

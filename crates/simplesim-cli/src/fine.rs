//! `simplesim-cli fine`: list, add, change, rename, delete and run fine models (a small area of
//! a part with its own fine mesh; docs/UI.md, 0.9.5). Lengths are typed and printed in the
//! project's display units. Every change is a core command.

use std::io::Write;
use std::path::Path;

use serde_json::Value;
use simplesim_core::model::{ElementOrder, MeshSize, Study};
use simplesim_core::run::RunControl;
use simplesim_core::{Command, FineModelId, Project, Quantity, Session, StudyId, Vec3, file};
use simplesim_mcp::fine_report;
use simplesim_mcp::fine_tools::{self, AreaSpec, Settings};

use crate::{
    CliError, file_error, open_for_run, output_error, parse_criterion, solve_study, split_flags,
};

/// The options that describe a box and its settings.
const FLAGS: [&str; 10] = [
    "--study",
    "--name",
    "--centre",
    "--size",
    "--corners",
    "--faces",
    "--hot-spot",
    "--quality",
    "--mesh-size",
    "--limit",
];

fn usage(why: &str) -> CliError {
    CliError::Usage(why.to_string())
}

/// The `fine` command.
pub(crate) fn cmd_fine(args: &[String], out: &mut impl Write) -> Result<(), CliError> {
    let Some((action, rest)) = args.split_first() else {
        return Err(usage(
            "fine needs list, add, change, rename, delete or run.",
        ));
    };
    match action.as_str() {
        "list" => list(rest, out),
        "add" => add(rest, out),
        "change" => change(rest, out),
        "rename" => rename(rest, out),
        "delete" => delete(rest, out),
        "run" => run(rest, out),
        other => Err(CliError::Usage(format!(
            "Unknown fine command '{other}'. Use list, add, change, rename, delete or run."
        ))),
    }
}

fn open(path: &str) -> Result<Project, CliError> {
    file::open(Path::new(path)).map_err(file_error)
}

fn study_named<'a>(project: &'a Project, name: Option<&str>) -> Result<&'a Study, CliError> {
    match name {
        Some(name) => project
            .studies
            .iter()
            .find(|s| s.name == name)
            .ok_or_else(|| CliError::Failed(format!("This project has no study called '{name}'."))),
        None => project
            .studies
            .first()
            .ok_or_else(|| CliError::Failed("This project has no study.".into())),
    }
}

fn model_named(
    project: &Project,
    word: &str,
    study: Option<&str>,
) -> Result<FineModelId, CliError> {
    let study = study
        .map(|n| study_named(project, Some(n)).map(|s| s.id))
        .transpose()?;
    fine_tools::find_fine_model(project, &Value::String(word.to_string()), study)
        .map_err(CliError::Failed)
}

/// Applies `command` to the project file and returns the project as saved.
fn save(
    path: &str,
    project: Project,
    command: Command,
) -> Result<(Project, String, Vec<u64>), CliError> {
    let mut session = Session::new(project);
    let done = session
        .apply(command)
        .map_err(|e| CliError::Failed(e.to_string()))?;
    file::save(session.project(), Path::new(path)).map_err(file_error)?;
    Ok((session.project().clone(), done.description, done.created))
}

fn number(word: &str, flag: &str) -> Result<f64, CliError> {
    word.trim()
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite())
        .ok_or_else(|| CliError::Usage(format!("{flag} needs a number, not '{word}'.")))
}

/// `X,Y,Z` in the project's display units, as mm.
fn point(project: &Project, word: &str, flag: &str) -> Result<Vec3, CliError> {
    let parts: Vec<&str> = word.split(',').collect();
    let [x, y, z] = parts.as_slice() else {
        return Err(CliError::Usage(format!(
            "{flag} needs X,Y,Z in the project's units, not '{word}'."
        )));
    };
    let u = project.display_units;
    let mm = |w: &str| number(w, flag).map(|v| u.from_display(Quantity::Length, v));
    Ok(Vec3::new(mm(x)?, mm(y)?, mm(z)?))
}

/// The box and settings from the values of [`FLAGS`].
fn read_flags(
    project: &Project,
    values: &[Option<String>],
) -> Result<(AreaSpec, Settings), CliError> {
    let [
        _,
        name,
        centre,
        size,
        corners,
        faces,
        hot_spot,
        quality,
        mesh_size,
        limit,
    ] = values
    else {
        return Err(usage("Wrong options."));
    };
    let corners = corners
        .as_deref()
        .map(|w| {
            let (a, b) = w
                .split_once(':')
                .ok_or_else(|| usage("--corners needs X,Y,Z:X,Y,Z."))?;
            Ok::<_, CliError>((
                point(project, a, "--corners")?,
                point(project, b, "--corners")?,
            ))
        })
        .transpose()?;
    let faces = faces
        .as_deref()
        .map(|w| {
            w.split(',')
                .map(|n| n.trim().parse::<u32>())
                .collect::<Result<Vec<_>, _>>()
                .map_err(|_| usage("--faces needs face numbers, e.g. 3,4."))
        })
        .transpose()?;
    let hot_spot = hot_spot
        .as_deref()
        .map(|w| {
            w.parse::<usize>()
                .ok()
                .filter(|n| *n >= 1)
                .ok_or_else(|| usage("--hot-spot needs a number, 1 for the highest."))
        })
        .transpose()?;
    let spec = AreaSpec {
        centre: centre
            .as_deref()
            .map(|w| point(project, w, "--centre"))
            .transpose()?,
        size: size
            .as_deref()
            .map(|w| point(project, w, "--size"))
            .transpose()?,
        corners,
        faces,
        hot_spot,
    };
    let quality = match quality.as_deref() {
        None => None,
        Some("draft") => Some(ElementOrder::Linear),
        Some("high") => Some(ElementOrder::Quadratic),
        Some(_) => return Err(usage("--quality is draft or high.")),
    };
    let element_size = match mesh_size.as_deref() {
        None => None,
        Some("auto") => Some(MeshSize::Auto),
        Some(w) => Some(MeshSize::Value {
            size: project
                .display_units
                .from_display(Quantity::Length, number(w, "--mesh-size")?),
        }),
    };
    let cut_limit = limit
        .as_deref()
        .map(|w| number(w, "--limit").map(|v| v / 100.0))
        .transpose()?;
    let settings = Settings {
        name: name.clone(),
        quality,
        element_size,
        cut_limit,
    };
    Ok((spec, settings))
}

/// The box `spec` asks for. A hot spot needs the study's results, so it is run first.
fn area(
    path: &str,
    project: &Project,
    study: StudyId,
    spec: &AreaSpec,
    current: Option<simplesim_core::FineBox>,
    out: &mut impl Write,
) -> Result<Option<simplesim_core::FineBox>, CliError> {
    let results = match spec.hot_spot {
        None => None,
        Some(_) => {
            let project = open_for_run(path)?;
            let s = project
                .study(study)
                .ok_or_else(|| CliError::Failed("The study is gone.".into()))?;
            writeln!(out, "Ran study '{}' to find the hot spot.", s.name).map_err(output_error)?;
            Some(solve_study(&project, s)?)
        }
    };
    let found = fine_tools::area_from(project, study, spec, current, results.as_ref(), true)
        .map_err(CliError::Failed)?;
    let Some((area, notes)) = found else {
        return Ok(None);
    };
    for note in notes {
        writeln!(out, "Note: {note}").map_err(output_error)?;
    }
    Ok(Some(area))
}

fn line(project: &Project, id: FineModelId) -> String {
    project.fine_model(id).map_or_else(String::new, |(s, f)| {
        fine_report::model_line(project.display_units, s, f, None)
    })
}

fn list(args: &[String], out: &mut impl Write) -> Result<(), CliError> {
    let (positional, values) = split_flags(args, &["--study"])?;
    let [path] = positional.as_slice() else {
        return Err(usage("fine list needs one project file."));
    };
    let project = open(path)?;
    let study = values[0]
        .as_deref()
        .map(|n| study_named(&project, Some(n)).map(|s| s.id))
        .transpose()?;
    let lines = fine_report::list_lines(&project, study, &|_| None);
    if lines.is_empty() {
        return writeln!(out, "There are no fine models.").map_err(output_error);
    }
    for l in lines {
        writeln!(out, "{l}").map_err(output_error)?;
    }
    Ok(())
}

fn add(args: &[String], out: &mut impl Write) -> Result<(), CliError> {
    let (positional, values) = split_flags(args, &FLAGS)?;
    let [path] = positional.as_slice() else {
        return Err(usage(
            "fine add needs a project file and a box, e.g. simplesim-cli fine add bracket.ssim \
             --centre 0,0,0 --size 20,20,20",
        ));
    };
    let project = open(path)?;
    let study = study_named(&project, values[0].as_deref())?.id;
    let (spec, settings) = read_flags(&project, &values)?;
    if spec.is_empty() {
        return Err(usage(
            "fine add needs a box: --centre and --size, --corners, --faces or --hot-spot.",
        ));
    }
    if let Some(why) = project
        .study(study)
        .and_then(|s| simplesim_core::fine_model::refusal(&project, s))
    {
        return Err(CliError::Failed(why));
    }
    let found = area(path, &project, study, &spec, None, out)?
        .ok_or_else(|| usage("fine add needs a box."))?;
    let command = fine_tools::add_command(study, &settings, found);
    let (project, _, created) = save(path, project, command)?;
    let id = FineModelId(created.first().copied().unwrap_or_default());
    writeln!(out, "Added fine model {}", line(&project, id)).map_err(output_error)
}

fn change(args: &[String], out: &mut impl Write) -> Result<(), CliError> {
    let (positional, values) = split_flags(args, &FLAGS)?;
    let [path, name] = positional.as_slice() else {
        return Err(usage("fine change needs a project file and a fine model."));
    };
    let project = open(path)?;
    let id = model_named(&project, name, values[0].as_deref())?;
    let (spec, settings) = read_flags(&project, &values)?;
    let (study, current) = project
        .fine_model(id)
        .map(|(s, f)| (s.id, f.area))
        .ok_or_else(|| CliError::Failed("The fine model is gone.".into()))?;
    let found = area(path, &project, study, &spec, Some(current), out)?;
    let command =
        fine_tools::update_command(&project, id, &settings, found).map_err(CliError::Failed)?;
    let (project, _, _) = save(path, project, command)?;
    writeln!(out, "Changed fine model {}", line(&project, id)).map_err(output_error)
}

fn rename(args: &[String], out: &mut impl Write) -> Result<(), CliError> {
    let (positional, values) = split_flags(args, &["--study"])?;
    let [path, name, new_name] = positional.as_slice() else {
        return Err(usage(
            "fine rename needs a project file, a fine model and its new name.",
        ));
    };
    let project = open(path)?;
    let id = model_named(&project, name, values[0].as_deref())?;
    let command = Command::Rename {
        id: id.0,
        name: new_name.clone(),
    };
    let (_, description, _) = save(path, project, command)?;
    writeln!(out, "ok: {description}").map_err(output_error)
}

fn delete(args: &[String], out: &mut impl Write) -> Result<(), CliError> {
    let (positional, values) = split_flags(args, &["--study"])?;
    let [path, name] = positional.as_slice() else {
        return Err(usage("fine delete needs a project file and a fine model."));
    };
    let project = open(path)?;
    let id = model_named(&project, name, values[0].as_deref())?;
    let (_, description, _) = save(path, project, Command::Delete { id: id.0 })?;
    writeln!(out, "ok: {description}").map_err(output_error)
}

fn run(args: &[String], out: &mut impl Write) -> Result<(), CliError> {
    let (positional, values) = split_flags(args, &["--study", "--criterion", "--vtu", "--csv"])?;
    let [study, criterion, vtu, csv] = [&values[0], &values[1], &values[2], &values[3]];
    let [path, name] = positional.as_slice() else {
        return Err(usage(
            "fine run needs a project file and a fine model, e.g. simplesim-cli fine run \
             bracket.ssim \"Fine model 1\"",
        ));
    };
    let criterion = parse_criterion(criterion.as_deref())?;
    let project = open_for_run(path)?;
    let id = model_named(&project, name, study.as_deref())?;
    // Nothing is kept in the file, so the full study always runs first.
    let done = fine_tools::run(&project, id, None, None, &RunControl::new());
    if let Some(message) = &done.message {
        writeln!(out, "{message}").map_err(output_error)?;
    }
    let notes = done
        .new_full
        .as_ref()
        .map(|full| fine_report::full_run_notes(&project, full))
        .unwrap_or_default();
    let results = done.result.map_err(|e| CliError::Failed(e.to_string()))?;
    let text = fine_report::report_text(&project, &results, criterion)
        .ok_or_else(|| CliError::Failed("The fine model is gone.".into()))?;
    out.write_all(fine_report::full_run_lines(&notes, &text).as_bytes())
        .map_err(output_error)?;
    out.write_all(text.as_bytes()).map_err(output_error)?;
    let r = &results.results;
    let failed = |e: simplesim_core::export::ExportError| CliError::Failed(e.to_string());
    if let Some(file) = vtu {
        simplesim_core::export::write_vtu(r, criterion, Path::new(file)).map_err(failed)?;
        writeln!(out, "Wrote {file} (VTU of the fine model, for ParaView)")
            .map_err(output_error)?;
    }
    if let Some(file) = csv {
        simplesim_core::export::write_csv(r, project.display_units, criterion, Path::new(file))
            .map_err(failed)?;
        writeln!(
            out,
            "Wrote {file} (CSV of the fine model, one row per node)"
        )
        .map_err(output_error)?;
    }
    if (vtu.is_some() || csv.is_some())
        && let Some(note) = simplesim_core::export::fos_left_out_note(r, criterion)
    {
        writeln!(out, "Note: {note}").map_err(output_error)?;
    }
    Ok(())
}

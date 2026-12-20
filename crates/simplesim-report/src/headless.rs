//! Writing a report from the command line or the AI connection, where there is no window.
//!
//! The pictures need the app's off-screen renderer. When the `simplesim` program is next
//! to the caller (or named in `SIMPLESIM_APP`), the project is saved to a scratch file
//! and `simplesim --report` makes the whole report, pictures included. Without it the
//! report has the same text and tables and no pictures, and the notes say so.

use std::path::{Path, PathBuf};
use std::process::Command;

use simplesim_core::run::{RunControl, RunResults};
use simplesim_core::{Project, StudyId};

use crate::content::{Pictures, ReportInput, build};
use crate::model::Logo;
use crate::pdf::write_pdf;
use crate::text::today;

/// Where the `simplesim` program is: `SIMPLESIM_APP` if set, else next to this program.
pub fn app_exe() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("SIMPLESIM_APP") {
        let path = PathBuf::from(path);
        return path.is_file().then_some(path);
    }
    let me = std::env::current_exe().ok()?;
    let name = if cfg!(windows) {
        "simplesim.exe"
    } else {
        "simplesim"
    };
    let sibling = me.parent()?.join(name);
    (sibling.is_file() && sibling != me).then_some(sibling)
}

/// Meshes and solves `study` of `project` (3D or 2D).
pub fn solve(project: &Project, study: StudyId) -> Result<RunResults, String> {
    let control = RunControl::new();
    let is_2d = project.study(study).is_some_and(|s| s.dimension.is_2d());
    if is_2d {
        simplesim_solver::run_study_2d(
            project,
            study,
            |part, section, settings, ctl| {
                simplesim_mesh::mesh_section(part, section, settings, ctl)
                    .map_err(|e| e.to_string())
            },
            &control,
        )
    } else {
        simplesim_solver::run_study(
            project,
            study,
            |part, settings, ctl| {
                simplesim_mesh::mesh_part(part, settings, ctl).map_err(|e| e.to_string())
            },
            &control,
        )
    }
    .map_err(|e| e.to_string())
}

/// The report without pictures: the same text and tables. Solves the study when `results`
/// is `None`.
pub fn write_text_only(
    project: &Project,
    study: StudyId,
    results: Option<&RunResults>,
    logo: Option<&Path>,
) -> Result<Vec<u8>, String> {
    let solved;
    let results = match results {
        Some(r) => r,
        None => {
            solved = solve(project, study)?;
            &solved
        }
    };
    let logo = logo
        .and_then(|p| std::fs::read(p).ok())
        .and_then(|b| Logo::from_bytes(b).ok());
    let document = build(&ReportInput {
        project,
        study,
        results: Some(results),
        pictures: Pictures::default(),
        logo,
        date: today(),
        criterion: simplesim_core::stress::FosCriterion::default(),
        results_stale: false,
    })?;
    write_pdf(&document)
}

fn scratch_path() -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.subsec_nanos());
    std::env::temp_dir().join(format!(
        "simplesim-report-{}-{nanos}.ssim",
        std::process::id()
    ))
}

/// Writes the report of `study` to `out`, with pictures when the `simplesim` program is
/// found. Returns plain-English notes (for example that there are no pictures).
pub fn write_report(
    project: &Project,
    study: StudyId,
    results: Option<&RunResults>,
    out: &Path,
    logo: Option<&Path>,
) -> Result<Vec<String>, String> {
    let mut notes = Vec::new();
    let study_name = project
        .study(study)
        .map(|s| s.name.clone())
        .ok_or("The project has no such study.")?;
    if let Some(app) = app_exe() {
        let scratch = scratch_path();
        let saved = simplesim_core::file::save(project, &scratch).is_ok();
        if saved {
            let mut command = Command::new(&app);
            command
                .arg("--report")
                .arg(out)
                .arg(&scratch)
                .arg("--study")
                .arg(&study_name);
            if let Some(logo) = logo {
                command.arg("--logo").arg(logo);
            }
            let outcome = command.output();
            let _ = std::fs::remove_file(&scratch);
            match outcome {
                Ok(done) if done.status.success() && out.is_file() => {
                    notes.extend(
                        String::from_utf8_lossy(&done.stderr)
                            .lines()
                            .filter(|l| !l.trim().is_empty())
                            .map(str::to_owned),
                    );
                    return Ok(notes);
                }
                Ok(done) => {
                    let why = String::from_utf8_lossy(&done.stderr).trim().to_owned();
                    notes.push(format!(
                        "The pictures could not be made ({}). The report has no pictures.",
                        if why.is_empty() {
                            "the program stopped"
                        } else {
                            &why
                        }
                    ));
                }
                Err(e) => notes.push(format!(
                    "The pictures could not be made ({e}). The report has no pictures."
                )),
            }
        }
    } else {
        notes.push(
            "The report has no pictures: the SimpleSim program was not found next to this \
             tool (set SIMPLESIM_APP to its path)."
                .into(),
        );
    }
    let pdf = write_text_only(project, study, results, logo)?;
    std::fs::write(out, pdf).map_err(|e| format!("Could not write '{}': {e}", out.display()))?;
    Ok(notes)
}

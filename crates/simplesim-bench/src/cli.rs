//! The `simplesim-bench` command line. All logic is here so it can be tested; `main.rs`
//! only calls [`run`].

use crate::case::Level;
use crate::cases;
use crate::run::{
    OLDEST_SCHEMA_VERSION, Report, RunInfo, SCHEMA_VERSION, SpeedRecord, run_cases, select_cases,
};
use crate::{fieldcraft, scoreboard, speed};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// The usage text.
pub const USAGE: &str = "\
Usage:
  simplesim-bench run --level pr|nightly [--case NAME] [--json results.json]
  simplesim-bench speed [--json speed.json]
  simplesim-bench scoreboard results.json [more.json ...] [--previous last-night.json]
                             [--out SCOREBOARD.md]
  simplesim-bench fieldcraft --cli PATH-TO-fieldcraft-cli [--commit HASH] [--model NAME]
                             [--merge results.json] [--json comparison.json]
  simplesim-bench save --case NAME --out case.ssim [--draft] [--size coarse|medium|fine|auto]
  simplesim-bench stages [--model NAME --index N | --case NAME --size coarse|medium|fine|auto
                         [--draft]] [--repeat N]
  simplesim-bench compare before.json after.json [--max-relative X]
  simplesim-bench list
  simplesim-bench --version | help

Exit code: 0 when every gate passes, 1 when a gate fails or a run cannot finish,
2 for a usage error.";

/// Runs the command line with the arguments after the program name. Returns the exit
/// code. Normal output goes to `out`, errors to `err`.
pub fn run(args: &[String], out: &mut impl Write, err: &mut impl Write) -> i32 {
    let Some((command, rest)) = args.split_first() else {
        let _ = writeln!(out, "{USAGE}");
        return 0;
    };
    match command.as_str() {
        "help" | "--help" | "-h" => {
            let _ = writeln!(out, "{USAGE}");
            0
        }
        "--version" => {
            let _ = writeln!(out, "simplesim-bench {}", crate::VERSION);
            0
        }
        "list" => {
            for c in cases::all() {
                let _ = writeln!(
                    out,
                    "{:<14} {:<8} {}{}",
                    c.name,
                    c.level.name(),
                    c.description,
                    if c.gated { "" } else { " (not gated)" }
                );
            }
            0
        }
        "run" => match cmd_run(rest, out) {
            Ok(code) => code,
            Err(e) => failure(e, err),
        },
        "save" => match cmd_save(rest, out) {
            Ok(code) => code,
            Err(e) => failure(e, err),
        },
        "scoreboard" => match cmd_scoreboard(rest, out, err) {
            Ok(code) => code,
            Err(e) => failure(e, err),
        },
        "speed" => match cmd_speed(rest, out) {
            Ok(code) => code,
            Err(e) => failure(e, err),
        },
        // Used by `speed`: one model at one size, its result as one JSON line.
        "speed-one" => match cmd_speed_one(rest, out) {
            Ok(code) => code,
            Err(e) => failure(e, err),
        },
        "compare" => match cmd_compare(rest, out) {
            Ok(code) => code,
            Err(e) => failure(e, err),
        },
        "stages" => match cmd_stages(rest, out) {
            Ok(code) => code,
            Err(e) => failure(e, err),
        },
        // EXPERIMENT (branch exp/solver-speed).
        "solver-exp" => {
            let (Some(m), Some(i), Some(p)) = (rest.first(), rest.get(1), rest.get(2)) else {
                let _ = writeln!(err, "solver-exp MODEL INDEX OUT");
                return 2;
            };
            match crate::solverexp::run(m, i.parse().unwrap_or(0), p) {
                Ok(t) => {
                    let _ = write!(out, "{t}");
                    0
                }
                Err(e) => {
                    let _ = writeln!(err, "{e}");
                    1
                }
            }
        }
        "solver-exp-diff" => {
            let (Some(a), Some(b)) = (rest.first(), rest.get(1)) else {
                let _ = writeln!(err, "solver-exp-diff A B");
                return 2;
            };
            let r = crate::solverexp::read(a).and_then(|a| {
                crate::solverexp::read(b).and_then(|b| crate::solverexp::diff(&a, &b))
            });
            match r {
                Ok(t) => {
                    let _ = write!(out, "{t}");
                    0
                }
                Err(e) => {
                    let _ = writeln!(err, "{e}");
                    1
                }
            }
        }
        "fieldcraft" => match cmd_fieldcraft(rest, out) {
            Ok(code) => code,
            Err(e) => failure(e, err),
        },
        other => {
            let _ = writeln!(err, "Unknown command '{other}'.\n\n{USAGE}");
            2
        }
    }
}

enum Failure {
    Usage(String),
    Other(String),
}

fn failure(e: Failure, err: &mut impl Write) -> i32 {
    match e {
        Failure::Usage(m) => {
            let _ = writeln!(err, "{m}\n\n{USAGE}");
            2
        }
        Failure::Other(m) => {
            let _ = writeln!(err, "{m}");
            1
        }
    }
}

/// `scoreboard FILE... [--previous FILE] [--out PATH]`: writes the Markdown scoreboard of
/// the reports in the given JSON files (to `--out`, or to standard output). The speed
/// section compares with the speed records of `--previous`, when given.
fn cmd_scoreboard(
    args: &[String],
    out: &mut impl Write,
    err: &mut impl Write,
) -> Result<i32, Failure> {
    let mut files: Vec<PathBuf> = Vec::new();
    let mut target = None;
    let mut previous = None;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--out" => {
                let v = it
                    .next()
                    .ok_or_else(|| Failure::Usage("--out needs a file name.".into()))?;
                target = Some(PathBuf::from(v));
            }
            "--previous" => {
                let v = it
                    .next()
                    .ok_or_else(|| Failure::Usage("--previous needs a file name.".into()))?;
                previous = Some(PathBuf::from(v));
            }
            other if other.starts_with("--") => {
                return Err(Failure::Usage(format!("Unknown option '{other}'.")));
            }
            file => files.push(PathBuf::from(file)),
        }
    }
    if files.is_empty() {
        return Err(Failure::Usage("Give at least one results file.".into()));
    }
    let reports = files
        .iter()
        .map(|f| read_json(f))
        .collect::<Result<Vec<_>, _>>()
        .map_err(Failure::Other)?;
    // The FieldCraft comparison rides in the results file as an optional extra key; the
    // last file that has one is shown.
    let mut comparison = None;
    for f in &files {
        if let Some(c) = fieldcraft::read_from(f).map_err(Failure::Other)? {
            comparison = Some(c);
        }
    }
    // A previous file that cannot be read must not break tonight's scoreboard: the speed
    // check is skipped instead.
    let previous: Vec<SpeedRecord> = match previous {
        Some(path) => match read_json(&path) {
            Ok(report) => report.speed,
            Err(why) => {
                let _ = writeln!(
                    err,
                    "Last night's speed results could not be read, so the 15 % check is skipped. ({why})"
                );
                Vec::new()
            }
        },
        None => Vec::new(),
    };
    match target {
        Some(path) => {
            scoreboard::write_full(&reports, &previous, comparison.as_ref(), &path)
                .map_err(Failure::Other)?;
            let _ = writeln!(out, "Scoreboard written to {}", path.display());
        }
        None => {
            let _ = write!(
                out,
                "{}",
                scoreboard::render_full(&reports, &previous, comparison.as_ref())
            );
        }
    }
    Ok(0)
}

/// `speed [--json PATH]`: runs the speed models (each in its own process) and the draft
/// against high quality comparison, prints a table and writes the report to `--json`.
fn cmd_speed(args: &[String], out: &mut impl Write) -> Result<i32, Failure> {
    let mut json = None;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--json" => {
                let v = it
                    .next()
                    .ok_or_else(|| Failure::Usage("--json needs a file name.".into()))?;
                json = Some(v.clone());
            }
            other => return Err(Failure::Usage(format!("Unknown option '{other}'."))),
        }
    }
    if !simplesim_mesh::is_available() {
        return Err(Failure::Other(
            "Gmsh could not be loaded, so nothing can be meshed. Run scripts/fetch-gmsh first."
                .into(),
        ));
    }
    let exe = std::env::current_exe()
        .map_err(|e| Failure::Other(format!("Could not find this program: {e}")))?;
    let outcome = speed::run_all(&exe, &mut |step| {
        eprintln!("running {step} ...");
    });
    let report = Report {
        schema_version: SCHEMA_VERSION,
        level: Level::Nightly,
        simplesim_version: crate::VERSION.to_string(),
        records: outcome.failures.clone(),
        gates: Vec::new(),
        info: Some(run_info()),
        speed: outcome.speed.clone(),
        draft_vs_high: outcome.draft_vs_high.clone(),
    };
    let _ = write!(out, "{}", speed::table(&outcome.speed));
    for row in &outcome.draft_vs_high {
        let _ = writeln!(
            out,
            "{} {}: draft {:.1} {}, high quality {:.1} {}",
            row.case, row.measure, row.draft, row.unit, row.high, row.unit
        );
    }
    if let Some(path) = json {
        write_json(&report, Path::new(&path)).map_err(Failure::Other)?;
        let _ = writeln!(out, "Speed results written to {path}");
    }
    if outcome.failures.is_empty() {
        let _ = writeln!(out, "All speed runs finished.");
        Ok(0)
    } else {
        for f in &outcome.failures {
            let _ = writeln!(
                out,
                "did not finish: {} {} {}: {}",
                f.case,
                f.element,
                f.size.name(),
                f.failure.as_deref().unwrap_or("unknown")
            );
        }
        let _ = writeln!(out, "A speed run did not finish.");
        Ok(1)
    }
}

/// `speed-one MODEL INDEX`: measures one model at one size (0 coarse, 1 medium)
/// and prints its speed record as one JSON line. Run by `speed`, one process per run.
fn cmd_speed_one(args: &[String], out: &mut impl Write) -> Result<i32, Failure> {
    let [name, index] = args else {
        return Err(Failure::Usage(
            "speed-one needs a model name and a size index (0 or 1).".into(),
        ));
    };
    let index: usize = index
        .parse()
        .map_err(|_| Failure::Usage(format!("'{index}' is not a size index (0 or 1).")))?;
    let record = speed::measure(name, index).map_err(Failure::Other)?;
    let line = serde_json::to_string(&record)
        .map_err(|e| Failure::Other(format!("Could not write the result: {e}")))?;
    let _ = writeln!(out, "{line}");
    Ok(0)
}

/// `compare`: every quantity of two reports side by side (see [`crate::compare`]). Exit
/// code 0 when there is no problem (same runs, counts, references, bands, gate results) and
/// every number is equal to the bit, or within `--max-relative X` when given; else 1.
fn cmd_compare(args: &[String], out: &mut impl Write) -> Result<i32, Failure> {
    let mut files = Vec::new();
    let mut max_relative = 0.0;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        if a == "--max-relative" {
            let v = it
                .next()
                .ok_or_else(|| Failure::Usage("--max-relative needs a value.".into()))?;
            max_relative = v
                .parse::<f64>()
                .ok()
                .filter(|x| *x >= 0.0 && x.is_finite())
                .ok_or_else(|| Failure::Usage(format!("'{v}' is not a relative change.")))?;
        } else if a.starts_with("--") {
            return Err(Failure::Usage(format!("Unknown option '{a}'.")));
        } else {
            files.push(a);
        }
    }
    let [before, after] = files.as_slice() else {
        return Err(Failure::Usage(
            "compare needs two results files: before.json after.json.".into(),
        ));
    };
    let before = read_json(Path::new(before)).map_err(Failure::Other)?;
    let after = read_json(Path::new(after)).map_err(Failure::Other)?;
    let c = crate::compare::compare(&before, &after);
    let _ = write!(out, "{}", c.text(usize::MAX));
    Ok(if c.passes(max_relative) { 0 } else { 1 })
}

/// `stages`: the stage timings of one speed model or benchmark case, best of `--repeat`
/// runs (default 1), as a Markdown table.
fn cmd_stages(args: &[String], out: &mut impl Write) -> Result<i32, Failure> {
    let (mut model, mut index, mut case) = (None, 0usize, None);
    let mut size = crate::run::SizeLabel::Medium;
    let mut order = simplesim_core::ElementOrder::Quadratic;
    let mut repeat = 1usize;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let mut value = |name: &str| {
            it.next()
                .cloned()
                .ok_or_else(|| Failure::Usage(format!("{name} needs a value.")))
        };
        match a.as_str() {
            "--model" => model = Some(value("--model")?),
            "--case" => case = Some(value("--case")?),
            "--draft" => order = simplesim_core::ElementOrder::Linear,
            "--index" => {
                let v = value("--index")?;
                index = v
                    .parse()
                    .map_err(|_| Failure::Usage(format!("'{v}' is not a size index.")))?;
            }
            "--repeat" => {
                let v = value("--repeat")?;
                repeat = v
                    .parse()
                    .ok()
                    .filter(|n| *n > 0)
                    .ok_or_else(|| Failure::Usage(format!("'{v}' is not a number of runs.")))?;
            }
            "--size" => {
                let v = value("--size")?;
                size = crate::run::SizeLabel::ALL
                    .into_iter()
                    .find(|s| s.name() == v)
                    .ok_or_else(|| Failure::Usage(format!("'{v}' is not a size.")))?;
            }
            other => return Err(Failure::Usage(format!("Unknown option '{other}'."))),
        }
    }
    if model.is_some() == case.is_some() {
        return Err(Failure::Usage(
            "stages needs either --model NAME or --case NAME.".into(),
        ));
    }
    if !simplesim_mesh::is_available() {
        return Err(Failure::Other(
            "Gmsh could not be loaded, so nothing can be meshed. Run scripts/fetch-gmsh first."
                .into(),
        ));
    }
    let once = || match (&model, &case) {
        (Some(m), _) => crate::stages::speed_model(m, index),
        (_, Some(c)) => crate::stages::case(c, size, order),
        _ => Err("nothing to run".into()),
    };
    let mut best = once().map_err(Failure::Other)?;
    for _ in 1..repeat {
        let next = once().map_err(Failure::Other)?;
        best = best.best_of(&next);
    }
    let _ = write!(out, "{}", crate::stages::table(&[best]));
    Ok(0)
}

fn cmd_save(args: &[String], out: &mut impl Write) -> Result<i32, Failure> {
    let (mut case, mut path, mut size) = (None, None, crate::run::SizeLabel::Medium);
    let mut order = simplesim_core::ElementOrder::Quadratic;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let mut value = |name: &str| {
            it.next()
                .cloned()
                .ok_or_else(|| Failure::Usage(format!("{name} needs a value.")))
        };
        match a.as_str() {
            "--case" => case = Some(value("--case")?),
            "--out" => path = Some(value("--out")?),
            "--draft" => order = simplesim_core::ElementOrder::Linear,
            "--size" => {
                let v = value("--size")?;
                size = crate::run::SizeLabel::ALL
                    .into_iter()
                    .find(|s| s.name() == v)
                    .ok_or_else(|| {
                        Failure::Usage(format!(
                            "Size must be coarse, medium, fine or auto, not '{v}'."
                        ))
                    })?;
            }
            other => return Err(Failure::Usage(format!("Unknown option '{other}'."))),
        }
    }
    let name = case.ok_or_else(|| Failure::Usage("--case is needed.".into()))?;
    let path = path.ok_or_else(|| Failure::Usage("--out is needed.".into()))?;
    let case = cases::all()
        .into_iter()
        .find(|c| c.name == name)
        .ok_or_else(|| Failure::Other(format!("There is no case called '{name}'.")))?;
    crate::save::save_case(&case, Path::new(&path), order, size).map_err(Failure::Other)?;
    let _ = writeln!(out, "Saved '{name}' to {path}");
    Ok(0)
}

/// `fieldcraft --cli PATH ...`: runs the FieldCraft time-to-accuracy comparison (nightly
/// only) and stores it under the `fieldcraft` key of the results file given to `--merge`
/// (and/or writes it alone to `--json`). The scoreboard picks it up from there.
fn cmd_fieldcraft(args: &[String], out: &mut impl Write) -> Result<i32, Failure> {
    let (mut cli, mut commit, mut model, mut merge, mut json) = (None, None, None, None, None);
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let mut value = |name: &str| {
            it.next()
                .cloned()
                .ok_or_else(|| Failure::Usage(format!("{name} needs a value.")))
        };
        match a.as_str() {
            "--cli" => cli = Some(value("--cli")?),
            "--commit" => commit = Some(value("--commit")?),
            "--model" => model = Some(value("--model")?),
            "--merge" => merge = Some(value("--merge")?),
            "--json" => json = Some(value("--json")?),
            other => return Err(Failure::Usage(format!("Unknown option '{other}'."))),
        }
    }
    let cli =
        cli.ok_or_else(|| Failure::Usage("--cli needs the path to fieldcraft-cli.".into()))?;
    if merge.is_none() && json.is_none() {
        return Err(Failure::Usage(
            "Give --merge (a results file to add the comparison to) or --json (a file to write it to).".into(),
        ));
    }
    if !simplesim_mesh::is_available() {
        return Err(Failure::Other(
            "Gmsh could not be loaded, so SimpleSim cannot mesh. Run scripts/fetch-gmsh first."
                .into(),
        ));
    }
    let comparison = fieldcraft::run_comparison(
        Path::new(&cli),
        commit.as_deref().unwrap_or("unknown"),
        model.as_deref(),
        &mut |step| eprintln!("running {step} ..."),
    )
    .map_err(Failure::Other)?;
    let _ = write!(out, "{}", fieldcraft::summary(&comparison));
    if let Some(path) = &json {
        let text = serde_json::to_string_pretty(&comparison)
            .map_err(|e| Failure::Other(format!("Could not write the comparison: {e}")))?;
        std::fs::write(path, text)
            .map_err(|e| Failure::Other(format!("Could not write {path}: {e}")))?;
        let _ = writeln!(out, "Comparison written to {path}");
    }
    if let Some(path) = &merge {
        fieldcraft::merge_into(&comparison, Path::new(path)).map_err(Failure::Other)?;
        let _ = writeln!(out, "Comparison added to {path}");
    }
    // The results are written either way (so that the scoreboard shows what happened), but
    // a comparison with a missing program, a failed run or an empty series fails the step.
    let failures = comparison.failures();
    if failures.is_empty() {
        Ok(0)
    } else {
        let _ = writeln!(out, "\nThe comparison is incomplete:");
        for f in &failures {
            let _ = writeln!(out, "  - {f}");
        }
        Ok(1)
    }
}

fn cmd_run(args: &[String], out: &mut impl Write) -> Result<i32, Failure> {
    let (mut level, mut case, mut json) = (None, None, None);
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let mut value = |name: &str| {
            it.next()
                .cloned()
                .ok_or_else(|| Failure::Usage(format!("{name} needs a value.")))
        };
        match a.as_str() {
            "--level" => level = Some(value("--level")?),
            "--case" => case = Some(value("--case")?),
            "--json" => json = Some(value("--json")?),
            other => return Err(Failure::Usage(format!("Unknown option '{other}'."))),
        }
    }
    let level = level.ok_or_else(|| Failure::Usage("--level is needed (pr or nightly).".into()))?;
    let level = Level::parse(&level)
        .ok_or_else(|| Failure::Usage(format!("Level must be pr or nightly, not '{level}'.")))?;
    let selected = select_cases(cases::all(), level, case.as_deref());
    if selected.is_empty() {
        return Err(Failure::Other(match case {
            Some(c) => format!("No case called '{c}' runs at the {} level.", level.name()),
            None => "There are no cases to run.".into(),
        }));
    }
    if !simplesim_mesh::is_available() {
        return Err(Failure::Other(
            "Gmsh could not be loaded, so nothing can be meshed. Run scripts/fetch-gmsh first."
                .into(),
        ));
    }
    let mut report = run_cases(&selected, level, &mut |step| {
        eprintln!("running {step} ...");
    });
    report.info = Some(run_info());
    let _ = write!(out, "{}", report.table());
    if let Some(path) = json {
        write_json(&report, Path::new(&path)).map_err(Failure::Other)?;
        let _ = writeln!(out, "Results written to {path}");
    }
    let unfinished = report
        .records
        .iter()
        .filter(|r| r.failure.is_some() && (r.element == "Tet10" || r.element == "Tri6"))
        .count();
    if report.passed() && unfinished == 0 {
        let _ = writeln!(out, "All gates passed.");
        Ok(0)
    } else {
        let _ = writeln!(out, "A gate failed.");
        Ok(1)
    }
}

/// Writes `report` as pretty JSON to `path`.
pub fn write_json(report: &Report, path: &Path) -> Result<(), String> {
    let text = serde_json::to_string_pretty(report)
        .map_err(|e| format!("Could not write the results: {e}"))?;
    std::fs::write(path, text).map_err(|e| format!("Could not write {}: {e}", path.display()))
}

/// Reads a report written by [`write_json`]. Version 1 files are read too; a file from a
/// newer SimpleSim version is refused rather than misread.
pub fn read_json(path: &Path) -> Result<Report, String> {
    let text = std::fs::read_to_string(path)
        .map_err(|e| format!("Could not read {}: {e}", path.display()))?;
    let report: Report =
        serde_json::from_str(&text).map_err(|e| format!("Could not read the results: {e}"))?;
    if !(OLDEST_SCHEMA_VERSION..=SCHEMA_VERSION).contains(&report.schema_version) {
        return Err(format!(
            "{} has results format {}, but this program reads formats {} to {}.",
            path.display(),
            report.schema_version,
            OLDEST_SCHEMA_VERSION,
            SCHEMA_VERSION
        ));
    }
    Ok(report)
}

/// Where and when this run is made: today's date (UTC), the commit (from `GITHUB_SHA`,
/// else `git rev-parse HEAD`), the operating system and the processor count.
pub fn run_info() -> RunInfo {
    let days = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| (d.as_secs() / 86_400) as i64);
    let (y, m, d) = civil_from_days(days);
    let commit = std::env::var("GITHUB_SHA")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .or_else(git_head)
        .unwrap_or_else(|| "unknown".into());
    RunInfo {
        generated_on: format!("{y:04}-{m:02}-{d:02}"),
        commit: commit.trim().to_string(),
        os: format!("{} {}", std::env::consts::OS, std::env::consts::ARCH),
        cpus: std::thread::available_parallelism().map_or(0, |n| n.get()),
    }
}

fn git_head() -> Option<String> {
    let output = std::process::Command::new("git")
        .args(["rev-parse", "HEAD"])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    String::from_utf8(output.stdout).ok()
}

/// The proleptic Gregorian date of `days` days after 1970-01-01 (Howard Hinnant's
/// `civil_from_days`).
pub fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = (if mp < 10 { mp + 3 } else { mp - 9 }) as u32;
    let y = yoe + era * 400 + i64::from(m <= 2);
    (y, m, d)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;

    fn go(args: &[&str]) -> (i32, String, String) {
        let args: Vec<String> = args.iter().map(|s| s.to_string()).collect();
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let code = run(&args, &mut out, &mut err);
        (
            code,
            String::from_utf8(out).unwrap(),
            String::from_utf8(err).unwrap(),
        )
    }

    #[test]
    fn usage_errors_exit_2() {
        for args in [
            vec!["run"],
            vec!["run", "--level", "weekly"],
            vec!["run", "--level"],
            vec!["run", "--level", "pr", "--bogus"],
            vec!["frobnicate"],
        ] {
            let (code, _, err) = go(&args);
            assert_eq!(code, 2, "{args:?}");
            assert!(err.contains("Usage"), "{args:?}");
        }
    }

    #[test]
    fn list_and_version_work() {
        let (code, out, _) = go(&["list"]);
        assert_eq!(code, 0);
        assert!(out.contains("bar") && out.contains("cantilever"));
        assert_eq!(go(&["--version"]).0, 0);
        assert_eq!(go(&[]).0, 0);
    }

    #[test]
    fn dates_come_from_days_since_1970() {
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(civil_from_days(11_017), (2000, 3, 1));
        assert_eq!(civil_from_days(20_439), (2025, 12, 17));
    }

    #[test]
    fn a_newer_results_format_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("future.json");
        std::fs::write(
            &path,
            r#"{"schema_version":99,"level":"pr","simplesim_version":"x","records":[],"gates":[]}"#,
        )
        .unwrap();
        let err = read_json(&path).unwrap_err();
        assert!(err.contains("format 99"), "{err}");
    }

    #[test]
    fn scoreboard_needs_a_file_and_refuses_unknown_options() {
        let (code, _, err) = go(&["scoreboard"]);
        assert_eq!(code, 2, "{err}");
        let (code, _, err) = go(&["scoreboard", "a.json", "--bogus"]);
        assert_eq!(code, 2, "{err}");
        let (code, _, err) = go(&["scoreboard", "missing-file.json"]);
        assert_eq!(code, 1, "{err}");
    }

    #[test]
    fn speed_commands_refuse_bad_arguments() {
        for args in [
            vec!["speed-one", "bracket"],
            vec!["speed-one", "bracket", "fine"],
            vec!["speed", "--json"],
            vec!["speed", "--bogus"],
            vec!["scoreboard", "a.json", "--previous"],
        ] {
            let (code, _, err) = go(&args);
            assert_eq!(code, 2, "{args:?}: {err}");
        }
        let (code, _, err) = go(&["scoreboard", "a.json", "--previous", "missing.json"]);
        assert_eq!(code, 1, "{err}");
    }

    #[test]
    fn an_unreadable_previous_file_skips_the_speed_check_only() {
        let dir = tempfile::tempdir().unwrap();
        let report = dir.path().join("tonight.json");
        std::fs::write(
            &report,
            r#"{"schema_version":2,"level":"nightly","simplesim_version":"x","records":[],"gates":[]}"#,
        )
        .unwrap();
        let previous = dir.path().join("last-night.json");
        std::fs::write(&previous, "this is not a results file").unwrap();
        let target = dir.path().join("SCOREBOARD.md");
        let args: Vec<String> = [
            "scoreboard",
            report.to_str().unwrap(),
            "--previous",
            previous.to_str().unwrap(),
            "--out",
            target.to_str().unwrap(),
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let code = run(&args, &mut out, &mut err);
        let err = String::from_utf8(err).unwrap();
        assert_eq!(code, 0, "{err}");
        assert!(
            err.contains(
                "Last night's speed results could not be read, so the 15 % check is skipped."
            ),
            "{err}"
        );
        assert!(target.is_file());
    }

    #[test]
    fn an_unknown_case_is_an_error_not_a_pass() {
        let (code, _, err) = go(&["run", "--level", "pr", "--case", "nonsense"]);
        assert_eq!(code, 1);
        assert!(err.contains("nonsense"));
    }
}

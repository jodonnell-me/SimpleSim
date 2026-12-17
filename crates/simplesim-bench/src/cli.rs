//! The `simplesim-bench` command line. All logic is here so it can be tested; `main.rs`
//! only calls [`run`].

use crate::case::Level;
use crate::cases;
use crate::run::{Report, run_cases, select_cases};
use std::io::Write;
use std::path::Path;

/// The usage text.
pub const USAGE: &str = "\
Usage:
  simplesim-bench run --level pr|nightly [--case NAME] [--json results.json]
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
            Err(Failure::Usage(m)) => {
                let _ = writeln!(err, "{m}\n\n{USAGE}");
                2
            }
            Err(Failure::Other(m)) => {
                let _ = writeln!(err, "{m}");
                1
            }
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
    let report = run_cases(&selected, level, &mut |step| {
        eprintln!("running {step} ...");
    });
    let _ = write!(out, "{}", report.table());
    if let Some(path) = json {
        write_json(&report, Path::new(&path)).map_err(Failure::Other)?;
        let _ = writeln!(out, "Results written to {path}");
    }
    let unfinished = report
        .records
        .iter()
        .filter(|r| r.failure.is_some() && r.element == "Tet10")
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

/// Reads a report written by [`write_json`].
pub fn read_json(path: &Path) -> Result<Report, String> {
    let text = std::fs::read_to_string(path)
        .map_err(|e| format!("Could not read {}: {e}", path.display()))?;
    serde_json::from_str(&text).map_err(|e| format!("Could not read the results: {e}"))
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
    fn an_unknown_case_is_an_error_not_a_pass() {
        let (code, _, err) = go(&["run", "--level", "pr", "--case", "nonsense"]);
        assert_eq!(code, 1);
        assert!(err.contains("nonsense"));
    }
}

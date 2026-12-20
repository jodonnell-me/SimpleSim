//! The `write_report` tool (issue #307): writes the PDF report of a study to a file. The
//! layout and the PDF are made by `simplesim-report`; with the `simplesim` program next to
//! this one the report has pictures too. Headless tools only: it writes a file outside
//! the project, so the live set (the open window) does not offer it.

use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::tools::{State, ToolResult, study_id, study_schema, tool};

/// The tool's definition for `tools/list`.
pub(crate) fn definition() -> Value {
    tool(
        "write_report",
        "Writes the PDF report of a study to a file: title page, set-up, mesh, results with the chosen plots, solve checks, design studies and notes. The title page texts, notes and plots come from the report settings (set_report_settings). A study that has not been run is run first. Changes nothing in the project.",
        json!({
            "path": {"type": "string", "description": "The PDF file to write."},
            "study": study_schema(),
            "logo": {"type": "string", "description": "A PNG or JPEG file for the title page (optional)."},
        }),
        &["path"],
    )
}

/// Runs `write_report`.
pub(crate) fn call(state: &mut State, args: &Value) -> ToolResult {
    let path = args
        .get("path")
        .and_then(Value::as_str)
        .filter(|p| !p.trim().is_empty())
        .map(PathBuf::from)
        .ok_or("write_report needs a \"path\" for the PDF.")?;
    let logo = args
        .get("logo")
        .and_then(Value::as_str)
        .filter(|p| !p.trim().is_empty())
        .map(PathBuf::from);
    let study = study_id(state.project(), args)?;
    let results = state.fresh_results(study).ok();
    let notes = simplesim_report::headless::write_report(
        state.project(),
        study,
        results,
        &path,
        logo.as_deref(),
    )?;
    let text = format!(
        "Wrote the PDF report to {}.{}",
        path.display(),
        if notes.is_empty() {
            String::new()
        } else {
            format!(" {}", notes.join(" "))
        }
    );
    Ok((
        text,
        json!({"path": Path::new(&path).display().to_string(), "notes": notes}),
    ))
}

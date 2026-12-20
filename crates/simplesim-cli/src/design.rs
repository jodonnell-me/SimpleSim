//! `design <file.ssim> <design study name> [--csv out.csv]`: runs a design study with the
//! real mesher and solver and prints its table. The file is not changed (the runs'
//! results are not saved; use the app to keep the table in the project).

use std::io::Write;
use std::path::Path;

use simplesim_core::file;
use simplesim_core::run::RunControl;
use simplesim_core::{Command, Session};
use simplesim_mcp::design_run::{run_table, table_text};

use crate::{CliError, file_error, output_error, split_args};

/// The `design` command.
pub(crate) fn cmd_design(args: &[String], out: &mut impl Write) -> Result<(), CliError> {
    let (positional, csv) = split_args(args, Some("--csv"))?;
    let [path, name] = positional.as_slice() else {
        return Err(CliError::Usage(
            "design needs a project file and a design study name, e.g. \
             simplesim-cli design bracket.ssim \"Force sweep\""
                .into(),
        ));
    };
    let project = file::open(Path::new(path)).map_err(file_error)?;
    let key = serde_json::Value::String(name.clone());
    let id = simplesim_mcp::design_run::find_design_study(
        &project,
        &serde_json::json!({ "design_study": key }),
    )
    .map_err(CliError::Failed)?;
    let rows = run_table(&project, id, &RunControl::new()).map_err(CliError::Failed)?;
    // Record the rows in a session copy so the CSV and the text read the finished table.
    let mut session = Session::new(project);
    for (index, row) in rows.iter().enumerate() {
        session
            .apply(Command::RecordDesignRow {
                id,
                index,
                row: row.clone(),
            })
            .map_err(|e| CliError::Failed(e.to_string()))?;
    }
    let project = session.project();
    out.write_all(table_text(project, id, &rows).as_bytes())
        .map_err(output_error)?;
    if let Some(csv_path) = csv {
        let ds = project
            .design_study(id)
            .ok_or_else(|| CliError::Failed("The design study is gone.".into()))?;
        std::fs::write(
            &csv_path,
            simplesim_core::design_table::to_csv(project, ds, project.display_units),
        )
        .map_err(|e| CliError::Failed(format!("Could not write {csv_path}: {e}")))?;
        writeln!(out, "Wrote {csv_path}").map_err(output_error)?;
    }
    Ok(())
}

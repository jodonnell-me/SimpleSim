//! `simplesim-cli report <file.ssim> <out.pdf> [--study <name>] [--logo <file>]`: writes
//! the PDF report of a study (issue #307). The report layout and the PDF writer are in
//! `simplesim-report`; with the `simplesim` program next to this tool the report has its
//! pictures too (see `simplesim_report::headless`).

use std::io::Write;
use std::path::Path;

use simplesim_core::file;

use crate::{CliError, file_error, output_error, split_flags};

/// Runs the `report` command.
pub(crate) fn cmd_report(args: &[String], out: &mut impl Write) -> Result<(), CliError> {
    let (positional, values) = split_flags(args, &["--study", "--logo"])?;
    let [path, pdf] = positional.as_slice() else {
        return Err(CliError::Usage(
            "report needs a project file and the PDF to write, e.g. simplesim-cli report bracket.ssim report.pdf"
                .into(),
        ));
    };
    let project = file::open(Path::new(path)).map_err(file_error)?;
    let study = match &values[0] {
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
            .ok_or_else(|| CliError::Failed("This project has no study to report on.".into()))?,
    };
    let logo = values[1].as_deref().map(Path::new);
    let notes =
        simplesim_report::headless::write_report(&project, study.id, None, Path::new(pdf), logo)
            .map_err(CliError::Failed)?;
    writeln!(out, "Wrote {pdf} (PDF report of study '{}')", study.name).map_err(output_error)?;
    for note in notes {
        writeln!(out, "Note: {note}").map_err(output_error)?;
    }
    Ok(())
}

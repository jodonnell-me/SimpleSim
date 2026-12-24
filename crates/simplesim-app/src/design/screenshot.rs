//! The `SIMPLESIM_DESIGN` screenshot hook: `SIMPLESIM_DESIGN=1 simplesim --screenshot
//! out.bmp file.ssim` draws the Design study window (set-up line, table and graph), made
//! by the same code as the window.
//!
//! The project's design study is run first (every value, with the real mesher and solver).
//! A project without one gets a design study on the size of its first force, from half to
//! one and a half times its value in five runs.
//!
//! * `1`: the table and the graph of the maximum von Mises stress.
//! * `displacement` or `fos`: the graph shows that column.

use std::path::Path;

use egui::{Color32, Frame, UiBuilder};
use simplesim_core::design::{DesignParameter, DesignValues, LoadField};
use simplesim_core::design_table::DesignColumn;
use simplesim_core::run::RunControl;
use simplesim_core::{Command, DesignStudyId, ForceDirection, LoadKind, Project};
use simplesim_solver::design_run::{DesignEvent, run_design};

use crate::screenshot::{self, HEIGHT, Image, Loaded, WIDTH};

/// The column named by the hook text.
pub fn column_from(text: &str) -> Result<DesignColumn, String> {
    match text.trim() {
        "" | "1" | "von-mises" => Ok(DesignColumn::MaxVonMises),
        "displacement" => Ok(DesignColumn::MaxDisplacement),
        "fos" => Ok(DesignColumn::MinFactorOfSafety),
        other => Err(format!(
            "'{other}' is not understood. Use 1, displacement or fos."
        )),
    }
}

/// The command for a default design study: the first force of the first study, half to one
/// and a half times its size.
pub fn default_design(project: &Project) -> Result<Command, String> {
    let study = project.studies.first().ok_or("The project has no study.")?;
    let cell = project
        .load_cell(study.load_cell)
        .ok_or("The study has no loads.")?;
    let load = cell
        .loads
        .iter()
        .find(|l| matches!(l.kind, LoadKind::Force { .. }))
        .ok_or("The first study has no force to vary.")?;
    let size = match &load.kind {
        LoadKind::Force {
            direction: ForceDirection::Vector { force, .. },
            ..
        } => (force.x * force.x + force.y * force.y + force.z * force.z).sqrt(),
        LoadKind::Force {
            direction: ForceDirection::Normal { magnitude },
            ..
        } => magnitude.abs(),
        _ => 100.0,
    };
    Ok(Command::AddDesignStudy {
        name: "Force sweep".into(),
        study: study.id,
        parameter: DesignParameter::Load {
            load: load.id,
            field: LoadField::Size,
        },
        values: DesignValues::Range {
            from: (size * 0.5).round().max(1.0),
            to: (size * 1.5).round().max(2.0),
            steps: 5,
        },
    })
}

/// Makes the picture and writes it to `out`.
pub(crate) fn run(out: &Path, loaded: Loaded, text: &str) -> Result<(), String> {
    let column = column_from(text)?;
    let mut app = crate::app::SimpleSimApp::with_settings(crate::settings::UiSettings::default());
    app.doc = loaded.doc;
    app.settings.mode = crate::settings::UiMode::Advanced;
    if app.doc.project().design_studies.is_empty() {
        let command = default_design(app.doc.project())?;
        app.doc.apply(command).map_err(|e| e.to_string())?;
    }
    let id: DesignStudyId = app
        .doc
        .project()
        .design_studies
        .first()
        .map(|d| d.id)
        .ok_or("The project has no design study.")?;
    // Run every value, recording each row as the app does.
    let project = app.doc.project().clone();
    let mut rows = Vec::new();
    run_design(
        &project,
        id,
        &simplesim_mesh::joints_for_row,
        crate::run::solve_study,
        &RunControl::new(),
        |event| {
            if let DesignEvent::Row { index, row, .. } = event {
                rows.push((index, row));
            }
        },
    )?;
    for (index, row) in rows {
        app.doc
            .apply(Command::RecordDesignRow { id, index, row })
            .map_err(|e| e.to_string())?;
    }
    app.design.selected = Some(id);
    app.design.column = column;
    app.design.open = true;

    let (device, queue) = screenshot::headless_device()?;
    let mut image = Image {
        width: WIDTH,
        height: HEIGHT,
        rgba: vec![245; (WIDTH * HEIGHT * 4) as usize],
    };
    screenshot::draw_overlay(&mut image, &device, &queue, |ui, screen| {
        ui.scope_builder(UiBuilder::new().max_rect(screen), |ui| {
            Frame::NONE
                .fill(Color32::from_gray(245))
                .inner_margin(12)
                .show(ui, |ui| {
                    ui.set_min_size(screen.size() - egui::vec2(24.0, 24.0));
                    crate::design::window::contents(&mut app, ui);
                });
        });
    })?;
    std::fs::write(out, screenshot::bmp_bytes(&image))
        .map_err(|e| format!("Could not write '{}': {e}", out.display()))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn the_hook_text_names_a_column() {
        assert_eq!(column_from("1").unwrap(), DesignColumn::MaxVonMises);
        assert_eq!(column_from("fos").unwrap(), DesignColumn::MinFactorOfSafety);
        assert!(column_from("jump").unwrap_err().contains("'jump'"));
    }
}

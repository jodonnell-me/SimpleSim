//! Running a design study headless: for MCP (`run_design_study`) and the command line
//! (`simplesim-cli design`). The runner itself is `simplesim_solver::design_run`; this
//! adds the mesher.

use serde_json::{Value, json};
use simplesim_core::DisplayUnits;
use simplesim_core::design::DesignRow;
use simplesim_core::design_table::{
    is_out_of_date, parameter_label, pass_text, state_text, value_text,
};
use simplesim_core::run::{RunControl, RunResults};
use simplesim_core::{DesignStudyId, Project, StudyId};
use simplesim_solver::RunError;
use simplesim_solver::design_run::{DesignEvent, run_design};

/// Meshes and solves `study` exactly as the Run button does (2D studies with the section
/// mesher).
pub fn solve_study(
    project: &Project,
    study: StudyId,
    control: &RunControl,
) -> Result<RunResults, RunError> {
    if project.study(study).is_some_and(|s| s.dimension.is_2d()) {
        simplesim_solver::run_study_2d(
            project,
            study,
            |part, section, settings, ctl| {
                simplesim_mesh::mesh_section(part, section, settings, ctl)
                    .map_err(|e| e.to_string())
            },
            control,
        )
    } else {
        simplesim_solver::run_study(
            project,
            study,
            |part, settings, ctl| {
                simplesim_mesh::mesh_part(part, settings, ctl).map_err(|e| e.to_string())
            },
            control,
        )
    }
}

/// Runs every value of design study `id` with the real mesher and solver and returns the
/// table rows in order. Nothing is changed in `project`.
pub fn run_table(
    project: &Project,
    id: DesignStudyId,
    control: &RunControl,
) -> Result<Vec<DesignRow>, String> {
    let mut rows = Vec::new();
    run_design(project, id, solve_study, control, |event| {
        if let DesignEvent::Row { row, .. } = event {
            rows.push(row);
        }
    })?;
    Ok(rows)
}

/// A design study named by id (a number or "7") or by name.
pub fn find_design_study(project: &Project, args: &Value) -> Result<DesignStudyId, String> {
    let key = args
        .get("design_study")
        .ok_or("Say which design study: \"design_study\" is its id or name.")?;
    let found = match key {
        Value::Number(n) => n
            .as_u64()
            .and_then(|n| project.design_study(DesignStudyId(n)))
            .map(|d| d.id),
        Value::String(s) => {
            let by_name: Vec<_> = project
                .design_studies
                .iter()
                .filter(|d| &d.name == s)
                .collect();
            match by_name.as_slice() {
                [one] => Some(one.id),
                [] => s
                    .parse::<u64>()
                    .ok()
                    .and_then(|n| project.design_study(DesignStudyId(n)))
                    .map(|d| d.id),
                _ => {
                    return Err(format!(
                        "More than one design study is called '{s}'. Use its id."
                    ));
                }
            }
        }
        _ => return Err("\"design_study\" must be an id or a name.".into()),
    };
    found.ok_or_else(|| "This project has no such design study.".to_string())
}

/// The table as plain text lines, for the command line and MCP replies.
pub fn table_text(project: &Project, id: DesignStudyId, rows: &[DesignRow]) -> String {
    use simplesim_core::design_table::number_text;
    let Some(ds) = project.design_study(id) else {
        return String::new();
    };
    // The command line and MCP always use mm, N and MPa and say so.
    let si = DisplayUnits::MmNMpa;
    let mut text = format!(
        "Design study '{}' (varies {}; values in mm, N, MPa; pass = smallest von Mises factor of safety at least 1){}:\n",
        ds.name,
        parameter_label(project, ds, si),
        if is_out_of_date(project, ds) {
            " - OUT OF DATE, run again"
        } else {
            ""
        }
    );
    for (i, row) in rows.iter().enumerate() {
        let o = |v: Option<f64>| v.map_or_else(|| "-".to_string(), number_text);
        text.push_str(&format!(
            "  {}. {}: max von Mises {} MPa, max displacement {} mm, min factor of safety {}, {} ({})\n",
            i + 1,
            value_text(project, ds, &row.value, si),
            o(row.max_von_mises),
            o(row.max_displacement),
            o(row.min_factor_of_safety),
            match pass_text(row) {
                "" => "no pass or fail",
                t => t,
            },
            state_text(row),
        ));
    }
    text
}

/// The rows as JSON for an MCP reply (values in mm, N, MPa).
pub fn rows_json(project: &Project, id: DesignStudyId, rows: &[DesignRow]) -> Value {
    let Some(ds) = project.design_study(id) else {
        return Value::Null;
    };
    let si = DisplayUnits::MmNMpa;
    Value::Array(
        rows.iter()
            .map(|r| {
                json!({
                    "value": value_text(project, ds, &r.value, si),
                    "state": state_text(r),
                    "max_von_mises_mpa": r.max_von_mises,
                    "max_displacement_mm": r.max_displacement,
                    "min_factor_of_safety": r.min_factor_of_safety,
                    "pass": r.pass,
                })
            })
            .collect(),
    )
}

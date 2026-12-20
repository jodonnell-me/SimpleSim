//! Reading a design study's table: column names with units, value texts, the pass rule
//! and the CSV export. Shared by the app, the command line and MCP.
//!
//! Units are the internal ones (mm, N, MPa); the CSV header says so.

use crate::design::{
    DesignParameter, DesignRow, DesignStudy, DesignValue, FixtureField, LoadField, RowState,
};
use crate::model::{LoadKind, Project};
use crate::run::RunResults;

/// A design row passes when its smallest factor of safety is at least this (1.0 means
/// the material just reaches its yield strength).
pub const PASS_FACTOR_OF_SAFETY: f64 = 1.0;

/// One number of a table row that can be drawn in the graph.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DesignColumn {
    /// Largest von Mises stress (MPa).
    MaxVonMises,
    /// Largest displacement (mm).
    MaxDisplacement,
    /// Smallest factor of safety.
    MinFactorOfSafety,
}

impl DesignColumn {
    /// Every column, in table order.
    pub const ALL: [DesignColumn; 3] = [
        Self::MaxVonMises,
        Self::MaxDisplacement,
        Self::MinFactorOfSafety,
    ];

    /// Plain-English name with the unit.
    pub fn label(self) -> &'static str {
        match self {
            Self::MaxVonMises => "Max von Mises (MPa)",
            Self::MaxDisplacement => "Max displacement (mm)",
            Self::MinFactorOfSafety => "Min factor of safety",
        }
    }

    /// The number in `row`, if the run is done.
    pub fn of(self, row: &DesignRow) -> Option<f64> {
        match self {
            Self::MaxVonMises => row.max_von_mises,
            Self::MaxDisplacement => row.max_displacement,
            Self::MinFactorOfSafety => row.min_factor_of_safety,
        }
    }
}

/// The numbers of a finished run as a `Done` row for `value`. The factor of safety is
/// yield strength / von Mises stress (the same as the results summary); a row passes
/// when its smallest factor of safety is at least [`PASS_FACTOR_OF_SAFETY`]. A material
/// without a yield strength gives no factor of safety and no pass or fail.
pub fn done_row(value: DesignValue, results: &RunResults) -> DesignRow {
    let max = |v: &[f64]| v.iter().copied().fold(0.0_f64, f64::max);
    let min_fos = results
        .factor_of_safety()
        .map(|f| f.iter().copied().fold(f64::INFINITY, f64::min));
    // No stress at all gives an infinite factor of safety: it passes and shows no number.
    let pass = min_fos.map(|f| f >= PASS_FACTOR_OF_SAFETY);
    DesignRow {
        value,
        state: RowState::Done,
        max_von_mises: Some(max(&results.von_mises)),
        max_displacement: Some(max(&results.displacement_magnitude())),
        min_factor_of_safety: min_fos.filter(|f| f.is_finite()),
        pass,
    }
}

/// A row for `value` whose run failed.
pub fn failed_row(value: DesignValue, message: impl Into<String>) -> DesignRow {
    DesignRow {
        state: RowState::Failed {
            message: message.into(),
        },
        ..DesignRow::not_run(value)
    }
}

/// A row for `value` whose run was cancelled.
pub fn cancelled_row(value: DesignValue) -> DesignRow {
    DesignRow {
        state: RowState::Cancelled,
        ..DesignRow::not_run(value)
    }
}

/// "12.5" for a number (no trailing zeros), the material's name for a material.
pub fn value_text(project: &Project, value: &DesignValue) -> String {
    match value {
        DesignValue::Number { value } => number_text(*value),
        DesignValue::Material { material } => project
            .material(*material)
            .map_or_else(|| format!("material {material}"), |m| m.name.clone()),
    }
}

/// A number with up to 6 decimals and no trailing zeros.
pub fn number_text(v: f64) -> String {
    let s = format!("{v:.6}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" || s.is_empty() {
        "0".into()
    } else {
        s.into()
    }
}

/// A number for the table on screen: four significant figures, no trailing zeros (the
/// CSV keeps the full number).
pub fn short_text(v: f64) -> String {
    if v == 0.0 || !v.is_finite() {
        return number_text(v);
    }
    let decimals = (3 - v.abs().log10().floor() as i32).clamp(0, 8) as usize;
    let s = format!("{v:.decimals$}");
    if s.contains('.') {
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    } else {
        s
    }
}

/// The unit of the varied number ("N", "MPa", "mm", ...); empty for a material.
pub fn parameter_unit(project: &Project, ds: &DesignStudy) -> &'static str {
    match &ds.parameter {
        DesignParameter::Material => "",
        DesignParameter::MeshSize => "mm",
        DesignParameter::Fixture { field, .. } => match field {
            FixtureField::X | FixtureField::Y | FixtureField::Z => "mm",
            FixtureField::Stiffness => "N/mm\u{b3}",
            FixtureField::Radial | FixtureField::Axial => "mm",
            FixtureField::Tangential => "deg",
        },
        DesignParameter::Load { load, field } => {
            if *field == LoadField::AngularAcceleration {
                return "rad/s\u{b2}";
            }
            let kind = project.study(ds.study).and_then(|s| {
                project
                    .load_cell(s.load_cell)
                    .and_then(|c| c.loads.iter().find(|l| l.id == *load))
                    .map(|l| &l.kind)
            });
            match kind {
                Some(LoadKind::Force { .. })
                | Some(LoadKind::Bearing { .. })
                | Some(LoadKind::Remote { .. }) => "N",
                Some(LoadKind::Pressure { .. }) | Some(LoadKind::ForcePerArea { .. }) => "MPa",
                Some(LoadKind::Torque { .. }) => "N\u{b7}mm",
                Some(LoadKind::Gravity { .. }) => "g",
                Some(LoadKind::Centrifugal { .. }) => "rpm",
                None => "",
            }
        }
    }
}

/// The name of the varied setting for a column heading and the graph axis: "Load 'Pull'
/// size (N)", "Material", "Mesh size (mm)".
pub fn parameter_label(project: &Project, ds: &DesignStudy) -> String {
    let unit = parameter_unit(project, ds);
    let with_unit = |name: String| {
        if unit.is_empty() {
            name
        } else {
            format!("{name} ({unit})")
        }
    };
    let study = project.study(ds.study);
    match &ds.parameter {
        DesignParameter::Material => "Material".into(),
        DesignParameter::MeshSize => with_unit("Mesh size".into()),
        DesignParameter::Load { load, field } => {
            let name = study
                .and_then(|s| project.load_cell(s.load_cell))
                .and_then(|c| c.loads.iter().find(|l| l.id == *load))
                .map_or_else(|| "Load".to_string(), |l| format!("Load '{}'", l.name));
            let what = match field {
                LoadField::Size => "size",
                LoadField::AngularAcceleration => "angular acceleration",
            };
            with_unit(format!("{name} {what}"))
        }
        DesignParameter::Fixture { fixture, field } => {
            let name = study
                .and_then(|s| project.fixture_cell(s.fixture_cell))
                .and_then(|c| c.fixtures.iter().find(|f| f.id == *fixture))
                .map_or_else(
                    || "Fixture".to_string(),
                    |f| format!("Fixture '{}'", f.name),
                );
            let what = match field {
                FixtureField::X => "movement X",
                FixtureField::Y => "movement Y",
                FixtureField::Z => "movement Z",
                FixtureField::Stiffness => "stiffness",
                FixtureField::Radial => "radial movement",
                FixtureField::Tangential => "movement round the axis",
                FixtureField::Axial => "axial movement",
            };
            with_unit(format!("{name} {what}"))
        }
    }
}

/// "Done", "Failed: ...", "Cancelled" or "Not run" for a row.
pub fn state_text(row: &DesignRow) -> String {
    match &row.state {
        RowState::NotRun => "Not run".into(),
        RowState::Done => "Done".into(),
        RowState::Failed { message } => format!("Failed: {message}"),
        RowState::Cancelled => "Cancelled".into(),
    }
}

/// "Pass", "Fail" or "" for a row.
pub fn pass_text(row: &DesignRow) -> &'static str {
    match row.pass {
        Some(true) => "Pass",
        Some(false) => "Fail",
        None => "",
    }
}

/// Quotes a CSV field when it holds a comma, quote or line break.
fn csv_field(text: &str) -> String {
    if text.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", text.replace('"', "\"\""))
    } else {
        text.to_string()
    }
}

/// The table as plain CSV: a header row with units, then one line per run. Units are mm,
/// N and MPa. A number a row does not have is left empty.
pub fn to_csv(project: &Project, ds: &DesignStudy) -> String {
    let mut out = String::new();
    let head = [
        "Run".to_string(),
        parameter_label(project, ds),
        DesignColumn::MaxVonMises.label().to_string(),
        DesignColumn::MaxDisplacement.label().to_string(),
        DesignColumn::MinFactorOfSafety.label().to_string(),
        "Pass".to_string(),
        "State".to_string(),
    ];
    out.push_str(
        &head
            .iter()
            .map(|h| csv_field(h))
            .collect::<Vec<_>>()
            .join(","),
    );
    out.push('\n');
    for (i, row) in ds.table.iter().enumerate() {
        let cell = |v: Option<f64>| v.map_or_else(String::new, number_text);
        let fields = [
            (i + 1).to_string(),
            csv_field(&value_text(project, &row.value)),
            cell(row.max_von_mises),
            cell(row.max_displacement),
            cell(row.min_factor_of_safety),
            pass_text(row).to_string(),
            csv_field(&state_text(row)),
        ];
        out.push_str(&fields.join(","));
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::design::DesignValues;
    use crate::ids::{DesignStudyId, StudyId};

    fn study_with(table: Vec<DesignRow>) -> DesignStudy {
        DesignStudy {
            id: DesignStudyId(1),
            name: "Sweep".into(),
            study: StudyId(2),
            parameter: DesignParameter::MeshSize,
            values: DesignValues::List {
                values: vec![4.0, 2.0],
            },
            table,
        }
    }

    #[test]
    fn csv_has_a_header_with_units_and_one_line_per_run() {
        let mut done = DesignRow::not_run(DesignValue::Number { value: 4.0 });
        done.state = RowState::Done;
        done.max_von_mises = Some(123.456);
        done.max_displacement = Some(0.5);
        done.min_factor_of_safety = Some(2.0);
        done.pass = Some(true);
        let failed = failed_row(DesignValue::Number { value: 2.0 }, "Bad, \"mesh\"");
        let ds = study_with(vec![done, failed]);
        let csv = to_csv(&Project::new("T"), &ds);
        let lines: Vec<&str> = csv.lines().collect();
        assert_eq!(
            lines[0],
            "Run,Mesh size (mm),Max von Mises (MPa),Max displacement (mm),Min factor of safety,Pass,State"
        );
        assert_eq!(lines[1], "1,4,123.456,0.5,2,Pass,Done");
        assert_eq!(lines[2], "2,2,,,,,\"Failed: Bad, \"\"mesh\"\"\"");
        assert_eq!(lines.len(), 3);
    }

    #[test]
    fn short_text_has_four_significant_figures() {
        assert_eq!(short_text(27.422115), "27.42");
        assert_eq!(short_text(0.003697123), "0.003697");
        assert_eq!(short_text(12345.678), "12346");
        assert_eq!(short_text(5.0), "5");
        assert_eq!(short_text(0.0), "0");
    }

    #[test]
    fn numbers_have_no_trailing_zeros() {
        assert_eq!(number_text(2.5), "2.5");
        assert_eq!(number_text(100.0), "100");
        assert_eq!(number_text(-0.0), "0");
    }
}

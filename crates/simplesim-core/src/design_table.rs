//! Reading a design study's table: column names with units, value texts, the pass rule,
//! the out-of-date check and the CSV export. Shared by the app, the command line and MCP.
//!
//! Everything stored is in internal units (mm, N, MPa). Texts for people take the
//! project's [`DisplayUnits`]: numbers are converted for showing and the units are named
//! in the headings (CLAUDE.md rule 4).

use crate::design::{
    DesignParameter, DesignRow, DesignStudy, DesignValue, FixtureField, LoadField, RowState,
};
use crate::ids::{JointId, StudyId};
use crate::model::{LoadKind, Project};
use crate::run::{RunResults, study_inputs_hash};
use crate::units::{DisplayUnits, Quantity};

/// A design row passes when its smallest von Mises factor of safety (yield strength divided
/// by von Mises stress) is at least this.
pub const PASS_FACTOR_OF_SAFETY: f64 = 1.0;

/// The warning on a row whose largest stress is at a sharp corner
/// ([`DesignRow::stress_unreliable`]).
pub const STRESS_UNRELIABLE: &str = "not reliable: the largest stress is at a sharp corner and \
     rises each time the mesh becomes finer, so do not trust the stress, the factor of safety \
     or the pass";

/// Shown over a table whose runs were made before the study changed.
pub const OUT_OF_DATE: &str = "These results are from before a change \u{2014} run again";

/// What kind of number the varied setting is, for conversion to display units.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParamKind {
    /// A quantity the display units convert.
    Quantity(Quantity),
    /// A spring stiffness per area (stress per length).
    Stiffness,
    /// A number with its own unit that display units do not change (g, rpm, degrees).
    Plain(&'static str),
    /// A material (no number).
    Material,
}

/// One number of a table row that can be drawn in the graph.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DesignColumn {
    /// Largest von Mises stress.
    MaxVonMises,
    /// Largest displacement.
    MaxDisplacement,
    /// Smallest von Mises factor of safety.
    MinFactorOfSafety,
}

impl DesignColumn {
    /// Every column, in table order.
    pub const ALL: [DesignColumn; 3] = [
        Self::MaxVonMises,
        Self::MaxDisplacement,
        Self::MinFactorOfSafety,
    ];

    /// Plain-English name with the unit in `units`.
    pub fn label(self, units: DisplayUnits) -> String {
        match self {
            Self::MaxVonMises => {
                format!("Max von Mises ({})", units.unit_label(Quantity::Stress))
            }
            Self::MaxDisplacement => {
                format!("Max displacement ({})", units.unit_label(Quantity::Length))
            }
            Self::MinFactorOfSafety => "Min factor of safety (von Mises)".into(),
        }
    }

    /// The internal number in `row`, if the run is done.
    pub fn of(self, row: &DesignRow) -> Option<f64> {
        match self {
            Self::MaxVonMises => row.max_von_mises,
            Self::MaxDisplacement => row.max_displacement,
            Self::MinFactorOfSafety => row.min_factor_of_safety,
        }
    }

    /// The number in `row` in display units.
    pub fn display(self, row: &DesignRow, units: DisplayUnits) -> Option<f64> {
        let v = self.of(row)?;
        Some(match self {
            Self::MaxVonMises => units.to_display(Quantity::Stress, v),
            Self::MaxDisplacement => units.to_display(Quantity::Length, v),
            Self::MinFactorOfSafety => v,
        })
    }
}

/// The numbers of a finished run as a `Done` row for `value`. The factor of safety is
/// yield strength / von Mises stress (the same as the results summary); a row passes when
/// its smallest factor of safety is at least [`PASS_FACTOR_OF_SAFETY`]. A material without
/// a yield strength gives no factor of safety and no pass or fail. The row has no
/// fingerprint yet (the runner sets it).
pub fn done_row(value: DesignValue, results: &RunResults) -> DesignRow {
    let max = |v: &[f64]| v.iter().copied().fold(0.0_f64, f64::max);
    let min_fos = results.lowest_factor_of_safety();
    // No stress at all gives an infinite factor of safety: it passes and shows no number.
    let pass = min_fos.map(|f| f >= PASS_FACTOR_OF_SAFETY);
    DesignRow {
        value,
        state: RowState::Done,
        max_von_mises: Some(results.highest_von_mises()),
        max_displacement: Some(max(&results.displacement_magnitude())),
        min_factor_of_safety: min_fos.filter(|f| f.is_finite()),
        pass,
        stress_unreliable: results
            .adaptive
            .as_ref()
            .is_some_and(|a| a.maximum_is_unreliable()),
        note: None,
        inputs_hash: None,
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

/// The fingerprint the runs of `ds` are made from now: the base study's inputs as they are
/// in `project` (before any value is applied), see [`study_inputs_hash`].
pub fn current_inputs_hash(project: &Project, ds: &DesignStudy) -> Option<String> {
    study_inputs_hash(project, ds.study)
}

/// What to say under a table whose runs did not use the adaptive meshing of their study
/// ([`DesignStudy::adaptive_in_each_run`] is off); `None` when the runs are the study's own.
pub fn adaptive_off_note(project: &Project, ds: &DesignStudy) -> Option<&'static str> {
    let study = project.study(ds.study)?;
    let adaptive = project.mesh_cell(study.mesh_cell)?.settings.adaptive;
    (adaptive.is_some() && !ds.adaptive_in_each_run).then_some(
        "Adaptive meshing was off in these runs: each value was run once, on the mesh of the \
         mesh settings.",
    )
}

/// True when a finished row of `ds` was made from other inputs than the base study has
/// now, or has no fingerprint (a file from before format 8). Such a table must not be
/// shown as current: the study changed after the runs.
pub fn is_out_of_date(project: &Project, ds: &DesignStudy) -> bool {
    let now = current_inputs_hash(project, ds);
    ds.table
        .iter()
        .filter(|r| r.state == RowState::Done)
        .any(|r| r.inputs_hash.is_none() || r.inputs_hash != now)
}

/// What kind of number the setting of `ds` is.
pub fn param_kind(project: &Project, ds: &DesignStudy) -> ParamKind {
    param_kind_of(project, ds.study, &ds.parameter)
}

/// What kind of number `parameter` of `study` is.
pub fn param_kind_of(
    project: &Project,
    study: crate::ids::StudyId,
    parameter: &DesignParameter,
) -> ParamKind {
    match parameter {
        DesignParameter::Material => ParamKind::Material,
        DesignParameter::MeshSize
        | DesignParameter::Thickness { .. }
        | DesignParameter::CrossSection { .. } => ParamKind::Quantity(Quantity::Length),
        DesignParameter::Fixture { field, .. } => match field {
            FixtureField::X | FixtureField::Y | FixtureField::Z => {
                ParamKind::Quantity(Quantity::Length)
            }
            FixtureField::Radial | FixtureField::Axial => ParamKind::Quantity(Quantity::Length),
            FixtureField::Stiffness => ParamKind::Stiffness,
            FixtureField::Tangential => ParamKind::Plain("deg"),
        },
        DesignParameter::Load { load, field } => {
            if *field == LoadField::AngularAcceleration {
                return ParamKind::Plain("rad/s\u{b2}");
            }
            let kind = project.study(study).and_then(|s| {
                project
                    .load_cell(s.load_cell)
                    .and_then(|c| c.loads.iter().find(|l| l.id == *load))
                    .map(|l| &l.kind)
            });
            match kind {
                Some(LoadKind::Force { .. })
                | Some(LoadKind::Bearing { .. })
                | Some(LoadKind::Remote { .. }) => ParamKind::Quantity(Quantity::Force),
                Some(LoadKind::Pressure { .. }) | Some(LoadKind::ForcePerArea { .. }) => {
                    ParamKind::Quantity(Quantity::Stress)
                }
                Some(LoadKind::Torque { .. }) => ParamKind::Quantity(Quantity::Moment),
                Some(LoadKind::Gravity { .. }) => ParamKind::Plain("g"),
                Some(LoadKind::Centrifugal { .. }) => ParamKind::Plain("rpm"),
                None => ParamKind::Plain(""),
            }
        }
    }
}

/// Internal value to display units.
pub fn to_display(units: DisplayUnits, kind: ParamKind, v: f64) -> f64 {
    match kind {
        ParamKind::Quantity(q) => units.to_display(q, v),
        ParamKind::Stiffness => {
            v * units.to_display(Quantity::Stress, 1.0) / units.to_display(Quantity::Length, 1.0)
        }
        ParamKind::Plain(_) | ParamKind::Material => v,
    }
}

/// Value typed in display units to internal units.
pub fn from_display(units: DisplayUnits, kind: ParamKind, v: f64) -> f64 {
    match kind {
        ParamKind::Quantity(q) => units.from_display(q, v),
        ParamKind::Stiffness => {
            v * units.to_display(Quantity::Length, 1.0) / units.to_display(Quantity::Stress, 1.0)
        }
        ParamKind::Plain(_) | ParamKind::Material => v,
    }
}

/// The unit label of a kind of number in `units` (empty for a material).
pub fn kind_unit(units: DisplayUnits, kind: ParamKind) -> String {
    match kind {
        ParamKind::Quantity(q) => units.unit_label(q).to_string(),
        ParamKind::Stiffness => format!(
            "{}/{}",
            units.unit_label(Quantity::Stress),
            units.unit_label(Quantity::Length)
        ),
        ParamKind::Plain(u) => u.to_string(),
        ParamKind::Material => String::new(),
    }
}

/// The unit of the varied number in `units`; empty for a material.
pub fn parameter_unit(project: &Project, ds: &DesignStudy, units: DisplayUnits) -> String {
    kind_unit(units, param_kind(project, ds))
}

/// A varied value as text in display units; a material by name.
pub fn value_text(
    project: &Project,
    ds: &DesignStudy,
    value: &DesignValue,
    units: DisplayUnits,
) -> String {
    match value {
        DesignValue::Number { value } => {
            number_text(to_display(units, param_kind(project, ds), *value))
        }
        DesignValue::Material { material } => project
            .material(*material)
            .map_or_else(|| format!("material {material}"), |m| m.name.clone()),
    }
}

/// A number with 9 significant figures at most and no trailing zeros.
pub fn number_text(v: f64) -> String {
    if v == 0.0 || !v.is_finite() {
        return if v.is_finite() {
            "0".into()
        } else {
            format!("{v}")
        };
    }
    let decimals = (8 - v.abs().log10().floor() as i32).clamp(0, 20) as usize;
    let s = format!("{v:.decimals$}");
    let s = if s.contains('.') {
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    } else {
        s
    };
    if s == "-0" || s.is_empty() {
        "0".into()
    } else {
        s
    }
}

/// A number for the table on screen: four significant figures, no trailing zeros (the
/// CSV keeps the full number).
pub fn short_text(v: f64) -> String {
    if v == 0.0 || !v.is_finite() {
        return number_text(v);
    }
    let decimals = (3 - v.abs().log10().floor() as i32).clamp(0, 12) as usize;
    let s = format!("{v:.decimals$}");
    if s.contains('.') {
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    } else {
        s
    }
}

/// The name of the varied setting for a column heading and the graph axis, with its unit
/// in `units`: "Load 'Pull' size (lbf)", "Material", "Mesh size (in)".
pub fn parameter_label(project: &Project, ds: &DesignStudy, units: DisplayUnits) -> String {
    let unit = parameter_unit(project, ds, units);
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
        DesignParameter::Thickness { part, faces } => {
            let name = project.part_name(*part);
            with_unit(match faces.as_deref() {
                None => format!("Part '{name}' thickness"),
                Some([one]) => format!("Part '{name}' thickness of face {}", one.0),
                Some(list) => {
                    let list: Vec<String> = list.iter().map(|f| f.0.to_string()).collect();
                    format!("Part '{name}' thickness of faces {}", list.join(", "))
                }
            })
        }
        DesignParameter::CrossSection {
            cross_section,
            size,
        } => {
            let name = project
                .cross_section(*cross_section)
                .map_or("", |s| s.name.as_str());
            with_unit(format!("Cross-section '{name}' {}", size.label()))
        }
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

/// The heading of the pass column.
pub const PASS_HEADING: &str = "Pass (von Mises)";

/// What a row's joints differ in from those of the study in `project`, for [`DesignRow::note`];
/// `run` is the scratch copy of the run, with its own joints.
pub fn joints_note(project: &Project, run: &Project, study: StudyId) -> Option<String> {
    let joints = |p: &Project| -> Vec<(JointId, String)> {
        let study = p.study(study).into_iter();
        study
            .flat_map(|s| s.active_joints())
            .map(|j| (j.id, j.name.clone()))
            .collect()
    };
    let (before, now) = (joints(project), joints(run));
    let without = |a: &[(JointId, String)], b: &[(JointId, String)]| -> Vec<String> {
        let new = a.iter().filter(|x| !b.iter().any(|y| y.0 == x.0));
        new.map(|x| format!("'{}'", x.1)).collect()
    };
    let say = |names: Vec<String>, what: &str, why: &str| {
        let list = match names.len() {
            0 => return None,
            n @ 1..=3 => format!(
                "joint{} {}",
                if n == 1 { "" } else { "s" },
                names.join(", ")
            ),
            n => format!("{n} joints ({}, \u{2026})", names[..3].join(", ")),
        };
        let is = if names.len() == 1 { "is" } else { "are" };
        Some(format!(
            "{list} {is} {what}, as the parts {why} with this value"
        ))
    };
    let gone = say(without(&before, &now), "gone", "do not touch there");
    let new = say(without(&now, &before), "new", "touch there");
    let all: Vec<String> = gone.into_iter().chain(new).collect();
    (!all.is_empty()).then(|| all.join("; "))
}

/// "Done", "Done (not reliable: ...)", "Failed: ...", "Cancelled" or "Not run" for a row, with its
/// note.
pub fn state_text(row: &DesignRow) -> String {
    let state = plain_state(row);
    match &row.note {
        Some(note) => format!("{state} (note: {note})"),
        None => state,
    }
}

fn plain_state(row: &DesignRow) -> String {
    match &row.state {
        RowState::NotRun => "Not run".into(),
        RowState::Done if row.stress_unreliable => format!("Done ({STRESS_UNRELIABLE})"),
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

/// The table as plain CSV in `units`: a header row with units, then one line per run. A
/// number a row does not have is left empty. When the table is out of date
/// ([`is_out_of_date`]) every finished row's State says "Done (out of date)".
pub fn to_csv(project: &Project, ds: &DesignStudy, units: DisplayUnits) -> String {
    let stale = is_out_of_date(project, ds);
    let mut out = String::new();
    let head = [
        "Run".to_string(),
        parameter_label(project, ds, units),
        DesignColumn::MaxVonMises.label(units),
        DesignColumn::MaxDisplacement.label(units),
        DesignColumn::MinFactorOfSafety.label(units),
        PASS_HEADING.to_string(),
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
        let cell = |c: DesignColumn| c.display(row, units).map_or_else(String::new, number_text);
        let mut state = state_text(row);
        if stale && row.state == RowState::Done {
            state.push_str(" (out of date)");
        }
        let fields = [
            (i + 1).to_string(),
            csv_field(&value_text(project, ds, &row.value, units)),
            cell(DesignColumn::MaxVonMises),
            cell(DesignColumn::MaxDisplacement),
            cell(DesignColumn::MinFactorOfSafety),
            pass_text(row).to_string(),
            csv_field(&state),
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
            adaptive_in_each_run: true,
        }
    }

    fn done(value: f64) -> DesignRow {
        let mut r = DesignRow::not_run(DesignValue::Number { value });
        r.state = RowState::Done;
        r.max_von_mises = Some(123.456);
        r.max_displacement = Some(0.5);
        r.min_factor_of_safety = Some(2.0);
        r.pass = Some(true);
        r
    }

    #[test]
    fn csv_has_a_header_with_units_and_one_line_per_run() {
        let failed = failed_row(DesignValue::Number { value: 2.0 }, "Bad, \"mesh\"");
        let ds = study_with(vec![done(4.0), failed]);
        let csv = to_csv(&Project::new("T"), &ds, DisplayUnits::MmNMpa);
        let lines: Vec<&str> = csv.lines().collect();
        assert_eq!(
            lines[0],
            "Run,Mesh size (mm),Max von Mises (MPa),Max displacement (mm),Min factor of safety (von Mises),Pass (von Mises),State"
        );
        // The study does not exist, so the table cannot be current: Done rows say so.
        assert_eq!(lines[1], "1,4,123.456,0.5,2,Pass,Done (out of date)");
        assert_eq!(lines[2], "2,2,,,,,\"Failed: Bad, \"\"mesh\"\"\"");
        assert_eq!(lines.len(), 3);
    }

    #[test]
    fn a_row_with_an_unreliable_stress_says_so_in_the_csv() {
        let mut row = done(4.0);
        row.stress_unreliable = true;
        let csv = to_csv(
            &Project::new("T"),
            &study_with(vec![row]),
            DisplayUnits::MmNMpa,
        );
        let line = csv.lines().nth(1).unwrap();
        assert!(
            line.starts_with("1,4,123.456,0.5,2,Pass,\"Done (not reliable: the largest stress"),
            "{line}"
        );
        assert!(line.ends_with("(out of date)\""), "{line}");
    }

    #[test]
    fn csv_is_in_display_units() {
        let ds = study_with(vec![done(25.4)]);
        let csv = to_csv(&Project::new("T"), &ds, DisplayUnits::Ips);
        let lines: Vec<&str> = csv.lines().collect();
        assert!(
            lines[0].starts_with("Run,Mesh size (in),Max von Mises (psi),Max displacement (in),"),
            "{}",
            lines[0]
        );
        assert!(lines[1].starts_with("1,1,"), "{}", lines[1]);
        let cols: Vec<&str> = lines[1].split(',').collect();
        // 123.456 MPa = 17905.9... psi; 0.5 mm = 0.019685 in.
        assert!(
            (cols[2].parse::<f64>().unwrap() - 17905.86).abs() < 0.1,
            "{cols:?}"
        );
        assert!(
            (cols[3].parse::<f64>().unwrap() - 0.0196850394).abs() < 1e-8,
            "{cols:?}"
        );
    }

    #[test]
    fn typed_values_convert_back_to_internal_units() {
        for units in [DisplayUnits::MmNMpa, DisplayUnits::Ips, DisplayUnits::Si] {
            for kind in [
                ParamKind::Quantity(Quantity::Force),
                ParamKind::Quantity(Quantity::Length),
                ParamKind::Stiffness,
                ParamKind::Plain("rpm"),
            ] {
                let there = to_display(units, kind, 37.5);
                let back = from_display(units, kind, there);
                assert!((back - 37.5).abs() < 1e-9, "{units:?} {kind:?}");
            }
        }
        assert_eq!(kind_unit(DisplayUnits::Ips, ParamKind::Stiffness), "psi/in");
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
    fn numbers_have_no_trailing_zeros_and_keep_small_digits() {
        assert_eq!(number_text(2.5), "2.5");
        assert_eq!(number_text(100.0), "100");
        assert_eq!(number_text(-0.0), "0");
        assert_eq!(number_text(0.000007394123), "0.000007394123");
        assert_eq!(number_text(54844229.3), "54844229.3");
    }
}

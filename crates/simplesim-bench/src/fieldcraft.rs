//! The FieldCraft comparison: how long SimpleSim and FieldCraft take to reach 5 % and
//! 1 % error on the same models (issue #46). It is run by the nightly workflow only.
//!
//! FieldCraft (<https://github.com/tangency-labs/fieldcraft>, MIT or Apache-2.0) is driven
//! as a separate program (`fieldcraft-cli run script.json`). It is never a Cargo
//! dependency of any SimpleSim crate and is never shipped.
//!
//! The comparison is **time to accuracy**: each tool solves a model at four or five
//! element sizes (Tet10 both), the time is mesh plus solve, and the time needed to reach
//! a given error is found by interpolating between the sizes on log-log axes
//! ([`time_to_error`]). When FieldCraft cannot run a model the same way, the comparison
//! says so instead of showing a number.
//!
//! * This file: the data (written to JSON, read by the scoreboard), the interpolation, and
//!   [`run_series`], which drives any [`Runner`] so that the logic is tested with a mock.
//! * [`models`]: the three models; [`simplesim`] and [`program`]: the two real runners.

use crate::run::relative_error;
use serde::{Deserialize, Serialize};
use std::path::Path;

pub mod mesh_file;
pub mod models;
pub mod program;
pub mod simplesim;

/// The two accuracy targets of the comparison, as relative errors: 5 % and 1 %.
pub const TARGETS: [f64; 2] = [0.05, 0.01];

/// Version of the comparison JSON. Bumped when a field changes meaning.
pub const SCHEMA_VERSION: u32 = 1;

/// The key under which the comparison is stored in a bench results file.
pub const JSON_KEY: &str = "fieldcraft";

/// What one run at one element size gave, before the error is worked out.
#[derive(Debug, Clone, PartialEq)]
pub struct RawRun {
    /// Number of nodes.
    pub nodes: usize,
    /// Number of equations (3 per node).
    pub equations: usize,
    /// Time spent meshing (s).
    pub mesh_seconds: f64,
    /// Time spent solving (s).
    pub solve_seconds: f64,
    /// The measured quantity.
    pub value: f64,
}

/// Something that can run one model at one element size: SimpleSim, FieldCraft, or a
/// mock in a test.
pub trait Runner {
    /// Meshes and solves at `size_mm`; the `Err` text says in plain English why it could
    /// not.
    fn run(&mut self, size_mm: f64) -> Result<RawRun, String>;
}

/// One finished run of one tool.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SizePoint {
    /// The element size asked for (mm).
    pub size_mm: f64,
    /// Number of nodes.
    pub nodes: usize,
    /// Number of equations.
    pub equations: usize,
    /// Time spent meshing (s).
    pub mesh_seconds: f64,
    /// Time spent solving (s).
    pub solve_seconds: f64,
    /// The measured value (mm or MPa).
    pub value: f64,
    /// `|value - reference| / |reference|`.
    pub error: f64,
}

impl SizePoint {
    /// Mesh time plus solve time (s).
    pub fn seconds(&self) -> f64 {
        self.mesh_seconds + self.solve_seconds
    }
}

/// All runs of one tool on one model.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct ToolSeries {
    /// The runs that finished, coarse to fine.
    pub points: Vec<SizePoint>,
    /// Plain-English reasons for the runs that did not finish.
    pub problems: Vec<String>,
}

/// Where a model's reference value comes from.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReferenceInfo {
    /// The reference value (mm or MPa); `None` when there is none because the model could
    /// not be set up or the reference run failed (then `source` says why). Never stored
    /// as a stand-in number.
    #[serde(default)]
    pub value: Option<f64>,
    /// Where it comes from, or why there is no reference.
    pub source: String,
}

/// The start of `source` in files written before the reference value could be missing:
/// they stored `value: 0.0` with this source. [`read_from`] reads those as no value.
const OLD_NOT_AVAILABLE: &str = "not available: ";

impl ReferenceInfo {
    /// A reference with a value.
    pub fn known(value: f64, source: impl Into<String>) -> Self {
        Self {
            value: Some(value),
            source: source.into(),
        }
    }

    /// No reference; `why` says why, in plain English.
    pub fn unavailable(why: impl Into<String>) -> Self {
        Self {
            value: None,
            source: why.into(),
        }
    }

    /// The value with its unit, e.g. "-5.380000 MPa", or "not available (why)".
    pub fn value_text(&self, unit: &str) -> String {
        match self.value {
            Some(v) => format!("{v:.6} {unit}"),
            None => format!("not available ({})", self.source),
        }
    }

    /// The value with its unit and where it comes from, e.g. "-5.380000 MPa (NAFEMS)",
    /// or "not available (why)".
    pub fn full_text(&self, unit: &str) -> String {
        match self.value {
            Some(_) => format!("{} ({})", self.value_text(unit), self.source),
            None => self.value_text(unit),
        }
    }
}

/// One model compared across the two tools.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ModelComparison {
    /// Model name, e.g. "cantilever".
    pub model: String,
    /// The quantity both tools read, e.g. "tip deflection (UZ)".
    pub quantity: String,
    /// Its unit.
    pub unit: String,
    /// The reference the errors are measured against.
    pub reference: ReferenceInfo,
    /// SimpleSim's runs (Tet10).
    pub simplesim: ToolSeries,
    /// FieldCraft's runs (Tet10); `None` when FieldCraft could not run the model the
    /// same way (the `note` says why).
    pub fieldcraft: Option<ToolSeries>,
    /// Why FieldCraft has no series (`fieldcraft` is `None`); shown in the table cell.
    #[serde(default)]
    pub fieldcraft_error: Option<String>,
    /// How the two runs were set up, and anything that differs between them.
    pub note: String,
}

/// The whole comparison, stored in the bench results JSON under [`JSON_KEY`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Comparison {
    /// [`SCHEMA_VERSION`].
    pub schema_version: u32,
    /// The FieldCraft commit that was built.
    pub fieldcraft_commit: String,
    /// What `fieldcraft-cli --version` printed.
    pub fieldcraft_version: String,
    /// The models.
    pub models: Vec<ModelComparison>,
}

/// How long a tool needs to reach a given error.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TimeToError {
    /// Found between two runs by log-log interpolation (s).
    Reached(f64),
    /// The coarsest run was already inside the target; the time is that run's, so the true
    /// time is that or less (s).
    AtMost(f64),
    /// No run got there.
    NotReached,
}

impl TimeToError {
    /// The seconds, when there are any.
    pub fn seconds(self) -> Option<f64> {
        match self {
            TimeToError::Reached(s) | TimeToError::AtMost(s) => Some(s),
            TimeToError::NotReached => None,
        }
    }

    /// Text for a table cell: "1.23 s", "at most 0.40 s" or "not reached".
    pub fn text(self) -> String {
        match self {
            TimeToError::Reached(s) => format!("{} s", fmt_seconds(s)),
            TimeToError::AtMost(s) => format!("at most {} s", fmt_seconds(s)),
            TimeToError::NotReached => "not reached".into(),
        }
    }
}

/// Seconds with enough digits to read: two decimals under 100 s, none above.
pub fn fmt_seconds(s: f64) -> String {
    if s < 100.0 {
        format!("{s:.2}")
    } else {
        format!("{s:.0}")
    }
}

/// Errors below this count as this (round-off), so that the logarithm exists.
const ERROR_FLOOR: f64 = 1e-12;

/// The time (s) a tool needs to reach `target` (a relative error such as 0.05), from its
/// runs as `(seconds, error)` pairs, in any order.
///
/// The runs are sorted by time. The first run whose error is at or below the target ends
/// the search: when it is also the fastest run, the answer is [`TimeToError::AtMost`];
/// otherwise the time is found on the straight line through the previous run and this one
/// in log(time)-log(error) axes. On a converging mesh sequence the error follows a power
/// law in the element size, error ~ C h^p (P. J. Roache, *Verification and Validation in
/// Computational Science and Engineering*, Hermosa, 1998, on grid convergence), and the
/// time follows a power law in the element size too, so error against time is a straight
/// line in log-log axes. A tool that never gets there gives [`TimeToError::NotReached`].
pub fn time_to_error(runs: &[(f64, f64)], target: f64) -> TimeToError {
    let mut runs: Vec<(f64, f64)> = runs
        .iter()
        .copied()
        .filter(|(t, e)| t.is_finite() && *t > 0.0 && e.is_finite())
        .collect();
    runs.sort_by(|a, b| a.0.total_cmp(&b.0));
    let Some(first) = runs.iter().position(|(_, e)| *e <= target) else {
        return TimeToError::NotReached;
    };
    if first == 0 {
        return TimeToError::AtMost(runs[0].0);
    }
    let (t0, e0) = runs[first - 1];
    let (t1, e1) = runs[first];
    // e0 > target >= e1 here, and t0 < t1 (or equal: then the answer is that time).
    let (le0, le1) = (e0.max(ERROR_FLOOR).ln(), e1.max(ERROR_FLOOR).ln());
    if t1 <= t0 || (le0 - le1).abs() < f64::EPSILON {
        return TimeToError::Reached(t1);
    }
    let fraction = (le0 - target.ln()) / (le0 - le1);
    TimeToError::Reached((t0.ln() + fraction * (t1.ln() - t0.ln())).exp())
}

impl ToolSeries {
    /// The `(seconds, error)` pairs of the runs, mesh plus solve.
    pub fn runs(&self) -> Vec<(f64, f64)> {
        self.points.iter().map(|p| (p.seconds(), p.error)).collect()
    }

    /// Time to reach `target`.
    pub fn time_to(&self, target: f64) -> TimeToError {
        time_to_error(&self.runs(), target)
    }
}

impl ToolSeries {
    /// Text for a table cell: the time to `target`, or, when it was not reached and runs
    /// failed, why (so that a failed run is never shown as plain "not reached").
    pub fn cell_text(&self, target: f64) -> String {
        let time = self.time_to(target);
        if time != TimeToError::NotReached || self.problems.is_empty() {
            return time.text();
        }
        if self.points.is_empty() {
            let first = self.problems.first().map_or("", String::as_str);
            format!("could not run: {first}")
        } else {
            format!("not reached ({} runs failed)", self.problems.len())
        }
    }
}

impl ModelComparison {
    /// Table cell for FieldCraft's time to `target`, with the reason when it did not run.
    pub fn fieldcraft_cell(&self, target: f64) -> String {
        match (&self.fieldcraft, &self.fieldcraft_error) {
            (Some(f), _) => f.cell_text(target),
            (None, Some(why)) => format!("could not run: {why}"),
            (None, None) => "could not run".to_string(),
        }
    }
}

impl Comparison {
    /// Plain-English list of what did not work: a model one of the programs could not run,
    /// a run that failed or a program with no finished run. Empty when everything ran.
    pub fn failures(&self) -> Vec<String> {
        let mut out = Vec::new();
        for m in &self.models {
            let mut series = vec![("SimpleSim", Some(&m.simplesim))];
            series.push(("FieldCraft", m.fieldcraft.as_ref()));
            for (name, s) in series {
                match s {
                    None => out.push(format!(
                        "{} ({name}): could not run: {}",
                        m.model,
                        m.fieldcraft_error.as_deref().unwrap_or("no reason given")
                    )),
                    Some(s) => {
                        if s.points.is_empty() {
                            out.push(format!("{} ({name}): no run finished", m.model));
                        }
                        for p in &s.problems {
                            out.push(format!("{} ({name}): {p}", m.model));
                        }
                    }
                }
            }
        }
        out
    }
}

/// `fieldcraft / simplesim` for one target, when both are known and neither is only an
/// upper bound. Above 1 means SimpleSim is faster.
pub fn speed_ratio(simplesim: TimeToError, fieldcraft: TimeToError) -> Option<f64> {
    match (simplesim, fieldcraft) {
        (TimeToError::Reached(s), TimeToError::Reached(f)) if s > 0.0 => Some(f / s),
        _ => None,
    }
}

/// Runs `runner` at every size (coarse to fine) and works out each error against
/// `reference`. A run that fails is reported in `problems` and left out of the points.
pub fn run_series(
    runner: &mut dyn Runner,
    sizes: &[f64],
    reference: f64,
    progress: &mut dyn FnMut(&str),
) -> ToolSeries {
    let mut series = ToolSeries::default();
    for &size in sizes {
        progress(&format!("element size {size} mm"));
        match runner.run(size) {
            Ok(r) if r.value.is_finite() => series.points.push(SizePoint {
                size_mm: size,
                nodes: r.nodes,
                equations: r.equations,
                mesh_seconds: r.mesh_seconds,
                solve_seconds: r.solve_seconds,
                value: r.value,
                error: relative_error(r.value, reference),
            }),
            Ok(_) => series
                .problems
                .push(format!("element size {size} mm: the value is not a number")),
            Err(why) => series
                .problems
                .push(format!("element size {size} mm: {why}")),
        }
    }
    series
}

/// Runs one model in both programs. A set-up or reference run that fails is recorded as
/// that model's problem (the other models still run), never as made-up numbers.
fn run_model(
    cli: &Path,
    scratch: &Path,
    model: models::Model,
    progress: &mut dyn FnMut(&str),
) -> ModelComparison {
    let name = model.name;
    let case_reference = || {
        (
            model.case.measures[0].reference,
            model.case.measures[0].source.clone(),
        )
    };
    let mut note = model.note.to_string();
    let mut sim = match simplesim::SimpleSimRunner::new(&model.case, model.measures.clone()) {
        Ok(sim) => sim,
        Err(e) => {
            let reference = match model.reference {
                models::Reference::Case => {
                    let (value, source) = case_reference();
                    ReferenceInfo::known(value, source)
                }
                models::Reference::FineSimpleSim(_) => {
                    ReferenceInfo::unavailable("SimpleSim could not set the model up")
                }
            };
            return ModelComparison {
                model: name.into(),
                quantity: model.quantity.into(),
                unit: model.unit.into(),
                reference,
                simplesim: ToolSeries {
                    points: Vec::new(),
                    problems: vec![format!("SimpleSim could not set the model up: {e}")],
                },
                fieldcraft: None,
                fieldcraft_error: Some("SimpleSim could not set the model up".into()),
                note,
            };
        }
    };
    let reference = match model.reference {
        models::Reference::Case => Ok(case_reference()),
        models::Reference::FineSimpleSim(size) => {
            progress(&format!("{name}: SimpleSim reference at {size} mm"));
            // The reference is a value, not a timing: one run is enough.
            sim.repeats = 1;
            let r = sim.run(size);
            sim.repeats = simplesim::REPEATS;
            match r {
                Ok(r) if r.value.is_finite() => Ok((
                    r.value,
                    format!(
                        "SimpleSim, Tet10, element size {size} mm ({} unknowns); not a published value",
                        r.equations
                    ),
                )),
                Ok(_) => Err("the reference run gave a value that is not a number".to_string()),
                Err(e) => Err(format!("the reference run failed: {e}")),
            }
        }
    };
    let (reference_value, reference) = match reference {
        Ok((value, source)) => (value, ReferenceInfo::known(value, source)),
        Err(why) => {
            return ModelComparison {
                model: name.into(),
                quantity: model.quantity.into(),
                unit: model.unit.into(),
                reference: ReferenceInfo::unavailable(why.clone()),
                simplesim: ToolSeries {
                    points: Vec::new(),
                    problems: vec![why],
                },
                fieldcraft: None,
                fieldcraft_error: Some("there is no reference to measure against".into()),
                note,
            };
        }
    };
    progress(&format!("{name}: SimpleSim"));
    let simplesim = run_series(&mut sim, &model.sizes, reference_value, &mut |s| {
        progress(&format!("{name}: SimpleSim, {s}"));
    });
    let mut fieldcraft_error = None;
    let fieldcraft = match model.fieldcraft {
        Err(why) => {
            note.push_str(&format!(" FieldCraft could not run this model: {why}"));
            fieldcraft_error = Some(why);
            None
        }
        Ok(fc_model) => {
            let dir = scratch.join(name);
            match program::FieldcraftRunner::new(cli, &dir, name, fc_model) {
                Err(why) => {
                    note.push_str(&format!(" FieldCraft could not run this model: {why}"));
                    fieldcraft_error = Some(why);
                    None
                }
                Ok(mut runner) => Some(run_series(
                    &mut runner,
                    &model.sizes,
                    reference_value,
                    &mut |s| progress(&format!("{name}: FieldCraft, {s}")),
                )),
            }
        }
    };
    ModelComparison {
        model: name.into(),
        quantity: model.quantity.into(),
        unit: model.unit.into(),
        reference,
        simplesim,
        fieldcraft,
        fieldcraft_error,
        note,
    }
}

/// Runs the whole comparison: every model (or only `only`) with SimpleSim and with the
/// `fieldcraft-cli` program at `cli`. A model FieldCraft cannot run the same way is
/// recorded with the reason, never with made-up numbers.
pub fn run_comparison(
    cli: &Path,
    commit: &str,
    only: Option<&str>,
    progress: &mut dyn FnMut(&str),
) -> Result<Comparison, String> {
    let version = std::process::Command::new(cli)
        .arg("--version")
        .env("FIELDCRAFT_TELEMETRY", "0")
        .output()
        .map_err(|e| format!("Could not start {}: {e}", cli.display()))?;
    if !version.status.success() {
        return Err(format!("{} --version failed.", cli.display()));
    }
    let version = String::from_utf8_lossy(&version.stdout).trim().to_string();
    let scratch = std::env::temp_dir().join(format!("simplesim-fieldcraft-{}", std::process::id()));
    let mut models_out = Vec::new();
    for model in models::all() {
        if only.is_some_and(|n| n != model.name) {
            continue;
        }
        models_out.push(run_model(cli, &scratch, model, progress));
    }
    let _ = std::fs::remove_dir_all(&scratch);
    if models_out.is_empty() {
        return Err("No model matched.".into());
    }
    Ok(Comparison {
        schema_version: SCHEMA_VERSION,
        fieldcraft_commit: commit.into(),
        fieldcraft_version: version,
        models: models_out,
    })
}

/// A short text summary of `comparison` for the terminal.
pub fn summary(comparison: &Comparison) -> String {
    use std::fmt::Write as _;
    let mut t = String::new();
    for m in &comparison.models {
        for target in TARGETS {
            let ss = m.simplesim.cell_text(target);
            let fc = m.fieldcraft_cell(target);
            let _ = writeln!(
                t,
                "{:<12} {:>3.0} %  SimpleSim {:<16} FieldCraft {}",
                m.model,
                100.0 * target,
                ss,
                fc
            );
        }
        let problems = m
            .simplesim
            .problems
            .iter()
            .chain(m.fieldcraft.iter().flat_map(|f| f.problems.iter()));
        for p in problems {
            let _ = writeln!(t, "    {p}");
        }
    }
    t
}

/// Writes the comparison under [`JSON_KEY`] in the JSON object stored at `path` (the
/// bench results file), keeping every other key as it is. A file that does not exist yet
/// is created.
pub fn merge_into(comparison: &Comparison, path: &Path) -> Result<(), String> {
    let mut root = match std::fs::read_to_string(path) {
        Ok(text) => serde_json::from_str::<serde_json::Value>(&text)
            .map_err(|e| format!("Could not read {}: {e}", path.display()))?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => serde_json::json!({}),
        Err(e) => return Err(format!("Could not read {}: {e}", path.display())),
    };
    let serde_json::Value::Object(map) = &mut root else {
        return Err(format!("{} is not a JSON object.", path.display()));
    };
    let value = serde_json::to_value(comparison)
        .map_err(|e| format!("Could not write the comparison: {e}"))?;
    map.insert(JSON_KEY.into(), value);
    let text = serde_json::to_string_pretty(&root)
        .map_err(|e| format!("Could not write the comparison: {e}"))?;
    std::fs::write(path, text).map_err(|e| format!("Could not write {}: {e}", path.display()))
}

/// Reads the comparison stored in a bench results file, if it has one. Files without the
/// key (every file written before this feature) give `Ok(None)`.
pub fn read_from(path: &Path) -> Result<Option<Comparison>, String> {
    let text = std::fs::read_to_string(path)
        .map_err(|e| format!("Could not read {}: {e}", path.display()))?;
    let root: serde_json::Value = serde_json::from_str(&text)
        .map_err(|e| format!("Could not read {}: {e}", path.display()))?;
    let Some(value) = root.get(JSON_KEY) else {
        return Ok(None);
    };
    let comparison: Comparison = serde_json::from_value(value.clone())
        .map_err(|e| format!("Could not read the FieldCraft comparison: {e}"))?;
    let mut comparison = comparison;
    if comparison.schema_version != SCHEMA_VERSION {
        return Err(format!(
            "{} has FieldCraft comparison format {}, but this program reads format {}.",
            path.display(),
            comparison.schema_version,
            SCHEMA_VERSION
        ));
    }
    for m in &mut comparison.models {
        if let Some(why) = m.reference.source.strip_prefix(OLD_NOT_AVAILABLE) {
            m.reference = ReferenceInfo::unavailable(why.to_string());
        }
    }
    Ok(Some(comparison))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;

    /// Exactly a power law: error = 0.2 * seconds^-1 (so 5 % at 4 s, 1 % at 20 s).
    fn power_law() -> Vec<(f64, f64)> {
        [1.0_f64, 2.0, 5.0, 10.0, 40.0]
            .iter()
            .map(|&t| (t, 0.2 / t))
            .collect()
    }

    #[test]
    fn interpolation_recovers_a_power_law_exactly() {
        // The straight line in log-log axes is exact for a power law, wherever it is cut.
        let runs = power_law();
        let five = time_to_error(&runs, 0.05).seconds().unwrap();
        assert!((five - 4.0).abs() < 1e-9, "{five}");
        let one = time_to_error(&runs, 0.01).seconds().unwrap();
        assert!((one - 20.0).abs() < 1e-9, "{one}");
        assert!(matches!(
            time_to_error(&runs, 0.01),
            TimeToError::Reached(_)
        ));
    }

    #[test]
    fn interpolation_is_not_a_straight_line_in_linear_axes() {
        // Between (2 s, 10 %) and (8 s, 2.5 %) the log-log line gives 5 % at 4 s; a
        // straight line in linear axes would give 5.6 s.
        let got = time_to_error(&[(2.0, 0.10), (8.0, 0.025)], 0.05)
            .seconds()
            .unwrap();
        assert!((got - 4.0).abs() < 1e-9, "{got}");
    }

    #[test]
    fn runs_may_come_in_any_order() {
        let mut runs = power_law();
        runs.reverse();
        let got = time_to_error(&runs, 0.05).seconds().unwrap();
        assert!((got - 4.0).abs() < 1e-9, "{got}");
    }

    #[test]
    fn a_target_never_met_is_not_reached() {
        let runs = [(1.0, 0.30), (2.0, 0.12), (4.0, 0.06)];
        assert_eq!(time_to_error(&runs, 0.05), TimeToError::NotReached);
        assert_eq!(time_to_error(&[], 0.05), TimeToError::NotReached);
        assert_eq!(TimeToError::NotReached.text(), "not reached");
    }

    #[test]
    fn a_target_met_by_the_first_run_is_only_an_upper_bound() {
        let got = time_to_error(&[(3.0, 0.04), (9.0, 0.01)], 0.05);
        assert_eq!(got, TimeToError::AtMost(3.0));
        assert_eq!(got.text(), "at most 3.00 s");
        assert_eq!(speed_ratio(got, TimeToError::Reached(1.0)), None);
    }

    #[test]
    fn a_run_exactly_on_the_target_gives_its_own_time() {
        let got = time_to_error(&[(1.0, 0.2), (2.0, 0.05), (4.0, 0.01)], 0.05);
        assert!((got.seconds().unwrap() - 2.0).abs() < 1e-9, "{got:?}");
    }

    #[test]
    fn the_error_may_rise_between_runs() {
        // Noise: 4 % at the coarsest run is the first below 5 %, whatever follows.
        let got = time_to_error(&[(1.0, 0.04), (2.0, 0.06), (4.0, 0.01)], 0.05);
        assert_eq!(got, TimeToError::AtMost(1.0));
        // A rise before the crossing: the crossing is found on the last segment.
        let got = time_to_error(&[(1.0, 0.20), (2.0, 0.30), (4.0, 0.025)], 0.05);
        let t = got.seconds().unwrap();
        assert!(t > 2.0 && t < 4.0, "{t}");
    }

    #[test]
    fn a_zero_error_does_not_break_the_logarithm() {
        let got = time_to_error(&[(1.0, 0.1), (2.0, 0.0)], 0.01);
        let t = got.seconds().unwrap();
        assert!(t > 1.0 && t < 2.0, "{t}");
    }

    #[test]
    fn nonsense_runs_are_ignored() {
        let got = time_to_error(
            &[(f64::NAN, 0.0), (0.0, 0.0), (1.0, 0.2), (2.0, 0.02)],
            0.05,
        );
        let t = got.seconds().unwrap();
        assert!(t > 1.0 && t < 2.0, "{t}");
    }

    #[test]
    fn the_ratio_needs_two_real_times() {
        let r = speed_ratio(TimeToError::Reached(2.0), TimeToError::Reached(5.0)).unwrap();
        assert!((r - 2.5).abs() < 1e-12);
        assert_eq!(
            speed_ratio(TimeToError::Reached(2.0), TimeToError::NotReached),
            None
        );
        assert_eq!(
            speed_ratio(TimeToError::NotReached, TimeToError::Reached(2.0)),
            None
        );
    }

    /// A mock tool whose error is 0.2 / (mesh + solve seconds): the same power law.
    struct Mock {
        fail_at: Option<f64>,
    }

    impl Runner for Mock {
        fn run(&mut self, size_mm: f64) -> Result<RawRun, String> {
            if self.fail_at == Some(size_mm) {
                return Err("the mesher refused".into());
            }
            let seconds = 8.0 / size_mm;
            Ok(RawRun {
                nodes: (1000.0 / size_mm) as usize,
                equations: (3000.0 / size_mm) as usize,
                mesh_seconds: seconds * 0.25,
                solve_seconds: seconds * 0.75,
                // error = 0.2 / seconds against a reference of 100.
                value: 100.0 * (1.0 + 0.2 / seconds),
            })
        }
    }

    #[test]
    fn a_series_gets_its_errors_from_the_reference() {
        let sizes = [8.0, 4.0, 2.0, 1.0, 0.5];
        let series = run_series(&mut Mock { fail_at: None }, &sizes, 100.0, &mut |_| {});
        assert_eq!(series.points.len(), 5);
        assert!(series.problems.is_empty());
        // 8 mm: 1 s, 20 % error; 0.5 mm: 16 s, 1.25 %.
        assert!((series.points[0].error - 0.2).abs() < 1e-12);
        assert!((series.points[4].error - 0.2 / 16.0).abs() < 1e-12);
        assert_eq!(series.points[0].seconds(), 1.0);
        // The power law of the mock: 5 % at 4 s, 1 % at 20 s (beyond the last run).
        let five = series.time_to(0.05).seconds().unwrap();
        assert!((five - 4.0).abs() < 1e-9, "{five}");
        assert_eq!(series.time_to(0.01), TimeToError::NotReached);
    }

    #[test]
    fn a_target_not_reached_names_the_failed_runs() {
        let sizes = [8.0, 4.0];
        let mut ok = run_series(&mut Mock { fail_at: None }, &sizes, 100.0, &mut |_| {});
        // Reached or not, with no failures it is plain text.
        assert_eq!(ok.cell_text(0.001), "not reached");
        ok.problems.push("size 2 mm: boom".into());
        assert_eq!(ok.cell_text(0.001), "not reached (1 runs failed)");
        // A target that was reached is still shown as a time.
        assert!(ok.cell_text(0.2).ends_with(" s"), "{}", ok.cell_text(0.2));
        let none = run_series(&mut Mock { fail_at: Some(8.0) }, &[8.0], 100.0, &mut |_| {});
        assert_eq!(
            none.cell_text(0.05),
            "could not run: element size 8 mm: the mesher refused"
        );
    }

    #[test]
    fn failures_list_missing_programs_runs_and_empty_series() {
        let mut c = sample_comparison();
        assert!(c.failures().is_empty());
        c.models[0].fieldcraft = None;
        c.models[0].fieldcraft_error = Some("no face matches".into());
        assert_eq!(
            c.models[0].fieldcraft_cell(0.05),
            "could not run: no face matches"
        );
        assert!(summary(&c).contains("could not run: no face matches"));
        let f = c.failures();
        assert_eq!(f.len(), 1);
        assert!(
            f[0].contains("FieldCraft") && f[0].contains("no face matches"),
            "{f:?}"
        );
        c.models[0].simplesim.points.clear();
        c.models[0]
            .simplesim
            .problems
            .push("size 8 mm: boom".into());
        assert_eq!(c.failures().len(), 3);
    }

    #[test]
    fn a_failed_run_is_reported_and_left_out() {
        let sizes = [8.0, 4.0, 2.0];
        let series = run_series(&mut Mock { fail_at: Some(4.0) }, &sizes, 100.0, &mut |_| {});
        assert_eq!(series.points.len(), 2);
        assert_eq!(series.problems.len(), 1);
        assert!(series.problems[0].contains("4 mm"), "{:?}", series.problems);
        assert!(series.problems[0].contains("mesher refused"));
    }

    fn sample_comparison() -> Comparison {
        let series = run_series(
            &mut Mock { fail_at: None },
            &[8.0, 4.0, 2.0],
            100.0,
            &mut |_| {},
        );
        Comparison {
            schema_version: SCHEMA_VERSION,
            fieldcraft_commit: "78e74b97ba115d542ae92ee8635661ef78f0d266".into(),
            fieldcraft_version: "fieldcraft-cli 0.0".into(),
            models: vec![ModelComparison {
                model: "mock".into(),
                quantity: "q".into(),
                unit: "mm".into(),
                reference: ReferenceInfo::known(100.0, "test"),
                simplesim: series.clone(),
                fieldcraft: Some(series),
                fieldcraft_error: None,
                note: String::new(),
            }],
        }
    }

    #[test]
    fn the_comparison_is_added_to_a_results_file_and_read_back() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("bench.json");
        std::fs::write(
            &path,
            r#"{"schema_version":2,"level":"nightly","simplesim_version":"x","records":[],"gates":[]}"#,
        )
        .unwrap();
        // A file from before this feature has no comparison.
        assert_eq!(read_from(&path).unwrap(), None);
        let comparison = sample_comparison();
        merge_into(&comparison, &path).unwrap();
        assert_eq!(read_from(&path).unwrap(), Some(comparison));
        // The other keys are still there, and the bench report still reads it.
        let report = crate::cli::read_json(&path).unwrap();
        assert_eq!(report.simplesim_version, "x");
    }

    #[test]
    fn merging_into_a_missing_file_creates_it() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("only.json");
        let comparison = sample_comparison();
        merge_into(&comparison, &path).unwrap();
        assert_eq!(read_from(&path).unwrap(), Some(comparison));
    }

    #[test]
    fn a_missing_reference_is_stored_as_no_value_and_read_back() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("missing.json");
        let mut comparison = sample_comparison();
        comparison.models[0].reference = ReferenceInfo::unavailable("the reference run failed");
        merge_into(&comparison, &path).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("\"value\": null"), "{text}");
        assert_eq!(read_from(&path).unwrap(), Some(comparison));
    }

    #[test]
    fn older_comparison_files_still_read() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("old.json");
        // Written before the reference value could be missing: a missing reference was
        // stored as 0.0 with a "not available: ..." source; a known one as a number.
        std::fs::write(
            &path,
            r#"{"fieldcraft":{"schema_version":1,
               "fieldcraft_commit":"78e74b97ba115d542ae92ee8635661ef78f0d266",
               "fieldcraft_version":"fieldcraft-cli 0.0","models":[
               {"model":"cantilever","quantity":"q","unit":"mm",
                "reference":{"value":-1.5,"source":"a book"},
                "simplesim":{"points":[],"problems":[]},"fieldcraft":null,"note":""},
               {"model":"bracket","quantity":"q","unit":"mm",
                "reference":{"value":0.0,"source":"not available: the reference run failed: x"},
                "simplesim":{"points":[],"problems":["x"]},"fieldcraft":null,"note":""},
               {"model":"nothing","quantity":"q","unit":"mm",
                "reference":{"source":"no value key at all"},
                "simplesim":{"points":[],"problems":[]},"fieldcraft":null,"note":""}]}}"#,
        )
        .unwrap();
        let c = read_from(&path).unwrap().unwrap();
        assert_eq!(c.models[0].reference, ReferenceInfo::known(-1.5, "a book"));
        assert_eq!(
            c.models[1].reference,
            ReferenceInfo::unavailable("the reference run failed: x")
        );
        assert_eq!(c.models[2].reference.value, None);
        assert_eq!(c.models[0].fieldcraft_error, None);
    }

    #[test]
    fn a_newer_comparison_format_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("future.json");
        let mut comparison = sample_comparison();
        comparison.schema_version = 99;
        merge_into(&comparison, &path).unwrap();
        let err = read_from(&path).unwrap_err();
        assert!(err.contains("format 99"), "{err}");
    }
}

//! What a fine model and a run of it read as, for the command line and MCP: the same facts
//! the window shows (docs/UI.md, 0.9.5), in the project's display units.

use serde_json::{Value, json};
use simplesim_core::fine_model::{FineMesh, FineModel};
use simplesim_core::fine_results::{AreaNumbers, AtPlace, Compared, CutCheck, ItemId, NearCut};
use simplesim_core::model::{ElementOrder, MeshSize, Study};
use simplesim_core::run::{Point, RunResults};
use simplesim_core::stress::FosCriterion;
use simplesim_core::{DisplayUnits, Project, Quantity, StudyId};
use simplesim_solver::{FullRunKind, NewFullRun};

use crate::tools::FineResultsRef;
use std::fmt::Write as _;

use crate::units::{shown, shown_vec};

/// Said with a passed cut check, so it never reads as a proof.
const PASS_IS_NO_PROOF: &str = "A passed cut check is not a proof that the fine model is right: \
     a full study mesh that is too coarse can be wrong in the same way.";

const LOCKED: &str = "Loads and fixtures are locked: change them in the full study.";

/// A number with four significant figures, without useless zeros.
fn four(v: f64) -> String {
    if v == 0.0 || !v.is_finite() {
        return if v == 0.0 { "0".into() } else { v.to_string() };
    }
    let places = (3 - v.abs().log10().floor() as i32).clamp(0, 9) as usize;
    let mut s = format!("{v:.places$}");
    if s.contains('.') {
        s.truncate(s.trim_end_matches('0').trim_end_matches('.').len());
    }
    s
}

fn value(u: DisplayUnits, q: Quantity, v: f64) -> String {
    format!("{} {}", four(u.to_display(q, v)), u.unit_label(q))
}

fn triple(u: DisplayUnits, q: Quantity, v: Point) -> String {
    // Round-off of a sum that is zero (N, N·mm or mm) reads as 0.
    let [x, y, z] = v.map(|c| {
        four(if c.abs() < 1e-6 {
            0.0
        } else {
            u.to_display(q, c)
        })
    });
    format!("({x}, {y}, {z}) {}", u.unit_label(q))
}

/// A box as "centre (..) mm, size (..) mm".
pub fn box_text(u: DisplayUnits, f: &FineModel) -> String {
    format!(
        "centre {}, size {}",
        triple(u, Quantity::Length, f.area.centre.to_array()),
        triple(u, Quantity::Length, f.area.size.to_array())
    )
}

fn mesh_text(u: DisplayUnits, m: &FineMesh) -> String {
    let quality = match m.element {
        ElementOrder::Linear => "draft",
        ElementOrder::Quadratic => "high",
    };
    let size = match m.size {
        MeshSize::Auto => "automatic".to_string(),
        MeshSize::Value { size } => value(u, Quantity::Length, size),
    };
    format!("mesh {quality} quality, element size {size}")
}

/// One fine model in one line. `status` says where its results stand, when known.
pub fn model_line(u: DisplayUnits, s: &Study, f: &FineModel, status: Option<&str>) -> String {
    format!(
        "{}: {} (study '{}'): {}; {}; cut check limit {} %{}",
        f.id,
        f.name,
        s.name,
        box_text(u, f),
        mesh_text(u, &f.mesh),
        four(100.0 * f.cut_limit),
        status.map(|t| format!("; {t}")).unwrap_or_default()
    )
}

/// One fine model as JSON.
pub fn model_data(u: DisplayUnits, s: &Study, f: &FineModel) -> Value {
    let (low, high) = f.area.bounds();
    json!({
        "id": f.id.0,
        "name": f.name,
        "study": s.id.0,
        "centre": shown_vec(u, Quantity::Length, f.area.centre.to_array()),
        "size": shown_vec(u, Quantity::Length, f.area.size.to_array()),
        "corner1": shown_vec(u, Quantity::Length, low),
        "corner2": shown_vec(u, Quantity::Length, high),
        "quality": match f.mesh.element { ElementOrder::Linear => "draft", ElementOrder::Quadratic => "high" },
        "element_size": match f.mesh.size {
            MeshSize::Auto => json!("auto"),
            MeshSize::Value { size } => shown(u, Quantity::Length, size),
        },
        "cut_limit_percent": 100.0 * f.cut_limit,
    })
}

/// The fine models of the project (or of `study`), one line each.
pub fn list_lines(
    project: &Project,
    study: Option<StudyId>,
    status: &dyn Fn(&FineModel) -> Option<String>,
) -> Vec<String> {
    let u = project.display_units;
    project
        .studies
        .iter()
        .filter(|s| study.is_none_or(|id| s.id == id))
        .flat_map(|s| {
            s.fine_models
                .iter()
                .map(move |f| model_line(u, s, f, status(f).as_deref()))
        })
        .collect()
}

/// What the user should know about a full study run that a fine model made first: the notes of
/// its mesher and of adaptive meshing.
pub fn full_run_notes(project: &Project, run: &NewFullRun) -> Vec<String> {
    let mut notes = run.results.mesh.notes.clone();
    if let Some(a) = &run.results.adaptive {
        notes.extend(a.messages(project.display_units));
    }
    notes.extend(
        run.results
            .checks
            .lines()
            .into_iter()
            .filter(|l| !l.ok)
            .map(|l| l.text),
    );
    notes.dedup();
    notes
}

/// Those `notes` of the full study run that the report of the fine model does not say already,
/// as lines.
pub fn full_run_lines(notes: &[String], report: &str) -> String {
    notes
        .iter()
        .filter(|n| !report.contains(n.as_str()))
        .map(|n| format!("Note on the full study run: {n}\n"))
        .collect()
}

fn percent_text(c: &Compared) -> String {
    c.percent()
        .map_or_else(|| "-".into(), |p| format!("{p:+.1} %"))
}

fn row(label: &str, c: &Compared, show: impl Fn(f64) -> String) -> String {
    let cell = |a: Option<AtPlace>| a.map_or_else(|| "-".into(), |a| show(a.value));
    format!(
        "  {label}: full study {}, fine model {}, difference {}",
        cell(c.full),
        cell(c.fine),
        percent_text(c)
    )
}

fn factor(v: f64) -> String {
    if v.is_finite() {
        format!("{v:.3}")
    } else {
        "no limit".into()
    }
}

fn table_lines(u: DisplayUnits, n: &AreaNumbers, criterion: FosCriterion) -> Vec<String> {
    let mut out = vec!["Comparison in the area (difference: fine model minus full study):".into()];
    out.push(row("Highest von Mises stress", &n.highest_stress, |v| {
        value(u, Quantity::Stress, v)
    }));
    let label = format!("Lowest factor of safety ({})", criterion.label());
    match n.safety_by(criterion).map(|r| &r.values) {
        Some(Ok(c)) => out.push(row(&label, c, factor)),
        Some(Err(why)) => out.push(format!("  {label}: not available. {why}")),
        None => {}
    }
    out.push(row("Largest displacement", &n.largest_displacement, |v| {
        value(u, Quantity::Length, v)
    }));
    out
}

/// Whether the reference of the cut check is not the highest stress.
fn references_differ(c: &CutCheck) -> bool {
    c.reference_stress < c.highest_stress
}

fn cut_lines(u: DisplayUnits, check: &CutCheck, model: &FineModel) -> Vec<String> {
    let limit = four(100.0 * model.cut_limit);
    let verdict = if check.passes(model) {
        "passed"
    } else {
        "FAILED"
    };
    let mut out = vec![format!(
        "Cut check: {verdict}. The stress on the cut faces differs by {} % between the full \
         study and the fine model (limit {limit} %).",
        CutCheck::difference_text(check.difference, model)
    )];
    for f in &check.faces {
        out.push(format!(
            "  {}: {} % (largest at one point {:.1} %)",
            f.side.words(),
            CutCheck::difference_text(f.difference, model),
            100.0 * f.largest.value
        ));
    }
    if references_differ(check) {
        out.push(format!(
            "  The percentages are of {} (highest stress away from sharp corners and fixture \
             edges). The highest stress of the fine model is {}; as a share of that the \
             difference is {:.1} %.",
            value(u, Quantity::Stress, check.reference_stress),
            value(u, Quantity::Stress, check.highest_stress),
            100.0 * check.of_highest(check.difference)
        ));
    } else {
        out.push(format!(
            "  The percentages are of the highest stress of the fine model, {}.",
            value(u, Quantity::Stress, check.highest_stress)
        ));
    }
    match check.warning(model) {
        Some(w) => out.push(format!("WARNING: {w}")),
        None => out.push(format!("  {PASS_IS_NO_PROOF}")),
    }
    out
}

fn item_lines(results: FineResultsRef<'_>) -> Vec<String> {
    let mut out = vec![format!("Loads and fixtures in the area. {LOCKED}")];
    for i in &results.outcome.items {
        let kind = match i.id {
            ItemId::Load(_) => "Load",
            ItemId::Fixture(_) => "Fixture",
        };
        out.push(match &i.note {
            Some(note) => format!("  {note}"),
            None => format!("  {kind} '{}' acts as in the full study.", i.name),
        });
    }
    out
}

fn force_lines(u: DisplayUnits, r: &RunResults, results: FineResultsRef<'_>) -> Vec<String> {
    let o = &results.outcome;
    let f = |v: Point| triple(u, Quantity::Force, v);
    let mut out = vec![format!(
        "Force through the cut, from the rest of the part: {} (moment about the origin {}).",
        f(o.cut_force),
        triple(u, Quantity::Moment, o.cut_moment)
    )];
    for x in &r.reactions {
        out.push(format!("Reaction of fixture '{}': {}", x.name, f(x.force)));
    }
    out.push(format!("Reaction total: {}", f(r.reaction_total)));
    out.push(format!(
        "Applied load total in the area: {}",
        f(r.applied_total)
    ));
    if let Some(d) = o.fixture_difference {
        out.push(format!(
            "Where a fixture and the cut meet, the fixture wins; the largest disagreement is {} \
             at {}.",
            value(u, Quantity::Length, d.value),
            triple(u, Quantity::Length, d.position)
        ));
    }
    out
}

/// The sentences to show besides the table: the note of the table's criterion and every note
/// of the run that is not already printed in `printed`, each once.
fn notes(results: FineResultsRef<'_>, criterion: FosCriterion, printed: &str) -> Vec<String> {
    let numbers = &results.outcome.numbers;
    let by_criterion = (criterion != FosCriterion::VonMises
        || numbers.highest_stress_is == NearCut::Away)
        .then(|| numbers.safety_by(criterion))
        .flatten()
        .and_then(|r| r.near_cut_note());
    let mut out: Vec<String> = Vec::new();
    for note in results.outcome.notes.iter().cloned().chain(by_criterion) {
        if !printed.contains(&note) && !out.contains(&note) {
            out.push(note);
        }
    }
    out
}

/// The text of a run of a fine model: the table, the cut check, the loads and fixtures, the
/// forces and the notes. `None` when the fine model is gone.
pub fn report_text<'a>(
    project: &Project,
    results: impl Into<FineResultsRef<'a>>,
    criterion: FosCriterion,
) -> Option<String> {
    let results = results.into();
    let (s, model) = project.fine_model(results.model)?;
    let u = project.display_units;
    let r = results.results;
    let mut text = String::new();
    let _ = writeln!(text, "Fine model '{}' of study '{}'", model.name, s.name);
    let _ = writeln!(
        text,
        "Area: {}; {}. {} elements, {} nodes.",
        box_text(u, model),
        mesh_text(u, &model.mesh),
        r.mesh.element_count(),
        r.mesh.nodes.len()
    );
    let _ = writeln!(
        text,
        "Full study run used: {}.",
        match results.full_run {
            FullRunKind::Own => "the study's own",
            FullRunKind::HighQuality => "one at high quality, made for fine models only",
        }
    );
    let mut lines = table_lines(u, &results.outcome.numbers, criterion);
    lines.extend(results.outcome.numbers.near_cut_note());
    lines.extend(cut_lines(u, &results.outcome.cut_check, model));
    lines.extend(results.outcome.cut_check.reference_note());
    lines.extend(item_lines(results));
    lines.extend(force_lines(u, r, results));
    lines.extend(r.checks.lines().into_iter().map(|l| l.text));
    for line in lines {
        let _ = writeln!(text, "{line}");
    }
    for note in notes(results, criterion, &text) {
        let _ = writeln!(text, "Note: {note}");
    }
    Some(text)
}

/// The same as data. `None` when the fine model is gone.
pub fn report_data<'a>(
    project: &Project,
    results: impl Into<FineResultsRef<'a>>,
    criterion: FosCriterion,
) -> Option<Value> {
    let results = results.into();
    let (s, model) = project.fine_model(results.model)?;
    let u = project.display_units;
    let o = &results.outcome;
    let check = &o.cut_check;
    let compared = |c: &Compared, show: &dyn Fn(f64) -> Value| {
        let cell = |a: Option<AtPlace>| {
            a.map_or(Value::Null, |a| {
                json!({"value": show(a.value), "position": shown_vec(u, Quantity::Length, a.position)})
            })
        };
        json!({"full_study": cell(c.full), "fine_model": cell(c.fine),
            "difference_percent": c.percent()})
    };
    let stress = |v: f64| shown(u, Quantity::Stress, v);
    let length = |v: f64| shown(u, Quantity::Length, v);
    let safety = match o.numbers.safety_by(criterion).map(|r| &r.values) {
        Some(Ok(c)) => compared(c, &|v| {
            if v.is_finite() {
                json!(v)
            } else {
                json!("no limit")
            }
        }),
        Some(Err(why)) => json!({"not_available": why.to_string()}),
        None => Value::Null,
    };
    let near = |n: NearCut| match n {
        NearCut::OnCut => "on a cut face",
        NearCut::NextToCut => "next to a cut face",
        NearCut::Away => "away from the cut",
    };
    Some(json!({
        "fine_model": model_data(u, s, model),
        "full_run": match results.full_run {
            FullRunKind::Own => "own",
            FullRunKind::HighQuality => "high_quality",
        },
        "table": {
            "highest_stress": compared(&o.numbers.highest_stress, &stress),
            "highest_stress_is": near(o.numbers.highest_stress_is),
            "lowest_factor_of_safety": safety,
            "criterion": criterion.cli_name(),
            "largest_displacement": compared(&o.numbers.largest_displacement, &length),
        },
        "cut_check": {
            "passed": check.passes(model),
            "is_a_proof": false,
            "difference_percent": 100.0 * check.difference,
            "difference_text": CutCheck::difference_text(check.difference, model),
            "limit_percent": 100.0 * model.cut_limit,
            "reference_stress": stress(check.reference_stress),
            "highest_stress": stress(check.highest_stress),
            "difference_of_highest_stress_percent": 100.0 * check.of_highest(check.difference),
            "warning": check.warning(model),
            "faces": check.faces.iter().map(|f| json!({
                "side": f.side.words(),
                "difference_percent": 100.0 * f.difference,
                "largest_at_one_point_percent": 100.0 * f.largest.value,
            })).collect::<Vec<_>>(),
        },
        "loads_and_fixtures": o.items.iter().map(|i| {
            let (kind, id) = match i.id {
                ItemId::Load(id) => ("load", id.0),
                ItemId::Fixture(id) => ("fixture", id.0),
            };
            json!({"kind": kind, "id": id, "name": i.name, "locked": true,
                "in_area": i.note.clone().unwrap_or_else(|| "acts as in the full study".into())})
        }).collect::<Vec<_>>(),
        "cut_force": shown_vec(u, Quantity::Force, o.cut_force),
        "cut_moment_about_origin": shown_vec(u, Quantity::Moment, o.cut_moment),
        "reaction_total": shown_vec(u, Quantity::Force, results.results.reaction_total),
        "applied_total": shown_vec(u, Quantity::Force, results.results.applied_total),
        "reactions": results.results.reactions.iter().map(|x| json!({
            "fixture": x.fixture.0, "name": x.name,
            "force": shown_vec(u, Quantity::Force, x.force)})).collect::<Vec<_>>(),
        "fixture_disagreement_at_cut": o.fixture_difference.map(|d| json!({
            "value": length(d.value), "position": shown_vec(u, Quantity::Length, d.position)})),
        "notes": notes(results, criterion, ""),
    }))
}

//! The graphs of the forces along beams (0.9.6, issue #372), in reports made in Advanced mode.

use simplesim_core::Project;
use simplesim_core::beam_runs::{Run, Sample, range, run_of, samples};
use simplesim_core::run::RunResults;
use simplesim_core::thin_results::{BeamQuantity, FrameResult};
use simplesim_core::units::Quantity;
use simplesim_core::{BeamId, FrameId};

use crate::model::{Block, GraphLine};

/// The most straight runs of beams that get graphs: those with the highest stress.
pub const MOST_RUNS: usize = 6;

/// Every straight run of the frames once, the one with the highest stress first.
fn runs(frames: &[FrameResult]) -> Vec<(&FrameResult, Run, f64)> {
    let mut out: Vec<(&FrameResult, Run, f64)> = Vec::new();
    for f in frames {
        let mut done: Vec<BeamId> = Vec::new();
        for b in &f.beams {
            if done.contains(&b.beam) {
                continue;
            }
            let Some(run) = run_of(f, b.beam, true) else {
                continue;
            };
            done.extend(run.pieces.iter().map(|p| p.beam));
            let worst = (run.pieces.iter())
                .filter_map(|p| f.beam(p.beam))
                .map(|b| b.highest_stress.von_mises)
                .fold(0.0, f64::max);
            out.push((f, run, worst));
        }
    }
    out.sort_by(|a, b| b.2.total_cmp(&a.2));
    out
}

fn graph(
    project: &Project,
    along: &[Sample],
    title: String,
    (name, quantity): (&str, Quantity),
    parts: &[(BeamQuantity, &str)],
) -> Vec<Block> {
    let units = project.display_units;
    let x = |s: f64| units.to_display(Quantity::Length, s);
    let y = |v: f64| units.to_display(quantity, v);
    let used: Vec<_> = (parts.iter())
        .filter(|(q, _)| along.iter().any(|s| s.forces.get(*q) != 0.0))
        .collect();
    if used.is_empty() {
        return Vec::new();
    }
    let mut lines = Vec::new();
    let mut marks = Vec::new();
    let mut texts = Vec::new();
    for (q, label) in used {
        let r = range(along, *q);
        let text = |v: f64| units.value_text(quantity, v);
        let at = |s: f64| units.value_text(Quantity::Length, s);
        texts.push(format!(
            "{label}: highest {} at {}, lowest {} at {}.",
            text(r.largest),
            at(r.largest_at),
            text(r.smallest),
            at(r.smallest_at)
        ));
        for (v, s) in [(r.largest, r.largest_at), (r.smallest, r.smallest_at)] {
            marks.push(((x(s), y(v)), text(v)));
        }
        lines.push(GraphLine {
            name: (*label).to_string(),
            points: along
                .iter()
                .map(|s| (x(s.s), y(s.forces.get(*q))))
                .collect(),
        });
    }
    vec![
        Block::Graph {
            title,
            x_label: format!(
                "Distance from the start ({})",
                units.unit_label(Quantity::Length)
            ),
            y_label: format!("{name} ({})", units.unit_label(quantity)),
            lines,
            marks,
        },
        Block::Text(texts.join(" ")),
    ]
}

/// The graphs of the beams of a run, empty without beams.
pub fn graphs(project: &Project, results: &RunResults) -> Vec<Block> {
    use BeamQuantity::{MomentY, MomentZ, Pull, ShearY, ShearZ, Torque};
    let Some(t) = results.thin.as_deref() else {
        return Vec::new();
    };
    let all = runs(&t.frames);
    if all.is_empty() {
        return Vec::new();
    }
    let frame_name = |id: FrameId| project.frame(id).map_or("?", |f| f.name.as_str());
    let mut blocks = vec![
        Block::SubHeading("Forces along the beams".into()),
        Block::Text(format!(
            "One set of graphs for each straight row of beams. {} Pull above zero stretches the \
             beam; shear and bending moments are along and about the y and z axes of the \
             cross-section of the first beam named. A graph that would be zero everywhere is \
             left out.",
            if all.len() > MOST_RUNS {
                format!(
                    "Of {} rows, the {MOST_RUNS} with the highest stress.",
                    all.len()
                )
            } else {
                String::new()
            }
        )),
    ];
    for (frame, run, _) in all.into_iter().take(MOST_RUNS) {
        let beams: Vec<String> = run.pieces.iter().map(|p| p.beam.0.to_string()).collect();
        let name = format!(
            "{}, {} {}",
            frame_name(frame.frame),
            if beams.len() == 1 { "beam" } else { "beams" },
            beams.join(", ")
        );
        let along = samples(frame, &run);
        type Kind<'a> = (&'a str, Quantity, &'a [(BeamQuantity, &'a str)]);
        let kinds: [Kind<'_>; 4] = [
            ("Pull", Quantity::Force, &[(Pull, "Pull")]),
            (
                "Shear",
                Quantity::Force,
                &[(ShearY, "Along y"), (ShearZ, "Along z")],
            ),
            (
                "Bending moment",
                Quantity::Moment,
                &[(MomentY, "About y"), (MomentZ, "About z")],
            ),
            ("Torque", Quantity::Moment, &[(Torque, "Torque")]),
        ];
        for (what, quantity, parts) in kinds {
            let title = format!("{name}: {}", what.to_lowercase());
            blocks.extend(graph(project, &along, title, (what, quantity), parts));
        }
    }
    blocks
}

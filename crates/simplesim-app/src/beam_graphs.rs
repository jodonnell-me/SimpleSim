//! "Forces along a beam" (0.9.6, issue #372; docs/UI.md, "Results"): graphs of the pull,
//! shear, bending moment and torque along a selected beam, or along the straight row of beams
//! it is part of, with the highest and lowest value marked. Advanced mode. The numbers are
//! [`simplesim_core::beam_runs`]; choosing a beam is a view choice, not a command.

use egui::{Context, RichText, ScrollArea, Ui, Window};
use simplesim_core::beam_runs::{Run, Sample, range, run_of, samples};
use simplesim_core::run::RunResults;
use simplesim_core::thin_results::{BeamQuantity, FrameResult, ThinResults};
use simplesim_core::{BeamId, DisplayUnits, FrameId, Quantity, StudyItem};

use crate::app::SimpleSimApp;
use crate::diagram::data::{Graph, GraphKind, Series};
use crate::diagram::graph::{self, Mark};
use crate::results::Freshness;

/// The window's title.
pub const TITLE: &str = "Forces along a beam";

const BLUE: [u8; 3] = [40, 100, 200];
const ORANGE: [u8; 3] = [220, 120, 30];
/// Height of one graph (points).
const HEIGHT: f32 = 160.0;

/// The state of the window. A view setting for this session, not saved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BeamGraphs {
    /// The window is open.
    pub open: bool,
    /// The beam chosen.
    pub beam: Option<(FrameId, BeamId)>,
    /// Go on along the straight line into the beams that follow.
    pub whole_line: bool,
}

impl Default for BeamGraphs {
    fn default() -> Self {
        Self {
            open: false,
            beam: None,
            whole_line: true,
        }
    }
}

/// One graph with its marks and the lines written under it.
#[derive(Debug, Clone, PartialEq)]
pub struct BeamGraph {
    /// The lines.
    pub graph: Graph,
    /// The highest and lowest values.
    pub marks: Vec<Mark>,
    /// "Highest 4 N at 0 mm · Lowest -4 N at 500 mm", one per line.
    pub extremes: Vec<String>,
}

/// A graph's kind, title, unit and lines.
type Kind = (
    GraphKind,
    &'static str,
    Quantity,
    &'static [(BeamQuantity, &'static str)],
);

/// The four graphs of a run, in the display units.
pub fn graphs(samples: &[Sample], units: DisplayUnits) -> Vec<BeamGraph> {
    use BeamQuantity::{MomentY, MomentZ, Pull, ShearY, ShearZ, Torque};
    let x = |s: f64| units.to_display(Quantity::Length, s);
    let length = units.unit_label(Quantity::Length);
    let kinds: [Kind; 4] = [
        (GraphKind::Path, "Pull", Quantity::Force, &[(Pull, "Pull")]),
        (
            GraphKind::Shear,
            "Shear",
            Quantity::Force,
            &[(ShearY, "Along y"), (ShearZ, "Along z")],
        ),
        (
            GraphKind::Moment,
            "Bending moment",
            Quantity::Moment,
            &[(MomentY, "About y"), (MomentZ, "About z")],
        ),
        (
            GraphKind::Torque,
            "Torque",
            Quantity::Moment,
            &[(Torque, "Torque")],
        ),
    ];
    (kinds.into_iter())
        .map(|(kind, title, quantity, parts)| {
            let unit = units.unit_label(quantity);
            let value = |v: f64| units.to_display(quantity, v);
            let zero = |q: BeamQuantity| samples.iter().all(|s| s.forces.get(q) == 0.0);
            // A direction with nothing in it is left out when the other one has something.
            let any = parts.iter().any(|(q, _)| !zero(*q));
            let mut marks = Vec::new();
            let mut extremes = Vec::new();
            let series = (parts.iter().enumerate())
                .filter(|(_, (q, _))| !any || !zero(*q))
                .map(|(i, (q, name))| {
                    let named = if parts.len() > 1 {
                        format!("{name}: ")
                    } else {
                        String::new()
                    };
                    if zero(*q) {
                        if any || i == 0 {
                            extremes.push("Zero everywhere.".to_string());
                        }
                    } else {
                        let r = range(samples, *q);
                        let text = |v: f64| units.value_text(quantity, v);
                        let at = |s: f64| units.value_text(Quantity::Length, s);
                        let level = r.largest - r.smallest <= 1e-9 * r.largest.abs();
                        extremes.push(if level {
                            format!("{named}{} everywhere.", text(r.largest))
                        } else {
                            format!(
                                "{named}highest {} at {}, lowest {} at {}.",
                                text(r.largest),
                                at(r.largest_at),
                                text(r.smallest),
                                at(r.smallest_at)
                            )
                        });
                        let marked = [(r.largest, r.largest_at), (r.smallest, r.smallest_at)];
                        for (v, s) in marked.into_iter().take(if level { 1 } else { 2 }) {
                            marks.push(Mark {
                                at: [x(s), value(v)],
                                text: text(v),
                            });
                        }
                    }
                    Series {
                        name: (*name).to_string(),
                        color: if i == 0 { BLUE } else { ORANGE },
                        xs: samples.iter().map(|s| x(s.s)).collect(),
                        points: (samples.iter())
                            .map(|s| Some([x(s.s), value(s.forces.get(*q))]))
                            .collect(),
                        near_boundary: vec![false; samples.len()],
                    }
                })
                .collect();
            BeamGraph {
                graph: Graph {
                    kind,
                    title: title.to_string(),
                    x_label: format!("Distance from the start ({length})"),
                    y_label: format!("{title} ({unit})"),
                    series,
                    note: None,
                },
                marks,
                extremes,
            }
        })
        .collect()
}

/// The beam to show: the chosen one when the results have it, else the first one.
fn chosen(thin: &ThinResults, beam: Option<(FrameId, BeamId)>) -> Option<(&FrameResult, BeamId)> {
    beam.and_then(|(f, b)| {
        thin.frame(f)
            .filter(|x| x.beam(b).is_some())
            .map(|x| (x, b))
    })
    .or_else(|| {
        let f = thin.frames.first()?;
        Some((f, f.beams.first()?.beam))
    })
}

fn name(thin: &ThinResults, frame: FrameId, beam: BeamId) -> String {
    let frame = (thin.item(StudyItem::Frame(frame))).map_or("Frame", |i| i.name.as_str());
    format!("{frame}, beam {}", beam.0)
}

fn point(units: DisplayUnits, p: [f64; 3]) -> String {
    let [x, y, z] = p.map(|v| {
        let v = if v.abs() < 1e-9 { 0.0 } else { v };
        crate::results::plots::format_value(units.to_display(Quantity::Length, v))
    });
    format!("({x}, {y}, {z})")
}

/// Which way an axis of a section points.
fn way(a: [f64; 3]) -> String {
    for (k, name) in ["X", "Y", "Z"].iter().enumerate() {
        if a[k].abs() > 0.999 {
            let sign = if a[k] < 0.0 { "\u{2212}" } else { "+" };
            return format!("{sign}{name}");
        }
    }
    let [x, y, z] = a.map(|v| crate::results::plots::format_value((v * 100.0).round() / 100.0));
    format!("({x}, {y}, {z})")
}

/// What is above the graphs: where the run is, and what the signs mean.
fn about(run: &Run, units: DisplayUnits) -> String {
    let beams: Vec<String> = run.pieces.iter().map(|p| p.beam.0.to_string()).collect();
    format!(
        "{} {} from {} to {}, {} long. y points to {}, z to {}.",
        if beams.len() == 1 { "Beam" } else { "Beams" },
        beams.join(", "),
        point(units, run.start),
        point(units, run.end),
        units.value_text(Quantity::Length, run.length),
        way(run.axes[1]),
        way(run.axes[2]),
    )
}

/// What the signs of the graphs mean.
pub const SIGNS: &str = "Pull above zero stretches the beam. Shear is the force along y or z on \
     a cut, from the part further from the start. A moment about y above zero pulls the +z side; \
     about z above zero it pushes the +y side.";

/// The window's content for `results`.
pub fn body(ui: &mut Ui, state: &mut BeamGraphs, results: &RunResults, units: DisplayUnits) {
    let Some(thin) = results.thin.as_deref() else {
        ui.label("These results have no beams.");
        return;
    };
    let Some((frame, beam)) = chosen(thin, state.beam) else {
        ui.label("These results have no beams.");
        return;
    };
    let mut picked = (frame.frame, beam);
    ui.horizontal(|ui| {
        ui.label("Beam");
        egui::ComboBox::from_id_salt("beam_graphs_beam")
            .width(200.0)
            .selected_text(name(thin, picked.0, picked.1))
            .show_ui(ui, |ui| {
                for f in &thin.frames {
                    for b in &f.beams {
                        let label = name(thin, f.frame, b.beam);
                        ui.selectable_value(&mut picked, (f.frame, b.beam), label);
                    }
                }
            });
        ui.checkbox(&mut state.whole_line, "Go on along the straight line");
    });
    ui.label(RichText::new("Or click a beam in the view.").weak());
    state.beam = Some(picked);
    let Some(frame) = thin.frame(picked.0) else {
        return;
    };
    let Some(run) = run_of(frame, picked.1, state.whole_line) else {
        return;
    };
    ui.label(about(&run, units));
    ui.label(RichText::new(SIGNS).weak());
    let along = samples(frame, &run);
    ScrollArea::vertical()
        .id_salt("beam_graphs_scroll")
        .show(ui, |ui| {
            ui.separator();
            // Two beside two: pull and shear, then moment and torque.
            for pair in graphs(&along, units).chunks(2) {
                ui.columns(pair.len(), |columns| {
                    for (ui, g) in columns.iter_mut().zip(pair) {
                        graph::draw_marked(ui, &g.graph, HEIGHT, &g.marks);
                        for line in &g.extremes {
                            ui.label(line);
                        }
                    }
                });
            }
        });
}

/// Draws the window while it is open. Advanced mode only.
pub fn show(app: &mut SimpleSimApp, ctx: &Context) {
    if !app.beam_graphs.open || app.settings.mode != crate::settings::UiMode::Advanced {
        return;
    }
    let units = app.doc.project().display_units;
    let mut open = true;
    Window::new(TITLE)
        .open(&mut open)
        .default_size([820.0, 640.0])
        .resizable(true)
        .show(ctx, |ui| {
            let current = app.results.freshness() == Freshness::Current;
            match app.results.results() {
                None => {
                    ui.label("Run the study to draw the graphs.");
                }
                Some(_) if !current => {
                    ui.label(
                        RichText::new(crate::results::out_of_date_text(app))
                            .color(ui.visuals().warn_fg_color),
                    );
                }
                Some(results) => body(ui, &mut app.beam_graphs, results, units),
            }
        });
    app.beam_graphs.open = open;
}

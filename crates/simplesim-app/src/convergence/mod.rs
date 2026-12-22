//! Adaptive meshing on screen (docs/UI.md, "0.9.3 — owner decisions 2026-12-21"): the plain
//! result messages in the Results tab, the "Convergence" group with its graph and table of
//! passes, the larger window, and the warnings and marks for a maximum stress that a sharp
//! corner makes unreliable. The rules for what is unreliable are in
//! `simplesim_report::convergence`, so that the window and the PDF never disagree.

pub mod graph;
pub mod marks;

use egui::{Context, Grid, RichText, ScrollArea, Ui, Window, vec2};
use simplesim_core::adaptive::AdaptiveOutcome;
use simplesim_core::report::ComponentQuantity;
use simplesim_core::run::RunResults;
use simplesim_report::convergence as rules;

use crate::app::SimpleSimApp;
use crate::layout::attention_color;
use crate::results::{Freshness, Plot};
use crate::settings::UiMode;

pub use rules::{UNRELIABLE, UNRELIABLE_MARK, unreliable_maximum};

/// Name of the larger window.
pub const TITLE: &str = "Convergence";

/// Shown under out-of-date results of a study that is never re-run by itself.
pub const NO_AUTO_RERUN: &str = "Adaptive meshing studies are not re-run by themselves, because \
                                 the passes take much longer. Press Run.";

/// The value the graph shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Value {
    /// The largest von Mises stress of each pass.
    #[default]
    MaxVonMises,
    /// The largest displacement of each pass.
    MaxDisplacement,
    /// The estimated overall error of each pass, with the target.
    Error,
}

impl Value {
    /// Every value, in list order.
    pub const ALL: [Value; 3] = [Self::MaxVonMises, Self::MaxDisplacement, Self::Error];
}

/// What the graph shows, and whether the larger window is open.
#[derive(Debug, Default)]
pub struct State {
    /// The value chosen in the list.
    pub value: Value,
    /// Number of elements on the horizontal axis instead of the pass number.
    pub by_elements: bool,
    /// The larger window is open.
    pub window: bool,
    /// Nearest mesh node of the ends of the sharp-corner pieces (for the deformed shape).
    pub(crate) marks: marks::Cache,
}

/// True for the plots whose extreme values follow the stress: everything but displacement
/// (also as a component in a coordinate system, `component`), mesh quality and the error
/// estimate.
pub fn follows_stress(plot: Plot, component: Option<ComponentQuantity>) -> bool {
    match plot {
        Plot::Component => component != Some(ComponentQuantity::Displacement),
        Plot::Displacement
        | Plot::DisplacementX
        | Plot::DisplacementY
        | Plot::DisplacementZ
        | Plot::MeshQuality
        | Plot::ErrorEstimate => false,
        _ => true,
    }
}

/// The line "not reliable: sharp corner" for the shown results, when the shown plot follows
/// the stress and their maximum is not reliable.
pub fn shown_warning(app: &SimpleSimApp) -> Option<&'static str> {
    let component = app.results.component().map(|c| c.rc.quantity);
    (app.results.results().is_some_and(unreliable_maximum)
        && follows_stress(app.results.plots().current(), component))
    .then_some(UNRELIABLE)
}

/// True when mesh node `node` of an adaptive result lies at one of its sharp corners:
/// on it, or closer than the distance left out around it.
pub fn at_sharp_corner(results: &RunResults, node: usize) -> bool {
    let (Some(outcome), Some(p)) = (results.adaptive.as_deref(), results.mesh.nodes.get(node))
    else {
        return false;
    };
    // The distance from the node to the line piece a-b (a point when a = b).
    let distance = |a: [f64; 3], b: [f64; 3]| {
        let along: [f64; 3] = std::array::from_fn(|k| b[k] - a[k]);
        let to: [f64; 3] = std::array::from_fn(|k| p[k] - a[k]);
        let length2: f64 = along.iter().map(|v| v * v).sum();
        let t = if length2 > 0.0 {
            (0..3).map(|k| to[k] * along[k]).sum::<f64>() / length2
        } else {
            0.0
        }
        .clamp(0.0, 1.0);
        (0..3)
            .map(|k| (to[k] - t * along[k]).powi(2))
            .sum::<f64>()
            .sqrt()
    };
    outcome.sharp_corners.iter().any(|c| {
        let reach = c.radius.max(AT_CORNER_MM);
        c.pieces.iter().any(|[a, b]| distance(*a, *b) <= reach)
            || distance(c.position, c.position) <= reach
    })
}

/// A node this close to a corner line or point (mm) is on it.
const AT_CORNER_MM: f64 = 1e-6;

/// The warning and the plain result text of an adaptive run, shown high up in the Results
/// tab in both modes. Nothing for other results.
pub fn messages(app: &SimpleSimApp, ui: &mut Ui) {
    let Some(results) = app.results.results() else {
        return;
    };
    let Some(outcome) = results.adaptive.as_deref() else {
        return;
    };
    let dark = app.settings.dark;
    let units = app.doc.project().display_units;
    ui.add_space(4.0);
    if outcome.maximum_is_unreliable() {
        ui.label(
            RichText::new(UNRELIABLE)
                .color(attention_color(dark))
                .strong(),
        );
    }
    let corners: Vec<String> = outcome
        .sharp_corners
        .iter()
        .map(|c| c.message(units))
        .collect();
    let peak = outcome.peak_warning();
    for text in outcome.messages(units) {
        if corners.contains(&text) || peak.as_ref() == Some(&text) {
            ui.label(RichText::new(text).color(attention_color(dark)));
        } else {
            ui.label(text);
        }
    }
}

/// The folded "Convergence" group of the Results tab (Advanced mode): graph and table.
pub fn group(app: &mut SimpleSimApp, ui: &mut Ui) {
    if app.settings.mode != UiMode::Advanced
        || app.results.results().is_none_or(|r| r.adaptive.is_none())
    {
        return;
    }
    let mut header = crate::layout::results_extra::folded(ui, TITLE, "results_convergence");
    if ui.ctx().data(|d| d.get_temp::<bool>(open_id())) == Some(true) {
        header = header.open(Some(true));
    }
    header.show(ui, |ui| {
        contents(app, ui, 220.0);
        if ui.button("Open in a larger window").clicked() {
            app.convergence.window = true;
        }
    });
    ui.separator();
}

fn open_id() -> egui::Id {
    egui::Id::unique("convergence_group_open")
}

/// Opens the folded group in `ctx` (screenshot hook).
pub(crate) fn open_group(ctx: &Context) {
    ctx.data_mut(|d| d.insert_temp(open_id(), true));
}

/// The larger window. It is closed by itself when there is nothing to show, and hides its
/// numbers while the results are out of date.
pub fn window(app: &mut SimpleSimApp, ctx: &Context) {
    if !app.convergence.window {
        return;
    }
    let mut open = true;
    Window::new(TITLE)
        .open(&mut open)
        .collapsible(false)
        .resizable(true)
        .default_size(vec2(760.0, 600.0))
        .show(ctx, |ui| {
            if app.results.freshness() == Freshness::Current {
                ScrollArea::vertical().show(ui, |ui| contents(app, ui, 340.0));
            } else {
                ui.label(crate::results::out_of_date_text(app));
            }
        });
    app.convergence.window = open;
}

/// The value list, the axis switch, the graph and the table of passes.
pub fn contents(app: &mut SimpleSimApp, ui: &mut Ui, graph_height: f32) {
    let Some(outcome) = app
        .results
        .results()
        .and_then(|r| r.adaptive.as_deref())
        .cloned()
    else {
        ui.label("These results were not made with adaptive meshing.");
        return;
    };
    let project = app.doc.project();
    let units = project.display_units;
    let state = &mut app.convergence;
    egui::ComboBox::from_id_salt("convergence_value")
        .selected_text(graph::title(state.value, &outcome, units))
        .width(260.0)
        .show_ui(ui, |ui| {
            for v in Value::ALL {
                ui.selectable_value(&mut state.value, v, graph::title(v, &outcome, units));
            }
        });
    ui.horizontal(|ui| {
        ui.label("Across:");
        ui.selectable_value(&mut state.by_elements, false, "Pass number");
        ui.selectable_value(&mut state.by_elements, true, "Number of elements");
    });
    let width = ui.available_width().clamp(260.0, 900.0);
    let (rect, _) = ui.allocate_exact_size(vec2(width, graph_height), egui::Sense::hover());
    graph::draw(ui, rect, state.value, state.by_elements, &outcome, units);
    table(ui, project, &outcome);
}

fn table(ui: &mut Ui, project: &simplesim_core::Project, outcome: &AdaptiveOutcome) {
    ui.add_space(4.0);
    ScrollArea::horizontal()
        .id_salt("convergence_table_scroll")
        .show(ui, |ui| {
            Grid::new("convergence_table")
                .striped(true)
                .spacing([12.0, 3.0])
                .show(ui, |ui| {
                    for title in rules::table_titles(project, outcome) {
                        ui.label(RichText::new(title.replace(" (", "\n(")).strong().small());
                    }
                    ui.end_row();
                    for row in rules::table_rows(project, outcome) {
                        for cell in row {
                            ui.label(cell);
                        }
                        ui.end_row();
                    }
                });
        });
    if outcome
        .passes
        .iter()
        .any(|p| rules::pass_is_unreliable(outcome, p))
    {
        ui.label(RichText::new(rules::TABLE_FOOTNOTE).weak());
    }
}

#[cfg(test)]
mod tests;

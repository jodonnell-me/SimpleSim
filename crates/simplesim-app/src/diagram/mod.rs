//! Diagram ▾ in the toolbar (`docs/UI.md`, "M6 — full static feature set"):
//!
//! - **Shear and moment between two points**: the shear forces, bending moments, axial
//!   force and torque carried across cuts square to the line A→B (`section_forces` in
//!   `simplesim-core`).
//! - **Graph along a path**: one result along a straight line A→B or a chain of edges
//!   (2D studies), 100 points (`sample_path`).
//!
//! A and B are typed in the display length units, or picked by clicking the part in the
//! results view. A diagram is a view of the results: nothing here is a command, nothing
//! is saved. The window has Export CSV. The numbers are made in [`data`], the drawing is in
//! [`graph`].

pub mod data;
pub mod graph;

use egui::{Context, RichText, ScrollArea, Ui, Window};
use simplesim_core::results_sampling::ResultField;
use simplesim_core::run::{Point, RunResults};
use simplesim_core::{DisplayUnits, Quantity};

use crate::actions::Action;
use crate::app::SimpleSimApp;
use crate::editors::fixture_kinds::tidy;
use crate::results::Freshness;

use data::{Graph, PathOutput, SectionOutput};

/// Which diagram the window makes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiagramKind {
    /// Shear, moment, axial force and torque between two points.
    ShearMoment,
    /// A result along a path.
    Path,
}

/// The path of a path graph.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PathKind {
    /// A straight line from A to B.
    Line,
    /// A chain of edges (2D studies).
    Edges,
}

/// Which end the next click on the part sets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum End {
    /// The start.
    A,
    /// The end.
    B,
}

/// What a diagram window made.
#[derive(Debug, Clone, PartialEq)]
pub enum Output {
    /// Shear and moment.
    Section(SectionOutput),
    /// A path.
    Path(PathOutput),
}

/// The state of the Diagram window. Lives in the app; reset with the project.
#[derive(Debug, Clone)]
pub struct DiagramState {
    /// The window is open.
    pub open: bool,
    /// Which diagram.
    pub kind: DiagramKind,
    /// Point A, typed (display length units).
    pub a: [String; 3],
    /// Point B, typed (display length units).
    pub b: [String; 3],
    /// A click on the part sets this end.
    pub picking: Option<End>,
    /// The result field of a path graph.
    pub field: ResultField,
    /// Straight line or chain of edges.
    pub path: PathKind,
    /// The edge numbers of a chain, typed.
    pub edges: String,
    /// What was made, and for which run.
    pub output: Option<(u64, Output)>,
    /// Why nothing was made (plain English).
    pub message: Option<String>,
}

impl Default for DiagramState {
    fn default() -> Self {
        Self {
            open: false,
            kind: DiagramKind::ShearMoment,
            a: [String::new(), String::new(), String::new()],
            b: [String::new(), String::new(), String::new()],
            picking: None,
            field: ResultField::VonMises,
            path: PathKind::Line,
            edges: String::new(),
            output: None,
            message: None,
        }
    }
}

impl DiagramState {
    /// Forgets everything (another project was opened or started).
    pub fn reset(&mut self) {
        *self = Self::default();
    }
}

/// Reads three typed numbers (display length units) as a point in mm.
pub fn read_point(text: &[String; 3], units: DisplayUnits, name: &str) -> Result<Point, String> {
    let mut p = [0.0; 3];
    for (slot, (t, axis)) in p.iter_mut().zip(text.iter().zip(["X", "Y", "Z"])) {
        let shown: f64 = t
            .trim()
            .parse()
            .ok()
            .filter(|v: &f64| v.is_finite())
            .ok_or_else(|| {
                format!("Type a number for {axis} of point {name}, or click the part to pick it.")
            })?;
        *slot = units.from_display(Quantity::Length, shown);
    }
    Ok(p)
}

/// Writes a point (mm) into the typed fields.
fn write_point(text: &mut [String; 3], units: DisplayUnits, p: Point) {
    for (t, v) in text.iter_mut().zip(p) {
        *t = tidy(units.to_display(Quantity::Length, v));
    }
}

/// Makes the diagram the state asks for.
pub fn make(
    state: &DiagramState,
    results: &RunResults,
    units: DisplayUnits,
) -> Result<Output, String> {
    match state.kind {
        DiagramKind::ShearMoment => {
            let a = read_point(&state.a, units, "A")?;
            let b = read_point(&state.b, units, "B")?;
            data::section_output(results, a, b).map(Output::Section)
        }
        DiagramKind::Path => match state.path {
            PathKind::Line => {
                let a = read_point(&state.a, units, "A")?;
                let b = read_point(&state.b, units, "B")?;
                data::line_output(results, state.field, a, b).map(Output::Path)
            }
            PathKind::Edges => {
                let edges = data::parse_edges(&state.edges)?;
                data::edges_output(results, state.field, &edges).map(Output::Path)
            }
        },
    }
}

/// The graphs of an output.
pub fn graphs(output: &Output, units: DisplayUnits) -> Vec<Graph> {
    match output {
        Output::Section(s) => data::section_graphs(s, units),
        Output::Path(p) => vec![data::path_graph(p, units)],
    }
}

/// The CSV text of an output.
pub fn csv(output: &Output, units: DisplayUnits) -> String {
    match output {
        Output::Section(s) => data::section_csv(s, units),
        Output::Path(p) => data::path_csv(p, units),
    }
}

/// Starts the toolbar action if it belongs to this module.
pub fn handle_action(app: &mut SimpleSimApp, action: Action) -> bool {
    let kind = match action {
        Action::DiagramShearMoment => DiagramKind::ShearMoment,
        Action::DiagramPath => DiagramKind::Path,
        _ => return false,
    };
    if app.results.results().is_none() {
        app.status_note = "Run the study first, then draw a diagram".into();
        return true;
    }
    app.diagram.open = true;
    app.diagram.kind = kind;
    app.diagram.picking = None;
    app.diagram.message = None;
    true
}

/// A click on the part while a point is being picked: puts the point in the field. Returns
/// true when the click was used.
pub fn take_pick(app: &mut SimpleSimApp, point: [f64; 3]) -> bool {
    let Some(end) = app.diagram.picking.take() else {
        return false;
    };
    let units = app.doc.project().display_units;
    match end {
        End::A => write_point(&mut app.diagram.a, units, point),
        End::B => write_point(&mut app.diagram.b, units, point),
    }
    app.diagram.output = None;
    true
}

/// Draws the Diagram window while it is open.
pub fn show(app: &mut SimpleSimApp, ctx: &Context) {
    if !app.diagram.open {
        return;
    }
    let units = app.doc.project().display_units;
    let mut open = true;
    let title = match app.diagram.kind {
        DiagramKind::ShearMoment => "Diagram: shear and moment between two points",
        DiagramKind::Path => "Diagram: graph along a path",
    };
    Window::new(title)
        .open(&mut open)
        .default_size([540.0, 600.0])
        .resizable(true)
        .show(ctx, |ui| body(app, ui, units));
    if !open {
        app.diagram.open = false;
        app.diagram.picking = None;
    }
}

fn point_row(ui: &mut Ui, label: &str, text: &mut [String; 3], units: DisplayUnits) -> bool {
    let mut pick = false;
    ui.horizontal(|ui| {
        ui.label(label);
        for (t, axis) in text.iter_mut().zip(["X", "Y", "Z"]) {
            ui.label(axis);
            ui.add(egui::TextEdit::singleline(t).desired_width(70.0));
        }
        ui.label(units.unit_label(Quantity::Length));
        let pick_button = ui.button("Pick on part");
        pick = crate::ui_help::meta(ui, pick_button, crate::ui_help::more::ids::DIAGRAM_PICK)
            .clicked();
    });
    pick
}

/// Why there is no shear and moment diagram of a fine area.
pub(crate) const ONLY_PART_OF_THE_SECTION: &str = "The fine area holds only part of the cross-section, so its forces are not those of the \
     part. Click \"Full part\" to draw this diagram.";

fn body(app: &mut SimpleSimApp, ui: &mut Ui, units: DisplayUnits) {
    let current = app.results.freshness() == Freshness::Current;
    let Some(results) = app.results.results() else {
        ui.label("Run the study to draw a diagram.");
        return;
    };
    if !current {
        ui.label(
            RichText::new("The results are out of date. Run the study to update them.")
                .color(ui.visuals().warn_fg_color),
        );
    }
    if app.diagram.kind == DiagramKind::ShearMoment && app.results.fine_area().is_some() {
        ui.label(RichText::new(ONLY_PART_OF_THE_SECTION).color(ui.visuals().warn_fg_color));
        return;
    }
    let two_d = results.mesh.is_2d();
    let id = app.results.revision();
    let state = &mut app.diagram;
    if state.output.as_ref().is_some_and(|(o, _)| *o != id) {
        state.output = None;
    }
    match state.kind {
        DiagramKind::ShearMoment => {
            ui.label(
                "Cuts square to the line from A to B, drawn from A to B. A and B are in the 3D \
                 view's coordinates; 2D studies take them onto the shape's plane.",
            );
        }
        DiagramKind::Path => {
            ui.horizontal(|ui| {
                ui.label("Result");
                egui::ComboBox::from_id_salt("diagram_field")
                    .selected_text(state.field.label())
                    .show_ui(ui, |ui| {
                        for f in ResultField::ALL {
                            if f.values(results).is_ok() {
                                ui.selectable_value(&mut state.field, f, f.label());
                            }
                        }
                    });
            });
            if two_d {
                ui.horizontal(|ui| {
                    ui.radio_value(&mut state.path, PathKind::Line, "Straight line A to B");
                    ui.radio_value(&mut state.path, PathKind::Edges, "Chain of edges");
                });
            } else {
                state.path = PathKind::Line;
            }
        }
    }
    let edges = state.kind == DiagramKind::Path && state.path == PathKind::Edges;
    if edges {
        ui.horizontal(|ui| {
            ui.label("Edge numbers");
            ui.add(egui::TextEdit::singleline(&mut state.edges).desired_width(160.0));
        });
        let numbers: Vec<String> = results
            .mesh
            .edge_segs
            .keys()
            .map(|e| e.0.to_string())
            .collect();
        ui.label(
            RichText::new(format!(
                "Edges of this shape: {}. Pick edges that join end to end.",
                numbers.join(", ")
            ))
            .weak(),
        );
    } else {
        if point_row(ui, "A", &mut state.a, units) {
            state.picking = Some(End::A);
        }
        if point_row(ui, "B", &mut state.b, units) {
            state.picking = Some(End::B);
        }
        if let Some(end) = state.picking {
            ui.label(
                RichText::new(format!(
                    "Click the part in the 3D view to set point {}.",
                    if end == End::A { "A" } else { "B" }
                ))
                .color(ui.visuals().hyperlink_color),
            );
        }
    }
    ui.horizontal(|ui| {
        if ui.button("Draw graph").clicked() {
            match make(state, results, units) {
                Ok(output) => {
                    state.output = Some((id, output));
                    state.message = None;
                }
                Err(message) => {
                    state.output = None;
                    state.message = Some(message);
                }
            }
        }
        let has = state.output.is_some();
        if ui
            .add_enabled(has, egui::Button::new("Export CSV…"))
            .on_disabled_hover_text("Draw a graph first")
            .clicked()
            && let Some((_, output)) = &state.output
        {
            let text = csv(output, units);
            let name = match output {
                Output::Section(_) => "shear-and-moment.csv",
                Output::Path(_) => "path-graph.csv",
            };
            export_csv(&mut app.status_note, name, &text);
        }
    });
    if let Some(message) = &state.message {
        ui.label(RichText::new(message).color(ui.visuals().warn_fg_color));
    }
    let Some((_, output)) = &state.output else {
        return;
    };
    ui.separator();
    if let Output::Section(s) = output
        && let Some(f) = s.stations.iter().find_map(|st| st.forces)
    {
        use crate::editors::edges::world_words;
        use simplesim_core::Vec3 as V;
        let w = |p: Point| world_words(V::new(p[0], p[1], p[2]));
        let cross = if s.two_d {
            format!(
                "Shear V1 acts along {} and the bending moment M turns about {}.",
                w(f.axis_1),
                w(f.axis_2)
            )
        } else {
            format!(
                "Shear V1 acts along {} and V2 along {}. Moment M1 turns about {} and M2 \
                 about {} (a shear along {} gives a moment about {}). The axial force acts \
                 along {}.",
                w(f.axis_1),
                w(f.axis_2),
                w(f.axis_1),
                w(f.axis_2),
                w(f.axis_2),
                w(f.axis_1),
                w(f.normal)
            )
        };
        ui.label(RichText::new(cross).weak());
        if s.per_mm {
            ui.label(RichText::new("Plane strain: forces are per mm of thickness.").weak());
        }
    }
    ScrollArea::vertical().show(ui, |ui| {
        for g in graphs(output, units) {
            let height = match g.kind {
                data::GraphKind::Axial | data::GraphKind::Torque => 100.0,
                _ => 150.0,
            };
            graph::draw(ui, &g, height);
            ui.add_space(6.0);
        }
    });
}

/// Asks where to save and writes the CSV; reports in the status line.
fn export_csv(note: &mut String, name: &str, text: &str) {
    let Some(path) = rfd::FileDialog::new()
        .add_filter("CSV file", &["csv"])
        .set_file_name(name)
        .save_file()
    else {
        return;
    };
    *note = match std::fs::write(&path, text) {
        Ok(()) => format!("Exported {}", path.display()),
        Err(e) => format!("Could not write '{}': {e}", path.display()),
    };
}

#[cfg(test)]
pub(crate) mod tests;

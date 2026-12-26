//! The Results tab of a study with several parts or connectors (0.9.4): "Show results for",
//! the values per part, the forces in joints and connectors, the check of pins and bolts,
//! what is not reliable and every note of the solver. Notes are shown whole.

use std::sync::Arc;

use egui::{CollapsingHeader, ComboBox, RichText, Ui};
use simplesim_core::assembly_results::{
    AssemblyResults, AtNode, ConnectorResult, FASTENER_FORMULA, FASTENER_LIMITS, FASTENER_SOURCE,
    JointMethod, JointResult, PartResult,
};
use simplesim_core::noise::JointNoise;
use simplesim_core::run::RunResults;
use simplesim_core::{DisplayUnits, Quantity};

use crate::app::SimpleSimApp;

/// The title of the box that limits the plot to one part.
pub const SHOW_FOR: &str = "Show results for";

fn shared(app: &SimpleSimApp) -> Option<Arc<RunResults>> {
    let results = app.results.shared_results()?;
    results.assembly.as_ref()?;
    Some(results)
}

/// "Show results for", above the plot's summary. Nothing for one part.
pub fn part_choice(app: &mut SimpleSimApp, ui: &mut Ui) {
    let Some(results) = shared(app) else {
        return;
    };
    let Some(assembly) = &results.assembly else {
        return;
    };
    if results.mesh.parts.len() < 2 {
        return;
    }
    let mut chosen = app.results.shown_part();
    let name = |id| (assembly.part(id)).map_or_else(String::new, |p: &PartResult| p.name.clone());
    ui.label(SHOW_FOR);
    ComboBox::from_id_salt("results_show_for")
        .width(180.0)
        .selected_text(chosen.map_or_else(|| "All parts".to_string(), name))
        .show_ui(ui, |ui| {
            ui.selectable_value(&mut chosen, None, "All parts");
            for p in &assembly.parts {
                ui.selectable_value(&mut chosen, Some(p.part), &p.name);
            }
        });
    app.results.show_part(chosen);
}

/// A vector and its size: "12 N (X 0 N, Y 0 N, Z -12 N)".
fn vector(units: DisplayUnits, q: Quantity, v: [f64; 3]) -> String {
    let size = v.iter().map(|c| c * c).sum::<f64>().sqrt();
    let [x, y, z] = v.map(|c| units.value_text(q, c));
    format!("{} (X {x}, Y {y}, Z {z})", units.value_text(q, size))
}

fn stress(units: DisplayUnits, at: Option<AtNode>) -> Option<String> {
    at.map(|a| units.value_text(Quantity::Stress, a.value))
}

fn row(ui: &mut Ui, label: &str, value: impl Into<String>) {
    ui.label(format!("{label}: {}", value.into()));
}

fn part_block(ui: &mut Ui, units: DisplayUnits, p: &PartResult) {
    ui.label(RichText::new(&p.name).strong());
    row(ui, "Material", &p.material);
    if p.mass > 0.0 {
        row(ui, "Mass", units.value_text(Quantity::Mass, p.mass));
    }
    if let Some(s) = stress(units, p.highest_stress) {
        row(ui, "Highest stress", s);
    }
    match stress(units, p.highest_stress_elsewhere) {
        Some(s) => row(ui, "Highest away from joints and connectors", s),
        None => {
            ui.label("Highest away from joints and connectors: the whole part is near one.");
        }
    }
    if let Some(f) = p.lowest_factor_of_safety {
        row(ui, "Lowest factor of safety", format!("{:.2}", f.value));
    }
    if let Some(f) = p.lowest_factor_of_safety_elsewhere {
        row(
            ui,
            "Lowest away from joints and connectors",
            format!("{:.2}", f.value),
        );
    }
    if let Some(d) = p.largest_displacement {
        row(
            ui,
            "Largest displacement",
            units.value_text(Quantity::Length, d.value),
        );
    }
    if let Some(e) = p.error_percent {
        row(ui, "Estimated error", format!("{e:.1} %"));
    }
    ui.add_space(4.0);
}

fn joint_block(ui: &mut Ui, units: DisplayUnits, noise: JointNoise, j: &JointResult) {
    ui.label(RichText::new(&j.name).strong());
    let how = match j.method {
        JointMethod::SharedMesh => "one shared mesh",
        JointMethod::Tied => "two meshes tied by calculation",
    };
    row(ui, "Kind", format!("{}, {how}", j.kind.label()));
    let first = &j.names[0];
    row(
        ui,
        &format!("Force on '{first}'"),
        vector(units, Quantity::Force, noise.force(j.force)),
    );
    row(
        ui,
        "Moment",
        vector(units, Quantity::Moment, noise.moment(j.moment)),
    );
    match j.length {
        Some(l) => row(ui, "Joined length", units.value_text(Quantity::Length, l)),
        None if j.area > 0.0 => row(ui, "Joined area", units.value_text(Quantity::Area, j.area)),
        None => {}
    }
    if let Some(d) = j.distance {
        row(
            ui,
            "Distance of the middles",
            units.value_text(Quantity::Length, d),
        );
    }
    row(ui, "Largest gap", units.value_text(Quantity::Length, j.gap));
    if let Some(p) = j.pulls {
        ui.label(format!(
            "Pulls apart over {}, up to {}. Real faces would open there.",
            units.value_text(Quantity::Area, p.area),
            units.value_text(Quantity::Stress, p.stress)
        ));
    }
    ui.add_space(4.0);
}

fn connector_block(
    ui: &mut Ui,
    units: DisplayUnits,
    noise: JointNoise,
    a: &AssemblyResults,
    c: &ConnectorResult,
) {
    ui.label(RichText::new(&c.name).strong());
    if let Some(f) = c.tightening {
        row(ui, "Tightening force", units.value_text(Quantity::Force, f));
    }
    if let Some(f) = c.pull {
        let way = if f < 0.0 { " (pushed)" } else { "" };
        row(
            ui,
            "Pull along it",
            format!("{}{way}", units.value_text(Quantity::Force, f)),
        );
    }
    if let Some(d) = c.length_change {
        row(ui, "Length change", units.value_text(Quantity::Length, d));
    }
    if let Some(v) = c.shear() {
        row(ui, "Shear", units.value_text(Quantity::Force, v));
    }
    if let Some(v) = c.bending() {
        row(ui, "Bending", units.value_text(Quantity::Moment, v));
    }
    if let Some(v) = c.torque() {
        row(ui, "Torque", units.value_text(Quantity::Moment, v));
    }
    if let Some(check) = c.check {
        row(
            ui,
            "Combined stress",
            units.value_text(Quantity::Stress, check.stress),
        );
        match (check.yield_strength, check.factor_of_safety) {
            (Some(y), Some(f)) => {
                row(ui, "Yield strength", units.value_text(Quantity::Stress, y));
                row(ui, "Factor of safety", format!("{f:.2}"));
            }
            _ => {
                ui.label("No yield strength, so no factor of safety.");
            }
        }
    }
    for end in &c.ends {
        let on = end
            .part
            .and_then(|p| a.part(p))
            .map_or("the ground", |p| p.name.as_str());
        row(
            ui,
            &format!("Force on '{on}'"),
            vector(units, Quantity::Force, noise.force(end.force)),
        );
        row(
            ui,
            "Moment",
            vector(units, Quantity::Moment, noise.moment(end.moment)),
        );
    }
    ui.add_space(4.0);
}

/// The groups below the plot's summary.
pub fn groups(app: &mut SimpleSimApp, ui: &mut Ui) {
    let Some(results) = shared(app) else {
        return;
    };
    let Some(a) = &results.assembly else {
        return;
    };
    let units = app.doc.project().display_units;
    // What is only rounding in the forces reads 0, as in the report.
    let noise = JointNoise::of(a, &results.mesh.nodes);
    // With shells and beams the parts' own numbers know the peaks between the nodes of beams.
    let elsewhere = match &results.thin {
        Some(t) => (t.highest_stress_away_from_joints()).map(|p| (p.value, None)),
        None => (a.highest_stress_elsewhere).map(|at| (at.value, Some(at.node))),
    };
    if let Some((value, node)) = elsewhere {
        let part = node
            .and_then(|n| a.part_of_node(n))
            .map(|p| p.name.clone())
            .or_else(|| {
                let t = results.thin.as_ref()?;
                let item = (t.items.iter())
                    .find(|i| i.highest_stress_elsewhere.map(|p| p.value) == Some(value))?;
                Some(item.name.clone())
            })
            .map_or_else(String::new, |name| format!(" in '{name}'"));
        ui.label(format!(
            "Highest stress away from joints and connectors: {}{part}",
            units.value_text(Quantity::Stress, value)
        ));
    }
    let group = |ui: &mut Ui, title: String, add: &mut dyn FnMut(&mut Ui)| {
        CollapsingHeader::new(title.clone())
            .id_salt((
                "results_assembly",
                title.split(' ').next().unwrap_or("").to_owned(),
            ))
            .default_open(true)
            .show(ui, |ui| add(ui));
    };
    if results.mesh.parts.len() > 1 {
        group(ui, format!("Parts ({})", a.parts.len()), &mut |ui| {
            for p in &a.parts {
                part_block(ui, units, p);
            }
        });
    }
    if !a.joints.is_empty() {
        group(ui, format!("Joints ({})", a.joints.len()), &mut |ui| {
            for j in &a.joints {
                joint_block(ui, units, noise, j);
            }
        });
    }
    if !a.connectors.is_empty() {
        group(
            ui,
            format!("Connectors ({})", a.connectors.len()),
            &mut |ui| {
                for c in &a.connectors {
                    connector_block(ui, units, noise, a, c);
                }
                if a.connectors.iter().any(|c| c.check.is_some()) {
                    ui.label(RichText::new("How pins and bolts are checked").strong());
                    ui.label(FASTENER_FORMULA);
                    ui.label(RichText::new(FASTENER_SOURCE).weak());
                    ui.label(FASTENER_LIMITS);
                }
            },
        );
    }
    // With shells or beams the line goes with their warnings (`results_thin`).
    if results.thin.is_none() {
        crate::layout::results_thin::units_line(app, ui);
    }
    if !a.unreliable.is_empty() {
        group(
            ui,
            format!("Not reliable ({})", a.unreliable.len()),
            &mut |ui| {
                ui.label("The stress is not reliable at these places:");
                for area in &a.unreliable {
                    ui.label(format!("\u{2022} {}", area.text));
                }
            },
        );
    }
    let notes: Vec<&String> = (a.notes.iter())
        .filter(|n| crate::layout::results_thin::note_shown(app, n))
        .collect();
    if !notes.is_empty() {
        group(ui, format!("Notes ({})", notes.len()), &mut |ui| {
            for note in &notes {
                ui.label(format!("\u{2022} {note}"));
            }
        });
    }
    ui.separator();
}

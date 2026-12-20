//! The `SIMPLESIM_EDITOR` screenshot hook: `SIMPLESIM_EDITOR=hinge simplesim --screenshot
//! out.bmp file.ssim` draws the 3D view with the symbols of the item the editor makes and
//! the editor panel at the left, drawn by the same code as the window.
//!
//! The value is one of `hinge`, `displacement`, `elastic`, `torque`, `bearing`, `remote`,
//! `pressure-equation` (a pressure `0.1 + 0.02*z` on the side faces, coloured by the formula),
//! `centrifugal-2d` (the flat view of a 2D example with a 3000 rpm spin), `centrifugal` (3000 rpm about the first round face's axis), `cylindrical` (the first round
//! face held radially and turned 5 degrees),
//! `edge` (a set movement "no movement in Z" on an edge of the part, with the part's
//! edges drawn for picking and that edge picked), `direction` (the material direction
//! editor, with its arrows), `orthotropic` (the orthotropic material editor) or
//! `freeparts` (the Run ▾ choices). For `edge` the hook picks the longest CAD edge
//! nearest the middle height of the part (NAFEMS LE10: the line EE'). The hook
//! picks a face for you (the first round face for hinge, torque and bearing; the top
//! flat face for the others), fills in example values, adds the item to the study so that
//! its symbol is drawn, and shows the editor open on that item. It needs a project with a
//! study and a part.

use std::path::Path;
use std::sync::Arc;

use egui::{Color32, Frame, UiBuilder};
use simplesim_core::{Face, FaceId, FaceKind, Project};

use crate::editors::fixture_kinds::SpringBasis;
use crate::editors::{
    CentrifugalEditor, CylindricalEditor, DirectionEditor, Editor, FixtureChoice,
    FixtureKindEditor, LoadChoice, LoadEditor, LoadKindChoice, LoadKindEditor, RemoteEditor,
    cylindrical::MoveChoice, fixture_kinds,
};
use crate::screenshot::{self, HEIGHT, Loaded, WIDTH};
use crate::view3d::widget::ViewInput;
use crate::view3d::{PartDisplay, ViewState, symbols_for};

/// Width of the editor panel in the picture (pixels).
const PANEL_WIDTH: f32 = 330.0;

/// The first face of the part for which `want` is true.
fn first_face(
    project: &Project,
    part: simplesim_core::PartId,
    want: impl Fn(&Face) -> bool,
) -> Option<FaceId> {
    project
        .part(part)?
        .faces
        .iter()
        .find(|f| want(f))
        .map(|f| f.id)
}

/// Builds the editor the hook names, with a face picked and example values filled in.
pub fn build_editor(project: &Project, text: &str) -> Result<Editor, String> {
    let study = project.studies.first().ok_or("The project has no study.")?;
    let part = study.part.ok_or("The study has no part.")?;
    let round = || {
        first_face(project, part, fixture_kinds::is_round)
            .ok_or_else(|| "The part has no round face for this editor.".to_string())
    };
    // The smallest round face: a hole, whose symbols stand clear of the part.
    let hole = || {
        project
            .part(part)
            .and_then(|p| {
                p.faces
                    .iter()
                    .filter(|f| fixture_kinds::is_round(f))
                    .min_by(|a, b| {
                        a.radius
                            .unwrap_or(f64::MAX)
                            .total_cmp(&b.radius.unwrap_or(f64::MAX))
                    })
                    .map(|f| f.id)
            })
            .ok_or_else(|| "The part has no round face for this editor.".to_string())
    };
    // The flat face that points most upwards (the top), so its symbol is seen.
    let flat = || {
        project
            .part(part)
            .and_then(|p| {
                p.faces
                    .iter()
                    .filter(|f| f.kind == FaceKind::Plane)
                    .max_by(|a, b| {
                        let z = |f: &Face| f.normal.map_or(-2.0, |n| n.z);
                        z(a).total_cmp(&z(b))
                    })
                    .map(|f| f.id)
            })
            .ok_or_else(|| "The part has no flat face for this editor.".to_string())
    };
    match text.trim() {
        "hinge" => {
            let mut e = FixtureKindEditor::new(project, study, FixtureChoice::Hinge);
            e.faces.insert(round()?);
            Ok(Editor::FixtureKind(e))
        }
        "displacement" => {
            let mut e = FixtureKindEditor::new(project, study, FixtureChoice::Displacement);
            e.faces.insert(flat()?);
            e.displacement.on = [true, false, true];
            e.displacement.text = ["0.5".into(), String::new(), "0".into()];
            Ok(Editor::FixtureKind(e))
        }
        "elastic" => {
            let mut e = FixtureKindEditor::new(project, study, FixtureChoice::Elastic);
            e.faces.insert(flat()?);
            e.spring.basis = SpringBasis::PerArea;
            e.spring.text = "50".into();
            Ok(Editor::FixtureKind(e))
        }
        "torque" => {
            let mut e = LoadKindEditor::new(project, study, LoadKindChoice::Torque);
            e.faces.insert(round()?);
            e.torque = "50".into();
            Ok(Editor::LoadKind(e))
        }
        "bearing" => {
            let mut e = LoadKindEditor::new(project, study, LoadKindChoice::Bearing);
            e.faces.insert(round()?);
            e.force = ["100".into(), String::new(), String::new()];
            Ok(Editor::LoadKind(e))
        }
        "pressure-equation" => {
            let mut e = LoadEditor::new(project, study, LoadChoice::Pressure);
            e.value = "0.1 + 0.02*z".into();
            // The side faces (their normals are level), so the colours change up the part.
            let sides: Vec<FaceId> = project
                .part(part)
                .map(|p| {
                    p.faces
                        .iter()
                        .filter(|f| f.normal.is_some_and(|n| n.z.abs() < 0.5))
                        .map(|f| f.id)
                        .collect()
                })
                .unwrap_or_default();
            if sides.is_empty() {
                e.faces.insert(flat()?);
            }
            e.faces.extend(sides);
            Ok(Editor::Load(e))
        }
        "centrifugal" => {
            let mut e = CentrifugalEditor::new(project, study);
            e.faces.insert(hole()?);
            e.rpm = "3000".into();
            Ok(Editor::Centrifugal(e))
        }
        "cylindrical" => {
            let mut e = CylindricalEditor::new(project, study);
            e.faces.insert(hole()?);
            e.rows[1].choice = MoveChoice::Given;
            e.rows[1].text = "5".into();
            Ok(Editor::Cylindrical(e))
        }
        "remote" => {
            let mut e = RemoteEditor::new(project, study);
            e.faces.insert(round()?);
            // A point just above the middle of the top face, so the line to the round face
            // is seen next to the part.
            let top = flat()?;
            let c = project
                .part(part)
                .and_then(|p| p.faces.iter().find(|f| f.id == top))
                .map_or([0.0; 3], |f| [f.centroid.x, f.centroid.y, f.centroid.z]);
            e.point = [
                format!("{:.1}", c[0]),
                format!("{:.1}", c[1]),
                format!("{}", c[2] + 12.0),
            ];
            e.force = ["0".into(), "0".into(), "-500".into()];
            e.moment = ["0".into(), "20000".into(), "0".into()];
            Ok(Editor::Remote(e))
        }
        "edge" => {
            let mut e = FixtureKindEditor::new(project, study, FixtureChoice::Displacement);
            e.edges.insert(edge_to_show(project, part)?);
            e.displacement.on = [false, false, true];
            e.displacement.text = [String::new(), String::new(), "0".into()];
            Ok(Editor::FixtureKind(e))
        }
        "direction" => {
            // Direction 1 along Y (layers stacked in Z), so the arrows differ from the default.
            let mut e = DirectionEditor::new(project, study);
            e.direction1 = simplesim_core::PartAxis::Y;
            Ok(Editor::Direction(Box::new(e)))
        }
        other => Err(format!(
            "'{other}' is not understood. Use hinge, displacement, elastic, torque, bearing, \
             remote, pressure-equation, centrifugal, cylindrical, edge, direction, orthotropic \
             or freeparts."
        )),
    }
}

/// The CAD edge the `edge` picture holds: the longest edge of the part (to 1e-5), and of
/// those the one whose middle is nearest the middle height of the part.
fn edge_to_show(
    project: &Project,
    part: simplesim_core::PartId,
) -> Result<simplesim_core::PartEdgeId, String> {
    let edges = &project.part(part).ok_or("The study has no part.")?.edges;
    let longest = edges.iter().map(|e| e.length).fold(0.0_f64, f64::max);
    let (lo, hi) = edges
        .iter()
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), e| {
            (lo.min(e.midpoint.z), hi.max(e.midpoint.z))
        });
    let middle = 0.5 * (lo + hi);
    edges
        .iter()
        // Within 1e-5: a curve made by splitting a face (LE10's EE') is a few micrometres
        // shorter than the original arcs.
        .filter(|e| e.length >= longest * (1.0 - 1e-5))
        .min_by(|a, b| {
            (a.midpoint.z - middle)
                .abs()
                .total_cmp(&(b.midpoint.z - middle).abs())
        })
        .map(|e| e.id)
        .ok_or_else(|| {
            "The part's edges are not known (a file from before format 5). Replace the part \
             with its CAD file first."
                .to_string()
        })
}

fn study_of(project: &Project) -> Option<&simplesim_core::Study> {
    project.studies.first()
}

/// `SIMPLESIM_EDITOR=orthotropic` (the orthotropic material editor) or `freeparts` (the
/// "Parts without enough fixtures" choices of the Run ▾ menu) beside the plain 3D view.
fn run_panel(out: &Path, loaded: Loaded, which: &str) -> Result<(), String> {
    let display = loaded
        .part
        .as_ref()
        .map(|(_, m)| PartDisplay::new(Arc::clone(m)));
    let part = loaded
        .part
        .as_ref()
        .zip(display.as_ref())
        .map(|((id, _), d)| (*id, d));
    let symbols = Vec::new();
    let input = ViewInput {
        part,
        symbols: &symbols,
        dark: false,
        message: part.is_none().then(|| ("No part yet.".to_string(), false)),
    };
    let (device, queue) = screenshot::headless_device()?;
    let mut view = ViewState::new();
    let mut image = screenshot::render_image(&mut view, &input, &device, &queue, [WIDTH, HEIGHT])?;
    let units = loaded.doc.project().display_units;
    let setting = loaded
        .doc
        .active_study()
        .map(|s| s.solver_settings.free_parts)
        .unwrap_or_default();
    let mut draft = crate::editors::orthotropic::OrthoDraft::from_orthotropic(
        &simplesim_core::Orthotropic {
            e1: 12000.0,
            e2: 800.0,
            e3: 600.0,
            g12: 700.0,
            g13: 650.0,
            g23: 80.0,
            nu12: 0.37,
            nu13: 0.4,
            nu23: 0.45,
        },
        units,
    );
    screenshot::draw_overlay(&mut image, &device, &queue, |ui, screen| {
        let rect = egui::Rect::from_min_max(
            screen.min,
            egui::pos2(screen.min.x + PANEL_WIDTH + 40.0, screen.max.y),
        );
        ui.scope_builder(UiBuilder::new().max_rect(rect), |ui| {
            Frame::NONE
                .fill(Color32::from_gray(245))
                .inner_margin(8)
                .show(ui, |ui| {
                    ui.set_min_size(rect.size() - egui::vec2(16.0, 16.0));
                    if which == "orthotropic" {
                        ui.label(egui::RichText::new("New orthotropic material").strong());
                        crate::editors::orthotropic::draw(ui, &mut draft, units);
                    } else {
                        ui.label(egui::RichText::new(crate::layout::free_parts::HEADING).strong());
                        for choice in crate::layout::free_parts::CHOICES {
                            let _ = ui.radio(
                                setting == choice,
                                crate::layout::free_parts::choice_label(choice),
                            );
                            ui.label(
                                egui::RichText::new(crate::layout::free_parts::choice_hint(choice))
                                    .weak(),
                            );
                        }
                    }
                });
        });
    })?;
    std::fs::write(out, screenshot::bmp_bytes(&image))
        .map_err(|e| format!("Could not write '{}': {e}", out.display()))
}

/// Makes the picture and writes it to `out`.
pub(crate) fn run(out: &Path, mut loaded: Loaded, text: &str) -> Result<(), String> {
    // A spinning 2D study: the flat view with the centrifugal load's symbol (axisymmetric:
    // the symmetry axis; plane: a curved arrow). Needs a project whose study is 2D.
    if text.trim() == "centrifugal-2d" {
        return crate::screenshot2d::run(out, loaded, "spin");
    }
    if matches!(text.trim(), "orthotropic" | "freeparts") {
        return run_panel(out, loaded, text.trim());
    }
    let mut editor = build_editor(loaded.doc.project(), text)?;
    let study = loaded
        .doc
        .active_study()
        .ok_or("The project has no study.")?
        .clone();
    // Add the item, so that its symbol is drawn, then open the editor on it.
    let command = editor
        .verdict(loaded.doc.project(), &study)?
        .ok_or("The editor made no command.")?;
    loaded.doc.apply(command).map_err(|e| e.to_string())?;
    let project = loaded.doc.project();
    let added = match &editor {
        Editor::FixtureKind(_) => project
            .fixture_cells
            .iter()
            .flat_map(|c| c.fixtures.iter())
            .last()
            .and_then(|f| FixtureKindEditor::edit(project, f))
            .map(Editor::FixtureKind),
        Editor::Cylindrical(_) => project
            .fixture_cells
            .iter()
            .flat_map(|c| c.fixtures.iter())
            .last()
            .and_then(|f| CylindricalEditor::edit(project, f))
            .map(Editor::Cylindrical),
        Editor::Centrifugal(_) => project
            .load_cells
            .iter()
            .flat_map(|c| c.loads.iter())
            .last()
            .zip(study_of(project))
            .and_then(|(l, s)| CentrifugalEditor::edit(project, s, l))
            .map(Editor::Centrifugal),
        Editor::Load(_) => project
            .load_cells
            .iter()
            .flat_map(|c| c.loads.iter())
            .last()
            .zip(study_of(project))
            .and_then(|(l, s)| LoadEditor::edit(project, s, l))
            .map(Editor::Load),
        Editor::Direction(_) => {
            study_of(project).map(|s| Editor::Direction(Box::new(DirectionEditor::new(project, s))))
        }
        _ => project
            .load_cells
            .iter()
            .flat_map(|c| c.loads.iter())
            .last()
            .and_then(|l| {
                LoadKindEditor::edit(project, l)
                    .map(Editor::LoadKind)
                    .or_else(|| RemoteEditor::edit(project, l).map(Editor::Remote))
            }),
    };
    if let Some(added) = added {
        editor = added;
    }

    let display = loaded
        .part
        .as_ref()
        .map(|(_, m)| PartDisplay::new(Arc::clone(m)));
    let part = loaded
        .part
        .as_ref()
        .zip(display.as_ref())
        .map(|((id, _), d)| (*id, d));
    // The direction picture shows only its own arrows, not the fixtures and loads.
    let mut symbols = match (&part, loaded.doc.active_study()) {
        (Some((id, d)), Some(study)) if !matches!(editor, Editor::Direction(_)) => {
            symbols_for(loaded.doc.project(), study, *id, d)
        }
        _ => Vec::new(),
    };
    if let (Editor::Direction(d), Some((_, display))) = (&editor, &part) {
        symbols.extend(crate::editors::direction::arrows(
            d,
            loaded.doc.project(),
            display.center,
        ));
    }
    let input = ViewInput {
        part,
        symbols: &symbols,
        dark: false,
        message: part.is_none().then(|| ("No part yet.".to_string(), false)),
    };
    // A support on edges: the part's edges drawn for picking, the picked ones marked.
    let edge_overlay = match (&editor, &part, editor.edge_picks()) {
        (Editor::FixtureKind(_), Some((id, d)), Some(picked)) if !picked.is_empty() => {
            let shown = loaded
                .doc
                .project()
                .part(*id)
                .ok_or("The study has no part.")?;
            let topology = simplesim_mesh::solid_topology(shown).map_err(|e| e.to_string())?;
            let mut o = crate::measure::overlay::Overlay::new(*id, &topology, d.radius);
            o.vertices.clear();
            o.picked = picked
                .iter()
                .map(|e| simplesim_mesh::Pick::Edge(e.0))
                .collect();
            Some(o)
        }
        _ => None,
    };
    // A formula in a Pressure editor colours the picked faces; its range is read under the box.
    let preview = match (&mut editor, &part) {
        (Editor::Load(e), Some((_, d))) => {
            crate::editors::preview::for_load_editor(e, loaded.doc.project(), d).map(
                |(preview, range)| {
                    e.range = Some(range);
                    preview
                },
            )
        }
        _ => None,
    };
    let (device, queue) = screenshot::headless_device()?;
    let mut view = ViewState::new();
    view.preview = preview;
    if edge_overlay.is_some() {
        // Look at the outside of the part from low down, so a line on its side is seen.
        view.request_view(glam::Vec3::new(1.0, 0.45, 0.5), glam::Vec3::Z);
    }
    let mut image = screenshot::render_image(&mut view, &input, &device, &queue, [WIDTH, HEIGHT])?;
    let doc = &loaded.doc;
    let size = display.as_ref().map_or(1.0, |d| d.radius);
    screenshot::draw_overlay(&mut image, &device, &queue, |ui, screen| {
        let view_rect = egui::Rect::from_min_max(screen.min, screen.max);
        if let Some(o) = &edge_overlay {
            crate::measure::overlay::draw(
                ui.painter(),
                &view.camera,
                view_rect,
                WIDTH as f32 / HEIGHT as f32,
                o,
                false,
            );
        }
        crate::view3d::symbols::draw_labels(
            ui.painter(),
            &view.camera,
            view_rect,
            WIDTH as f32 / HEIGHT as f32,
            &symbols,
            size,
            false,
        );
        let rect = egui::Rect::from_min_max(
            screen.min,
            egui::pos2(screen.min.x + PANEL_WIDTH, screen.max.y),
        );
        ui.scope_builder(UiBuilder::new().max_rect(rect), |ui| {
            Frame::NONE
                .fill(Color32::from_gray(245))
                .inner_margin(8)
                .show(ui, |ui| {
                    ui.set_min_size(rect.size() - egui::vec2(16.0, 16.0));
                    let study = doc.active_study();
                    let verdict = match study {
                        Some(s) => editor.verdict(doc.project(), s),
                        None => Err("Add a study first.".to_owned()),
                    };
                    editor.draw(
                        doc.project(),
                        study,
                        ui,
                        crate::settings::UiMode::Advanced,
                        &verdict,
                    );
                });
        });
    })?;
    std::fs::write(out, screenshot::bmp_bytes(&image))
        .map_err(|e| format!("Could not write '{}': {e}", out.display()))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::document::Document;
    use simplesim_core::{Axis, Vec3};

    fn doc() -> Document {
        let face = |id: u32, round: bool| Face {
            id: FaceId(id),
            kind: if round {
                FaceKind::Cylinder
            } else {
                FaceKind::Plane
            },
            area: 100.0,
            centroid: Vec3::new(0.0, 0.0, 0.0),
            normal: (!round).then(|| Vec3::new(0.0, 0.0, 1.0)),
            axis: round.then(|| Axis {
                origin: Vec3::new(0.0, 0.0, 0.0),
                direction: Vec3::new(0.0, 1.0, 0.0),
            }),
            radius: round.then_some(4.0),
            fingerprint: format!("face {id}"),
        };
        let mut doc = Document::new();
        crate::import::add_part(
            &mut doc,
            "block.step",
            b"x".to_vec(),
            vec![face(1, false), face(2, true)],
        )
        .unwrap();
        doc
    }

    #[test]
    fn every_hook_value_builds_an_editor_that_can_be_applied() {
        for name in [
            "hinge",
            "displacement",
            "elastic",
            "torque",
            "bearing",
            "remote",
        ] {
            let doc = doc();
            let editor = build_editor(doc.project(), name).unwrap();
            let study = doc.active_study().unwrap();
            assert!(
                matches!(editor.verdict(doc.project(), study), Ok(Some(_))),
                "{name}"
            );
        }
        assert!(
            build_editor(doc().project(), "spin")
                .err()
                .unwrap()
                .contains("'spin'")
        );
    }
}

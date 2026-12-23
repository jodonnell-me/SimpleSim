//! The Hot spots list of the Results tab: the highest (or, for the factor of safety and
//! the most negative principal values, the lowest) nodal values of the shown plot, kept
//! apart from each other. Clicking a row pins the spot with its number and turns the view
//! to it.
//!
//! The search is [`simplesim_core::hot_spots`]; this module turns it into rows and decides
//! how the camera moves. A view of a run: no command, nothing saved.

use egui::{Color32, FontId, Painter, Rect, Stroke, pos2};
use glam::Vec3;
use simplesim_core::Project;
use simplesim_core::hot_spots::{Extreme, HotSpot, hot_spots};
use simplesim_core::run::RunResults;
use simplesim_core::stress::FosCriterion;

use super::plots::{self, Plot};
use crate::view3d::{Camera, ViewState};

/// How many rows the list shows at first.
pub const DEFAULT_ROWS: usize = 5;
/// The most rows the list can show ("more ▾").
pub const MAX_ROWS: usize = 20;
/// How many rows "more" adds.
pub const MORE_STEP: usize = 5;

/// The list's own state (a view setting for this session, not saved).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HotState {
    /// How many rows to show, 5 to 20.
    pub rows: usize,
    /// The row (1 for the top row) whose pin is drawn.
    pub pin: Option<usize>,
    /// The end the user chose with the choice above the list. `None` keeps the plot's own
    /// end ([`extreme_for`]). Only plots that [`offers_choice`] follow it.
    pub chosen: Option<Extreme>,
}

impl Default for HotState {
    fn default() -> Self {
        Self {
            rows: DEFAULT_ROWS,
            pin: None,
            chosen: None,
        }
    }
}

impl HotState {
    /// Shows more rows (up to [`MAX_ROWS`]).
    pub fn more(&mut self) {
        self.rows = (self.rows + MORE_STEP).min(MAX_ROWS);
    }

    /// Shows fewer rows (down to [`DEFAULT_ROWS`]).
    pub fn fewer(&mut self) {
        self.rows = self.rows.saturating_sub(MORE_STEP).max(DEFAULT_ROWS);
        if self.pin.is_some_and(|p| p > self.rows) {
            self.pin = None;
        }
    }
}

/// Which end of the plot is hot: the lowest values for the factor of safety (the value to
/// watch) and for the most negative principal stress and strain; the highest otherwise.
pub fn extreme_for(plot: Plot) -> Extreme {
    match plot {
        Plot::FactorOfSafety | Plot::PrincipalP3 | Plot::PrincipalE3 => Extreme::Smallest,
        _ => Extreme::Largest,
    }
}

/// Whether the plot can have negative values, so that the list offers the choice between
/// the largest and the most negative values (stress and strain components, shears,
/// principal values, displacement components). Plots that are never negative, and the
/// factor of safety (the lowest value is the one to watch), have no choice.
pub fn offers_choice(plot: Plot) -> bool {
    matches!(
        plot,
        Plot::StrainX
            | Plot::StrainY
            | Plot::StrainZ
            | Plot::ShearXY
            | Plot::ShearYZ
            | Plot::ShearZX
            | Plot::StrainU
            | Plot::StrainV
            | Plot::StrainRadial
            | Plot::StrainAxial
            | Plot::StrainHoop
            | Plot::PrincipalE1
            | Plot::PrincipalE2
            | Plot::PrincipalE3
            | Plot::HoopStress
            | Plot::RadialStress
            | Plot::AxialStress
            | Plot::StressU
            | Plot::StressV
            | Plot::StressX
            | Plot::StressY
            | Plot::StressZ
            | Plot::StressXY
            | Plot::StressYZ
            | Plot::StressZX
            | Plot::PrincipalP1
            | Plot::PrincipalP2
            | Plot::PrincipalP3
            | Plot::DisplacementX
            | Plot::DisplacementY
            | Plot::DisplacementZ
    )
}

/// The end the list shows for `plot`: the user's choice where the plot offers one, else
/// the plot's own end ([`extreme_for`]).
pub fn effective_extreme(plot: Plot, chosen: Option<Extreme>) -> Extreme {
    match chosen {
        Some(e) if offers_choice(plot) => e,
        _ => extreme_for(plot),
    }
}

/// One row of the list.
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    /// 1 for the hottest.
    pub rank: usize,
    /// The spot.
    pub spot: HotSpot,
    /// The value with its unit, as the probe writes it.
    pub value: String,
    /// Where it is, in plain English: "on face 12", "on edge 3" or "inside the part".
    pub place: String,
    /// In results of several parts, the part it is on; the face and edge of `spot` are
    /// that part's.
    pub part: Option<simplesim_core::PartId>,
}

/// "on face 12" / "on edge 3", or "inside the part" when the node is more than a few
/// per cent of its distance scale from every face (the distance is in mm).
pub fn place_text(spot: &HotSpot, part_size: f64) -> String {
    let near = spot.distance_to_boundary <= 0.01 * part_size;
    match (spot.face, spot.edge) {
        (Some(f), _) if near => format!("on face {}", f.0),
        (_, Some(e)) if near => format!("on edge {}", e.0),
        (Some(f), _) => format!("inside, nearest face {}", f.0),
        (_, Some(e)) => format!("inside, nearest edge {}", e.0),
        _ => "inside the part".to_string(),
    }
}

/// The hot spots of `plot`, `count` of them, from the `extreme` end, with default separation. The same list every
/// time for the same results.
///
/// # Errors
/// A plain-English reason when the plot is not available or the search refuses.
pub fn list(
    results: &RunResults,
    plot: Plot,
    criterion: FosCriterion,
    count: usize,
    extreme: Extreme,
) -> Result<Vec<Row>, String> {
    let all = super::shown_parts::Choice::default();
    list_for(results, &all, plot, criterion, count, extreme)
}

/// [`list`] limited to the part chosen in "Show results for".
pub fn list_for(
    results: &RunResults,
    choice: &super::shown_parts::Choice,
    plot: Plot,
    criterion: FosCriterion,
    count: usize,
    extreme: Extreme,
) -> Result<Vec<Row>, String> {
    let data = plots::plot_data(results, plot, criterion)
        .ok_or_else(|| "This plot is not available for these results.".to_string())?;
    let data = super::shown_parts::limit(&results.mesh, choice, plot, data);
    let spots = hot_spots(&results.mesh, &data.values, count, None, extreme)?;
    let size = simplesim_core::results_sampling::mesh_size(&results.mesh);
    Ok(spots
        .into_iter()
        .enumerate()
        .map(|(i, mut spot)| {
            // Several parts: the mesh numbers faces and edges by key.
            let mut part = None;
            if !results.mesh.parts.is_empty() {
                if let Some(key) = spot.face {
                    let (p, face) = results.mesh.cad_face(key);
                    (part, spot.face) = (p, Some(face));
                }
                part = (results.mesh.parts.iter())
                    .find(|p| p.nodes.contains(&spot.node))
                    .map(|p| p.keys.part)
                    .or(part);
            }
            let mut place = place_text(&spot, size);
            let name = (results.assembly.as_ref())
                .and_then(|a| part.and_then(|p| a.part(p)))
                .map(|p| p.name.clone());
            if let Some(name) = name {
                place = format!("{place} of '{name}'");
            }
            Row {
                rank: i + 1,
                value: plots::value_text(plot, spot.value),
                place,
                spot,
                part,
            }
        })
        .collect())
}

/// Turns the camera to a spot: looks at it from outside the part (along the outward
/// normal of its face when it has one; otherwise the direction is kept) and moves the
/// camera's target onto it, zooming in to a quarter of the part size at most.
pub fn turn_to(camera: &mut Camera, point: [f64; 3], outward: Option<[f64; 3]>) {
    let p = Vec3::new(point[0] as f32, point[1] as f32, point[2] as f32);
    if let Some(n) = outward {
        let back = Vec3::new(n[0] as f32, n[1] as f32, n[2] as f32);
        if back.length_squared() > 0.0 {
            camera.look_along(back, camera.up());
        }
    }
    camera.target = p;
    camera.half_height = camera.half_height.min(camera.radius * 0.5).max(1e-6);
}

/// The outward normal of the CAD face a 3D spot lies on, if that face is flat.
pub fn face_normal(
    project: &Project,
    study_part: Option<simplesim_core::PartId>,
    spot: &HotSpot,
) -> Option<[f64; 3]> {
    let part = project.part(study_part?)?;
    let face = part.faces.iter().find(|f| Some(f.id) == spot.face)?;
    face.normal.map(|n| [n.x, n.y, n.z])
}

/// Draws the pin of a row: a numbered disc on the node, with a small stem. Not drawn when
/// the section view cuts the node away (the row stays in the list).
pub fn draw_pin(
    painter: &Painter,
    area: Rect,
    view: &ViewState,
    row: &Row,
    unreliable: bool,
    dark: bool,
) {
    let Some(results) = view.results() else {
        return;
    };
    let aspect = (area.width() / area.height().max(1.0)).max(1e-3);
    let view_proj = view.camera.view_proj(aspect);
    if super::maxmin::is_cut_away(
        results,
        row.spot.node,
        view.drawn_scale(),
        view.section_plane(),
    ) {
        return;
    }
    let Some(point) = super::maxmin::node_point(results, row.spot.node, view.drawn_scale()) else {
        return;
    };
    let [x, y, z] = point.map(|c| c as f32);
    let clip = view_proj * glam::Vec4::new(x, y, z, 1.0);
    if clip.w <= 0.0 {
        return;
    }
    let at = pos2(
        area.left() + (clip.x / clip.w * 0.5 + 0.5) * area.width(),
        area.top() + (0.5 - clip.y / clip.w * 0.5) * area.height(),
    );
    if !area.contains(at) {
        return;
    }
    let (fill, text) = if dark {
        (Color32::from_rgb(255, 200, 60), Color32::BLACK)
    } else {
        (Color32::from_rgb(200, 60, 20), Color32::WHITE)
    };
    let head = at + egui::vec2(0.0, -16.0);
    painter.line_segment([at, head], Stroke::new(2.0, fill));
    painter.circle_filled(head, 10.0, fill);
    painter.circle_stroke(head, 10.0, Stroke::new(1.0, Color32::BLACK));
    painter.text(
        head,
        egui::Align2::CENTER_CENTER,
        row.rank.to_string(),
        FontId::proportional(13.0),
        text,
    );
    if unreliable {
        painter.text(
            head + egui::vec2(14.0, 0.0),
            egui::Align2::LEFT_CENTER,
            crate::convergence::UNRELIABLE_MARK,
            FontId::proportional(13.0),
            if dark { Color32::WHITE } else { Color32::BLACK },
        );
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use simplesim_core::Dimension;
    use simplesim_core::ids::FaceId;
    use simplesim_core::run::{FeMesh, SolveChecks};
    use std::sync::Arc;

    /// A 1 × 1 × 1 cube of two tets is enough: only the nodes and values matter. Nodes
    /// run along X at 0, 10, 20, ... mm.
    fn line_results(von_mises: Vec<f64>) -> RunResults {
        let nodes: Vec<[f64; 3]> = (0..von_mises.len())
            .map(|i| [10.0 * i as f64, 0.0, 0.0])
            .collect();
        RunResults {
            error_estimate: None,
            adaptive: None,
            assembly: None,
            study: simplesim_core::StudyId(1),
            dimension: Dimension::Solid3d,
            inputs_hash: String::new(),
            mesh: Arc::new(FeMesh {
                nodes: nodes.clone(),
                ..Default::default()
            }),
            displacement: vec![[0.0; 3]; nodes.len()],
            stress: vec![[0.0; 6]; nodes.len()],
            strain: vec![[0.0; 6]; nodes.len()],
            reactions: vec![],
            von_mises,
            yield_strength: Some(250.0),
            ultimate_strength: None,
            compressive_strength: None,
            reaction_total: [0.0; 3],
            applied_total: [0.0; 3],
            checks: SolveChecks::default(),
            mesh_seconds: 0.0,
            solve_seconds: 0.0,
        }
    }

    #[test]
    fn the_list_is_sorted_numbered_and_kept_apart() {
        // Part size 90 mm: the default separation is 5 % = 4.5 mm, so every node counts.
        let r = line_results(vec![
            10.0, 90.0, 80.0, 5.0, 70.0, 60.0, 50.0, 40.0, 30.0, 20.0,
        ]);
        let rows = list(
            &r,
            Plot::VonMises,
            FosCriterion::VonMises,
            5,
            extreme_for(Plot::VonMises),
        )
        .unwrap();
        let values: Vec<f64> = rows.iter().map(|x| x.spot.value).collect();
        assert_eq!(values, [90.0, 80.0, 70.0, 60.0, 50.0]);
        let ranks: Vec<usize> = rows.iter().map(|x| x.rank).collect();
        assert_eq!(ranks, [1, 2, 3, 4, 5]);
        assert_eq!(rows[0].value, "90 MPa");
        // The same every time.
        assert_eq!(
            list(
                &r,
                Plot::VonMises,
                FosCriterion::VonMises,
                5,
                extreme_for(Plot::VonMises)
            )
            .unwrap(),
            rows
        );
    }

    #[test]
    fn the_factor_of_safety_lists_its_lowest_values() {
        // FoS = 250 / von Mises: the highest stress is the lowest factor of safety.
        let r = line_results(vec![
            250.0, 125.0, 50.0, 25.0, 100.0, 200.0, 10.0, 5.0, 1.0, 2.0,
        ]);
        assert_eq!(extreme_for(Plot::FactorOfSafety), Extreme::Smallest);
        let rows = list(
            &r,
            Plot::FactorOfSafety,
            FosCriterion::VonMises,
            5,
            extreme_for(Plot::FactorOfSafety),
        )
        .unwrap();
        assert_eq!(rows[0].spot.node, 0, "FoS 1 at the 250 MPa node");
        assert!(rows.windows(2).all(|w| w[0].spot.value <= w[1].spot.value));
    }

    #[test]
    fn twenty_rows_at_most_and_five_at_least() {
        let mut state = HotState::default();
        assert_eq!(state.rows, 5);
        for _ in 0..10 {
            state.more();
        }
        assert_eq!(state.rows, MAX_ROWS);
        state.pin = Some(18);
        state.fewer();
        assert_eq!(state.rows, 15);
        assert_eq!(state.pin, None, "a pin on a row that is gone is dropped");
        for _ in 0..10 {
            state.fewer();
        }
        assert_eq!(state.rows, DEFAULT_ROWS);
        let r = line_results((0..30).map(|i| i as f64 + 1.0).collect());
        assert!(
            list(
                &r,
                Plot::VonMises,
                FosCriterion::VonMises,
                0,
                extreme_for(Plot::VonMises)
            )
            .is_err()
        );
    }

    #[test]
    fn a_strain_plot_has_hot_spots_with_no_unit_and_nothing_rounds_to_zero() {
        let mut r = line_results(vec![1.0; 10]);
        let mut strain = vec![[0.0; 6]; 10];
        strain[4][0] = 3.0e-4;
        strain[7][0] = 1.5e-4;
        r.strain = strain;
        let rows = list(
            &r,
            Plot::StrainX,
            FosCriterion::VonMises,
            5,
            extreme_for(Plot::StrainX),
        )
        .unwrap();
        assert_eq!(rows[0].spot.node, 4);
        assert_eq!(rows[0].value, "3e-4", "no unit, and never rounded to 0");
        assert_eq!(rows[1].value, "1.5e-4");
    }

    #[test]
    fn only_plots_that_can_be_negative_offer_the_choice() {
        for plot in [
            Plot::StrainX,
            Plot::HoopStress,
            Plot::StressX,
            Plot::PrincipalP1,
            Plot::PrincipalP3,
            Plot::PrincipalE3,
            Plot::DisplacementX,
        ] {
            assert!(offers_choice(plot), "{plot:?}");
        }
        for plot in [
            Plot::VonMises,
            Plot::Displacement,
            Plot::Tresca,
            Plot::EquivalentStrain,
            Plot::FactorOfSafety,
        ] {
            assert!(!offers_choice(plot), "{plot:?}");
            // A stored choice changes nothing for these plots.
            assert_eq!(
                effective_extreme(plot, Some(Extreme::Smallest)),
                extreme_for(plot)
            );
        }
        assert_eq!(
            effective_extreme(Plot::StrainX, Some(Extreme::Smallest)),
            Extreme::Smallest
        );
        assert_eq!(effective_extreme(Plot::StrainX, None), Extreme::Largest);
    }

    #[test]
    fn the_most_negative_end_lists_the_lowest_signed_values() {
        let mut r = line_results(vec![0.0; 10]);
        let mut strain = vec![[0.0; 6]; 10];
        strain[2][0] = -5.0e-4;
        strain[5][0] = -2.0e-4;
        strain[7][0] = 3.0e-4;
        r.strain = strain;
        let low = list(
            &r,
            Plot::StrainX,
            FosCriterion::VonMises,
            2,
            Extreme::Smallest,
        )
        .unwrap();
        assert_eq!(low[0].spot.node, 2);
        assert_eq!(low[1].spot.node, 5);
        assert_eq!(low[0].value, "-5e-4");
        let high = list(
            &r,
            Plot::StrainX,
            FosCriterion::VonMises,
            2,
            Extreme::Largest,
        )
        .unwrap();
        assert_eq!(high[0].spot.node, 7);
    }

    #[test]
    fn places_are_in_plain_english() {
        let spot = |face: Option<u64>, d: f64| HotSpot {
            node: 0,
            point: [0.0; 3],
            value: 1.0,
            face: face.map(|f| FaceId(f as u32)),
            edge: None,
            distance_to_boundary: d,
        };
        assert_eq!(place_text(&spot(Some(12), 0.0), 100.0), "on face 12");
        assert_eq!(
            place_text(&spot(Some(12), 20.0), 100.0),
            "inside, nearest face 12"
        );
        assert_eq!(place_text(&spot(None, 0.0), 100.0), "inside the part");
    }

    #[test]
    fn turning_to_a_spot_looks_at_it_from_outside() {
        let mut camera = Camera {
            radius: 100.0,
            half_height: 400.0,
            ..Camera::default()
        };
        turn_to(&mut camera, [10.0, 20.0, 30.0], Some([1.0, 0.0, 0.0]));
        assert!((camera.target - Vec3::new(10.0, 20.0, 30.0)).length() < 1e-4);
        assert!(
            (camera.back() - Vec3::X).length() < 1e-4,
            "looks along -X from +X"
        );
        assert!(camera.half_height <= 50.0 + 1e-4);
        // Without a normal the direction stays.
        let before = camera.back();
        turn_to(&mut camera, [0.0, 0.0, 0.0], None);
        assert!((camera.back() - before).length() < 1e-6);
    }
}

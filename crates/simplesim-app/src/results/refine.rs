//! The "refine here" hint that goes with the error estimate (docs/UI.md, 0.9.2 part 5).
//!
//! The estimate is a guide: it changes no result. When the overall error is above the
//! target, the Results tab says in plain words that the mesh may be too coarse near some
//! faces (edges in a 2D study), highlights them when the pointer is on the hint, and offers
//! "Refine the mesh here". The button adds one local mesh size on those faces through
//! `SetMeshSettings` (one undo step); the user runs again themselves.

use simplesim_core::error_estimate::{DEFAULT_TARGET_PERCENT, RefineHint, WorstElement};
use simplesim_core::run::RunResults;
use simplesim_core::{
    Command, FaceId, MeshControl, MeshRegion, MeshSettings, PartId, Project, Quantity, StudyId,
    Target, error_estimate,
};

use super::reactions::FocusShape;
use crate::settings::UiMode;

/// Shown instead of the error estimate for a run that has none (made before 0.9.2).
pub const NO_ESTIMATE: &str = "Run again to see the error estimate.";

/// In Simple mode the hint shows only when the overall error is above this (%).
pub const SIMPLE_MODE_THRESHOLD: f64 = 10.0;

/// How many of the worst elements the hint looks at (so it names at most this many faces).
pub const WORST_COUNT: usize = 5;

/// Growth away from the new local size (the same start value as the Mesh editor uses).
pub const GROWTH: f64 = 1.3;

/// The tooltip of the hint and of the button: it is a guide only.
pub const GUIDE_NOTE: &str = "This is a guide; it changes no result.";

/// Whether the hint is shown for an overall error of `overall_percent` in `mode`: in
/// Advanced mode whenever it is above [`DEFAULT_TARGET_PERCENT`], in Simple mode only
/// when it is above [`SIMPLE_MODE_THRESHOLD`].
pub fn shows_hint(mode: UiMode, overall_percent: f64) -> bool {
    let limit = match mode {
        UiMode::Advanced => DEFAULT_TARGET_PERCENT,
        UiMode::Simple => SIMPLE_MODE_THRESHOLD,
    };
    overall_percent.is_finite() && overall_percent > limit
}

/// The hint in plain English: "The mesh may be too coarse near the highlighted faces
/// (estimated error 12 %)." A 2D study says "edges".
pub fn hint_text(hint: &RefineHint) -> String {
    let what = if hint.edges.is_empty() {
        "faces"
    } else {
        "edges"
    };
    let remarks: String = (error_estimate::remarks(hint.beams_left_out, hint.draft_shells).iter())
        .map(|r| format!(", {r}"))
        .collect();
    format!(
        "The mesh may be too coarse near the highlighted {what} (estimated error {} %{remarks}).",
        error_estimate::percent_text(hint.overall_percent)
    )
}

/// The element size the button asks for (mm): the **median** of the suggested sizes
/// (`WorstElement::suggested_size`, Zienkiewicz-Zhu's h / (error / target)^(1/p)) of the
/// worst elements that are above the target, rounded to three figures. The median keeps
/// one odd element from making the whole area far finer than the rest needs. `None`
/// when no worst element is above the target or no size is a positive number.
pub fn refine_size(hint: &RefineHint) -> Option<f64> {
    let mut sizes: Vec<f64> = hint
        .worst
        .iter()
        .filter(|w: &&WorstElement| w.percent > hint.target_percent)
        .map(|w| w.suggested_size)
        .filter(|s| s.is_finite() && *s > 0.0)
        .collect();
    if sizes.is_empty() {
        return None;
    }
    sizes.sort_by(f64::total_cmp);
    let middle = sizes.len() / 2;
    let median = if sizes.len() % 2 == 1 {
        sizes[middle]
    } else {
        0.5 * (sizes[middle - 1] + sizes[middle])
    };
    Some(round3(median))
}

/// Three significant figures, so the size reads as a plain number.
fn round3(v: f64) -> f64 {
    if v <= 0.0 || !v.is_finite() {
        return v;
    }
    let p = 10f64.powf(v.log10().floor() - 2.0);
    (v / p).round() * p
}

/// The command "Refine the mesh here" applies: the study's mesh settings with one local
/// size of [`refine_size`] on the hint's faces (3D) or edges (2D), growth [`GROWTH`]. A
/// local size already on exactly those faces or edges is made finer instead of being
/// listed twice. Nothing else in the settings changes. An error says in plain English
/// why there is nothing to do.
pub fn refine_command(
    project: &Project,
    study: StudyId,
    hint: &RefineHint,
) -> Result<Command, String> {
    let size = refine_size(hint).ok_or("No element is above the target error.")?;
    let study = project.study(study).ok_or("This study is gone.")?;
    let targets: Vec<Target> = if study.dimension.is_2d() {
        if hint.edges.is_empty() {
            return Err("No edges to refine.".into());
        }
        vec![Target::Edges {
            section: study.section.ok_or("This study has no 2D shape yet.")?,
            edges: hint.edges.clone(),
        }]
    } else {
        if hint.faces.is_empty() {
            return Err("No faces to refine.".into());
        }
        // One local size for each part.
        let mut by_part: std::collections::BTreeMap<PartId, Vec<FaceId>> = Default::default();
        for (part, face) in &hint.faces {
            let part = part.or(study.part).ok_or("This study has no part yet.")?;
            by_part.entry(part).or_default().push(*face);
        }
        (by_part.into_iter())
            .map(|(part, faces)| Target::Faces { part, faces })
            .collect()
    };
    let mut settings: MeshSettings = project
        .mesh_cell(study.mesh_cell)
        .map(|c| c.settings.clone())
        .unwrap_or_default();
    for target in targets {
        let region = MeshRegion::Target { target };
        match settings.controls.iter_mut().find(|c| c.region == region) {
            Some(existing) => existing.size = existing.size.min(size),
            None => settings.controls.push(MeshControl {
                region,
                size,
                growth: GROWTH,
            }),
        }
    }
    if let Some(problem) = simplesim_core::mesh_control_problems(&settings, "Mesh").first() {
        return Err(problem.clone());
    }
    Ok(Command::SetMeshSettings {
        study: study.id,
        settings,
    })
}

/// What the "Refine the mesh here" button does: applies [`refine_command`] to the document
/// as one undo step. The user runs the study again themselves. Returns the plain-English
/// note for the status line.
pub fn apply_refine(
    doc: &mut crate::document::Document,
    study: StudyId,
    hint: &RefineHint,
) -> Result<String, String> {
    let size = refine_size(hint).ok_or("No element is above the target error.")?;
    let command = refine_command(doc.project(), study, hint)?;
    doc.apply(command)
        .map_err(|e| format!("Could not change the mesh. {e}"))?;
    let units = doc.project().display_units;
    Ok(format!(
        "Added a local mesh size of {} {} near the highlighted {}. Run again to see the effect.",
        crate::summary::fmt_number(units.to_display(Quantity::Length, size)),
        units.unit_label(Quantity::Length),
        if hint.edges.is_empty() {
            "faces"
        } else {
            "edges"
        }
    ))
}

/// The faces or edges of the hint as mesh triangles or segments, for drawing (no
/// reaction arrow).
pub fn highlight_shape(results: &RunResults, hint: &RefineHint) -> FocusShape {
    let mesh = &results.mesh;
    FocusShape {
        triangles: hint
            .faces
            .iter()
            .filter_map(|(part, face)| {
                let key = part.map_or(Some(*face), |p| mesh.face_key(p, *face))?;
                mesh.face_tris.get(&key)
            })
            .flatten()
            .copied()
            .collect(),
        segments: hint
            .edges
            .iter()
            .filter_map(|e| mesh.edge_segs.get(e))
            .flatten()
            .copied()
            .collect(),
        force: [0.0; 3],
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn worst(percent: f64, suggested: f64) -> WorstElement {
        WorstElement {
            element: 0,
            percent,
            share_percent: percent,
            centre: [0.0; 3],
            size: 4.0,
            suggested_size: suggested,
        }
    }

    fn hint(percents: &[(f64, f64)]) -> RefineHint {
        RefineHint {
            beams_left_out: 0,
            draft_shells: false,
            overall_percent: 12.0,
            target_percent: DEFAULT_TARGET_PERCENT,
            elements_above_target: percents.len(),
            worst: percents.iter().map(|&(p, s)| worst(p, s)).collect(),
            faces: vec![(None, FaceId(3)), (None, FaceId(7))],
            edges: Vec::new(),
        }
    }

    #[test]
    fn the_hint_follows_the_threshold_and_the_mode() {
        // Advanced: whenever above the 5 % target.
        assert!(!shows_hint(UiMode::Advanced, 5.0));
        assert!(shows_hint(UiMode::Advanced, 5.1));
        assert!(shows_hint(UiMode::Advanced, 12.0));
        // Simple: only over 10 %.
        assert!(!shows_hint(UiMode::Simple, 8.0));
        assert!(!shows_hint(UiMode::Simple, 10.0));
        assert!(shows_hint(UiMode::Simple, 10.5));
        assert!(!shows_hint(UiMode::Advanced, f64::NAN));
    }

    #[test]
    fn the_hint_text_is_plain_english() {
        let h = hint(&[(20.0, 2.0)]);
        assert_eq!(
            hint_text(&h),
            "The mesh may be too coarse near the highlighted faces (estimated error 12 %)."
        );
        let mut with_beams = h.clone();
        with_beams.beams_left_out = 3;
        assert!(hint_text(&with_beams).ends_with("(estimated error 12 %, without the beams)."));
        let mut draft = h.clone();
        draft.draft_shells = true;
        assert!(hint_text(&draft).ends_with(
            "(estimated error 12 %, with draft shell elements the real error can be 2 \
             times as large or more)."
        ));
        let mut two_d = h;
        two_d.faces.clear();
        two_d.edges = vec![simplesim_core::ids::EdgeId(1)];
        assert!(hint_text(&two_d).contains("highlighted edges"));
    }

    fn doc_with_part() -> crate::document::Document {
        use simplesim_core::{Face, FaceKind, Vec3};
        let face = |id: u32| Face {
            id: FaceId(id),
            kind: FaceKind::Plane,
            area: 100.0,
            centroid: Vec3::new(0.0, 0.0, 0.0),
            normal: Some(Vec3::new(0.0, 0.0, 1.0)),
            axis: None,
            radius: None,
            fingerprint: format!("plane {id}"),
        };
        let mut doc = crate::document::Document::new();
        crate::import::add_part(
            &mut doc,
            "bracket.step",
            b"x".to_vec(),
            vec![face(3), face(7)],
        )
        .unwrap();
        doc
    }

    #[test]
    fn the_button_adds_one_local_size_on_the_hint_faces_and_undoes() {
        let mut doc = doc_with_part();
        let study = doc.active_study().unwrap().clone();
        let before = doc.project().clone();
        let h = hint(&[(20.0, 1.0), (15.0, 2.0), (9.0, 3.0)]);
        let note = apply_refine(&mut doc, study.id, &h).unwrap();
        assert!(note.contains("2 mm") && note.contains("faces"), "{note}");
        let cell = doc.project().mesh_cell(study.mesh_cell).unwrap();
        assert_eq!(cell.settings.controls.len(), 1);
        let control = &cell.settings.controls[0];
        assert_eq!(control.size, 2.0);
        assert_eq!(control.growth, GROWTH);
        let MeshRegion::Target {
            target: Target::Faces { part, faces },
        } = &control.region
        else {
            panic!("{:?}", control.region);
        };
        assert_eq!(Some(*part), study.part);
        assert_eq!(faces, &vec![FaceId(3), FaceId(7)]);
        // Everything else in the settings stays; one undo step takes it back.
        assert_eq!(cell.settings.element, MeshSettings::default().element);
        doc.undo().unwrap();
        assert_eq!(doc.project(), &before);
    }

    #[test]
    fn pressing_twice_makes_the_same_size_finer_instead_of_listing_it_twice() {
        let mut doc = doc_with_part();
        let study = doc.active_study().unwrap().clone();
        apply_refine(&mut doc, study.id, &hint(&[(20.0, 2.0)])).unwrap();
        apply_refine(&mut doc, study.id, &hint(&[(20.0, 1.0)])).unwrap();
        apply_refine(&mut doc, study.id, &hint(&[(20.0, 3.0)])).unwrap();
        let cell = doc.project().mesh_cell(study.mesh_cell).unwrap();
        assert_eq!(cell.settings.controls.len(), 1);
        assert_eq!(cell.settings.controls[0].size, 1.0);
    }

    /// Face numbers repeat from part to part, so each part gets a local size of its own.
    #[test]
    fn faces_of_several_parts_get_a_local_size_for_each_part() {
        let doc = doc_with_part();
        let study = doc.active_study().unwrap().id;
        let mut h = hint(&[(20.0, 2.0)]);
        let (a, b) = (PartId(1), PartId(2));
        h.faces = vec![
            (Some(b), FaceId(3)),
            (Some(a), FaceId(3)),
            (Some(b), FaceId(7)),
        ];
        let Ok(Command::SetMeshSettings { settings, .. }) =
            refine_command(doc.project(), study, &h)
        else {
            panic!("no command");
        };
        let targets: Vec<&MeshRegion> = settings.controls.iter().map(|c| &c.region).collect();
        let on = |part, faces: &[u32]| MeshRegion::Target {
            target: Target::Faces {
                part,
                faces: faces.iter().map(|f| FaceId(*f)).collect(),
            },
        };
        assert_eq!(targets, [&on(a, &[3]), &on(b, &[3, 7])]);
    }

    #[test]
    fn nothing_is_done_when_no_element_is_above_the_target() {
        let mut doc = doc_with_part();
        let study = doc.active_study().unwrap().clone();
        let before = doc.project().clone();
        let err = apply_refine(&mut doc, study.id, &hint(&[(2.0, 4.0)])).unwrap_err();
        assert!(err.contains("above the target"), "{err}");
        assert_eq!(doc.project(), &before);
    }

    #[test]
    fn the_size_is_the_median_of_the_suggested_sizes_above_the_target() {
        let h = hint(&[(20.0, 1.0), (15.0, 2.0), (9.0, 3.0), (2.0, 4.0)]);
        // The 2 % element is below the 5 % target and is left out: median of 1, 2, 3.
        assert_eq!(refine_size(&h), Some(2.0));
        let even = hint(&[(20.0, 1.0), (15.0, 2.0)]);
        assert_eq!(refine_size(&even), Some(1.5));
        let none = hint(&[(2.0, 4.0)]);
        assert_eq!(refine_size(&none), None);
        assert_eq!(refine_size(&hint(&[(20.0, 1.23456)])), Some(1.23));
    }
}

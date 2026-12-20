//! The colour preview of a load by equation. While a Pressure or Force per area editor
//! holds a formula that changes with position, each frame this works out the smallest and
//! largest value of the formula on the picked faces (3D: at the corners of the faces'
//! display triangles; 2D: at the ends and middles of the picked edges), tells the editor
//! (for the line under its box), and hands the 3D view the colours to draw
//! ([`crate::view3d::preview::LoadPreview`]). Nothing here is saved or changes the project.
//!
//! The work is kept between frames and done again only when the formula, its axes, the
//! picks or the part change.

use std::collections::BTreeSet;

use simplesim_core::{
    CompiledMagnitude, EdgeId, FaceId, Magnitude, PartId, Project, SectionId, Vec3,
};

use super::edges::EdgeEditor;
use super::magnitude::{self, RangeNote};
use super::{Editor, load::LoadEditor};
use crate::app::SimpleSimApp;
use crate::view3d::PartState;
use crate::view3d::preview::LoadPreview;

/// The last preview, kept while nothing it depends on changes.
pub struct Cache {
    /// What it was made from: the identity of the part's display mesh (0 in 2D).
    mesh: usize,
    preview: LoadPreview,
    range: RangeNote,
}

/// Each frame: sets the preview of the open editor on the view (or clears it), and the
/// range note on the editor. Does nothing for other editors.
pub fn update(app: &mut SimpleSimApp) {
    app.view.preview = None;
    let Some(editor) = app.setup.editor.as_mut() else {
        app.setup.preview = None;
        return;
    };
    let project = app.doc.project();
    let found = match editor {
        Editor::Load(e) => load_3d(e, project, &app.parts),
        Editor::Edge(EdgeEditor::Load(e)) => load_2d(e, project),
        _ => None,
    };
    let Some(found) = found else {
        app.setup.preview = None;
        match editor {
            Editor::Load(e) => e.range = None,
            Editor::Edge(EdgeEditor::Load(e)) => e.range = None,
            _ => {}
        }
        return;
    };
    let Found {
        mesh,
        faces,
        edges,
        field,
        points,
    } = found;
    let cache = &mut app.setup.preview;
    let fresh = cache.as_ref().is_none_or(|c| {
        c.mesh != mesh
            || c.preview.faces != faces
            || c.preview.edges != edges
            || c.preview.field != field
    });
    if fresh {
        let range = magnitude::range_of(&field, points());
        let (min, max) = range.map_or((0.0, 1.0), |r| (r.min, r.max));
        *cache = Some(Cache {
            mesh,
            preview: LoadPreview {
                faces,
                edges,
                field,
                min,
                max,
            },
            range,
        });
    }
    let Some(cache) = cache.as_ref() else { return };
    match editor {
        Editor::Load(e) => e.range = Some(cache.range),
        Editor::Edge(EdgeEditor::Load(e)) => e.range = Some(cache.range),
        _ => {}
    }
    if cache.range.is_ok() {
        app.view.preview = Some(cache.preview.clone());
    }
}

/// The preview and range of a 3D Pressure or Force per area editor on the given display
/// mesh, or `None` when its box holds no formula that changes with position. For the
/// screenshot hook, which has no app.
pub fn for_load_editor(
    e: &LoadEditor,
    project: &Project,
    part: &crate::view3d::PartDisplay,
) -> Option<(LoadPreview, RangeNote)> {
    if !e.choice.takes_formula() {
        return None;
    }
    let field = field_of(&e.value, e.system, project)?;
    let faces: BTreeSet<FaceId> = e.faces.clone();
    let range = magnitude::range_of(&field, face_points(part, &faces));
    let (min, max) = range.map_or((0.0, 1.0), |r| (r.min, r.max));
    Some((
        LoadPreview {
            faces,
            edges: BTreeSet::new(),
            field,
            min,
            max,
        },
        range,
    ))
}

/// What an editor asks to be previewed.
struct Found<'a> {
    mesh: usize,
    faces: BTreeSet<FaceId>,
    edges: BTreeSet<EdgeId>,
    field: CompiledMagnitude,
    /// The points (mm) to take the smallest and largest value over.
    points: Box<dyn Fn() -> Vec<Vec3> + 'a>,
}

/// The formula of an editor, compiled, when it has one that changes with position.
fn field_of(
    text: &str,
    system: Option<simplesim_core::CsId>,
    project: &Project,
) -> Option<CompiledMagnitude> {
    if !magnitude::varies(text) {
        return None;
    }
    Magnitude::Equation {
        text: text.trim().to_owned(),
        system,
    }
    .compile(project)
    .ok()
}

fn load_3d<'a>(
    e: &LoadEditor,
    project: &'a Project,
    parts: &'a crate::view3d::PartDisplays,
) -> Option<Found<'a>> {
    if !e.choice.takes_formula() {
        return None;
    }
    let field = field_of(&e.value, e.system, project)?;
    let part: PartId = e.part?;
    let faces: BTreeSet<FaceId> = match e.group {
        Some(g) => project
            .face_group(g)
            .map(|g| g.faces.iter().copied().collect())
            .unwrap_or_default(),
        None => e.faces.clone(),
    };
    let display = match parts.get(part) {
        Some(PartState::Ready(p)) => p,
        _ => return None,
    };
    let mesh = std::sync::Arc::as_ptr(&display.mesh) as usize;
    let wanted = faces.clone();
    Some(Found {
        mesh,
        faces,
        edges: BTreeSet::new(),
        field,
        points: Box::new(move || face_points(display, &wanted)),
    })
}

/// The corners (mm) of the display triangles of the given faces.
pub fn face_points(display: &crate::view3d::PartDisplay, faces: &BTreeSet<FaceId>) -> Vec<Vec3> {
    let mut out = Vec::new();
    for (i, t) in display.mesh.triangles.iter().enumerate() {
        let on = display
            .mesh
            .triangle_faces
            .get(i)
            .is_some_and(|f| faces.contains(f));
        if !on {
            continue;
        }
        for &v in t {
            if let Some(p) = display.pos.get(v as usize) {
                out.push(Vec3::new(f64::from(p.x), f64::from(p.y), f64::from(p.z)));
            }
        }
    }
    out
}

fn load_2d<'a>(e: &super::edges::EdgeLoadEditor, project: &'a Project) -> Option<Found<'a>> {
    if !e.choice.takes_formula() {
        return None;
    }
    let field = field_of(&e.value, e.system, project)?;
    let section: SectionId = e.section?;
    let edges: BTreeSet<EdgeId> = match e.group {
        Some(g) => project
            .edge_group(g)
            .map(|g| g.edges.iter().copied().collect())
            .unwrap_or_default(),
        None => e.edges.clone(),
    };
    let wanted = edges.clone();
    Some(Found {
        mesh: 0,
        faces: BTreeSet::new(),
        edges,
        field,
        points: Box::new(move || edge_points(project, section, &wanted)),
    })
}

/// The ends and middles (mm) of the given edges of a 2D shape.
pub fn edge_points(project: &Project, section: SectionId, edges: &BTreeSet<EdgeId>) -> Vec<Vec3> {
    let Some(shape) = project.section(section) else {
        return Vec::new();
    };
    edges
        .iter()
        .filter_map(|id| shape.edge(*id))
        .flat_map(|e| [e.start, e.midpoint, e.end])
        .collect()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::editors::load::LoadChoice;
    use crate::editors::magnitude::RangeProblem;
    use crate::settings::UiSettings;
    use simplesim_core::{Face, FaceKind};
    use std::sync::Arc;

    /// An app showing the 10 x 20 x 30 test box with a Pressure editor open.
    fn app_with_editor(text: &str, faces: &[u32]) -> SimpleSimApp {
        let mut app = SimpleSimApp::with_settings(UiSettings::default());
        let display = crate::view3d::scene::test_data::box_display();
        let face = |id: u32| Face {
            id: FaceId(id),
            kind: FaceKind::Plane,
            area: 100.0,
            centroid: Vec3::new(5.0, 10.0, 15.0),
            normal: Some(Vec3::new(0.0, 0.0, 1.0)),
            axis: None,
            radius: None,
            fingerprint: format!("f{id}"),
        };
        crate::import::add_part(
            &mut app.doc,
            "box.step",
            b"x".to_vec(),
            (1..=6).map(face).collect(),
        )
        .unwrap();
        let part = app.doc.project().parts[0].id;
        app.parts
            .insert_ready(app.doc.project(), part, Arc::new(display));
        let study = app.doc.active_study().unwrap().clone();
        let mut e = LoadEditor::new(app.doc.project(), &study, LoadChoice::Pressure);
        e.value = text.into();
        e.faces = faces.iter().map(|f| FaceId(*f)).collect();
        app.setup.editor = Some(Editor::Load(e));
        app
    }

    fn range(app: &SimpleSimApp) -> Option<RangeNote> {
        match app.setup.editor.as_ref() {
            Some(Editor::Load(e)) => e.range,
            _ => None,
        }
    }

    #[test]
    fn a_formula_on_picked_faces_gives_the_range_and_the_colours() {
        let mut app = app_with_editor("0.1 + 0.02*z", &[1, 2, 3, 4, 5, 6]);
        update(&mut app);
        let Some(Ok(r)) = range(&app) else {
            panic!("no range: {:?}", range(&app));
        };
        // The test box is 30 mm tall: 0.1 at the bottom, 0.1 + 0.02 * 30 at the top.
        assert!((r.min - 0.1).abs() < 1e-9, "{r:?}");
        assert!(r.max > r.min + 0.1, "{r:?}");
        let p = app.view.preview.as_ref().unwrap();
        assert_eq!(p.faces.len(), 6);
        assert!((p.min - r.min).abs() < 1e-12 && (p.max - r.max).abs() < 1e-12);
    }

    #[test]
    fn nothing_picked_says_so_and_a_plain_number_has_no_preview() {
        let mut app = app_with_editor("0.1 + 0.02*z", &[]);
        update(&mut app);
        assert_eq!(range(&app), Some(Err(RangeProblem::NothingPicked)));
        assert!(app.view.preview.is_none());
        let mut app = app_with_editor("0.5", &[1]);
        update(&mut app);
        assert_eq!(range(&app), None);
        assert!(app.view.preview.is_none());
    }

    #[test]
    fn a_formula_with_a_mistake_has_no_preview() {
        let mut app = app_with_editor("0.1 + q", &[1]);
        update(&mut app);
        assert_eq!(range(&app), None);
        assert!(app.view.preview.is_none());
    }

    #[test]
    fn a_formula_that_gives_no_number_is_flagged() {
        let mut app = app_with_editor("sqrt(0 - 1 - z)", &[1, 2]);
        update(&mut app);
        assert_eq!(range(&app), Some(Err(RangeProblem::NoNumber)));
        assert!(app.view.preview.is_none());
    }

    #[test]
    fn closing_the_editor_clears_the_preview() {
        let mut app = app_with_editor("z", &[1, 2]);
        update(&mut app);
        assert!(app.view.preview.is_some());
        app.setup.editor = None;
        update(&mut app);
        assert!(app.view.preview.is_none() && app.setup.preview.is_none());
    }

    #[test]
    fn the_work_is_kept_until_the_formula_changes() {
        let mut app = app_with_editor("z", &[1, 2]);
        update(&mut app);
        let first = app.view.preview.clone().unwrap();
        update(&mut app);
        assert_eq!(app.view.preview.as_ref(), Some(&first));
        if let Some(Editor::Load(e)) = app.setup.editor.as_mut() {
            e.value = "2*z".into();
        }
        update(&mut app);
        let second = app.view.preview.clone().unwrap();
        assert!((second.max - 2.0 * first.max).abs() < 1e-9);
    }
}

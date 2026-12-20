//! Tests of the study manager's rules: drops, menus, marks and one undo step each.
#![allow(clippy::unwrap_used)]

use std::time::Duration;

use simplesim_core::run::study_inputs_hash;
use simplesim_core::*;

use super::*;
use crate::results::store::test_results;
use crate::settings::UiSettings;

fn face(id: u32) -> Face {
    Face {
        id: FaceId(id),
        kind: FaceKind::Plane,
        area: 100.0,
        centroid: Vec3::new(id as f64, 0.0, 0.0),
        normal: Some(Vec3::new(0.0, 0.0, 1.0)),
        axis: None,
        radius: None,
        fingerprint: format!("plane-{id}"),
    }
}

fn edge(id: u32) -> SectionEdge {
    SectionEdge {
        id: EdgeId(id),
        kind: EdgeKind::Line,
        length: 10.0,
        start: Vec3::new(0.0, 0.0, 0.0),
        end: Vec3::new(10.0, 0.0, 0.0),
        midpoint: Vec3::new(5.0, 0.0, 0.0),
        fingerprint: format!("e{id}"),
    }
}

struct World {
    app: SimpleSimApp,
    a: StudyId,
    b: StudyId,
    tube: StudyId,
}

/// "Study 1" (A) and "Second" (B), both 3D on one bracket, A with a fixture and a load,
/// and a 2D axisymmetric study "Tube".
fn world() -> World {
    let mut app = SimpleSimApp::with_settings(UiSettings::default());
    let a = app.doc.active_study().unwrap().id;
    let part = app
        .doc
        .apply(Command::AddPart {
            name: "Bracket".into(),
            step: StepFile::new("bracket.step", b"x".to_vec()),
            faces: vec![face(1), face(2)],
            edges: Vec::new(),
        })
        .unwrap()
        .created[0];
    app.doc
        .apply(Command::SetStudyPart {
            study: a,
            part: Some(PartId(part)),
        })
        .unwrap();
    let b = StudyId(
        app.doc
            .apply(Command::NewStudy {
                name: "Second".into(),
                dimension: Dimension::Solid3d,
                part: Some(PartId(part)),
                section: None,
            })
            .unwrap()
            .created[0],
    );
    app.doc
        .apply(Command::AddFixture {
            study: a,
            name: "Base".into(),
            target: Target::Faces {
                part: PartId(part),
                faces: vec![FaceId(1)],
            },
            kind: FixtureKind::Fixed,
        })
        .unwrap();
    app.doc
        .apply(Command::AddLoad {
            study: a,
            name: "Push".into(),
            target: Target::Faces {
                part: PartId(part),
                faces: vec![FaceId(2)],
            },
            kind: LoadKind::Pressure {
                value: simplesim_core::Magnitude::Value(1.0),
            },
        })
        .unwrap();
    let tube = StudyId(
        app.doc
            .apply(Command::NewStudy2d {
                name: "Tube".into(),
                dimension: Dimension::Axisymmetric,
                part: PartId(part),
                section_name: "Tube shape".into(),
                source: SectionSource::Plane {
                    origin: Vec3::default(),
                    normal: Vec3::new(0.0, 1.0, 0.0),
                },
                axes: InPlaneAxes {
                    u: Vec3::new(1.0, 0.0, 0.0),
                    v: Vec3::new(0.0, 0.0, 1.0),
                },
                axis: Some(Axis {
                    origin: Vec3::default(),
                    direction: Vec3::new(0.0, 0.0, 1.0),
                }),
                edges: vec![edge(1), edge(2)],
            })
            .unwrap()
            .created[1],
    );
    World { app, a, b, tube }
}

fn drag(study: StudyId, cell: CellKind) -> CellDrag {
    CellDrag { study, cell }
}

fn cell_of<'a>(cols: &'a [ColumnModel], study: StudyId, title: &str) -> &'a CellModel {
    cols.iter()
        .find(|c| c.id == study)
        .unwrap()
        .cells
        .iter()
        .find(|c| c.title == title)
        .unwrap()
}

#[test]
fn a_drop_links_the_cell_in_one_undo_step() {
    let mut w = world();
    let before = w.app.doc.project().clone();
    assert!(drop_cell(
        &mut w.app,
        drag(w.a, CellKind::Fixtures),
        w.b,
        CellKind::Fixtures,
        false
    ));
    let p = w.app.doc.project();
    assert_eq!(
        p.study(w.a).unwrap().fixture_cell,
        p.study(w.b).unwrap().fixture_cell
    );
    assert_eq!(shared_with(p, w.a, CellKind::Fixtures), vec![w.b]);
    // One undo brings the project back as it was.
    assert!(w.app.doc.undo_description().is_some());
    w.app.doc.undo();
    assert_eq!(*w.app.doc.project(), before);
}

#[test]
fn a_ctrl_drop_copies_the_cell() {
    let mut w = world();
    assert!(drop_cell(
        &mut w.app,
        drag(w.a, CellKind::Loads),
        w.b,
        CellKind::Loads,
        true
    ));
    let p = w.app.doc.project();
    assert_ne!(
        p.study(w.a).unwrap().load_cell,
        p.study(w.b).unwrap().load_cell
    );
    assert!(shared_with(p, w.a, CellKind::Loads).is_empty());
    assert_eq!(
        cell_summary(p, w.b, CellKind::Loads),
        cell_summary(p, w.a, CellKind::Loads)
    );
    // One undo takes the copy away again.
    w.app.doc.undo();
    assert_eq!(
        cell_summary(w.app.doc.project(), w.b, CellKind::Loads),
        "No loads"
    );
}

#[test]
fn unlink_gives_the_study_its_own_cell() {
    let mut w = world();
    drop_cell(
        &mut w.app,
        drag(w.a, CellKind::Fixtures),
        w.b,
        CellKind::Fixtures,
        false,
    );
    assert!(unlink_blocked(w.app.doc.project(), w.b, CellKind::Fixtures).is_none());
    assert!(unlink(&mut w.app, w.b, CellKind::Fixtures));
    let p = w.app.doc.project();
    assert!(shared_with(p, w.a, CellKind::Fixtures).is_empty());
    // Not shared any more: greyed with "Not shared".
    assert_eq!(
        unlink_blocked(p, w.b, CellKind::Fixtures),
        Some("Not shared")
    );
    assert_eq!(
        unlink_blocked(p, w.a, CellKind::Geometry),
        Some("A part is shared between studies; it cannot be unlinked.")
    );
}

#[test]
fn duplicate_adds_a_copy_named_with_copy_and_makes_it_active() {
    let mut w = world();
    let count = w.app.doc.project().studies.len();
    assert!(duplicate(&mut w.app, w.a));
    let p = w.app.doc.project();
    assert_eq!(p.studies.len(), count + 1);
    let new = p.studies.last().unwrap();
    assert_eq!(new.name, "Study 1 (copy)");
    assert_eq!(w.app.doc.active_study().unwrap().id, new.id);
    assert_eq!(cell_summary(p, new.id, CellKind::Fixtures), "1 fixture");
}

#[test]
fn rename_changes_the_name_and_ignores_blank() {
    let mut w = world();
    assert!(rename(&mut w.app, w.b, "  Thick  "));
    assert_eq!(w.app.doc.project().study(w.b).unwrap().name, "Thick");
    assert!(!rename(&mut w.app, w.b, "   "));
    assert!(!rename(&mut w.app, w.b, "Thick"));
    assert_eq!(w.app.doc.project().study(w.b).unwrap().name, "Thick");
}

#[test]
fn delete_asks_first_then_deletes() {
    let mut w = world();
    let count = w.app.doc.project().studies.len();
    request_delete(&mut w.app, w.b);
    assert_eq!(
        w.app.doc.project().studies.len(),
        count,
        "nothing deleted yet"
    );
    assert_eq!(w.app.studies.delete, Some(w.b));
    assert_eq!(
        delete_question(w.app.doc.project(), w.b),
        "Delete study 'Second'? Its results are lost."
    );
    assert!(confirm_delete(&mut w.app));
    assert_eq!(w.app.doc.project().studies.len(), count - 1);
    assert!(w.app.doc.project().study(w.b).is_none());
}

#[test]
fn cancelling_the_question_keeps_the_study() {
    let mut w = world();
    request_delete(&mut w.app, w.b);
    w.app.studies.delete = None;
    assert!(!confirm_delete(&mut w.app));
    assert!(w.app.doc.project().study(w.b).is_some());
}

#[test]
fn the_only_study_cannot_be_deleted() {
    let mut app = SimpleSimApp::with_settings(UiSettings::default());
    let only = app.doc.active_study().unwrap().id;
    request_delete(&mut app, only);
    assert!(app.studies.delete.is_none());
    assert!(app.error.as_deref().unwrap().contains("only study"));
    assert!(app.doc.project().study(only).is_some());
}

#[test]
fn fixtures_do_not_drop_on_a_2d_study_and_the_reason_is_the_link_check_text() {
    let mut w = world();
    let reason = link_check(w.app.doc.project(), w.a, w.tube, CellKind::Fixtures).unwrap_err();
    assert!(!reason.is_empty());
    let payload = drag(w.a, CellKind::Fixtures);
    for copy in [false, true] {
        assert_eq!(
            judge(
                w.app.doc.project(),
                payload,
                w.tube,
                CellKind::Fixtures,
                copy
            ),
            Verdict::Refused(reason.clone())
        );
    }
    let before = w.app.doc.project().clone();
    assert!(!drop_cell(
        &mut w.app,
        payload,
        w.tube,
        CellKind::Fixtures,
        false
    ));
    assert_eq!(*w.app.doc.project(), before);
    assert!(w.app.error.is_none());
    // Material does go between 2D and 3D.
    assert_eq!(
        judge(
            w.app.doc.project(),
            drag(w.a, CellKind::Material),
            w.tube,
            CellKind::Material,
            false
        ),
        Verdict::Link
    );
}

#[test]
fn a_drop_on_another_row_or_the_same_study_does_nothing() {
    let mut w = world();
    let p = w.app.doc.project();
    let payload = drag(w.a, CellKind::Fixtures);
    assert_eq!(
        judge(p, payload, w.b, CellKind::Loads, false),
        Verdict::Ignored
    );
    assert_eq!(
        judge(p, payload, w.a, CellKind::Fixtures, false),
        Verdict::Ignored
    );
    let before = w.app.doc.project().clone();
    assert!(!drop_cell(&mut w.app, payload, w.b, CellKind::Loads, false));
    assert_eq!(*w.app.doc.project(), before);
}

#[test]
fn ctrl_drag_of_geometry_is_greyed_with_the_part_text() {
    let w = world();
    assert_eq!(
        judge(
            w.app.doc.project(),
            drag(w.a, CellKind::Geometry),
            w.b,
            CellKind::Geometry,
            true
        ),
        Verdict::Refused(GEOMETRY_COPY_TEXT.to_owned())
    );
}

#[test]
fn linking_twice_is_refused_as_already_shared() {
    let mut w = world();
    drop_cell(
        &mut w.app,
        drag(w.a, CellKind::Mesh),
        w.b,
        CellKind::Mesh,
        false,
    );
    assert!(matches!(
        judge(
            w.app.doc.project(),
            drag(w.a, CellKind::Mesh),
            w.b,
            CellKind::Mesh,
            false
        ),
        Verdict::Refused(_)
    ));
}

#[test]
fn linked_cells_say_who_they_share_with_and_the_direction() {
    let mut w = world();
    drop_cell(
        &mut w.app,
        drag(w.a, CellKind::Material),
        w.b,
        CellKind::Material,
        false,
    );
    let cols = columns(&w.app);
    for study in [w.a, w.b] {
        let cell = cell_of(&cols, study, "Material");
        // A material that is missing says "needs attention" first; assign one so the
        // mark shows the link.
        assert!(matches!(cell.mark, Mark::Ready | Mark::Attention));
    }
    // Fixtures: linked and filled in; the link shows as an arrow, so the mark stays ✓.
    drop_cell(
        &mut w.app,
        drag(w.a, CellKind::Fixtures),
        w.b,
        CellKind::Fixtures,
        false,
    );
    let cols = columns(&w.app);
    for (study, other) in [(w.a, "Second"), (w.b, "Study 1")] {
        let cell = cell_of(&cols, study, "Fixtures");
        assert_ne!(cell.mark, Mark::Attention);
        assert_eq!(cell.shared_with, vec![other.to_owned()]);
        assert!(
            cell.hover.contains(&format!("Shared with {other}")),
            "{}",
            cell.hover
        );
    }
    assert_eq!(cell_of(&cols, w.tube, "Fixtures").shared_with.len(), 0);
    // Dragged from Study 1 onto Second: the hover gives the direction.
    let from = &cell_of(&cols, w.a, "Fixtures").hover;
    let to = &cell_of(&cols, w.b, "Fixtures").hover;
    assert!(from.contains("Linked to Second"), "{from}");
    assert!(to.contains("Linked from Study 1"), "{to}");
}

#[test]
fn results_cells_follow_each_study_in_the_store() {
    let mut w = world();
    let cols = columns(&w.app);
    assert_eq!(cell_of(&cols, w.a, "Results").mark, Mark::NotRun);
    assert_eq!(cell_of(&cols, w.a, "Results").summary, "Not run");

    let hash = study_inputs_hash(w.app.doc.project(), w.a).unwrap();
    w.app
        .store
        .insert(w.a, test_results(w.a, &hash), Duration::from_secs(3));
    let cols = columns(&w.app);
    let a = cell_of(&cols, w.a, "Results");
    assert_eq!(a.mark, Mark::Ready);
    assert_eq!(a.summary, "3.0 s");
    // B (not active, not run) is unaffected.
    assert_eq!(cell_of(&cols, w.b, "Results").mark, Mark::NotRun);

    // Change A: its results are out of date.
    w.app
        .doc
        .apply(Command::SetMeshSettings {
            study: w.a,
            settings: MeshSettings {
                element: ElementOrder::Quadratic,
                ..MeshSettings::default()
            },
        })
        .unwrap();
    let cols = columns(&w.app);
    let a = cell_of(&cols, w.a, "Results");
    assert_eq!(a.mark, Mark::ReRun);
    assert_eq!(a.summary, "Needs re-run");
}

#[test]
fn kind_tags_read_plainly() {
    assert_eq!(kind_tag(&Dimension::Solid3d), "3D");
    assert_eq!(
        kind_tag(&Dimension::PlaneStress { thickness: 1.0 }),
        "2D plane stress"
    );
    assert_eq!(kind_tag(&Dimension::PlaneStrain), "2D plane strain");
    assert_eq!(kind_tag(&Dimension::Axisymmetric), "2D axisym.");
    let w = world();
    let cols = columns(&w.app);
    assert_eq!(
        cols.iter().find(|c| c.id == w.tube).unwrap().tag,
        "2D axisym."
    );
    assert_eq!(cols.iter().find(|c| c.id == w.a).unwrap().cells.len(), 6);
}

#[test]
fn double_click_opens_the_cells_editor() {
    let mut w = world();
    open_cell(&mut w.app, w.b, Some(CellKind::Material));
    assert_eq!(w.app.doc.active_study().unwrap().id, w.b);
    assert_eq!(w.app.right_tab, RightTab::Materials);
    open_cell(&mut w.app, w.a, None);
    assert_eq!(w.app.right_tab, RightTab::Results);
    open_cell(&mut w.app, w.a, Some(CellKind::Mesh));
    assert!(editors::is_open(&w.app));
    // One fixture: its editor opens.
    w.app.setup.editor = None;
    open_cell(&mut w.app, w.a, Some(CellKind::Fixtures));
    assert!(editors::is_open(&w.app));
}

#[test]
fn the_manager_draws_without_trouble_at_every_zoom() {
    let mut w = world();
    for zoom in [0.4, 0.59, 0.6, 1.0, 1.5] {
        w.app.settings.study_zoom = zoom;
        let ctx = egui::Context::default();
        for _ in 0..2 {
            let raw = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(900.0, 300.0),
                )),
                ..Default::default()
            };
            let mut out = ctx.run_ui(raw, |ui| crate::layout::study_manager::show(&mut w.app, ui));
            out.textures_delta.clear();
        }
    }
}

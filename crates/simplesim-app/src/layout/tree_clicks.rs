//! What clicking a work tree row does. A single click flashes the item for about a second:
//! its faces in the 3D view (fixtures, loads, face groups) and its cell in the study manager.
//! A double-click opens the counterpart: the mesh editor, the Materials tab on the part's
//! material, the Results tab or the Properties tab.

use std::collections::BTreeSet;

use egui::{Color32, Context, Id};
use simplesim_core::{CellKind, FaceId, Project, StudyId, Target};

use crate::actions::Action;
use crate::app::{RightTab, SimpleSimApp};
use crate::editors;

/// How long a tree click flashes (seconds).
pub const FLASH_SECONDS: f64 = 1.0;

/// A study manager cell, as the tree names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlashCell {
    /// One of the five cells with an item behind it.
    Kind(CellKind),
    /// The Results cell.
    Results,
}

impl FlashCell {
    /// The cell as the study manager draws it (`None` is the Results cell).
    fn manager_kind(self) -> Option<CellKind> {
        match self {
            Self::Kind(kind) => Some(kind),
            Self::Results => None,
        }
    }
}

/// The flash a tree click started. Nothing here is saved.
#[derive(Debug, Clone, PartialEq)]
pub struct Flash {
    /// When the click happened (egui time, seconds).
    pub since: f64,
    /// The study whose cell flashes.
    pub study: Option<StudyId>,
    /// The study manager cell that flashes, if any.
    pub cell: Option<FlashCell>,
    /// The faces that flash in the 3D view.
    pub faces: BTreeSet<FaceId>,
    /// The part those faces are on, when the item names one.
    pub part: Option<simplesim_core::PartId>,
}

impl Flash {
    /// Whether the flash is still going `now`.
    pub fn is_active(&self, now: f64) -> bool {
        (0.0..FLASH_SECONDS).contains(&(now - self.since))
    }

    /// Strength of the flash (1 at the click, 0 when it ends).
    pub fn strength(&self, now: f64) -> f32 {
        if self.is_active(now) {
            (1.0 - (now - self.since) / FLASH_SECONDS) as f32
        } else {
            0.0
        }
    }
}

/// The faces a fixture, load or face group with this id covers.
pub fn faces_of(project: &Project, id: u64) -> BTreeSet<FaceId> {
    let target = project
        .fixture_cells
        .iter()
        .flat_map(|c| c.fixtures.iter())
        .find(|f| f.id.0 == id)
        .map(|f| &f.target)
        .or_else(|| {
            project
                .load_cells
                .iter()
                .flat_map(|c| c.loads.iter())
                .find(|l| l.id.0 == id)
                .map(|l| &l.target)
        });
    match target {
        Some(Target::Faces { faces, .. }) => faces.iter().copied().collect(),
        Some(Target::FaceGroup { group }) => project
            .face_group(*group)
            .map(|g| g.faces.iter().copied().collect())
            .unwrap_or_default(),
        Some(_) => BTreeSet::new(),
        None => project
            .face_group(simplesim_core::FaceGroupId(id))
            .map(|g| g.faces.iter().copied().collect())
            .unwrap_or_default(),
    }
}

/// The part a fixture's, load's or face group's faces are on.
fn part_of(project: &Project, id: u64) -> Option<simplesim_core::PartId> {
    let fixtures = project.fixture_cells.iter().flat_map(|c| &c.fixtures);
    let loads = project.load_cells.iter().flat_map(|c| &c.loads);
    let target = fixtures
        .map(|f| (f.id.0, &f.target))
        .chain(loads.map(|l| (l.id.0, &l.target)))
        .find(|(i, _)| *i == id)
        .map(|(_, t)| t);
    match target {
        Some(t) => project.target_part(t),
        None => project
            .face_group(simplesim_core::FaceGroupId(id))
            .map(|g| g.part),
    }
}

/// The study manager cell of a fixture or a load; face and edge groups flash Geometry.
fn cell_of(project: &Project, id: u64) -> Option<FlashCell> {
    if project
        .fixture_cells
        .iter()
        .any(|c| c.fixtures.iter().any(|f| f.id.0 == id))
    {
        Some(FlashCell::Kind(CellKind::Fixtures))
    } else if project
        .load_cells
        .iter()
        .any(|c| c.loads.iter().any(|l| l.id.0 == id))
    {
        Some(FlashCell::Kind(CellKind::Loads))
    } else if project.face_groups.iter().any(|g| g.id.0 == id)
        || project.edge_groups.iter().any(|g| g.id.0 == id)
    {
        // Groups belong to the part.
        Some(FlashCell::Kind(CellKind::Geometry))
    } else {
        None
    }
}

/// Single click on a fixture, load or face group: its faces and its cell flash.
pub fn click_item(app: &mut SimpleSimApp, id: u64, now: f64) {
    // A coordinate system: its triad shows in the 3D view while it is selected.
    let system = app
        .doc
        .project()
        .coordinate_system(simplesim_core::CsId(id))
        .map(|c| c.id);
    app.setup.selected_cs = system;
    let project = app.doc.project();
    let mut faces = faces_of(project, id);
    faces.extend(editors::splits::faces_of(project, id));
    let flash = Flash {
        since: now,
        study: app.doc.active_study().map(|s| s.id),
        cell: cell_of(project, id),
        faces,
        part: part_of(project, id),
    };
    app.studies.flash = Some(flash);
}

/// Single click on a row without faces (Part, Material, Mesh, Results): only its cell flashes.
pub fn click_row(app: &mut SimpleSimApp, title: &str, now: f64) {
    app.setup.selected_cs = None;
    if title == "Results" {
        crate::fine::close_results(app);
    }
    let cell = match title {
        "Part" => Some(FlashCell::Kind(CellKind::Geometry)),
        "Material" => Some(FlashCell::Kind(CellKind::Material)),
        "Mesh" => Some(FlashCell::Kind(CellKind::Mesh)),
        "Fixtures" => Some(FlashCell::Kind(CellKind::Fixtures)),
        "External loads" => Some(FlashCell::Kind(CellKind::Loads)),
        "Results" => Some(FlashCell::Results),
        _ => None,
    };
    app.studies.flash = cell.map(|cell| Flash {
        since: now,
        study: app.doc.active_study().map(|s| s.id),
        cell: Some(cell),
        faces: BTreeSet::new(),
        part: None,
    });
}

/// Double-click on a row without items: opens the counterpart.
pub fn open_row(app: &mut SimpleSimApp, title: &str) {
    match title {
        "Part" => app.right_tab = RightTab::Properties,
        "Results" => app.right_tab = RightTab::Results,
        editors::coord_system::FOLDER => editors::open_coord_system(app),
        editors::splits::FOLDER => editors::splits::open_new(app, &Default::default(), None),
        "Mesh" => {
            let _ = editors::handle_action(app, Action::Mesh);
        }
        "Material" => {
            let name = app
                .doc
                .active_study()
                .and_then(|s| app.doc.project().material_cell(s.material_cell))
                .and_then(|c| c.material)
                .and_then(|m| app.doc.project().material(m))
                .map(|m| m.name.clone());
            app.right_tab = RightTab::Materials;
            // The list scrolls to the material once and highlights it with its details open.
            app.setup.material_scroll = name.is_some();
            app.setup.material_focus = name;
        }
        _ => {}
    }
}

/// Each frame: ends an old flash, tints the flashing faces in the 3D view and publishes the
/// cell flash for the study manager.
pub fn tick(app: &mut SimpleSimApp, ctx: &Context) {
    let now = ctx.input(|i| i.time);
    let active = app.studies.flash.as_ref().is_some_and(|f| f.is_active(now));
    if !active {
        if app.studies.flash.take().is_some() {
            ctx.request_repaint();
        }
        ctx.data_mut(|d| d.remove::<CellFlash>(cell_flash_id()));
        return;
    }
    if let Some(flash) = &app.studies.flash {
        app.view.selected_faces.extend(flash.faces.iter().copied());
        if let Some(part) = flash.part {
            app.view.face_part = Some(part);
        }
        let value = flash.study.zip(flash.cell).map(|(study, cell)| CellFlash {
            study,
            kind: cell.manager_kind(),
            strength: flash.strength(now),
        });
        ctx.data_mut(|d| {
            if let Some(v) = value {
                d.insert_temp(cell_flash_id(), v);
            } else {
                d.remove::<CellFlash>(cell_flash_id());
            }
        });
    }
    ctx.request_repaint_after(std::time::Duration::from_millis(50));
}

/// A study manager cell that is flashing now.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CellFlash {
    /// The study.
    pub study: StudyId,
    /// The cell (`None` is the Results cell).
    pub kind: Option<CellKind>,
    /// 1 at the click, falling to 0.
    pub strength: f32,
}

fn cell_flash_id() -> Id {
    Id::unique("tree_cell_flash")
}

/// How strongly the study manager cell `kind` of `study` flashes (0 to 1), if it does.
pub fn cell_flash(ctx: &Context, study: StudyId, kind: Option<CellKind>) -> Option<f32> {
    ctx.data(|d| d.get_temp::<CellFlash>(cell_flash_id()))
        .filter(|f| f.study == study && f.kind == kind)
        .map(|f| f.strength)
}

/// The colour a flashing cell is washed with.
pub fn flash_colour(strength: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(255, 190, 40, (170.0 * strength.clamp(0.0, 1.0)) as u8)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::document::Document;
    use crate::layout::{kind_icons, toolbar};
    use crate::settings::UiSettings;
    use simplesim_core::{
        Command, Dimension, Face, FaceKind, FixtureKind, LoadKind, Material, MaterialId,
        MaterialSource, PartId, StepFile, Vec3,
    };

    fn face(id: u32) -> Face {
        Face {
            id: FaceId(id),
            kind: FaceKind::Plane,
            area: 10.0,
            centroid: Vec3::new(0.0, 0.0, 0.0),
            normal: Some(Vec3::new(0.0, 0.0, 1.0)),
            axis: None,
            radius: None,
            fingerprint: format!("plane {id}"),
        }
    }

    /// An app with one study that has a part, a material, a fixture and a load.
    fn app_with_items() -> (SimpleSimApp, u64, u64) {
        let mut app = SimpleSimApp::with_settings(UiSettings::default());
        app.doc
            .apply(Command::NewStudy {
                name: "Study 1".into(),
                dimension: Dimension::Solid3d,
                part: None,
                section: None,
            })
            .unwrap();
        let study = app.doc.project().studies[0].id;
        let part = app
            .doc
            .apply(Command::AddPart {
                name: "Bracket".into(),
                step: StepFile::new("b.step", b"x".to_vec()),
                faces: vec![face(1), face(2)],
                edges: Vec::new(),
            })
            .unwrap()
            .created[0];
        app.doc
            .apply(Command::SetStudyPart {
                study,
                part: Some(PartId(part)),
            })
            .unwrap();
        let material = app
            .doc
            .apply(Command::AddMaterial {
                material: Material {
                    orthotropic: None,
                    id: MaterialId(0),
                    name: "Steel".into(),
                    youngs_modulus: 200_000.0,
                    poisson_ratio: 0.3,
                    density: 7.85e-9,
                    yield_strength: Some(250.0),
                    ultimate_strength: None,
                    compressive_strength: None,
                    notes: String::new(),
                    source: MaterialSource::User,
                },
            })
            .unwrap()
            .created[0];
        app.doc
            .apply(Command::SetStudyMaterial {
                study,
                material: Some(MaterialId(material)),
            })
            .unwrap();
        let fixture = app
            .doc
            .apply(Command::AddFixture {
                study,
                name: "Base".into(),
                target: Target::Faces {
                    part: PartId(part),
                    faces: vec![FaceId(1)],
                },
                kind: FixtureKind::Fixed,
            })
            .unwrap()
            .created[0];
        let load = app
            .doc
            .apply(Command::AddLoad {
                study,
                name: "Push".into(),
                target: Target::Faces {
                    part: PartId(part),
                    faces: vec![FaceId(2)],
                },
                kind: LoadKind::Pressure {
                    value: simplesim_core::Magnitude::Value(1.0),
                },
            })
            .unwrap()
            .created[0];
        (app, fixture, load)
    }

    fn toolbar_icon(action: Action) -> &'static str {
        toolbar::groups()
            .iter()
            .flat_map(|g| g.rows.iter().flatten())
            .flat_map(|e| match e {
                toolbar::Entry::Button(b) => vec![*b],
                toolbar::Entry::Menu { items, .. } => items.clone(),
            })
            .find(|b| b.action == Some(action))
            .unwrap()
            .icon
    }

    #[test]
    fn each_kind_has_the_icon_of_its_toolbar_menu_entry() {
        let fixtures = [
            (FixtureKind::Fixed, Action::AddFixed),
            (FixtureKind::Roller, Action::AddRoller),
            (FixtureKind::Hinge, Action::AddHinge),
            (
                FixtureKind::Displacement {
                    x: None,
                    y: None,
                    z: None,
                    system: None,
                },
                Action::AddDisplacement,
            ),
            (
                FixtureKind::Elastic {
                    stiffness_per_area: 1.0,
                },
                Action::AddElastic,
            ),
        ];
        for (kind, action) in fixtures {
            assert_eq!(kind_icons::fixture_icon(&kind), toolbar_icon(action));
        }
        let loads = [
            (
                LoadKind::Pressure {
                    value: simplesim_core::Magnitude::Value(1.0),
                },
                Action::AddPressure,
            ),
            (
                LoadKind::Gravity {
                    acceleration: Vec3::new(0.0, 0.0, -9810.0),
                },
                Action::AddGravity,
            ),
        ];
        for (kind, action) in loads {
            assert_eq!(kind_icons::load_icon(&kind), toolbar_icon(action));
        }
    }

    #[test]
    fn the_tree_rows_carry_the_kind_icon() {
        let (app, _, _) = app_with_items();
        let rows = crate::status::tree_rows(
            app.doc.project(),
            app.doc.active_study(),
            &app.run,
            &app.store,
        );
        let fixtures = rows.iter().find(|r| r.title == "Fixtures").unwrap();
        assert_eq!(
            fixtures.children[0].icon,
            Some(toolbar_icon(Action::AddFixed))
        );
        let loads = rows.iter().find(|r| r.title == "External loads").unwrap();
        assert_eq!(
            loads.children[0].icon,
            Some(toolbar_icon(Action::AddPressure))
        );
    }

    #[test]
    fn double_click_on_part_and_results_selects_their_tabs() {
        let (mut app, _, _) = app_with_items();
        open_row(&mut app, "Part");
        assert_eq!(app.right_tab, RightTab::Properties);
        open_row(&mut app, "Results");
        assert_eq!(app.right_tab, RightTab::Results);
    }

    #[test]
    fn double_click_on_mesh_opens_the_mesh_editor() {
        let (mut app, _, _) = app_with_items();
        open_row(&mut app, "Mesh");
        assert_eq!(app.setup.editor.as_ref().unwrap().title(), "Mesh");
    }

    #[test]
    fn double_click_on_material_shows_the_assigned_material() {
        let (mut app, _, _) = app_with_items();
        open_row(&mut app, "Material");
        assert_eq!(app.right_tab, RightTab::Materials);
        assert_eq!(app.setup.material_focus.as_deref(), Some("Steel"));
        assert!(app.setup.material_scroll);
    }

    #[test]
    fn clicking_a_face_group_flashes_its_faces_and_the_geometry_cell() {
        let (mut app, _, _) = app_with_items();
        let part = app.doc.project().parts[0].id;
        let group = app
            .doc
            .apply(Command::AddFaceGroup {
                name: "Holes".into(),
                part,
                faces: vec![FaceId(1), FaceId(2)],
            })
            .unwrap()
            .created[0];
        click_item(&mut app, group, 3.0);
        let flash = app.studies.flash.unwrap();
        assert_eq!(flash.faces, BTreeSet::from([FaceId(1), FaceId(2)]));
        assert_eq!(flash.cell, Some(FlashCell::Kind(CellKind::Geometry)));
    }

    #[test]
    fn clicking_a_fixture_flashes_its_faces_and_cell_for_a_second() {
        let (mut app, fixture, load) = app_with_items();
        click_item(&mut app, fixture, 10.0);
        let flash = app.studies.flash.clone().unwrap();
        assert_eq!(flash.faces, BTreeSet::from([FaceId(1)]));
        assert_eq!(flash.cell, Some(FlashCell::Kind(CellKind::Fixtures)));
        assert!(flash.is_active(10.5));
        assert!(!flash.is_active(11.1));
        click_item(&mut app, load, 20.0);
        let flash = app.studies.flash.unwrap();
        assert_eq!(flash.faces, BTreeSet::from([FaceId(2)]));
        assert_eq!(flash.cell, Some(FlashCell::Kind(CellKind::Loads)));
    }

    #[test]
    fn clicking_a_row_without_faces_flashes_only_its_cell() {
        let (mut app, _, _) = app_with_items();
        for (title, cell) in [
            ("Material", FlashCell::Kind(CellKind::Material)),
            ("Part", FlashCell::Kind(CellKind::Geometry)),
            ("Mesh", FlashCell::Kind(CellKind::Mesh)),
            ("Results", FlashCell::Results),
        ] {
            click_row(&mut app, title, 5.0);
            let flash = app.studies.flash.clone().unwrap();
            assert!(flash.faces.is_empty(), "{title}");
            assert_eq!(flash.cell, Some(cell), "{title}");
        }
    }

    #[test]
    fn the_flash_ends_and_tints_only_while_it_lasts() {
        let (mut app, fixture, _) = app_with_items();
        let study = app.doc.project().studies[0].id;
        let ctx = Context::default();
        click_item(&mut app, fixture, 0.0);
        for (time, flashing) in [(0.4, true), (1.5, false)] {
            app.view.selected_faces.clear();
            let input = egui::RawInput {
                time: Some(time),
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| {
                tick(&mut app, ui.ctx());
                let cell = cell_flash(ui.ctx(), study, Some(CellKind::Fixtures));
                assert_eq!(cell.is_some(), flashing);
            });
            out.textures_delta.clear();
            assert_eq!(app.view.selected_faces.contains(&FaceId(1)), flashing);
            assert_eq!(app.studies.flash.is_some(), flashing);
        }
    }

    /// A typed coordinate system added to the app's project.
    fn add_system(app: &mut SimpleSimApp) -> u64 {
        app.doc
            .apply(Command::AddCoordinateSystem {
                name: "Bore".into(),
                definition: simplesim_core::coords::CsDefinition::Typed {
                    origin: Vec3::new(1.0, 2.0, 3.0),
                    angles_deg: [0.0; 3],
                },
            })
            .unwrap()
            .created[0]
    }

    #[test]
    fn clicking_a_coordinate_system_selects_it_and_another_row_clears_it() {
        let (mut app, fixture, _) = app_with_items();
        let id = add_system(&mut app);
        click_item(&mut app, id, 0.0);
        assert_eq!(app.setup.selected_cs, Some(simplesim_core::CsId(id)));
        // It flashes like any row (no faces, no study cell).
        assert!(app.studies.flash.as_ref().unwrap().faces.is_empty());
        click_item(&mut app, fixture, 1.0);
        assert_eq!(app.setup.selected_cs, None);
        click_item(&mut app, id, 2.0);
        click_row(&mut app, "Mesh", 3.0);
        assert_eq!(app.setup.selected_cs, None);
    }

    #[test]
    fn double_click_opens_the_coordinate_system_editor_in_advanced_mode_only() {
        let (mut app, _, _) = app_with_items();
        let id = add_system(&mut app);
        app.settings.mode = crate::settings::UiMode::Simple;
        open_row(&mut app, editors::coord_system::FOLDER);
        assert!(app.setup.editor.is_none(), "Simple mode never opens it");
        app.settings.mode = crate::settings::UiMode::Advanced;
        open_row(&mut app, editors::coord_system::FOLDER);
        assert!(matches!(
            app.setup.editor,
            Some(editors::Editor::CoordSystem(_))
        ));
        app.setup.editor = None;
        editors::edit_item(&mut app, id);
        let Some(editors::Editor::CoordSystem(e)) = &app.setup.editor else {
            panic!("expected the coordinate system editor");
        };
        assert_eq!(e.edit, Some(simplesim_core::CsId(id)));
        assert_eq!(e.name, "Bore");
    }

    #[test]
    fn the_work_tree_lists_systems_with_their_icon_for_advanced_mode() {
        let (mut app, _, _) = app_with_items();
        let id = add_system(&mut app);
        let row = crate::status::coordinate_systems_row(app.doc.project());
        assert_eq!(row.title, "Coordinate systems");
        assert_eq!(row.children.len(), 1);
        assert_eq!(row.children[0].id, Some(id));
        assert_eq!(row.children[0].icon, Some(kind_icons::COORDINATE_SYSTEM));
        assert!(row.children[0].summary.contains("Typed origin and angles"));
        assert!(row.children[0].summary.contains("Origin (1, 2, 3) mm"));
        // The rows of the study never include the folder: the tree adds it in Advanced mode.
        let rows = crate::status::tree_rows(
            app.doc.project(),
            app.doc.active_study(),
            &app.run,
            &app.store,
        );
        assert!(rows.iter().all(|r| r.title != "Coordinate systems"));
        let empty = crate::status::coordinate_systems_row(&Document::new().project().clone());
        assert!(empty.children.is_empty());
        assert!(empty.summary.contains("Double-click"));
    }
}

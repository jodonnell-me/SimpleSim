//! The joint and connector screens of the `SIMPLESIM_PARTS` hook (0.9.4): `bolt`, `joint`,
//! `pin`, `spring`, `folders` and, solved, `results`, `results-explode`, `results-part`,
//! `results-joints` and `results-connectors`; each also with `-advanced`. Two plates with
//! two holes of 9 mm, one on the other.

use simplesim_core::assembly::{BoltSize, ConnectorKind};
use simplesim_core::{Command, FixtureKind, LoadKind, Magnitude, PartId, Target};
use simplesim_mesh::Solid;

use crate::app::SimpleSimApp;
use crate::editors::{self, Editor, Which};
use crate::settings::UiMode;

/// The part names of the two plates.
pub(crate) const NAMES: [&str; 2] = ["Base", "Cover"];

/// Whether `screen` is one of these.
pub(crate) fn is_ours(screen: &str) -> bool {
    matches!(
        screen.trim_end_matches("-advanced"),
        "bolt" | "joint" | "pin" | "spring" | "folders"
    ) || screen.starts_with("results")
}

/// How far the Results tab is scrolled for `screen`.
pub(crate) fn scroll(screen: &str) -> f32 {
    match screen.trim_end_matches("-advanced") {
        "results-joints" => 620.0,
        "results-connectors" => 1100.0,
        _ => 0.0,
    }
}

/// Two bolts, fixtures and a load, then solved and shown.
fn solve(app: &mut SimpleSimApp, screen: &str, base: PartId, cover: PartId) -> Result<(), String> {
    let study = app.doc.active_study().map(|s| s.id).ok_or("no study")?;
    let materials = simplesim_core::materials::starter_materials();
    let steel = materials.first().ok_or("no materials")?;
    crate::layout::materials_tab::assign_material(&mut app.doc, study, steel)
        .map_err(|e| e.to_string())?;
    let face = |app: &SimpleSimApp, part: PartId, up: f64| {
        (app.doc.project().part(part)?.faces.iter())
            .find(|f| f.normal.is_some_and(|n| n.z * up > 0.9))
            .map(|f| f.id)
    };
    let target = |part, face: Option<simplesim_core::FaceId>| Target::Faces {
        part,
        faces: face.into_iter().collect(),
    };
    let commands = [
        Command::AddFixture {
            study,
            name: "Held".into(),
            target: target(base, face(app, base, -1.0)),
            kind: FixtureKind::Fixed,
        },
        Command::AddLoad {
            study,
            name: "Push".into(),
            target: target(cover, face(app, cover, 1.0)),
            kind: LoadKind::Pressure {
                value: Magnitude::Value(2.0),
            },
        },
    ];
    for command in commands {
        app.doc.apply(command).map_err(|e| e.to_string())?;
    }
    crate::joint_search::finish(app);
    let control = simplesim_core::run::RunControl::new();
    let results =
        crate::run::solve_study(app.doc.project(), study, &control).map_err(|e| e.to_string())?;
    app.results.set_results(results, &mut app.view);
    app.right_tab = crate::app::RightTab::Results;
    match screen.trim_end_matches("-advanced") {
        "results-explode" => app.view.parts_view.explode = 0.8,
        "results-part" => app.results.show_part(Some(cover)),
        _ => {}
    }
    app.results.sync(
        app.doc.project(),
        &mut app.view,
        crate::view3d::ColorMap::Viridis,
        false,
    );
    Ok(())
}

/// The two plates.
pub(crate) fn solids() -> [Solid; 2] {
    let plate = |z: f64, height: f64| {
        let block = Solid::cuboid([0.0, 0.0, z], [60.0, 30.0, height]);
        [15.0, 45.0].into_iter().fold(block, |b, x| {
            b.cut(Solid::cylinder(
                [x, 15.0, z - 1.0],
                [0.0, 0.0, height + 2.0],
                4.5,
            ))
        })
    };
    [plate(0.0, 10.0), plate(10.0, 6.0)]
}

/// The round edge of the hole at `x` in the face at height `z`.
fn hole_edge(
    app: &SimpleSimApp,
    part: PartId,
    x: f64,
    z: f64,
) -> Option<simplesim_core::PartEdgeId> {
    let part = app.doc.project().part(part)?;
    (part.edges.iter())
        .find(|e| {
            e.circle
                .is_some_and(|c| (c.centre.x - x).abs() < 0.1 && (c.centre.z - z).abs() < 0.1)
        })
        .map(|e| e.id)
}

fn hole_face(app: &SimpleSimApp, part: PartId, x: f64) -> Option<simplesim_core::FaceId> {
    let part = app.doc.project().part(part)?;
    (part.faces.iter())
        .find(|f| f.radius.is_some() && (f.centroid.x - x).abs() < 5.0)
        .map(|f| f.id)
}

/// Picks head and nut of the bolt editor on the hole at `x`.
fn pick_bolt(app: &mut SimpleSimApp, base: PartId, cover: PartId, x: f64) -> Result<(), String> {
    let head = hole_edge(app, cover, x, 16.0).ok_or("no hole edge")?;
    let nut = hole_edge(app, base, x, 0.0).ok_or("no hole edge")?;
    let project = app.doc.project().clone();
    let Some(Editor::Connector(e)) = app.setup.editor.as_mut() else {
        return Err("no editor".into());
    };
    e.edge_clicked(&project, cover, head)?;
    e.edge_clicked(&project, base, nut)?;
    e.force = "5000".into();
    Ok(())
}

/// Sets up the state of one screen.
pub(crate) fn arrange(
    app: &mut SimpleSimApp,
    screen: &str,
    base: PartId,
    cover: PartId,
) -> Result<(), String> {
    if screen.ends_with("-advanced") {
        app.settings.mode = UiMode::Advanced;
    }
    if screen.starts_with("results") {
        // The bolts first, then solved.
        arrange(app, "folders", base, cover)?;
        if screen.ends_with("-advanced") {
            app.settings.mode = UiMode::Advanced;
        }
        return solve(app, screen, base, cover);
    }
    match screen.trim_end_matches("-advanced") {
        "joint" => {
            let id = (app.doc.active_study())
                .and_then(|s| s.assembly.joints.first())
                .map(|j| j.id.0)
                .ok_or("no joint")?;
            editors::edit_item(app, id);
        }
        "bolt" => {
            editors::open_new_connector(app, Which::Bolt);
            pick_bolt(app, base, cover, 15.0)?;
            if let Some(Editor::Connector(e)) = app.setup.editor.as_mut() {
                e.all_equal = true;
            }
        }
        "pin" | "spring" => {
            let which = if screen.starts_with("pin") {
                Which::Pin
            } else {
                Which::Spring
            };
            editors::open_new_connector(app, which);
            let (a, b) = (hole_face(app, base, 15.0), hole_face(app, cover, 15.0));
            let (Some(a), Some(b), Some(Editor::Connector(e))) = (a, b, app.setup.editor.as_mut())
            else {
                return Err("The connector editor needs Advanced mode.".into());
            };
            e.face_clicked(base, a)?;
            e.face_clicked(cover, b)?;
            e.stiffness = "1000".into();
        }
        _ => {
            // Two bolts, one of them left in the tree with the Sliding joint.
            editors::open_new_connector(app, Which::Bolt);
            pick_bolt(app, base, cover, 15.0)?;
            let commands = match app.setup.editor.take() {
                Some(Editor::Connector(mut e)) => {
                    e.all_equal = true;
                    e.commands(app.doc.project())?
                }
                _ => return Err("no editor".into()),
            };
            crate::part_edits::apply(&mut app.doc, commands).map_err(|e| e.to_string())?;
            crate::joint_search::finish(app);
            let bolts = app.doc.active_study().map_or(0, |s| {
                (s.assembly.connectors.iter())
                    .filter(|c| {
                        matches!(&c.kind, ConnectorKind::Bolt(b) if b.size == BoltSize::Metric { m: 8 })
                    })
                    .count()
            });
            if bolts != 2 {
                return Err(format!("{bolts} bolts were made, not two."));
            }
        }
    }
    editors::mark_picks(app);
    Ok(())
}

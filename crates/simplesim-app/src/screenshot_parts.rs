//! The `SIMPLESIM_PARTS` screenshot hook (0.9.4): `SIMPLESIM_PARTS=<screen> simplesim
//! --screenshot out.bmp` builds a small assembly with Gmsh and draws one of the parts
//! screens with the same code as the window. Screens: import, tree, menu, hidden, explode,
//! move, replace, loose, and the joint and connector screens of `screenshot_connectors`.

use std::path::Path;
use std::sync::Arc;

use simplesim_core::{Command, FixtureKind, LoadKind, Magnitude, PartId, Target};
use simplesim_mesh::{Solid, build_step_bodies, read_bodies};

use crate::app::SimpleSimApp;
use crate::editors;
use crate::import_window::BodiesChoice;
use crate::layout;
use crate::screenshot::{self, HEIGHT, WIDTH};
use crate::screenshot_connectors as connectors;
use crate::view3d::PartState;
use crate::view3d::widget::ViewInput;

const NAMES: [&str; 4] = ["Base plate", "Pin", "Block", "Lid"];

/// A plate with a hole, a pin in it, a block on it and a lid above everything.
fn solids(block_height: f64) -> [Solid; 4] {
    let plate = Solid::cuboid([0.0; 3], [80.0, 50.0, 10.0]);
    let hole = Solid::cylinder([20.0, 25.0, -1.0], [0.0, 0.0, 12.0], 6.0);
    [
        plate.cut(hole),
        Solid::cylinder([20.0, 25.0, 0.0], [0.0, 0.0, 30.0], 6.0),
        Solid::cuboid([48.0, 10.0, 10.0], [25.0, 30.0, block_height]),
        Solid::cuboid([0.0, 0.0, 45.0], [80.0, 50.0, 5.0]),
    ]
}

fn step(solids: &[Solid], names: &[&str]) -> Result<Vec<u8>, String> {
    let bytes = build_step_bodies(solids).map_err(|e| e.to_string())?;
    let mut text = String::from_utf8(bytes).map_err(|e| e.to_string())?;
    let start = text
        .find("'Open CASCADE STEP translator")
        .ok_or("no names in the file")?
        + 1;
    let whole = text[start..].split('\'').next().unwrap_or("").to_string();
    for (i, name) in names.iter().enumerate() {
        text = text.replace(&format!("'{whole}.{}'", i + 1), &format!("'{name}'"));
    }
    Ok(text.into_bytes())
}

/// The app with the four bodies imported (or, for `import`, waiting in the window).
fn assembly(screen: &str) -> Result<SimpleSimApp, String> {
    let mut app = SimpleSimApp::with_settings(crate::settings::UiSettings::default());
    app.start.open = false;
    let bytes = if connectors::is_ours(screen) {
        step(&connectors::solids(), &connectors::NAMES)?
    } else {
        step(&solids(20.0), &NAMES)?
    };
    let bodies = read_bodies("clamp.step", &bytes).map_err(|e| e.to_string())?;
    let mut choice = BodiesChoice::new("clamp.step".into(), bytes, bodies);
    if screen == "import" {
        choice.hover = Some(2);
        app.setup.choose_bodies = Some(choice);
        return Ok(app);
    }
    crate::import_window::apply(&mut app, choice);
    match app.error.take() {
        Some(e) => Err(e),
        None => {
            crate::joint_search::finish(&mut app);
            Ok(app)
        }
    }
}

fn id(app: &SimpleSimApp, name: &str) -> Result<PartId, String> {
    (app.doc.project().parts.iter())
        .find(|p| p.name == name)
        .map(|p| p.id)
        .ok_or_else(|| format!("no part '{name}'"))
}

/// Sets up the state of one screen.
fn arrange(app: &mut SimpleSimApp, screen: &str) -> Result<(), String> {
    if screen == "import" {
        return Ok(());
    }
    let study = app.doc.active_study().map(|s| s.id).ok_or("no study")?;
    if connectors::is_ours(screen) {
        let [base, cover] = connectors::NAMES.map(|n| id(app, n));
        return connectors::arrange(app, screen, base?, cover?);
    }
    let (plate, pin, lid) = (id(app, NAMES[0])?, id(app, NAMES[1])?, id(app, NAMES[3])?);
    let materials = simplesim_core::materials::starter_materials();
    let steel = materials.first().ok_or("no materials")?;
    layout::materials_tab::assign_material(&mut app.doc, study, steel)
        .map_err(|e| e.to_string())?;
    let aluminium = materials.iter().find(|m| m.name.contains("lumin"));
    crate::part_material::assign(&mut app.doc, study, lid, aluminium).map_err(|e| e.to_string())?;
    app.status_note = String::new();
    match screen {
        "tree" | "menu" => {}
        "hidden" => {
            app.view.parts_view.hide(lid);
            app.view.parts_view.toggle_see_through(plate);
        }
        "explode" => app.view.parts_view.explode = 0.7,
        "move" => {
            editors::open_move_part(app, lid);
            let top = |part: PartId, up: f64| {
                let p = app.doc.project().part(part)?;
                let face = (p.faces.iter())
                    .filter(|f| f.normal.is_some_and(|n| n.z * up > 0.9))
                    .max_by(|a, b| a.centroid.z.total_cmp(&b.centroid.z))?;
                Some(face.id)
            };
            // The lid's underside against the top of the pin.
            let (under, onto) = (top(lid, -1.0), top(pin, 1.0));
            let project = app.doc.project().clone();
            if let Some(editors::Editor::MovePart(m)) = app.setup.editor.as_mut() {
                if let Some(under) = under {
                    m.face_clicked(&project, lid, under);
                }
                if let Some(onto) = onto {
                    m.face_clicked(&project, pin, onto);
                }
                app.view.face_part = Some(lid);
                app.view.selected_faces = under.into_iter().collect();
                app.view.extra_selected = onto.map(|f| (pin, f)).into_iter().collect();
            }
        }
        "replace" => {
            // The block is taller, the lid is gone and a second pin is new.
            let [plate_solid, pin_solid, block, _] = solids(28.0);
            let new = [
                plate_solid,
                pin_solid,
                block,
                Solid::cylinder([8.0, 8.0, 10.0], [0.0, 0.0, 14.0], 4.0),
            ];
            let bytes = step(&new, &[NAMES[0], NAMES[1], NAMES[2], "Stop pin"])?;
            let update =
                simplesim_mesh::replace_file(app.doc.project(), plate, "clamp-v2.step", &bytes)
                    .map_err(|e| e.to_string())?;
            app.setup.reimport.bodies = Some(update);
        }
        "loose" => {
            let face = app.doc.project().part(plate).and_then(|p| p.faces.first());
            let target = Target::Faces {
                part: plate,
                faces: face.map(|f| f.id).into_iter().collect(),
            };
            let commands = [
                Command::AddFixture {
                    study,
                    name: "Base".into(),
                    target: target.clone(),
                    kind: FixtureKind::Fixed,
                },
                Command::AddLoad {
                    study,
                    name: "Push".into(),
                    target,
                    kind: LoadKind::Pressure {
                        value: Magnitude::Value(1.0),
                    },
                },
            ];
            for command in commands {
                app.doc.apply(command).map_err(|e| e.to_string())?;
            }
            let why =
                simplesim_core::assembly::loose_part_problems(app.doc.project(), study).join(" ");
            app.run.status = crate::run::RunStatus::Failed(why.clone());
            app.error = Some(why);
            app.view.lit_part = Some(lid);
        }
        other => {
            return Err(format!(
                "'{other}' is not understood. Use import, tree, menu, hidden, explode, move, \
                 replace, loose, bolt, joint, pin, spring or folders (-advanced)."
            ));
        }
    }
    Ok(())
}

/// The colour bar and pins, and the Results tab at the right.
fn results_overlay(app: &mut SimpleSimApp, ui: &mut egui::Ui, area: egui::Rect, screen: &str) {
    let rect = egui::Rect::from_min_max(egui::pos2(area.max.x - 300.0, area.min.y), area.max);
    let view = egui::Rect::from_min_max(area.min, egui::pos2(rect.min.x, area.max.y));
    crate::results::draw_overlays(app, ui, view);
    egui::Area::new(egui::Id::unique("results_tab_picture"))
        .fixed_pos(rect.min)
        .show(ui.ctx(), |ui| {
            egui::Frame::NONE
                .fill(egui::Color32::from_gray(245))
                .inner_margin(8)
                .show(ui, |ui| {
                    ui.set_min_size(rect.size() - egui::vec2(16.0, 16.0));
                    ui.set_max_size(rect.size() - egui::vec2(16.0, 16.0));
                    egui::ScrollArea::vertical()
                        .id_salt("results_tab_picture_scroll")
                        .vertical_scroll_offset(connectors::scroll(screen))
                        .show(ui, |ui| layout::results_tab::show(app, ui));
                });
        });
}

/// Makes the picture and writes it to `out`.
pub(crate) fn run(out: &Path, text: &str) -> Result<(), String> {
    let screen = text.trim().to_string();
    let mut app = assembly(&screen)?;
    arrange(&mut app, &screen)?;
    // Read the drawings of the parts, as the window does.
    let ctx = egui::Context::default();
    let start = std::time::Instant::now();
    loop {
        app.parts.sync(app.doc.project(), &ctx);
        app.parts.poll();
        let all = app.doc.project().parts.iter();
        if (all.map(|p| app.parts.get(p.id))).all(|s| matches!(s, Some(PartState::Ready(_)))) {
            break;
        }
        if start.elapsed().as_secs() > 60 {
            return Err("The parts could not be read.".into());
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    // The Move part editor shows the typed place before OK, as the window's frame does.
    if let Some(editors::Editor::MovePart(m)) = app.setup.editor.as_mut() {
        m.update_preview(app.doc.project(), app.parts.get(m.part));
    }
    let shown = crate::parts_scene::shown(&app).ok_or("The study has one part only.")?;
    let symbols = app.doc.active_study().map_or_else(Vec::new, |study| {
        crate::parts_scene::symbols(app.doc.project(), study, &shown.scene)
    });
    let first = shown
        .scene
        .parts
        .first()
        .map(|p| (p.id, Arc::clone(&p.display)));
    if screen == "import" {
        app.view.lit_part = app.setup.choose_bodies.as_ref().and_then(BodiesChoice::lit);
    }
    // Results draw all their parts themselves.
    if !app.view.showing_results() {
        app.view.assembly = Some(shown.scene);
    }
    let input = ViewInput {
        part: first.as_ref().map(|(id, d)| (*id, d.as_ref())),
        symbols: &symbols,
        dark: false,
        message: shown.message,
    };
    let (device, queue) = screenshot::headless_device()?;
    app.view.zoom_to_fit();
    // Room round the parts for the tree and the windows.
    let mut image =
        screenshot::render_image(&mut app.view, &input, &device, &queue, [WIDTH, HEIGHT])?;
    let mut first_pass = true;
    screenshot::draw_overlay(&mut image, &device, &queue, |ui, area| {
        // A new egui area is hidden on its first pass: ask for a second one.
        ui.ctx().all_styles_mut(|s| s.animation_time = 0.0);
        if std::mem::take(&mut first_pass) {
            ui.ctx().request_discard("size the areas");
        }
        let ctx = ui.ctx().clone();
        // Connector marks and round edges, as the view draws them.
        layout::connector_marks::show(&app, ui, area);
        if let Some(edges) = &app.view.round_edges {
            let aspect = area.width() / area.height();
            edges.draw(&ui.painter_at(area), &app.view.camera, area, aspect);
        }
        egui::Panel::bottom("progress").show(ui, |ui| layout::status_strip::show(&mut app, ui));
        // The view is what the status line leaves, as in the window.
        let area = area.intersect(ui.available_rect_before_wrap());
        app.export.view_rect = Some(area);
        let anchor = area.min + egui::vec2(12.0, 48.0);
        layout::work_tree::overlay(&mut app, &ctx, anchor);
        layout::explode_slider::show(&mut app, &ctx, area);
        crate::import_window::show(&mut app, &ctx);
        crate::replace_window::show(&mut app, &ctx);
        if app.view.showing_results() {
            results_overlay(&mut app, ui, area, &screen);
        }
        if screen == "menu"
            && let Ok(block) = id(&app, NAMES[2])
        {
            egui::Area::new(egui::Id::unique("part_menu"))
                .fixed_pos(area.center())
                .show(&ctx, |ui| {
                    egui::Frame::popup(ui.style()).show(ui, |ui| {
                        ui.set_width(230.0);
                        layout::parts_tree::view_menu(&mut app, ui, block);
                    });
                });
        }
        if screen == "loose" {
            app.dialogs(&ctx);
        }
    })?;
    std::fs::write(out, screenshot::bmp_bytes(&image))
        .map_err(|e| format!("Could not write '{}': {e}", out.display()))
}

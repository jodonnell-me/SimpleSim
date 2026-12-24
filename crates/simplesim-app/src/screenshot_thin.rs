//! The `SIMPLESIM_THIN` screenshot hook (0.9.6): `SIMPLESIM_THIN=<screen> simplesim
//! --screenshot out.bmp` builds a small model with Gmsh and draws one of the shell and beam
//! screens with the same code as the window. Screens: shell-editor, shell, import, tree,
//! beams, section, load, mesh, menu, design; add `-dark` for the dark look (`SIMPLESIM_THIN=beams-dark`).
//! Beams and load are drawn in Advanced mode, the others in Simple mode.

use std::path::Path;
use std::sync::Arc;

use simplesim_core::cross_section::{SectionShape, SectionSize};
use simplesim_core::design::{DesignParameter, DesignValues};
use simplesim_core::run::RunControl;
use simplesim_core::{
    BeamId, BeamPointId, Command, CrossSectionId, DesignStudyId, FaceId, FixtureKind,
    ForceDirection, ForceDistribution, LoadKind, PartId, Target, Vec3,
};
use simplesim_mesh::{Solid, build_step, import_cad};
use simplesim_solver::design_run::{DesignEvent, run_design};

use crate::app::SimpleSimApp;
use crate::editors::{self, Editor};
use crate::import_window::BodiesChoice;
use crate::layout;
use crate::screenshot::{self, HEIGHT, WIDTH};
use crate::settings::UiMode;
use crate::view3d::PartState;
use crate::view3d::render::Renderer;
use crate::view3d::widget::ViewInput;

/// A plate with another standing on its middle, and lines: one ends on the middle of another.
const MIXED: &str = "Rectangle(1) = {0,0,0, 120,60};
Rectangle(2) = {0,30,0, 120,40};
Rotate {{1,0,0}, {0,30,0}, Pi/2} {Surface{2};}
Point(100) = {0,0,80};
Point(101) = {180,0,80};
Point(102) = {90,0,80};
Point(103) = {90,60,80};
Line(100) = {100,101};
Line(101) = {102,103};";

/// The points of a small table (mm) and the lines between them.
const TABLE: [[f64; 3]; 8] = [
    [0.0, 0.0, 0.0],
    [0.0, 0.0, 400.0],
    [600.0, 0.0, 0.0],
    [600.0, 0.0, 400.0],
    [600.0, 350.0, 0.0],
    [600.0, 350.0, 400.0],
    [0.0, 350.0, 0.0],
    [0.0, 350.0, 400.0],
];
const LINES: [(usize, usize); 8] = [
    (0, 1),
    (2, 3),
    (4, 5),
    (6, 7),
    (1, 3),
    (3, 5),
    (5, 7),
    (7, 1),
];

pub(crate) fn say<T, E: std::fmt::Display>(r: Result<T, E>) -> Result<T, String> {
    r.map_err(|e| e.to_string())
}

pub(crate) fn apply(app: &mut SimpleSimApp, command: Command) -> Result<Vec<u64>, String> {
    Ok(say(app.doc.apply(command))?.created)
}

/// An L-shaped sheet metal bracket, 2 mm thick, as one part.
pub(crate) fn bracket(app: &mut SimpleSimApp) -> Result<(PartId, Vec<FaceId>), String> {
    let outline = vec![
        [0.0, 0.0],
        [80.0, 0.0],
        [80.0, 2.0],
        [2.0, 2.0],
        [2.0, 60.0],
        [0.0, 60.0],
    ];
    let bytes = say(build_step(&Solid::prism(outline, 0.0, 50.0)))?;
    let cad = say(import_cad("bracket.step", &bytes))?;
    let part = say(crate::import::add_part_with_edges(
        &mut app.doc,
        "bracket.step",
        bytes,
        cad.faces.clone(),
        cad.edges,
    ))?;
    app.parts
        .insert_ready(app.doc.project(), part, Arc::new(cad.display));
    // The two inner faces of the L: one side of the sheet.
    let inner = (cad.faces.iter())
        .filter(|f| {
            let n = f.normal;
            let c = f.centroid;
            n.is_some_and(|n| (n.y > 0.9 && c.y < 3.0) || (n.x > 0.9 && c.x < 3.0))
        })
        .map(|f| f.id)
        .collect();
    Ok((part, inner))
}

/// A table of beams with a section, legs held and a load.
pub(crate) fn table(app: &mut SimpleSimApp) -> Result<CrossSectionId, String> {
    let section = apply(
        app,
        Command::AddCrossSection {
            name: "Square tube 40 × 3".into(),
            shape: SectionShape::RectangularTube {
                height: 40.0,
                width: 40.0,
                wall: 3.0,
            },
        },
    )?;
    let section = CrossSectionId(section[0]);
    editors::open_beams(app, None);
    let Some(Editor::Beams(e)) = app.setup.editor.as_mut() else {
        return Err("The Beams editor did not open.".into());
    };
    e.section = Some(section);
    e.chain = false;
    for p in TABLE {
        e.place(Vec3::new(p[0], p[1], p[2]));
    }
    e.chain = true;
    for (a, b) in LINES {
        e.last = None;
        e.use_point(BeamPointId(a as u32 + 1));
        e.use_point(BeamPointId(b as u32 + 1));
    }
    e.last = None;
    let commands = e.commands(app.doc.project())?;
    for c in commands {
        apply(app, c)?;
    }
    app.setup.editor = None;
    Ok(section)
}

pub(crate) fn supports_and_load(app: &mut SimpleSimApp) -> Result<(), String> {
    let study = app.doc.active_study().map(|s| s.id).ok_or("no study")?;
    let frame = app.doc.project().frames.first().ok_or("no frame")?.id;
    apply(
        app,
        Command::AddFixture {
            study,
            name: "Fixed 1".into(),
            target: Target::BeamPoints {
                frame,
                points: [1, 3, 5, 7].map(BeamPointId).to_vec(),
            },
            kind: FixtureKind::Fixed,
        },
    )?;
    apply(
        app,
        Command::AddLoad {
            study,
            name: "Force 1".into(),
            target: Target::Beams {
                frame,
                beams: vec![BeamId(5), BeamId(7)],
            },
            kind: LoadKind::Force {
                direction: ForceDirection::Vector {
                    force: Vec3::new(0.0, 0.0, -800.0),
                    system: None,
                },
                distribution: ForceDistribution::Total,
            },
        },
    )?;
    Ok(())
}

pub(crate) fn steel(app: &mut SimpleSimApp) -> Result<(), String> {
    let study = app.doc.active_study().map(|s| s.id).ok_or("no study")?;
    let materials = simplesim_core::materials::starter_materials();
    let steel = materials.first().ok_or("no materials")?;
    say(layout::materials_tab::assign_material(
        &mut app.doc,
        study,
        steel,
    ))
    .map(drop)
}

fn arrange(app: &mut SimpleSimApp, screen: &str) -> Result<(), String> {
    match screen {
        "shell-editor" | "shell" | "menu" | "mesh" => {
            let (part, faces) = bracket(app)?;
            steel(app)?;
            editors::shell::open(app, part, None);
            if let Some(Editor::Shell(e)) = app.setup.editor.as_mut() {
                e.faces.extend(faces);
            }
            if screen != "shell-editor" {
                measured(app)?;
                let Some(editor) = app.setup.editor.take() else {
                    return Err("no editor".into());
                };
                for c in editor.commands(app.doc.project(), app.doc.active_study())? {
                    apply(app, c)?;
                }
            }
            if screen == "mesh" {
                let _ = editors::handle_action(app, crate::actions::Action::Mesh);
            }
        }
        "tree" => {
            app.settings.mode = UiMode::Advanced;
            let bytes = say(simplesim_mesh::testing::cad_of_script(MIXED, "step"))?;
            let cad = say(simplesim_mesh::read_cad("frame.step", &bytes))?;
            let mut choice = BodiesChoice::of_file("frame.step".into(), bytes, cad);
            if let Some(s) = &mut choice.surfaces {
                s.thickness = "1.5".into();
            }
            crate::import_window::apply(app, choice);
            steel(app)?;
            let section = apply(
                app,
                Command::AddCrossSection {
                    name: "Round bar 8".into(),
                    shape: SectionShape::RoundBar { diameter: 8.0 },
                },
            )?;
            let frame = app.doc.project().frames.first().ok_or("no frame")?;
            let (frame, mut beams) = (frame.id, frame.beams.clone());
            for b in &mut beams {
                b.section = Some(CrossSectionId(section[0]));
            }
            apply(app, Command::UpdateBeams { frame, beams })?;
            app.status_note = String::new();
        }
        "import" => {
            let bytes = say(simplesim_mesh::testing::cad_of_script(MIXED, "step"))?;
            let cad = say(simplesim_mesh::read_cad("frame.step", &bytes))?;
            let mut choice = BodiesChoice::of_file("frame.step".into(), bytes, cad);
            if let Some(s) = &mut choice.surfaces {
                s.thickness = "1.5".into();
            }
            app.setup.choose_bodies = Some(choice);
        }
        "question" => {
            // Another editor is chosen while beams are being drawn.
            editors::open_beams(app, None);
            if let Some(Editor::Beams(e)) = app.setup.editor.as_mut() {
                e.place(Vec3::new(0.0, 0.0, 0.0));
                e.place(Vec3::new(400.0, 0.0, 0.0));
                e.place(Vec3::new(400.0, 300.0, 0.0));
            }
            editors::unfinished::remember(app);
            let _ = editors::handle_action(app, crate::actions::Action::AddFixed);
        }
        "beams" | "section" | "load" => {
            app.settings.mode = UiMode::Advanced;
            let section = table(app)?;
            steel(app)?;
            supports_and_load(app)?;
            match screen {
                "beams" => {
                    let frame = app.doc.project().frames.first().map(|f| f.id);
                    editors::open_beams(app, frame);
                    if let Some(Editor::Beams(e)) = app.setup.editor.as_mut() {
                        e.picked.insert(BeamId(1));
                        e.plane_at = "0".into();
                    }
                }
                "section" => editors::open_cross_section(app, Some(section)),
                _ => {
                    let load = app.doc.project().load_cells[0].loads[0].id;
                    editors::edit_item(app, load.0);
                }
            }
        }
        other => {
            return Err(format!(
                "'{other}' is not understood. Use shell-editor, shell, import, beams, section, \
                 load, mesh, menu, tree, question or design (-dark)."
            ));
        }
    }
    Ok(())
}

/// Waits for the Shell editor's measurement.
pub(crate) fn measured(app: &mut SimpleSimApp) -> Result<(), String> {
    let start = std::time::Instant::now();
    loop {
        let Some(Editor::Shell(e)) = app.setup.editor.as_mut() else {
            return Ok(());
        };
        e.measure(app.doc.project(), None);
        if !e.is_measuring() {
            return Ok(());
        }
        if start.elapsed().as_secs() > 60 {
            return Err("The thickness could not be measured.".into());
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

/// The Design study window of a table of beams whose wall thickness is varied, run for
/// real.
fn design_study(app: &mut SimpleSimApp) -> Result<(), String> {
    app.settings.mode = UiMode::Advanced;
    let section = table(app)?;
    steel(app)?;
    supports_and_load(app)?;
    let study = app.doc.active_study().map(|s| s.id).ok_or("no study")?;
    let id = apply(
        app,
        Command::AddDesignStudy {
            name: "Tube wall".into(),
            study,
            parameter: DesignParameter::CrossSection {
                cross_section: section,
                size: SectionSize::Wall,
            },
            values: DesignValues::List {
                values: vec![1.5, 2.0, 3.0, 4.0],
            },
        },
    )?;
    let id = DesignStudyId(id[0]);
    let project = app.doc.project().clone();
    let mut rows = Vec::new();
    run_design(
        &project,
        id,
        &simplesim_mesh::joints_for_row,
        crate::run::solve_study,
        &RunControl::new(),
        |event| {
            if let DesignEvent::Row { index, row, .. } = event {
                rows.push((index, row));
            }
        },
    )?;
    for (index, row) in rows {
        apply(app, Command::RecordDesignRow { id, index, row })?;
    }
    app.design.selected = Some(id);
    app.design.open = true;
    Ok(())
}

/// The picture of the Design study window, which needs no 3D view.
fn design_picture(app: &mut SimpleSimApp, out: &Path, dark: bool) -> Result<(), String> {
    let (device, queue) = screenshot::headless_device()?;
    let mut image = screenshot::Image {
        width: WIDTH,
        height: HEIGHT,
        rgba: vec![255; (WIDTH * HEIGHT * 4) as usize],
    };
    screenshot::draw_overlay(&mut image, &device, &queue, |ui, screen| {
        ui.ctx().set_theme(if dark {
            egui::Theme::Dark
        } else {
            egui::Theme::Light
        });
        layout::square_corners(ui.ctx());
        ui.scope_builder(egui::UiBuilder::new().max_rect(screen), |ui| {
            egui::Frame::NONE
                .fill(ui.visuals().panel_fill)
                .inner_margin(12)
                .show(ui, |ui| {
                    ui.set_min_size(screen.size() - egui::vec2(24.0, 24.0));
                    crate::design::window::contents(app, ui);
                });
        });
    })?;
    std::fs::write(out, screenshot::bmp_bytes(&image))
        .map_err(|e| format!("Could not write '{}': {e}", out.display()))
}

/// Makes the picture and writes it to `out`.
pub(crate) fn run(out: &Path, text: &str) -> Result<(), String> {
    let text = text.trim();
    let (screen, dark) = match text.strip_suffix("-dark") {
        Some(s) => (s, true),
        None => (text, false),
    };
    if crate::screenshot_thin_results::handles(screen) {
        return crate::screenshot_thin_results::run(out, screen, dark);
    }
    let mut app = SimpleSimApp::with_settings(crate::settings::UiSettings::default());
    app.start.open = false;
    app.settings.dark = dark;
    app.settings.smooth_view_changes = false;
    // No study manager in these pictures: the work tree may use the height.
    app.settings.study_height = 0.0;
    if screen == "design" {
        design_study(&mut app)?;
        return design_picture(&mut app, out, dark);
    }
    arrange(&mut app, screen)?;
    crate::joint_search::finish(&mut app);
    // What the window's frame does before it draws.
    let ctx = egui::Context::default();
    let start = std::time::Instant::now();
    loop {
        app.parts.sync(app.doc.project(), &ctx);
        app.parts.poll();
        measured(&mut app)?;
        let all = app.doc.project().parts.iter();
        if (all.map(|p| app.parts.get(p.id))).all(|s| matches!(s, Some(PartState::Ready(_)))) {
            break;
        }
        if start.elapsed().as_secs() > 60 {
            return Err("The parts could not be read.".into());
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    editors::frame(&mut app, &ctx);
    crate::thin_scene::sync(&mut app);
    editors::frame(&mut app, &ctx);
    let shown = crate::parts_scene::shown(&app);
    let single = match &shown {
        Some(_) => None,
        None => (app.doc.project().parts.first()).and_then(|p| match app.parts.get(p.id) {
            Some(PartState::Ready(d)) => Some((p.id, Arc::clone(d))),
            _ => None,
        }),
    };
    let symbols = match (&shown, app.doc.active_study()) {
        (Some(s), Some(study)) => crate::parts_scene::symbols(app.doc.project(), study, &s.scene),
        _ => Vec::new(),
    };
    let first = match &shown {
        Some(s) => (s.scene.parts.first()).map(|p| (p.id, Arc::clone(&p.display))),
        None => single,
    };
    let message = shown.as_ref().and_then(|s| s.message.clone());
    app.view.assembly = shown.map(|s| s.scene);
    let input = ViewInput {
        part: first.as_ref().map(|(id, d)| (*id, d.as_ref())),
        symbols: &symbols,
        dark,
        message,
    };
    let (device, queue) = screenshot::headless_device()?;
    app.view.point_clicks = false;
    app.view.zoom_to_fit();
    let aspect = WIDTH as f32 / HEIGHT as f32;
    let mut renderer = Renderer::new(&device);
    app.view.prepare(&device, &mut renderer, &input, aspect);
    // Room round the model for the toolbar, the tree and the windows.
    app.view.camera.zoom(1.25, glam::Vec2::ZERO, aspect);
    let uniforms = app.view.prepare(&device, &mut renderer, &input, aspect);
    renderer.draw(&device, &queue, [WIDTH, HEIGHT], &uniforms);
    let (rgba, width, height) = renderer.read_pixels(&device, &queue)?;
    let mut image = screenshot::Image {
        width,
        height,
        rgba,
    };
    let mut first_pass = true;
    screenshot::draw_overlay(&mut image, &device, &queue, |ui, area| {
        ui.ctx().all_styles_mut(|s| s.animation_time = 0.0);
        ui.ctx().set_theme(if dark {
            egui::Theme::Dark
        } else {
            egui::Theme::Light
        });
        if std::mem::take(&mut first_pass) {
            ui.ctx().request_discard("size the areas");
        }
        layout::square_corners(ui.ctx());
        let ctx = ui.ctx().clone();
        egui::Panel::top("toolbar").show(ui, |ui| layout::toolbar::show(&mut app, ui));
        egui::Panel::bottom("progress").show(ui, |ui| layout::status_strip::show(&mut app, ui));
        let area = area.intersect(ui.available_rect_before_wrap());
        app.export.view_rect = Some(area);
        layout::draw_plane::show(&app, ui, area);
        let anchor = area.min + egui::vec2(12.0, 12.0);
        layout::work_tree::overlay(&mut app, &ctx, anchor);
        crate::import_window::show(&mut app, &ctx);
        if screen == "question" {
            editors::unfinished::dialog(&mut app, &ctx);
        }
        if screen == "menu" {
            let part = app.doc.project().parts.first().map(|p| p.id);
            egui::Area::new(egui::Id::unique("face_menu_picture"))
                .fixed_pos(area.center())
                .show(&ctx, |ui| {
                    egui::Frame::popup(ui.style()).show(ui, |ui| {
                        ui.set_width(230.0);
                        app.view.menu_part = part;
                        app.view.menu_face = Some(FaceId(1));
                        editors::face_menu::contents(&mut app, ui);
                    });
                });
        }
    })?;
    std::fs::write(out, screenshot::bmp_bytes(&image))
        .map_err(|e| format!("Could not write '{}': {e}", out.display()))
}

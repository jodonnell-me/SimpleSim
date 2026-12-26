//! The result screens of the `SIMPLESIM_THIN` hook (0.9.6, issue #372):
//! `SIMPLESIM_THIN=<screen> simplesim --screenshot out.bmp` builds a small model, runs it and
//! draws the 3D view with the Results tab beside it, with the same code as the window.
//!
//! Screens: `results-sheet` (Simple) and `results-sheet-side` (Advanced, the top side),
//! `results-beams` (Simple) and `results-beams-advanced` (deformed, Hot spots open),
//! `results-shapes` (every cross-section), `graphs` (a simply supported beam with a load in
//! the middle) and `graphs-cantilever`; `results-example-bracket` and `results-example-frame`
//! open the two examples of 0.9.6 instead (issue #374); add `-dark` for the dark look. With
//! `-card` after an example's name the picture is the 3D view alone, for its card on the Start
//! page.

use std::path::Path;

use egui::{Frame, UiBuilder};
use simplesim_core::cross_section::SectionShape;
use simplesim_core::{
    Command, CrossSectionId, FixtureKind, ForceDirection, ForceDistribution, LoadKind, Target, Vec3,
};

use crate::app::SimpleSimApp;
use crate::editors::{self, Editor};
use crate::screenshot::{self, HEIGHT, Image, WIDTH};
use crate::screenshot_thin::{apply, bracket, measured, steel, supports_and_load, table};
use crate::settings::UiMode;
use crate::view3d::widget::ViewInput;
use glam::Vec3 as Vec3Gl;

/// Width of the Results tab in the picture (pixels).
const TAB_WIDTH: u32 = 420;

/// Whether `screen` is one of the result screens.
pub(crate) fn handles(screen: &str) -> bool {
    screen.starts_with("results-") || screen.starts_with("graphs")
}

fn section(
    app: &mut SimpleSimApp,
    name: &str,
    shape: SectionShape,
) -> Result<CrossSectionId, String> {
    let made = apply(
        app,
        Command::AddCrossSection {
            name: name.into(),
            shape,
        },
    )?;
    Ok(CrossSectionId(made[0]))
}

/// Draws one frame: every beam from one place to another with its section and, at its two
/// ends, hinges.
fn draw_frame(
    app: &mut SimpleSimApp,
    points: &[[f64; 3]],
    beams: &[(usize, usize, CrossSectionId, [bool; 2])],
) -> Result<(), String> {
    editors::open_beams(app, None);
    let Some(Editor::Beams(e)) = app.setup.editor.as_mut() else {
        return Err("The Beams editor did not open.".into());
    };
    e.chain = false;
    for p in points {
        e.place(Vec3::new(p[0], p[1], p[2]));
    }
    e.chain = true;
    for (a, b, section, [hinge_a, hinge_b]) in beams {
        e.section = Some(*section);
        e.last = None;
        e.use_point(simplesim_core::BeamPointId(*a as u32 + 1));
        e.use_point(simplesim_core::BeamPointId(*b as u32 + 1));
        if let Some(beam) = e.draft.beams.last_mut() {
            (beam.hinge_a, beam.hinge_b) = (*hinge_a, *hinge_b);
        }
    }
    e.last = None;
    let commands = e.commands(app.doc.project())?;
    for c in commands {
        apply(app, c)?;
    }
    app.setup.editor = None;
    Ok(())
}

fn held(app: &mut SimpleSimApp, points: &[u32], kind: FixtureKind) -> Result<(), String> {
    let study = app.doc.active_study().map(|s| s.id).ok_or("no study")?;
    let frame = app.doc.project().frames.first().ok_or("no frame")?.id;
    let name = format!("Support {}", points[0]);
    apply(
        app,
        Command::AddFixture {
            study,
            name,
            target: Target::BeamPoints {
                frame,
                points: points
                    .iter()
                    .map(|p| simplesim_core::BeamPointId(*p))
                    .collect(),
            },
            kind,
        },
    )?;
    Ok(())
}

fn push(app: &mut SimpleSimApp, points: &[u32], force: [f64; 3]) -> Result<(), String> {
    let study = app.doc.active_study().map(|s| s.id).ok_or("no study")?;
    let frame = app.doc.project().frames.first().ok_or("no frame")?.id;
    apply(
        app,
        Command::AddLoad {
            study,
            name: "Force 1".into(),
            target: Target::BeamPoints {
                frame,
                points: points
                    .iter()
                    .map(|p| simplesim_core::BeamPointId(*p))
                    .collect(),
            },
            kind: LoadKind::Force {
                direction: ForceDirection::Vector {
                    force: Vec3::new(force[0], force[1], force[2]),
                    system: None,
                },
                distribution: ForceDistribution::PerFace,
            },
        },
    )?;
    Ok(())
}

/// The L-shaped bracket as a shell, held at its upright leg and pushed down on the other.
fn sheet(app: &mut SimpleSimApp) -> Result<(), String> {
    let (part, faces) = bracket(app)?;
    steel(app)?;
    editors::shell::open(app, part, None);
    if let Some(Editor::Shell(e)) = app.setup.editor.as_mut() {
        e.faces.extend(faces.clone());
    }
    measured(app)?;
    let Some(editor) = app.setup.editor.take() else {
        return Err("no editor".into());
    };
    for c in editor.commands(app.doc.project(), app.doc.active_study())? {
        apply(app, c)?;
    }
    let study = app.doc.active_study().map(|s| s.id).ok_or("no study")?;
    let normal = |id| {
        (app.doc.project().part(part))
            .and_then(|p| p.faces.iter().find(|f| f.id == id))
            .and_then(|f| f.normal)
    };
    let upright: Vec<_> = (faces.iter().copied())
        .filter(|f| normal(*f).is_some_and(|n| n.x > 0.9))
        .collect();
    let flat: Vec<_> = (faces.iter().copied())
        .filter(|f| normal(*f).is_some_and(|n| n.y > 0.9))
        .collect();
    apply(
        app,
        Command::AddFixture {
            study,
            name: "Fixed 1".into(),
            target: Target::Faces {
                part,
                faces: upright,
            },
            kind: FixtureKind::Fixed,
        },
    )?;
    apply(
        app,
        Command::AddLoad {
            study,
            name: "Force 1".into(),
            target: Target::Faces { part, faces: flat },
            kind: LoadKind::Force {
                direction: ForceDirection::Vector {
                    force: Vec3::new(0.0, -200.0, 0.0),
                    system: None,
                },
                distribution: ForceDistribution::Total,
            },
        },
    )?;
    Ok(())
}

/// One short cantilever of every kind of cross-section, side by side.
fn shapes(app: &mut SimpleSimApp) -> Result<(), String> {
    let (h, w, t) = (60.0, 40.0, 6.0);
    let all = [
        SectionShape::RoundBar { diameter: 40.0 },
        SectionShape::RoundTube {
            diameter: 50.0,
            wall: t,
        },
        SectionShape::Rectangle {
            height: h,
            width: 25.0,
        },
        SectionShape::RectangularTube {
            height: h,
            width: w,
            wall: t,
        },
        SectionShape::ISection {
            height: h,
            width: w,
            web: t,
            flange: t,
        },
        SectionShape::Channel {
            height: h,
            width: w,
            web: t,
            flange: t,
        },
        SectionShape::Angle {
            height: h,
            width: w,
            thickness: t,
        },
        SectionShape::TSection {
            height: h,
            width: w,
            web: t,
            flange: t,
        },
    ];
    let mut points = Vec::new();
    let mut beams = Vec::new();
    for (i, shape) in all.into_iter().enumerate() {
        let id = section(app, shape.label(), shape)?;
        let y = 110.0 * i as f64;
        points.extend([[0.0, y, 0.0], [700.0, y, 0.0]]);
        beams.push((2 * i, 2 * i + 1, id, [false, false]));
    }
    draw_frame(app, &points, &beams)?;
    steel(app)?;
    let starts: Vec<u32> = (0..8).map(|i| 2 * i + 1).collect();
    let ends: Vec<u32> = (0..8).map(|i| 2 * i + 2).collect();
    held(app, &starts, FixtureKind::Fixed)?;
    push(app, &ends, [0.0, 0.0, -100.0])
}

/// Opens the shipped example `id`, as the Start page does.
fn example(app: &mut SimpleSimApp, id: &str) -> Result<(), String> {
    let dir = simplesim_core::examples::examples_dir().ok_or("No examples folder was found.")?;
    let path = dir.join(format!("{id}.ssim"));
    app.doc = crate::document::Document::open(&path).map_err(|e| e.to_string())?;
    Ok(())
}

fn arrange(app: &mut SimpleSimApp, screen: &str) -> Result<(), String> {
    let square = SectionShape::Rectangle {
        height: 40.0,
        width: 20.0,
    };
    match screen {
        "results-sheet" => sheet(app),
        "results-sheet-side" => {
            app.settings.mode = UiMode::Advanced;
            sheet(app)
        }
        "results-beams" | "results-beams-advanced" => {
            if screen.ends_with("advanced") {
                app.settings.mode = UiMode::Advanced;
            }
            table(app)?;
            steel(app)?;
            supports_and_load(app)
        }
        "results-shapes" => shapes(app),
        "results-example-bracket" => example(app, "sheet-bracket"),
        "results-example-frame" => example(app, "tube-frame"),
        "graphs" => {
            app.settings.mode = UiMode::Advanced;
            let id = section(app, "Rectangle 40 × 20", square)?;
            draw_frame(
                app,
                &[[0.0; 3], [500.0, 0.0, 0.0], [1000.0, 0.0, 0.0]],
                &[(0, 1, id, [true, false]), (1, 2, id, [false, true])],
            )?;
            steel(app)?;
            held(app, &[1], FixtureKind::Fixed)?;
            held(
                app,
                &[3],
                FixtureKind::Displacement {
                    x: None,
                    y: Some(0.0),
                    z: Some(0.0),
                    system: None,
                },
            )?;
            push(app, &[2], [0.0, 0.0, -1000.0])
        }
        "graphs-cantilever" => {
            app.settings.mode = UiMode::Advanced;
            let id = section(app, "Rectangle 40 × 20", square)?;
            draw_frame(
                app,
                &[[0.0; 3], [800.0, 0.0, 0.0]],
                &[(0, 1, id, [false, false])],
            )?;
            steel(app)?;
            held(app, &[1], FixtureKind::Fixed)?;
            push(app, &[2], [200.0, 100.0, -300.0])
        }
        other => Err(format!(
            "'{other}' is not understood. Use results-sheet, results-sheet-side, \
             results-beams, results-beams-advanced, results-shapes, graphs or \
             graphs-cantilever, results-example-bracket or results-example-frame (-dark)."
        )),
    }
}

/// Makes the picture and writes it to `out`.
pub(crate) fn run(out: &Path, screen: &str, dark: bool) -> Result<(), String> {
    let mut app = SimpleSimApp::with_settings(crate::settings::UiSettings::default());
    app.start.open = false;
    app.settings.dark = dark;
    app.settings.smooth_view_changes = false;
    let card = screen.ends_with("-card");
    let screen = screen.trim_end_matches("-card");
    arrange(&mut app, screen)?;
    crate::joint_search::finish(&mut app);
    let ctx = egui::Context::default();
    let start = std::time::Instant::now();
    loop {
        app.parts.sync(app.doc.project(), &ctx);
        app.parts.poll();
        let all = app.doc.project().parts.iter();
        let ready = |p| matches!(app.parts.get(p), Some(crate::view3d::PartState::Ready(_)));
        if all.map(|p| p.id).all(ready) {
            break;
        }
        if start.elapsed().as_secs() > 60 {
            return Err("The parts could not be read.".into());
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let study = app.doc.active_study().ok_or("no study")?.id;
    let control = simplesim_core::run::RunControl::new();
    let results =
        crate::run::solve_study(app.doc.project(), study, &control).map_err(|e| e.to_string())?;
    let deformed = screen == "results-beams-advanced";
    app.results.set_results(results, &mut app.view);
    app.results
        .set_advanced(app.settings.mode == UiMode::Advanced);
    if screen == "results-sheet-side" {
        app.results
            .set_side(crate::results::thin_draw::SideShown::Top);
    }
    app.view.show_deformed = deformed;
    app.view.point_clicks = false;
    let color_map = app.settings.color_map;
    app.results
        .sync(app.doc.project(), &mut app.view, color_map, false);
    app.results.refresh_hot_spots();
    if screen.starts_with("graphs") {
        app.beam_graphs.open = true;
    }

    let input = ViewInput {
        part: None,
        symbols: &[],
        dark,
        message: None,
    };
    let (device, queue) = screenshot::headless_device()?;
    let view_size = [WIDTH - TAB_WIDTH, HEIGHT];
    if screen == "results-shapes" {
        // Look at the free ends, a little from above.
        app.view
            .request_view(Vec3Gl::new(1.0, -0.35, 0.45).normalize(), Vec3Gl::Z);
    }
    app.view.zoom_to_fit();
    if card {
        let image =
            screenshot::render_image(&mut app.view, &input, &device, &queue, [WIDTH, HEIGHT])?;
        return std::fs::write(out, screenshot::bmp_bytes(&image))
            .map_err(|e| format!("Could not write '{}': {e}", out.display()));
    }
    let left = screenshot::render_image(&mut app.view, &input, &device, &queue, view_size)?;
    let mut image = Image {
        width: WIDTH,
        height: HEIGHT,
        rgba: vec![if dark { 30 } else { 245 }; (WIDTH * HEIGHT * 4) as usize],
    };
    for y in 0..HEIGHT as usize {
        let from = y * view_size[0] as usize * 4;
        let to = y * WIDTH as usize * 4;
        let n = view_size[0] as usize * 4;
        image.rgba[to..to + n].copy_from_slice(&left.rgba[from..from + n]);
    }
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
        crate::layout::square_corners(ui.ctx());
        let split = area.max.x - TAB_WIDTH as f32;
        let view_rect = egui::Rect::from_min_max(area.min, egui::pos2(split, area.max.y));
        crate::results::draw_overlays(&mut app, ui, view_rect);
        let ctx = ui.ctx().clone();
        crate::beam_graphs::show(&mut app, &ctx);
        let rect = egui::Rect::from_min_max(egui::pos2(split, area.min.y), area.max);
        let fill = ui.visuals().panel_fill;
        ui.scope_builder(UiBuilder::new().max_rect(rect), |ui| {
            Frame::NONE.fill(fill).inner_margin(8).show(ui, |ui| {
                ui.set_min_size(rect.size() - egui::vec2(16.0, 16.0));
                egui::ScrollArea::vertical()
                    .id_salt("results_tab_scroll")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        if screen == "results-beams-advanced" {
                            crate::layout::results_extra::open_all_sections(ui.ctx());
                        }
                        crate::layout::results_tab::show(&mut app, ui)
                    });
            });
        });
    })?;
    std::fs::write(out, screenshot::bmp_bytes(&image))
        .map_err(|e| format!("Could not write '{}': {e}", out.display()))
}

//! The `SIMPLESIM_SPLIT` screenshot hook: `SIMPLESIM_SPLIT=circle simplesim --screenshot
//! out.bmp file.ssim` draws the view with the work tree (or the open split editor) over
//! it, by the same code as the window.
//!
//! * `plane`, `circle`, `line`, `offset`: the split line editor on the largest face that
//!   looks up, with example values and the preview of the split lines.
//! * `folder`: the work tree with its "Split lines" folder, after a circle and a plane cut.
//! * `load`: the force editor with that face picked and the "Split this face…" button.
//! * `point`: the file's 2D study with the split point editor on its longest straight
//!   edge.

use std::collections::BTreeSet;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use simplesim_core::split::EdgeEnd;
use simplesim_core::{EdgeId, FaceId, FaceKind, PartId, Project};

use crate::app::SimpleSimApp;
use crate::editors::edges::{EdgeEditor, EdgeLoadEditor};
use crate::editors::fixture_kinds::{EdgeFixtureKindEditor, FixtureChoice};
use crate::editors::section::{self, Computed, compute};
use crate::editors::split_line::{PlaneWay, Way};
use crate::editors::{Editor, LoadChoice, LoadEditor, SplitLineEditor, SplitPointEditor};
use crate::screenshot::{self, HEIGHT, Loaded, WIDTH};
use crate::view3d::widget::ViewInput;
use crate::view3d::{PartDisplay, ViewState, section2d};

/// Where the work tree's top left corner is in the picture.
const ANCHOR: egui::Vec2 = egui::vec2(12.0, 48.0);

/// Makes the picture and writes it to `out`.
pub(crate) fn run(out: &Path, loaded: Loaded, text: &str) -> Result<(), String> {
    let mode = text.trim();
    let Loaded { doc, part } = loaded;
    let (part_id, _) = part.ok_or("The split pictures need a part.")?;
    let mut app = SimpleSimApp::with_settings(crate::settings::UiSettings::default());
    app.doc = doc;
    match mode {
        "point" => point(out, app, part_id),
        "plane" | "circle" | "line" | "offset" | "folder" | "load" => {
            three_d(out, app, part_id, mode)
        }
        other => Err(format!(
            "'{other}' is not understood. Use plane, circle, line, offset, folder, load or point."
        )),
    }
}

/// The largest flat whole face that looks up (+Z).
fn top_face(project: &Project, part: PartId) -> Result<FaceId, String> {
    project
        .part(part)
        .and_then(|p| {
            p.whole_faces()
                .iter()
                .filter(|f| f.kind == FaceKind::Plane && f.normal.is_some_and(|n| n.z > 0.9))
                .max_by(|a, b| a.area.total_cmp(&b.area))
        })
        .map(|f| f.id)
        .ok_or_else(|| "The part has no flat face that looks up.".into())
}

/// Waits for the open split editor's preview and applies what OK would.
fn ok(app: &mut SimpleSimApp) -> Result<(), String> {
    let mut editor = app.setup.editor.take().ok_or("No editor is open.")?;
    wait(app, &mut editor);
    for command in editor.commands(app.doc.project(), app.doc.active_study())? {
        app.doc.apply(command).map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn wait(app: &SimpleSimApp, editor: &mut Editor) {
    for _ in 0..600 {
        let busy = match editor {
            Editor::SplitLine(e) => e.sync(app.doc.project()),
            Editor::SplitPoint(e) => e.sync(app.doc.project()),
            _ => false,
        };
        if !busy {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// An editor for a new split on the top face with example values for `mode`.
fn line_editor(app: &SimpleSimApp, part: PartId, mode: &str) -> Result<SplitLineEditor, String> {
    let project = app.doc.project();
    let top = top_face(project, part)?;
    let face = project
        .part(part)
        .and_then(|p| p.find_face(top))
        .ok_or("The face is gone.")?;
    let c = face.centroid;
    // A size in proportion to the face, rounded to a whole number of millimetres.
    let size = (face.area.sqrt() * 0.3).round().max(2.0);
    let mut e = SplitLineEditor::new(project, part, &BTreeSet::from([top]));
    let number = |v: f64| format!("{}", (v * 100.0).round() / 100.0);
    match mode {
        "circle" => {
            e.way = Way::Circle;
            e.diameter = number(size);
        }
        "line" => {
            e.way = Way::Line;
            e.points = [
                [number(c.x - size), number(c.y - size), number(c.z)],
                [number(c.x + size), number(c.y + size), number(c.z)],
            ];
        }
        "offset" => {
            e.way = Way::Offset;
            e.offset = number((size * 0.5).round());
            let edges = &project.part(part).ok_or("The part is gone.")?.edges;
            // A straight edge of the top face: the longest one in its plane.
            let edge = edges
                .iter()
                .filter(|x| (x.midpoint.z - c.z).abs() < 1e-6)
                .max_by(|a, b| a.length.total_cmp(&b.length))
                .ok_or("The face has no edge.")?;
            e.edge = Some(edge.id);
        }
        _ => e.plane = PlaneWay::Axis(simplesim_core::PartAxis::X),
    }
    Ok(e)
}

fn three_d(out: &Path, mut app: SimpleSimApp, part: PartId, mode: &str) -> Result<(), String> {
    match mode {
        "folder" => {
            let e = line_editor(&app, part, "circle")?;
            app.setup.editor = Some(Editor::SplitLine(Box::new(e)));
            ok(&mut app)?;
            let mut e = line_editor(&app, part, "plane")?;
            e.faces = BTreeSet::from([top_face(app.doc.project(), part)?]);
            app.setup.editor = Some(Editor::SplitLine(Box::new(e)));
            ok(&mut app)?;
        }
        "load" => {
            let study = app.doc.active_study().ok_or("The file has no study.")?;
            let mut e = LoadEditor::new(app.doc.project(), study, LoadChoice::Force);
            e.faces.insert(top_face(app.doc.project(), part)?);
            e.value = "500".into();
            app.setup.editor = Some(Editor::Load(e));
        }
        _ => {
            let e = line_editor(&app, part, mode)?;
            let mut editor = Editor::SplitLine(Box::new(e));
            wait(&app, &mut editor);
            app.setup.editor = Some(editor);
        }
    }
    let current = app
        .doc
        .project()
        .part(part)
        .ok_or("The part is gone.")?
        .clone();
    let imported = simplesim_mesh::split::import_part(&current).map_err(|e| e.to_string())?;
    let display = PartDisplay::new(Arc::new(imported.display));
    let input = ViewInput {
        part: Some((part, &display)),
        symbols: &[],
        dark: false,
        message: None,
    };
    let (device, queue) = screenshot::headless_device()?;
    let mut view = ViewState::new();
    // High enough that the top face, which is split, is seen well.
    view.request_view(glam::Vec3::new(0.35, -0.55, 0.75), glam::Vec3::Z);
    let mut overlay = None;
    match &mut app.setup.editor {
        Some(Editor::SplitLine(e)) => {
            view.selected_faces = e.shown_faces(app.doc.project());
            for _ in 0..600 {
                overlay = e.picking_overlay(app.doc.project(), display.radius);
                if !e.is_loading() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
        }
        Some(Editor::Load(e)) => view.selected_faces = e.faces.clone(),
        _ => {}
    }
    let mut image = screenshot::render_image(&mut view, &input, &device, &queue, [WIDTH, HEIGHT])?;
    let mut first_pass = true;
    screenshot::draw_overlay(&mut image, &device, &queue, |ui, screen| {
        ui.ctx().all_styles_mut(|s| s.animation_time = 0.0);
        if std::mem::take(&mut first_pass) {
            ui.ctx().request_discard("size the tree");
        }
        let rect = egui::Rect::from_min_max(screen.min, screen.max);
        if let Some(o) = &overlay {
            let aspect = WIDTH as f32 / HEIGHT as f32;
            crate::measure::overlay::draw(ui.painter(), &view.camera, rect, aspect, o, false);
        }
        if let Some(Editor::SplitLine(e)) = &app.setup.editor {
            e.draw_lines(ui.painter(), &view.camera, rect, app.doc.project());
        }
        crate::layout::work_tree::overlay(&mut app, ui.ctx(), screen.min + ANCHOR);
    })?;
    write(out, &image)
}

fn write(out: &Path, image: &screenshot::Image) -> Result<(), String> {
    std::fs::write(out, screenshot::bmp_bytes(image))
        .map_err(|e| format!("Could not write '{}': {e}", out.display()))
}

fn point(out: &Path, mut app: SimpleSimApp, part: PartId) -> Result<(), String> {
    let (shape, edge) = longest_edge(&app, part)?;
    let project = app.doc.project();
    let section = app
        .doc
        .active_study()
        .and_then(|s| s.section)
        .ok_or("The study has no 2D shape.")?;
    let mut e = SplitPointEditor::new(project, section, Some(edge));
    e.from = EdgeEnd::End;
    e.amount = "30".into();
    let mut editor = Editor::SplitPoint(Box::new(e));
    wait(&app, &mut editor);
    let selected = match &editor {
        Editor::SplitPoint(e) => e.shown_edges(app.doc.project()),
        _ => BTreeSet::new(),
    };
    app.setup.editor = Some(editor);

    flat(out, &mut app, &shape, &selected)
}

/// The 2D editors along a local system turned 30 degrees about Z: `force` or `movement`,
/// on the longest straight edge of the file's 2D shape (`SIMPLESIM_EDITOR=edge-force-system`
/// and `edge-movement-system`).
pub(crate) fn edge_system(out: &Path, loaded: Loaded, which: &str) -> Result<(), String> {
    let Loaded { doc, part } = loaded;
    let (part_id, _) = part.ok_or("The picture needs a part.")?;
    let mut app = SimpleSimApp::with_settings(crate::settings::UiSettings::default());
    app.settings.mode = crate::settings::UiMode::Advanced;
    app.doc = doc;
    let definition = simplesim_core::coords::CsDefinition::Typed {
        origin: simplesim_core::Vec3::new(0.0, 0.0, 0.0),
        angles_deg: [0.0, 0.0, 30.0],
    };
    let added = app
        .doc
        .apply(simplesim_core::Command::AddCoordinateSystem {
            name: "Turned".into(),
            definition,
        })
        .map_err(|e| e.to_string())?;
    let system = added.created.first().map(|id| simplesim_core::CsId(*id));
    let (shape, edge) = longest_edge(&app, part_id)?;
    let project = app.doc.project();
    let study = app.doc.active_study().ok_or("The file has no study.")?;
    let editor = if which == "force" {
        let mut e = EdgeLoadEditor::new(project, study, LoadChoice::Force);
        e.edges.insert(edge);
        e.force_system = system;
        e.components = ["300".into(), "-120".into()];
        EdgeEditor::Load(e)
    } else {
        let mut e = EdgeFixtureKindEditor::new(project, study, FixtureChoice::Displacement);
        e.edges.insert(edge);
        e.displacement.system = system;
        e.displacement.on = [true, true, false];
        e.displacement.text = ["0.02".into(), "0".into(), String::new()];
        EdgeEditor::FixtureKind(e)
    };
    let command = editor
        .verdict(project, study)?
        .ok_or("The editor made no command.")?;
    app.setup.editor = Some(Editor::Edge(editor));
    // The item itself is added too, so that its symbol is drawn.
    app.doc.apply(command).map_err(|e| e.to_string())?;
    flat(out, &mut app, &shape, &BTreeSet::from([edge]))
}

/// The 2D shape of the file's study and its longest straight edge.
fn longest_edge(app: &SimpleSimApp, part: PartId) -> Result<(Computed, EdgeId), String> {
    let project = app.doc.project();
    let data = project.part(part).ok_or("The part is gone.")?;
    let study = app
        .doc
        .active_study()
        .filter(|s| s.dimension.is_2d() && s.section.is_some())
        .ok_or("The picture needs a project whose study is 2D.")?;
    let request = section::display_request(project, study).ok_or("The study has no 2D shape.")?;
    let shape = compute(data, &request)?;
    let edge = study
        .section
        .and_then(|id| project.section(id))
        .and_then(|s| {
            s.edges
                .iter()
                .filter(|e| e.kind == simplesim_core::EdgeKind::Line)
                .max_by(|a, b| a.length.total_cmp(&b.length))
        })
        .ok_or("The shape has no straight edge.")?
        .id;
    Ok((shape, edge))
}

/// The face-on view with the selected edges, the split point editor's marks, the symbols
/// and the open editor at the left.
fn flat(
    out: &Path,
    app: &mut SimpleSimApp,
    shape: &Computed,
    selected: &BTreeSet<EdgeId>,
) -> Result<(), String> {
    let (device, queue) = screenshot::headless_device()?;
    // No study manager is drawn, so the editor gets the whole height.
    app.settings.study_height = 0.0;
    let mut view = ViewState::new();
    view.flat = true;
    section2d::face_on(&mut view.camera, &shape.shape.frame);
    if let Some((centre, radius)) = section2d::bounds(shape) {
        // Room for the editor on the left.
        view.camera
            .fit(centre, radius * 1.5, WIDTH as f32 / HEIGHT as f32);
    }
    let input = ViewInput {
        part: None,
        symbols: &[],
        dark: false,
        message: None,
    };
    let mut image = screenshot::render_image(&mut view, &input, &device, &queue, [WIDTH, HEIGHT])?;
    let mut first_pass = true;
    screenshot::draw_overlay(&mut image, &device, &queue, |ui, screen| {
        ui.ctx().all_styles_mut(|s| s.animation_time = 0.0);
        if std::mem::take(&mut first_pass) {
            ui.ctx().request_discard("size the tree");
        }
        let rect = egui::Rect::from_min_max(screen.min, screen.max);
        let marks = section2d::Marks {
            hover: None,
            selected: Some(selected),
            clear: false,
            preview: None,
        };
        section2d::draw_flat(ui.painter(), &view.camera, rect, shape, marks, false);
        let project = app.doc.project();
        if let Some(study) = app.doc.active_study() {
            section2d::draw_symbols(ui.painter(), &view.camera, rect, shape, project, study);
        }
        if let Some(Editor::SplitPoint(e)) = &app.setup.editor {
            e.draw_marks(ui.painter(), &view.camera, rect, app.doc.project(), false);
        }
        crate::layout::work_tree::overlay(app, ui.ctx(), screen.min + ANCHOR);
    })?;
    write(out, &image)
}

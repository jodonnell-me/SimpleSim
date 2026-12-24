//! The `SIMPLESIM_FINE` screenshot hook: pictures of the fine model screens, made by the
//! whole window's own frame code, off screen at 1280 x 800, with the pointer used as a
//! person would. `SIMPLESIM_FINE=<screen>[,advanced][,dark] simplesim --screenshot out.bmp
//! examples/plate-with-hole.ssim`.
//!
//! Screens:
//! * `hot`: the Results tab with "Look closer here" under the hot spots.
//! * `face-menu`: the right-click menu of a face.
//! * `editor`: the fine model editor with the box suggested round the hottest spot.
//! * `cover`: the editor with a box that covers the whole part.
//! * `tree`: the work tree with fine models that are up to date, need a re-run and failed.
//! * `running`: a fine model being run (the full study first).
//! * `results`: the results of a fine model.
//! * `example`: the results of the first fine model that the project already has (give
//!   `examples/plate-fine-model.ssim`).
//! * `draft`: the results of a fine model of a study set to draft quality.
//! * `full-part`: the switch on "Full part".
//! * `draft-full`: the same for a draft study (the kept high-quality run).
//! * `side`: side by side, with a point read in both panes.
//! * `cut-warning`: a fine model whose cut check fails.
//! * `larger`: the editor after "Make the area larger".
//! * `assistant`: the assistant's suggestion to run a fine model.
//! * `out-of-date`: the same after a change of the full study.
//! * `refused`: the study menu of a study that cannot have fine models (give a 2D or a
//!   multi-part project).

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use egui::{Event, Modifiers, PointerButton, Pos2, RawInput, Rect, pos2, vec2};
use egui_wgpu::wgpu;
use simplesim_core::run::Point;
use simplesim_core::{Command, FineBox, FineModelId, Vec3};

use crate::app::SimpleSimApp;
use crate::editors::Editor;
use crate::screenshot::{self, HEIGHT, Image, Loaded, WIDTH};
use crate::settings::{UiMode, UiSettings};

/// Reads the hook text: the screen and whether it is Advanced mode.
pub fn parse(text: &str) -> Result<(String, UiMode, bool), String> {
    let mut words = text.split(',').map(str::trim);
    let screen = words.next().unwrap_or_default().to_string();
    let mut mode = UiMode::Simple;
    let mut dark = false;
    for word in words {
        match word {
            "simple" => mode = UiMode::Simple,
            "advanced" => mode = UiMode::Advanced,
            "dark" => dark = true,
            other => {
                return Err(format!(
                    "'{other}' is not a mode. Use simple, advanced or dark."
                ));
            }
        }
    }
    const SCREENS: [&str; 17] = [
        "example",
        "hot",
        "face-menu",
        "editor",
        "cover",
        "tree",
        "running",
        "results",
        "draft",
        "out-of-date",
        "refused",
        "full-part",
        "draft-full",
        "side",
        "cut-warning",
        "larger",
        "assistant",
    ];
    if SCREENS.contains(&screen.as_str()) {
        Ok((screen, mode, dark))
    } else {
        Err(format!(
            "'{screen}' is not understood. Use {}.",
            SCREENS.join(", ")
        ))
    }
}

/// The window drawn off screen.
pub(crate) struct Window {
    ctx: egui::Context,
    app: SimpleSimApp,
    state: egui_wgpu::RenderState,
    frame: u32,
    texts: Vec<(String, Rect)>,
    last: Option<egui::FullOutput>,
}

fn block_on<F: std::future::Future>(future: F) -> F::Output {
    let mut future = std::pin::pin!(future);
    let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
    loop {
        match future.as_mut().poll(&mut cx) {
            std::task::Poll::Ready(value) => return value,
            std::task::Poll::Pending => std::thread::yield_now(),
        }
    }
}

fn render_state() -> Result<egui_wgpu::RenderState, String> {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let mut adapter = None;
    for fallback in [false, true] {
        adapter = block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::default(),
            force_fallback_adapter: fallback,
            compatible_surface: None,
            apply_limit_buckets: false,
        }))
        .ok();
        if adapter.is_some() {
            break;
        }
    }
    let adapter = adapter.ok_or("No graphics card or software renderer was found.")?;
    let (device, queue) = block_on(adapter.request_device(&wgpu::DeviceDescriptor::default()))
        .map_err(|e| format!("The graphics card could not be used: {e}"))?;
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let renderer = egui_wgpu::Renderer::new(&device, format, egui_wgpu::RendererOptions::default());
    Ok(egui_wgpu::RenderState {
        available_adapters: vec![adapter.clone()],
        adapter,
        instance,
        device,
        queue,
        target_format: format,
        renderer: Arc::new(egui::mutex::RwLock::new(renderer)),
    })
}

fn collect(shape: &egui::Shape, out: &mut Vec<(String, Rect)>) {
    match shape {
        egui::Shape::Text(t) => out.push((
            t.galley.text().to_string(),
            t.galley.rect.translate(t.pos.to_vec2()),
        )),
        egui::Shape::Vec(v) => v.iter().for_each(|s| collect(s, out)),
        _ => {}
    }
}

impl Window {
    pub(crate) fn new(app: SimpleSimApp) -> Result<Self, String> {
        let ctx = egui::Context::default();
        ctx.set_fonts(crate::fonts::definitions());
        let state = render_state()?;
        let mut app = app;
        app.render_state = Some(state.clone());
        Ok(Self {
            ctx,
            app,
            state,
            frame: 0,
            texts: Vec::new(),
            last: None,
        })
    }

    pub(crate) fn step(&mut self, events: Vec<Event>) {
        self.frame += 1;
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(
                Pos2::ZERO,
                vec2(WIDTH as f32, HEIGHT as f32),
            )),
            time: Some(f64::from(self.frame) * 0.1),
            events,
            ..Default::default()
        };
        let app = &mut self.app;
        let output = self.ctx.run_ui(input, |ui| {
            eframe::App::ui(app, ui, &mut eframe::Frame::_new_kittest());
        });
        {
            let mut renderer = self.state.renderer.write();
            for (id, deltas) in &output.textures_delta.set {
                for delta in deltas {
                    renderer.update_texture(&self.state.device, &self.state.queue, *id, delta);
                }
            }
        }
        self.texts.clear();
        for clipped in &output.shapes {
            collect(&clipped.shape, &mut self.texts);
        }
        if let Some(mut old) = self.last.replace(output) {
            old.textures_delta.clear();
        }
    }

    pub(crate) fn frames(&mut self, n: usize) {
        for _ in 0..n {
            self.step(Vec::new());
        }
    }

    fn until(&mut self, what: &str, done: impl Fn(&SimpleSimApp) -> bool) -> Result<(), String> {
        let start = Instant::now();
        while !done(&self.app) {
            if start.elapsed() > Duration::from_secs(300) {
                return Err(format!("Waited too long for {what}."));
            }
            std::thread::sleep(Duration::from_millis(20));
            self.step(Vec::new());
        }
        self.frames(4);
        Ok(())
    }

    fn find(&self, text: &str) -> Result<Pos2, String> {
        (self.texts.iter())
            .find(|(t, _)| t.starts_with(text))
            .map(|(_, r)| r.center())
            .ok_or_else(|| {
                let all: Vec<&str> = self.texts.iter().map(|t| t.0.as_str()).collect();
                format!("No '{text}' on the screen: {all:?}")
            })
    }

    fn click_with(&mut self, pos: Pos2, button: PointerButton) {
        let press = |pressed| Event::PointerButton {
            pos,
            button,
            pressed,
            modifiers: Modifiers::NONE,
        };
        self.step(vec![Event::PointerMoved(pos)]);
        self.step(vec![Event::PointerMoved(pos)]);
        self.step(vec![press(true)]);
        self.step(vec![press(false)]);
        self.frames(3);
    }

    /// Scrolls the right panel.
    fn wheel(&mut self, by: f32) {
        let over = pos2(WIDTH as f32 - 150.0, 400.0);
        self.step(vec![Event::PointerMoved(over)]);
        self.step(vec![Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: vec2(0.0, by),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Unknown,
            modifiers: Modifiers::NONE,
        }]);
        self.frames(20);
    }

    fn run_study(&mut self) -> Result<(), String> {
        self.app.start_run();
        self.until("the run", |a| !a.run.is_running())?;
        self.app.error.take().map_or(Ok(()), Err)
    }

    fn run_fine(&mut self, id: FineModelId) -> Result<(), String> {
        crate::fine::run(&mut self.app, id);
        self.until("the fine model", |a| !a.run.is_running())
    }

    /// Adds a fine model with a box of `size` mm round `centre`.
    fn add(&mut self, centre: Point, size: f64) -> Result<FineModelId, String> {
        let study = self
            .app
            .doc
            .active_study()
            .ok_or("The project has no study.")?;
        let command = Command::AddFineModel {
            study: study.id,
            name: String::new(),
            area: FineBox {
                centre: Vec3::new(centre[0], centre[1], centre[2]),
                size: Vec3::new(size, size, size),
            },
            mesh: Default::default(),
            cut_limit: 0.05,
        };
        let done = self.app.doc.apply(command).map_err(|e| e.to_string())?;
        let id = done.created.first().ok_or("Nothing was added.")?;
        Ok(FineModelId(*id))
    }

    /// The hottest spot of the results (mm).
    fn hottest(&mut self) -> Result<Point, String> {
        self.app.results.refresh_hot_spots();
        let rows = self.app.results.hot_rows().map_err(str::to_string)?;
        rows.first()
            .map(|r| r.spot.point)
            .ok_or_else(|| "No hot spots.".into())
    }

    pub(crate) fn picture(mut self) -> Result<Image, String> {
        // Long enough for the camera to have glided to its end.
        self.frames(12);
        let mut output = self.last.take().ok_or("Nothing was drawn.")?;
        let (device, queue) = (&self.state.device, &self.state.queue);
        let primitives = self.ctx.tessellate(output.shapes, output.pixels_per_point);
        let screen = egui_wgpu::ScreenDescriptor {
            size_in_pixels: [WIDTH, HEIGHT],
            pixels_per_point: output.pixels_per_point,
        };
        output.textures_delta.clear();
        let mut renderer = self.state.renderer.write();
        screenshot::render_egui(device, queue, &mut renderer, &primitives, &screen)
    }
}

/// The side of a box so close round the hot spot that its cut check fails (mm).
const SMALL: f64 = 6.0;

/// Sets the screen up.
fn arrange(w: &mut Window, screen: &str) -> Result<(), String> {
    match screen {
        "refused" => {
            let name = w.app.doc.active_study().ok_or("No study.")?.name.clone();
            let at = w.find(&name)?;
            w.click_with(at, PointerButton::Secondary);
            let entry = w.find("Add fine model")?;
            w.step(vec![Event::PointerMoved(entry)]);
            w.frames(12);
        }
        "face-menu" => {
            let area = w.app.export.view_rect.ok_or("No view.")?;
            let spot = pos2(area.center().x + 40.0, area.center().y - 10.0);
            w.click_with(spot, PointerButton::Secondary);
            w.find(crate::fine::LOOK_CLOSER)?;
        }
        "hot" => {
            w.run_study()?;
            // The hot spots are near the foot of the tab: go there first.
            w.wheel(-2000.0);
            let header = w.find("Hot spots")?;
            w.click_with(header, PointerButton::Primary);
            let row = w.find("1  ")?;
            w.click_with(row, PointerButton::Primary);
            // Down to the button under the list.
            w.wheel(-2000.0);
        }
        "editor" | "cover" => {
            w.run_study()?;
            let hot = w.hottest()?;
            crate::fine::look_closer_point(&mut w.app, hot);
            if screen == "cover"
                && let Some(Editor::FineModel(e)) = w.app.setup.editor.as_mut()
                && let Some((lo, hi)) = e.part_bounds
            {
                for side in simplesim_core::fine_results::BoxSide::ALL {
                    let k = side.axis();
                    let out = if side.is_high() { 1.0 } else { -1.0 };
                    e.drag_side(side, out * (hi[k] - lo[k]), 0.1);
                }
            }
            w.frames(3);
        }
        "tree" => {
            w.run_study()?;
            let hot = w.hottest()?;
            let done = w.add(hot, 30.0)?;
            w.run_fine(done)?;
            let close = w.add(hot, SMALL)?;
            w.run_fine(close)?;
            w.add([hot[0] + 5.0, hot[1], hot[2]], 30.0)?;
            // A box beside the part cannot be run.
            let failed = w.add([hot[0] + 10_000.0, hot[1], hot[2]], 30.0)?;
            w.run_fine(failed)?;
            w.app.error = None;
            crate::fine::close_results(&mut w.app);
        }
        "running" => {
            let id = w.add([0.0; 3], 30.0)?;
            let bounds = crate::fine::part_bounds(&w.app).ok_or("No part.")?;
            let middle = std::array::from_fn(|k| (bounds.0[k] + bounds.1[k]) / 2.0);
            w.app.doc.undo();
            let _ = id;
            let id = w.add(middle, 40.0)?;
            crate::fine::run(&mut w.app, id);
            w.step(Vec::new());
        }
        "example" => {
            let id = (w.app.doc.active_study())
                .and_then(|s| s.fine_models.first())
                .map(|f| f.id)
                .ok_or("This project has no fine model.")?;
            w.run_fine(id)?;
            w.frames(3);
        }
        "cut-warning" | "larger" => {
            w.run_study()?;
            let hot = w.hottest()?;
            let id = w.add(hot, SMALL)?;
            w.run_fine(id)?;
            if crate::fine::cut_warning(&w.app, id).is_none() {
                return Err("The cut check of the small box passes.".into());
            }
            if screen == "larger" {
                w.frames(3);
                let button = w.find(crate::fine::table::MAKE_LARGER)?;
                w.click_with(button, PointerButton::Primary);
            }
        }
        "results" | "out-of-date" | "draft" | "full-part" | "draft-full" | "side" | "assistant" => {
            if screen.starts_with("draft") {
                let study = w.app.doc.active_study().ok_or("No study.")?.id;
                let command = Command::SetMeshSettings {
                    study,
                    settings: simplesim_core::MeshSettings {
                        element: simplesim_core::ElementOrder::Linear,
                        ..Default::default()
                    },
                };
                w.app.doc.apply(command).map_err(|e| e.to_string())?;
            }
            w.run_study()?;
            let hot = w.hottest()?;
            crate::fine::look_closer_point(&mut w.app, hot);
            w.frames(3);
            let ok = w.find(&format!("{} OK", egui_phosphor::regular::CHECK))?;
            w.click_with(ok, PointerButton::Primary);
            let id = (w.app.doc.active_study())
                .and_then(|s| s.fine_models.first())
                .map(|f| f.id)
                .ok_or("No fine model was added.")?;
            w.run_fine(id)?;
            if screen == "out-of-date" {
                let study = w.app.doc.active_study().ok_or("No study.")?;
                let cells = w.app.doc.project().load_cell(study.load_cell);
                let load = cells
                    .and_then(|c| c.loads.first())
                    .map(|l| l.id.0)
                    .ok_or("The study has no load.")?;
                let command = Command::SetSuppressed {
                    id: load,
                    suppressed: true,
                };
                w.app.settings.auto_rerun = false;
                w.app.doc.apply(command).map_err(|e| e.to_string())?;
            }
            w.frames(3);
            if screen == "full-part" || screen == "draft-full" {
                let button = w.find(crate::fine::view::FULL_PART)?;
                w.click_with(button, PointerButton::Primary);
            }
            if screen == "side" {
                let button = w.find(&format!(
                    "{} {}",
                    egui_phosphor::regular::SIDEBAR,
                    crate::fine::table::SIDE_BY_SIDE
                ))?;
                w.click_with(button, PointerButton::Primary);
                w.frames(6);
                // A point in the first pane, read in both.
                w.app.compare.probe_point(hot);
            }
            if screen == "assistant" {
                let study = w.app.doc.active_study().ok_or("No study.")?;
                let model = study.fine_models.first().ok_or("No fine model.")?.id;
                let project = w.app.doc.project().clone();
                w.app
                    .agent
                    .assistant
                    .propose(
                        &project,
                        None,
                        "To see the stress at the hole after the change.".into(),
                        simplesim_core::SuggestedChange::RunFine { model },
                        "claude-ai".into(),
                    )
                    .map(|_| ())?;
                w.app.agent.bridge_override = Some(r"C:\SimpleSim\simplesim-bridge.exe".into());
                w.app.agent.clients.push(crate::agent::ClientInfo {
                    name: "claude-ai".into(),
                    connected_at: std::time::SystemTime::now(),
                });
                w.app.right_tab = crate::app::RightTab::Agent;
            }
        }
        _ => {}
    }
    Ok(())
}

/// Makes the picture and writes it to `out`.
pub(crate) fn run(out: &Path, loaded: Loaded, text: &str) -> Result<(), String> {
    let (screen, mode, dark) = parse(text)?;
    let settings = UiSettings {
        mode,
        dark,
        ..UiSettings::default()
    };
    let mut app = SimpleSimApp::with_settings(settings);
    app.start.open = false;
    app.doc = loaded.doc;
    let mut w = Window::new(app)?;
    w.frames(3);
    w.until("the part", |a| {
        let parts = a.doc.project().parts.iter();
        parts
            .map(|p| a.parts.get(p.id))
            .all(|s| matches!(s, Some(crate::view3d::PartState::Ready(_))))
    })?;
    arrange(&mut w, &screen)?;
    let image = w.picture()?;
    std::fs::write(out, screenshot::bmp_bytes(&image))
        .map_err(|e| format!("Could not write '{}': {e}", out.display()))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn the_hook_text_is_read() {
        let read = |t| parse(t).unwrap();
        assert_eq!(read("tree"), ("tree".into(), UiMode::Simple, false));
        assert_eq!(
            read("editor, advanced"),
            ("editor".into(), UiMode::Advanced, false)
        );
        assert_eq!(read("side,dark"), ("side".into(), UiMode::Simple, true));
        assert!(parse("loud").unwrap_err().contains("'loud'"));
        assert!(parse("tree,loud").is_err());
    }
}

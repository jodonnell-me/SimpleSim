//! The `SIMPLESIM_AGENT` screenshot hook: `SIMPLESIM_AGENT=suggestions simplesim
//! --screenshot out.bmp file.ssim` draws the 3D view with the Agent tab at the right,
//! drawn by the same code as the window.
//!
//! * `empty`: nothing connected (the "How to connect Claude" panel), no suggestions.
//! * `suggestions`: Claude connected, three suggestions (a fixture, a change to the first
//!   load, a run), the red badge on the tab and the toast.
//! * `ghost`: Claude connected, one selected suggestion that adds a fixture and makes the
//!   first load 50% bigger: its ghost is drawn in the 3D view in light colours with the
//!   label "old → new".
//! * `log`: Claude connected, two suggestions applied (so the log shows Undo on the newest
//!   only), one rejected, one question, a run still waiting.
//!
//! The suggestions are real commands on the opened project (it needs a study with a part),
//! made through [`simplesim_core::Assistant::propose`] and applied through the window's own
//! Apply. Nothing is run.

use std::path::Path;
use std::sync::Arc;
use std::time::{Instant, SystemTime};

use egui::{Color32, Frame, UiBuilder};
use simplesim_core::{
    Command, FaceKind, ForceDirection, LoadKind, Project, SuggestedChange, Target, Vec3,
};

use crate::agent::{ClientInfo, Toast};
use crate::app::{RightTab, SimpleSimApp};
use crate::screenshot::{self, HEIGHT, Image, Loaded, WIDTH};
use crate::view3d::widget::ViewInput;
use crate::view3d::{PartDisplay, symbols_for};

/// Width of the tab in the picture (pixels).
const TAB_WIDTH: u32 = 420;

/// What `SIMPLESIM_AGENT` asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Not connected, nothing waiting.
    Empty,
    /// Connected, three suggestions, badge and toast.
    Suggestions,
    /// Connected, some applied and rejected, a question.
    Log,
    /// Connected, one selected suggestion with its ghost in the 3D view.
    Ghost,
}

/// Reads the hook's text.
pub fn parse(text: &str) -> Result<Mode, String> {
    match text.trim() {
        "empty" => Ok(Mode::Empty),
        "suggestions" => Ok(Mode::Suggestions),
        "log" => Ok(Mode::Log),
        "ghost" => Ok(Mode::Ghost),
        other => Err(format!(
            "'{other}' is not understood. Use empty, suggestions, log or ghost."
        )),
    }
}

/// Example suggestions on `project`: a fixture on the lowest flat face, the first load
/// made 50% bigger (when there is one), and a run of the first study.
fn examples(project: &Project) -> Result<Vec<(Option<String>, String, SuggestedChange)>, String> {
    let study = project.studies.first().ok_or("The project has no study.")?;
    let part = study.part.ok_or("The study has no part.")?;
    let faces = &project.part(part).ok_or("The part is missing.")?.faces;
    let bottom = faces
        .iter()
        .filter(|f| f.kind == FaceKind::Plane)
        .min_by(|a, b| {
            let z = |f: &simplesim_core::Face| f.normal.map_or(2.0, |n| n.z);
            z(a).total_cmp(&z(b))
        })
        .ok_or("The part has no flat face.")?;
    let mut out = vec![(
        Some("Add fixture 'Base': fixed, on 1 face (the bottom)".to_string()),
        "the part can slide in X; add a fixture".to_string(),
        SuggestedChange::Commands(vec![Command::AddFixture {
            study: study.id,
            name: "Base".into(),
            target: Target::Faces {
                part,
                faces: vec![bottom.id],
            },
            kind: simplesim_core::FixtureKind::Fixed,
        }]),
    )];
    let load = project
        .load_cell(study.load_cell)
        .and_then(|c| c.loads.first());
    if let Some(load) = load
        && let LoadKind::Force {
            direction: ForceDirection::Vector { force },
            distribution,
        } = &load.kind
    {
        let bigger = Vec3::new(force.x * 1.5, force.y * 1.5, force.z * 1.5);
        out.push((
            Some(format!(
                "Change load '{}': {:.0} N to {:.0} N",
                load.name,
                force.length(),
                bigger.length()
            )),
            "your note says the load is 50% higher".to_string(),
            SuggestedChange::Commands(vec![Command::UpdateLoad {
                id: load.id,
                name: load.name.clone(),
                target: load.target.clone(),
                kind: LoadKind::Force {
                    direction: ForceDirection::Vector { force: bigger },
                    distribution: *distribution,
                },
            }]),
        ));
    }
    out.push((
        None,
        "the model is ready to run".to_string(),
        SuggestedChange::Run { study: study.id },
    ));
    Ok(out)
}

/// Fills the window's assistant for `mode`.
pub fn fill(app: &mut SimpleSimApp, mode: Mode) -> Result<(), String> {
    app.right_tab = RightTab::Agent;
    // A fixed example folder, so the picture shows no path of this machine.
    app.agent.bridge_override = Some(r"C:\SimpleSim\simplesim-bridge.exe".into());
    if mode == Mode::Empty {
        return Ok(());
    }
    app.agent.clients.push(ClientInfo {
        name: "claude-ai".into(),
        connected_at: SystemTime::now(),
    });
    let project = app.doc.project().clone();
    let mut ids = Vec::new();
    let mut list = examples(&project)?;
    if mode == Mode::Ghost {
        // One suggestion with both changes, so the ghost shows an added and a changed item.
        let mut commands = Vec::new();
        for (_, _, change) in list.iter().take(2) {
            if let SuggestedChange::Commands(c) = change {
                commands.extend(c.iter().cloned());
            }
        }
        list = vec![(
            None,
            "the part can slide and your note says the load is 50% higher".to_string(),
            SuggestedChange::Commands(commands),
        )];
    }
    for (summary, reason, change) in list {
        ids.push(app.agent.assistant.propose(
            &project,
            summary,
            reason,
            change,
            "claude-ai".into(),
        )?);
    }
    match mode {
        Mode::Empty => {}
        Mode::Ghost => {
            app.agent.selected = ids.first().copied();
        }
        Mode::Suggestions => {
            app.agent.selected = ids.first().copied();
            app.agent.toast = Some(Toast {
                text: crate::agent::status::toast_text(ids.len()),
                since: Instant::now(),
            });
        }
        Mode::Log => {
            // The last id is the run, which stays waiting; the first two are answered.
            let _ = app.apply_suggestion(ids[0]);
            if ids.len() > 2 {
                let _ = app.apply_suggestion(ids[1]);
            }
            let project = app.doc.project().clone();
            let extra = app.agent.assistant.propose(
                &project,
                Some("Rename the project to 'Bracket (refined)'".into()),
                "the name should say the model was refined".into(),
                SuggestedChange::Commands(vec![Command::SetProjectName {
                    name: "Bracket (refined)".into(),
                }]),
                "claude-ai".into(),
            )?;
            app.reject_suggestion(extra);
            app.agent.assistant.ask(
                "Hot spot 1 (factor of safety 1.4)".into(),
                String::new(),
                serde_json::Value::Null,
            );
            app.agent.assistant.mark_seen();
            app.agent.selected = ids.last().copied();
        }
    }
    Ok(())
}

/// Makes the picture and writes it to `out`.
pub(crate) fn run(out: &Path, loaded: Loaded, text: &str) -> Result<(), String> {
    let mode = parse(text)?;
    let mut app = SimpleSimApp::with_settings(crate::settings::UiSettings::default());
    app.doc = loaded.doc;
    fill(&mut app, mode)?;

    let display = loaded
        .part
        .as_ref()
        .map(|(_, m)| PartDisplay::new(Arc::clone(m)));
    let part = loaded
        .part
        .as_ref()
        .zip(display.as_ref())
        .map(|((id, _), d)| (*id, d));
    app.refresh_ghost();
    let mut symbols = match (&part, app.doc.active_study()) {
        (Some((id, d)), Some(study)) => symbols_for(app.doc.project(), study, *id, d),
        _ => Vec::new(),
    };
    if let (Some((id, d)), Some(study)) = (&part, app.doc.active_study()) {
        symbols.extend(app.agent.ghost.symbols(app.doc.project(), study.id, *id, d));
    }
    let input = ViewInput {
        part,
        symbols: &symbols,
        dark: false,
        message: part.is_none().then(|| ("No part yet.".to_string(), false)),
    };
    let (device, queue) = screenshot::headless_device()?;
    let view_size = [WIDTH - TAB_WIDTH, HEIGHT];
    let aspect = view_size[0] as f32 / view_size[1] as f32;
    if let Some(d) = &display {
        app.view.camera.fit(d.center, d.radius, aspect);
        app.view.fit_done();
    }
    let left = screenshot::render_image(&mut app.view, &input, &device, &queue, view_size)?;
    let mut image = Image {
        width: WIDTH,
        height: HEIGHT,
        rgba: vec![245; (WIDTH * HEIGHT * 4) as usize],
    };
    for y in 0..HEIGHT as usize {
        let from = y * view_size[0] as usize * 4;
        let to = y * WIDTH as usize * 4;
        let n = view_size[0] as usize * 4;
        image.rgba[to..to + n].copy_from_slice(&left.rgba[from..from + n]);
    }
    let toast = app.agent.toast.clone();
    let size = display.as_ref().map_or(1.0, |d| d.radius);
    let lines: Vec<String> = app.agent.ghost.lines().to_vec();
    screenshot::draw_overlay(&mut image, &device, &queue, |ui, screen| {
        let view_rect = egui::Rect::from_min_max(
            screen.min,
            egui::pos2(screen.max.x - TAB_WIDTH as f32, screen.max.y),
        );
        crate::view3d::symbols::draw_labels(
            ui.painter(),
            &app.view.camera,
            view_rect,
            view_size[0] as f32 / view_size[1] as f32,
            &symbols,
            size,
            false,
        );
        for (i, line) in lines.iter().enumerate() {
            ui.painter().text(
                egui::pos2(view_rect.center().x, 60.0 + 24.0 * i as f32),
                egui::Align2::CENTER_TOP,
                line,
                egui::FontId::proportional(13.0),
                Color32::BLACK,
            );
        }
        let rect = egui::Rect::from_min_max(
            egui::pos2(screen.max.x - TAB_WIDTH as f32, screen.min.y),
            screen.max,
        );
        ui.scope_builder(UiBuilder::new().max_rect(rect), |ui| {
            Frame::NONE
                .fill(Color32::from_gray(245))
                .inner_margin(8)
                .show(ui, |ui| {
                    ui.set_min_size(rect.size() - egui::vec2(16.0, 16.0));
                    crate::layout::right_panel::show(&mut app, ui);
                });
        });
        if let Some(toast) = &toast {
            let at = egui::pos2(
                screen.max.x - 12.0 - crate::layout::agent_toast::WIDTH,
                screen.max.y - 70.0,
            );
            ui.scope_builder(
                UiBuilder::new().max_rect(egui::Rect::from_min_size(
                    at,
                    egui::vec2(crate::layout::agent_toast::WIDTH, 50.0),
                )),
                |ui| {
                    crate::layout::agent_toast::contents(ui, toast);
                },
            );
        }
    })?;
    std::fs::write(out, screenshot::bmp_bytes(&image))
        .map_err(|e| format!("Could not write '{}': {e}", out.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_hook_text_is_read() {
        assert_eq!(parse("empty"), Ok(Mode::Empty));
        assert_eq!(parse(" suggestions "), Ok(Mode::Suggestions));
        assert_eq!(parse("log"), Ok(Mode::Log));
        assert!(parse("x").is_err());
    }
}

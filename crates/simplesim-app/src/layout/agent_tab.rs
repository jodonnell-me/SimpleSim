//! The Agent tab: connection status, how to connect Claude, pending suggestions
//! (Apply / Reject / Apply all), questions for the AI and the log of what was applied.
//!
//! Every button only calls [`perform`], which goes through the same app functions as the
//! rest of the window (`apply_suggestion`, `reject_suggestion`, `undo_log_entry`), so each
//! click is one normal undo step.

use std::path::Path;
use std::time::SystemTime;

use egui::{Color32, Frame, Margin, RichText, Sense, Ui};
use simplesim_core::{Assistant, LogEntry, LogKind, QuestionId, SuggestionId, ago_text};

use crate::agent::status::AgentStatus;
use crate::app::SimpleSimApp;

/// An arrow that the window's fonts have.
const ARROW: &str = egui_phosphor::regular::ARROW_RIGHT;

/// Text for the window: the arrow "→" that the texts use is not in the window's text font,
/// so it is swapped for the icon font's arrow.
pub(crate) fn glyphs(text: &str) -> String {
    crate::glyphs::glyphs(text)
}

/// What a click in the tab asks for.
#[derive(Debug, Clone, PartialEq)]
pub enum TabAction {
    /// Apply one suggestion.
    Apply(SuggestionId),
    /// Reject one suggestion.
    Reject(SuggestionId),
    /// Apply every pending suggestion.
    ApplyAll,
    /// Select a suggestion (its ghost preview shows).
    Select(SuggestionId),
    /// Remove a question from the list.
    RemoveQuestion(QuestionId),
    /// Undo log entry number `index`.
    UndoEntry(usize),
    /// Copy this text to the clipboard.
    Copy(String),
}

/// Does what a click asked for. The buttons call this and nothing else.
pub fn perform(app: &mut SimpleSimApp, ctx: &egui::Context, action: TabAction) {
    match action {
        TabAction::Apply(id) => {
            let _ = app.apply_suggestion(id);
        }
        TabAction::Reject(id) => {
            app.reject_suggestion(id);
        }
        TabAction::ApplyAll => {
            let _ = app.apply_all_suggestions();
        }
        TabAction::Select(id) => {
            if app.agent.assistant.get(id).is_some() {
                app.agent.selected = Some(id);
            }
        }
        TabAction::RemoveQuestion(id) => {
            app.agent.assistant.remove(id);
        }
        TabAction::UndoEntry(index) => {
            let _ = app.undo_log_entry(index);
        }
        TabAction::Copy(text) => {
            ctx.copy_text(text);
            app.status_note = "Copied".into();
        }
    }
}

/// File name of the bridge program next to the app.
pub fn bridge_name() -> &'static str {
    if cfg!(windows) {
        "simplesim-bridge.exe"
    } else {
        "simplesim-bridge"
    }
}

/// The bridge program's path: the app's folder plus [`bridge_name`].
pub fn bridge_path(exe: &Path) -> String {
    exe.parent()
        .unwrap_or_else(|| Path::new(""))
        .join(bridge_name())
        .display()
        .to_string()
}

/// Text for a JSON string: backslashes and quotes escaped.
fn json_escape(text: &str) -> String {
    text.replace('\\', "\\\\").replace('"', "\\\"")
}

/// The two texts to copy for a bridge at `bridge`: the Claude Desktop settings block (valid
/// JSON with "mcpServers", backslashes escaped) and the Claude Code command (path in quotes, so spaces are fine).
pub fn connect_lines_for(bridge: &str) -> (String, String) {
    (
        format!(
            "{{\n  \"mcpServers\": {{\n    \"simplesim\": {{ \"command\": \"{}\" }}\n  }}\n}}",
            json_escape(bridge)
        ),
        format!("claude mcp add simplesim -- \"{bridge}\""),
    )
}

/// The two lines to copy, for the bridge next to the running program `exe`.
pub fn connect_lines(exe: &Path) -> (String, String) {
    connect_lines_for(&bridge_path(exe))
}

/// The number in the tab's red badge: "3", or "9+" for ten or more. Empty for none.
pub fn badge_text(unseen: usize) -> String {
    match unseen {
        0 => String::new(),
        1..=9 => unseen.to_string(),
        _ => "9+".into(),
    }
}

/// One log line, without the time: "Applied: …", "Run started: …", "Rejected: …",
/// "Could not apply: … (why)", "Withdrawn by Claude: …", "Dropped: … (why)".
pub fn log_line(entry: &LogEntry) -> String {
    let s = &entry.summary;
    match &entry.kind {
        LogKind::Applied { .. } => format!("Applied: {s}"),
        LogKind::RunStarted => format!("Run started: {s}"),
        LogKind::Rejected => format!("Rejected: {s}"),
        LogKind::Failed(why) => format!(
            "Could not apply: {s} ({})",
            why.trim().trim_end_matches('.')
        ),
        LogKind::Withdrawn => format!("Withdrawn by Claude: {s}"),
        LogKind::Dropped(why) => format!("Dropped: {s} ({why})"),
    }
}

/// "asked 2 min ago · Claude has read it" / "· not read yet".
pub fn question_line(asked: SystemTime, read: bool, now: SystemTime) -> String {
    format!(
        "asked {} · {}",
        ago_text(asked, now),
        if read {
            "Claude has read it"
        } else {
            "not read yet"
        }
    )
}

/// The badge: a small red circle with the number, at the top right of `tab`.
pub fn paint_badge(ui: &Ui, tab: egui::Rect, unseen: usize) {
    let text = badge_text(unseen);
    if text.is_empty() {
        return;
    }
    let centre = egui::pos2(tab.right() - 1.0, tab.top() + 1.0);
    let painter = ui.painter();
    painter.circle_filled(centre, 8.0, Color32::from_rgb(200, 30, 40));
    painter.text(
        centre,
        egui::Align2::CENTER_CENTER,
        text,
        egui::FontId::proportional(10.5),
        Color32::WHITE,
    );
}

/// A coloured dot (painted, so it needs no font symbol) and bold text after it.
fn dot_label(ui: &mut Ui, colour: Color32, text: &str, size: f32) -> egui::Response {
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(egui::vec2(size * 0.7, size), Sense::hover());
        ui.painter()
            .circle_filled(rect.center(), size * 0.3, colour);
        ui.add(
            egui::Label::new(RichText::new(text).strong().size(size).color(colour))
                .sense(Sense::hover()),
        )
    })
    .inner
}

fn heading(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).strong().size(15.0));
}

fn weak(ui: &mut Ui, text: &str) {
    ui.add(egui::Label::new(RichText::new(text).weak()).wrap());
}

/// Draws the tab.
pub fn show(app: &mut SimpleSimApp, ui: &mut Ui) {
    let ctx = ui.ctx().clone();
    let dark = ui.visuals().dark_mode;
    let status = app.agent.status();
    let mut actions: Vec<TabAction> = Vec::new();

    status_line(ui, &status, dark, app);
    if status == AgentStatus::NotConnected {
        ui.add_space(6.0);
        connect_panel(ui, dark, app.agent.bridge_override.as_deref(), &mut actions);
    }
    ui.add_space(8.0);
    suggestions(app, ui, dark, &mut actions);
    ui.add_space(10.0);
    questions(app, ui, &mut actions);
    ui.add_space(10.0);
    log(app, ui, &mut actions);

    for action in actions {
        perform(app, &ctx, action);
    }
}

fn status_line(ui: &mut Ui, status: &AgentStatus, dark: bool, app: &SimpleSimApp) {
    let colour = if status.is_connected() {
        crate::layout::ready_color(dark)
    } else {
        Color32::GRAY
    };
    let response = dot_label(ui, colour, &status.text(), 15.0);
    if status.is_connected() {
        let names: Vec<String> = app.agent.clients.iter().map(|c| c.name.clone()).collect();
        let text = format!("Connected: {}", names.join(", "));
        crate::ui_help::meta_text(ui, response, crate::ui_help::ids::AGENT_STATUS, Some(&text));
    } else {
        crate::ui_help::meta(ui, response, crate::ui_help::ids::AGENT_STATUS);
    }
}

fn connect_panel(
    ui: &mut Ui,
    dark: bool,
    bridge_override: Option<&str>,
    actions: &mut Vec<TabAction>,
) {
    let (desktop, code) = match (bridge_override, std::env::current_exe()) {
        (Some(path), _) => connect_lines_for(path),
        (None, Ok(exe)) => connect_lines(&exe),
        (None, Err(_)) => connect_lines_for(bridge_name()),
    };
    let fill = if dark {
        Color32::from_rgb(30, 38, 52)
    } else {
        Color32::from_rgb(244, 248, 255)
    };
    Frame::group(ui.style())
        .fill(fill)
        .inner_margin(Margin::same(8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            heading(ui, "How to connect Claude");
            ui.add_space(4.0);
            ui.add(
                egui::Label::new(format!(
                    "1. Open Claude Desktop {ARROW} Settings {ARROW} Developer {ARROW} Edit config \
                     (Claude Code: run the command at the end of step 2 in a terminal).",
                ))
                .wrap(),
            );
            ui.add(
                egui::Label::new(
                    "2. Paste this inside \"mcpServers\" in that file (if the file is empty, paste the \
                     whole block below). It starts SimpleSim's small helper program; \
                     nothing uses the network:",
                )
                .wrap(),
            );
            copy_box(ui, &desktop, "copy_desktop", actions);
            ui.add_space(4.0);
            weak(ui, "Claude Code:");
            copy_box(ui, &code, "copy_code", actions);
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.label("3. Restart Claude. This line turns green:");
                dot_label(
                    ui,
                    crate::layout::ready_color(dark),
                    "Claude connected",
                    13.0,
                );
            });
            ui.add_space(4.0);
            weak(
                ui,
                "Claude can read the model and suggest changes. It cannot change anything \
                 or start a run until you click Apply.",
            );
        });
}

/// A read-only text box with a Copy button under it.
fn copy_box(ui: &mut Ui, text: &str, id: &str, actions: &mut Vec<TabAction>) {
    let mut shown = text;
    ui.add(
        egui::TextEdit::multiline(&mut shown)
            .id_salt(id)
            .desired_rows(text.lines().count().max(2))
            .desired_width(f32::INFINITY)
            .font(egui::TextStyle::Monospace),
    );
    if ui.button("Copy").clicked() {
        actions.push(TabAction::Copy(text.to_string()));
    }
}

fn suggestions(app: &SimpleSimApp, ui: &mut Ui, dark: bool, actions: &mut Vec<TabAction>) {
    let pending = app.agent.assistant.pending();
    ui.horizontal(|ui| {
        heading(ui, &format!("Suggestions ({})", pending.len()));
        if pending.len() >= 2 {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("Apply all").clicked() {
                    actions.push(TabAction::ApplyAll);
                }
            });
        }
    });
    if pending.is_empty() {
        weak(ui, "Nothing waiting. Claude's suggestions appear here.");
        return;
    }
    // Where a click ended this frame. (The press origin is already cleared on the frame of
    // the release, so it cannot be used here.)
    let pointer = ui.input(|i| {
        i.pointer
            .interact_pos()
            .filter(|_| i.pointer.primary_clicked())
    });
    for s in pending {
        let selected = app.agent.selected == Some(s.id);
        let fill = if selected {
            ui.visuals().selection.bg_fill.gamma_multiply(0.35)
        } else {
            Color32::TRANSPARENT
        };
        let mut button_clicked = false;
        let card = Frame::group(ui.style())
            .fill(fill)
            .inner_margin(Margin::same(6))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.add(egui::Label::new(RichText::new(glyphs(&s.summary)).strong()).wrap());
                let reason = if s.is_run() {
                    "Claude asks before every run.".to_string()
                } else {
                    format!("Claude: \"{}\"", glyphs(&s.reason))
                };
                ui.add(egui::Label::new(RichText::new(reason).weak()).wrap());
                for note in &s.notes {
                    ui.add(egui::Label::new(glyphs(note)).wrap());
                }
                ui.horizontal(|ui| {
                    let apply = egui::Button::new("Apply").fill(apply_fill(dark));
                    if ui.add(apply).clicked() {
                        actions.push(TabAction::Apply(s.id));
                        button_clicked = true;
                    }
                    let reject = egui::Button::new("Reject").fill(reject_fill(dark));
                    if ui.add(reject).clicked() {
                        actions.push(TabAction::Reject(s.id));
                        button_clicked = true;
                    }
                });
            });
        // A click anywhere else on the card selects it (the buttons keep their own click).
        if !button_clicked
            && let Some(at) = pointer
            && card.response.rect.contains(at)
            && ui.clip_rect().contains(at)
        {
            actions.push(TabAction::Select(s.id));
        }
    }
    ui.add_space(4.0);
    weak(
        ui,
        "Apply = one undo step. Reject tells Claude no. A run starts only after you apply \
         'Run study'.",
    );
}

fn apply_fill(dark: bool) -> Color32 {
    if dark {
        Color32::from_rgb(40, 90, 55)
    } else {
        Color32::from_rgb(200, 235, 205)
    }
}

fn reject_fill(dark: bool) -> Color32 {
    if dark {
        Color32::from_rgb(100, 50, 55)
    } else {
        Color32::from_rgb(245, 215, 215)
    }
}

fn questions(app: &SimpleSimApp, ui: &mut Ui, actions: &mut Vec<TabAction>) {
    let list = app.agent.assistant.questions();
    heading(ui, &format!("Questions for the AI ({})", list.len()));
    if list.is_empty() {
        weak(
            ui,
            &format!("Right-click any item {ARROW} Ask AI about this."),
        );
        return;
    }
    let now = SystemTime::now();
    for q in list {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.add(
                    egui::Label::new(RichText::new(format!("{}  {}", q.id, q.title)).strong())
                        .wrap(),
                );
                ui.label(
                    RichText::new(question_line(q.asked, q.read, now))
                        .small()
                        .weak(),
                );
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("Remove").clicked() {
                    actions.push(TabAction::RemoveQuestion(q.id));
                }
            });
        });
    }
}

fn log(app: &SimpleSimApp, ui: &mut Ui, actions: &mut Vec<TabAction>) {
    let entries = app.agent.assistant.log();
    heading(ui, &format!("Log ({})", entries.len()));
    if entries.is_empty() {
        weak(
            ui,
            "Changes you applied from the AI appear here, with Undo.",
        );
        return;
    }
    let now = SystemTime::now();
    for (index, entry) in entries.iter().enumerate() {
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(ago_text(entry.at, now)).small().weak());
            ui.add(egui::Label::new(glyphs(&log_line(entry))).wrap());
            if matches!(entry.kind, LogKind::Applied { .. }) {
                let can = Assistant::can_undo(entry, app.doc.session());
                let button = ui.add_enabled(can, egui::Button::new("Undo"));
                let button = if can {
                    button
                } else {
                    button.on_disabled_hover_text("Undo the later changes first (Ctrl+Z)")
                };
                if button.clicked() {
                    actions.push(TabAction::UndoEntry(index));
                }
            }
        });
    }
    ui.add_space(4.0);
    weak(
        ui,
        "Undo here is the normal Undo (Ctrl+Z works too). A run has no Undo: it changes no \
         setting.",
    );
}

#[cfg(test)]
#[path = "agent_tab_tests.rs"]
mod tests;

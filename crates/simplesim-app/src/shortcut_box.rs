//! The shortcut box (**S**): a small box at the cursor with a command search and the
//! user's pinned tools (`docs/UI.md`, "Keys and mouse").
//!
//! Typing filters every toolbar command by name. Right-click a command to pin or unpin
//! it; the pins are a personal app setting (`UiSettings::pinned_commands`), not part of
//! the project. Commands that are not connected yet are shown greyed, as on the toolbar.

use egui::{
    Area, Button, Context, Frame, Id, Key, Modifiers, Order, Pos2, RichText, TextEdit, Ui, vec2,
};
use egui_phosphor::regular as icons;

use crate::actions::Action;
use crate::app::SimpleSimApp;
use crate::layout::COMING_LATER;
use crate::layout::toolbar::{Entry, ToolButton, groups};
use crate::settings::UiMode;
use simplesim_core::Dimension;

/// Most search results shown at once.
const MAX_ROWS: usize = 12;

/// One command the box can run or pin.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Command {
    /// Plain-English name. Pins are stored by this name.
    pub label: &'static str,
    /// Phosphor icon.
    pub icon: &'static str,
    /// The action it starts, or `None` while it is not connected yet.
    pub action: Option<Action>,
}

impl From<ToolButton> for Command {
    fn from(b: ToolButton) -> Self {
        Command {
            label: b.label,
            icon: b.icon,
            action: b.action,
        }
    }
}

/// Every command the box knows: each toolbar button and menu item, plus the names the
/// pinned defaults use that have no toolbar button of their own.
pub fn commands() -> Vec<Command> {
    let mut out = Vec::new();
    for group in groups() {
        for row in group.rows {
            for entry in row {
                match entry {
                    Entry::Button(b) => out.push(b.into()),
                    Entry::Menu { items, .. } => out.extend(items.into_iter().map(Command::from)),
                }
            }
        }
    }
    out.push(Command {
        label: "Add fixture",
        icon: icons::ANCHOR,
        action: Some(Action::AddFixed),
    });
    out.push(Command {
        label: "Add load",
        icon: icons::ARROW_LINE_DOWN,
        action: Some(Action::AddForce),
    });
    out.push(Command {
        label: "Section view",
        icon: icons::SQUARE_HALF,
        action: Some(Action::ToggleSection),
    });
    out.push(Command {
        label: "Probe",
        icon: icons::CROSSHAIR,
        action: None,
    });
    out
}

/// The commands `mode` shows: all of them in Advanced mode, without the advanced ones
/// (`Action::is_advanced`) in Simple mode, and without the plots that do not fit a study
/// of kind `dimension`.
pub fn commands_in(mode: UiMode, dimension: Dimension) -> Vec<Command> {
    commands()
        .into_iter()
        .filter(|c| c.action.is_none_or(|a| a.shown_in(mode)))
        .filter(|c| {
            c.action
                .and_then(Action::plot)
                .is_none_or(|p| p.applies_to(dimension))
        })
        .collect()
}

/// The pins a new installation starts with, in order.
pub fn default_pins() -> Vec<String> {
    [
        "Measure",
        "Add fixture",
        "Add load",
        "Section view",
        "Probe",
        "Run",
    ]
    .iter()
    .map(|s| (*s).to_string())
    .collect()
}

/// Commands whose name contains `query` (ignoring case), in toolbar order. An empty
/// query matches nothing.
pub fn matches(query: &str, mode: UiMode, dimension: Dimension) -> Vec<Command> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return Vec::new();
    }
    commands_in(mode, dimension)
        .into_iter()
        .filter(|c| c.label.to_lowercase().contains(&q))
        .collect()
}

/// The pinned commands, in the order they were pinned. Names that no longer exist are
/// skipped.
pub fn pinned(pins: &[String], mode: UiMode, dimension: Dimension) -> Vec<Command> {
    let all = commands_in(mode, dimension);
    pins.iter()
        .filter_map(|name| all.iter().find(|c| c.label == name.as_str()).copied())
        .collect()
}

/// The state of the shortcut box.
#[derive(Debug, Default)]
pub struct ShortcutBox {
    /// Where the box's top left corner is, while it is open.
    at: Option<Pos2>,
    /// The frame it opened in: a click in that same frame must not close it again.
    opened_frame: u64,
    /// What is typed in the search box.
    search: String,
    /// Put the keyboard focus in the search box on the next frame.
    focus_next: bool,
}

impl ShortcutBox {
    /// Whether the box is on screen.
    pub fn is_open(&self) -> bool {
        self.at.is_some()
    }

    /// Opens the box at `at` in frame `frame`, with an empty search.
    pub fn open(&mut self, at: Pos2, frame: u64) {
        self.at = Some(at);
        self.opened_frame = frame;
        self.search.clear();
        self.focus_next = true;
    }

    /// Closes the box.
    pub fn close(&mut self) {
        self.at = None;
    }
}

/// Opens the shortcut box at the pointer and closes the view cube.
fn open_box(app: &mut SimpleSimApp, ctx: &Context) {
    let at = ctx
        .input(|i| i.pointer.hover_pos())
        .unwrap_or_else(|| ctx.content_rect().center());
    app.view_cube.close();
    app.shortcut_box.open(at, ctx.cumulative_frame_nr());
}

/// Esc closes the box; the shortcut box key (S by default, from the binding table)
/// toggles it at the pointer. The key is ignored while a text field has the keyboard, so
/// typing "s" in the search does nothing special.
pub fn handle_keys(app: &mut SimpleSimApp, ctx: &Context) {
    if app.shortcut_box.is_open() && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape))
    {
        app.shortcut_box.close();
        return;
    }
    let mode = app.settings.mode;
    if crate::keys::dispatch::take(
        ctx,
        &app.settings.bindings,
        crate::keys::ActionId::ShortcutBox,
        mode,
    ) {
        toggle_at_pointer(app, ctx);
    }
}

/// Opens the box at the pointer, or closes it when it is open.
pub fn toggle_at_pointer(app: &mut SimpleSimApp, ctx: &Context) {
    if app.shortcut_box.is_open() {
        app.shortcut_box.close();
    } else {
        open_box(app, ctx);
    }
}

/// Draws the box while it is open, runs or pins the command clicked, and closes it on a
/// click outside it.
pub fn show(app: &mut SimpleSimApp, ctx: &Context) {
    let Some(at) = app.shortcut_box.at else {
        return;
    };
    // A question or message on screen closes the box rather than leaving it behind it.
    if app.confirm.is_some() || app.error.is_some() {
        app.shortcut_box.close();
        return;
    }
    let frame_nr = ctx.cumulative_frame_nr();
    let pins = app.settings.pinned_commands.clone();
    let mode = app.settings.mode;
    let dimension = app.plot_dimension();
    let focus = app.shortcut_box.focus_next;
    app.shortcut_box.focus_next = false;

    let mut chosen: Option<Command> = None;
    let mut pin_toggle: Option<&'static str> = None;
    let search = &mut app.shortcut_box.search;

    let inner = Area::new(Id::unique("shortcut box"))
        .order(Order::Foreground)
        .fixed_pos(at)
        .show(ctx, |ui| {
            Frame::popup(ui.style()).show(ui, |ui| {
                ui.set_width(250.0);
                let edit = ui.add(
                    TextEdit::singleline(search)
                        .hint_text("Search commands")
                        .desired_width(f32::INFINITY),
                );
                if focus {
                    edit.request_focus();
                }
                let query = search.trim().to_string();
                let rows = if query.is_empty() {
                    pinned(&pins, mode, dimension)
                } else {
                    matches(&query, mode, dimension)
                };

                // Enter runs the first match.
                if !query.is_empty() && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter))
                {
                    chosen = rows.first().copied();
                }

                ui.add_space(4.0);
                if query.is_empty() {
                    ui.label(RichText::new("Pinned").weak().size(11.0));
                    if rows.is_empty() {
                        ui.label(
                            RichText::new("No pinned tools yet. Right-click a command to pin it.")
                                .size(12.0),
                        );
                    }
                } else {
                    ui.label(RichText::new("Matching commands").weak().size(11.0));
                    if rows.is_empty() {
                        ui.label(RichText::new("No command has that name.").size(12.0));
                    }
                }
                for command in rows.iter().take(MAX_ROWS) {
                    let (clicked, secondary) = command_row(ui, command, &pins);
                    if secondary {
                        pin_toggle = Some(command.label);
                    } else if clicked {
                        chosen = Some(*command);
                    }
                }
            });
        });

    // A pin or unpin is a personal setting, saved with the other window settings.
    if let Some(name) = pin_toggle {
        app.settings.toggle_pin(name);
        // The click moved the keyboard focus away; give it back to the search box.
        app.shortcut_box.focus_next = true;
    }
    if let Some(command) = chosen {
        app.shortcut_box.close();
        match command.action {
            Some(action) => app.pending_action = Some(action),
            None => app.status_note = format!("{} is coming in a later version", command.label),
        }
        return;
    }

    // A click outside the box closes it; the click that opened it does not count.
    let rect = inner.response.rect;
    if frame_nr != app.shortcut_box.opened_frame {
        let outside = ctx.input(|i| i.pointer.any_click())
            && ctx
                .input(|i| i.pointer.interact_pos())
                .is_some_and(|p| !rect.contains(p));
        if outside {
            app.shortcut_box.close();
        }
    }
}

/// One command row. Returns (clicked with the left button, right-clicked). Commands that
/// are not connected yet are drawn greyed but can still be pinned.
fn command_row(ui: &mut Ui, command: &Command, pins: &[String]) -> (bool, bool) {
    let pinned = pins.iter().any(|p| p == command.label);
    let mut text = format!("{} {}", command.icon, command.label);
    if pinned {
        text.push_str("  (pinned)");
    }
    let mut rich = RichText::new(text).size(12.5);
    if command.action.is_none() {
        rich = rich.weak();
    }
    let response = ui.add(Button::new(rich).min_size(vec2(ui.available_width(), 0.0)));
    let hint = if command.action.is_some() {
        format!("{}. Right-click to pin or unpin.", command.label)
    } else {
        format!("{COMING_LATER}. Right-click to pin or unpin.")
    };
    let response = response.on_hover_text(hint);
    (response.clicked(), response.secondary_clicked())
}

/// The greyed commands (not connected yet) among all commands.
#[cfg(test)]
fn greyed_commands() -> Vec<&'static str> {
    commands()
        .into_iter()
        .filter(|c| c.action.is_none())
        .map(|c| c.label)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_pins_are_the_six_named_tools_and_each_exists() {
        assert_eq!(
            default_pins(),
            vec![
                "Measure",
                "Add fixture",
                "Add load",
                "Section view",
                "Probe",
                "Run"
            ]
        );
        let all: Vec<&str> = commands().iter().map(|c| c.label).collect();
        for name in default_pins() {
            assert!(all.contains(&name.as_str()), "{name} is not a command");
        }
    }

    #[test]
    fn search_finds_commands_by_part_of_their_name_ignoring_case() {
        let names: Vec<&str> = matches("FIX", UiMode::Advanced, Dimension::Solid3d)
            .iter()
            .map(|c| c.label)
            .collect();
        assert!(names.contains(&"Fixed"), "{names:?}");
        assert!(names.contains(&"Add fixture"), "{names:?}");
        let mesh: Vec<&str> = matches("mesh", UiMode::Advanced, Dimension::Solid3d)
            .iter()
            .map(|c| c.label)
            .collect();
        // "Mesh" stays first, so Enter still runs it; the new Mesh quality plot also matches.
        assert_eq!(mesh, vec!["Mesh", "Mesh quality"]);
    }

    #[test]
    fn an_empty_search_matches_nothing_and_unknown_text_matches_nothing() {
        assert!(matches("", UiMode::Advanced, Dimension::Solid3d).is_empty());
        assert!(matches("   ", UiMode::Advanced, Dimension::Solid3d).is_empty());
        assert!(matches("zzzz", UiMode::Advanced, Dimension::Solid3d).is_empty());
    }

    #[test]
    fn measure_is_searchable_and_runs_the_toolbar_measure_action() {
        let found = matches("measure", UiMode::Advanced, Dimension::Solid3d);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].action, Some(Action::Measure));
    }

    #[test]
    fn pinned_list_keeps_pin_order_and_skips_unknown_names() {
        let pins = vec![
            "Run".to_string(),
            "No such command".to_string(),
            "Measure".to_string(),
        ];
        let labels: Vec<&str> = pinned(&pins, UiMode::Advanced, Dimension::Solid3d)
            .iter()
            .map(|c| c.label)
            .collect();
        assert_eq!(labels, vec!["Run", "Measure"]);
    }

    #[test]
    fn the_box_opens_and_closes() {
        let mut b = ShortcutBox::default();
        assert!(!b.is_open());
        b.open(Pos2::new(1.0, 2.0), 3);
        assert!(b.is_open());
        b.close();
        assert!(!b.is_open());
    }

    #[test]
    fn the_greyed_set_is_the_not_yet_connected_commands() {
        let mut greyed = greyed_commands();
        greyed.sort_unstable();
        assert!(!greyed.contains(&"Measure"));
        assert!(!greyed.contains(&"Section view"));
        let section = commands().into_iter().find(|c| c.label == "Section view");
        assert_eq!(section.and_then(|c| c.action), Some(Action::ToggleSection));
        assert!(greyed.contains(&"Probe"));
        assert!(!greyed.contains(&"Run"));
    }

    #[test]
    fn simple_mode_search_and_pins_leave_out_the_advanced_commands() {
        let hidden = [
            "Hinge",
            "Prescribed displacement",
            "Elastic support",
            "Torque",
            "Bearing",
            "Remote load",
            "Principal stress P1",
            "Principal stress P2",
            "Principal stress P3",
            "Mesh quality",
        ];
        let simple: Vec<&str> = commands_in(UiMode::Simple, Dimension::Solid3d)
            .iter()
            .map(|c| c.label)
            .collect();
        let advanced: Vec<&str> = commands_in(UiMode::Advanced, Dimension::Solid3d)
            .iter()
            .map(|c| c.label)
            .collect();
        for label in hidden {
            assert!(!simple.contains(&label), "{label} shown in Simple mode");
            assert!(
                advanced.contains(&label),
                "{label} missing in Advanced mode"
            );
        }
        for label in [
            "Fixed",
            "Roller",
            "Force",
            "Pressure",
            "Gravity",
            "Von Mises stress",
        ] {
            assert!(simple.contains(&label), "{label} missing in Simple mode");
        }
        // Search: "mesh" finds only Mesh in Simple mode; "hinge" finds nothing.
        let mesh: Vec<&str> = matches("mesh", UiMode::Simple, Dimension::Solid3d)
            .iter()
            .map(|c| c.label)
            .collect();
        assert_eq!(mesh, vec!["Mesh"]);
        assert!(matches("hinge", UiMode::Simple, Dimension::Solid3d).is_empty());
        assert_eq!(
            matches("hinge", UiMode::Advanced, Dimension::Solid3d).len(),
            1
        );
        // A hinge pinned in Advanced mode stays pinned but is not listed in Simple mode.
        let pins = vec!["Hinge".to_string(), "Run".to_string()];
        let shown: Vec<&str> = pinned(&pins, UiMode::Simple, Dimension::Solid3d)
            .iter()
            .map(|c| c.label)
            .collect();
        assert_eq!(shown, vec!["Run"]);
        assert_eq!(pinned(&pins, UiMode::Advanced, Dimension::Solid3d).len(), 2);
    }
}

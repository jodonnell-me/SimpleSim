//! The one place where key presses become actions, once per frame.
//!
//! [`take`] looks for a press of one of an action's keys and consumes it; [`handle`] runs
//! every key action of the table. Rules (owner decisions 2026-12-20):
//! * the modifiers must match exactly (Shift+T is not T), and Alt never matches;
//! * while a text box has the keyboard, only Ctrl and F-key bindings of the actions that
//!   allow it ([`ActionId::works_while_typing`]) fire, so typing "t" or "m" is just typing;
//! * Space does nothing while any widget has the focus (it would press a focused button);
//! * an Advanced-only action's key does nothing in Simple mode.
//!
//! Esc, Enter and Tab are fixed and handled where they act (closing a popup, a dialog).

use egui::{Context, Event, Key};

use super::{ActionId, ActionKind, Bindings, KeyCombo};
use crate::app::SimpleSimApp;
use crate::settings::UiMode;

/// What the keyboard is doing this frame, for [`allowed`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Focus {
    /// A text box has the keyboard.
    pub typing: bool,
    /// Any widget (a text box or a button) has the focus.
    pub focused: bool,
}

impl Focus {
    /// The focus of `ctx` now.
    pub fn of(ctx: &Context) -> Self {
        Self {
            typing: ctx.egui_wants_keyboard_input(),
            focused: ctx.memory(|m| m.focused().is_some()),
        }
    }
}

/// Whether `combo`, bound to `action`, may fire now.
pub fn allowed(action: ActionId, combo: KeyCombo, mode: UiMode, focus: Focus) -> bool {
    if !action.works_in(mode) {
        return false;
    }
    if combo.key == Key::Space && focus.focused {
        return false;
    }
    if focus.typing {
        return action.works_while_typing() && (combo.mods.ctrl() || combo.is_function_key());
    }
    true
}

/// True (and the key press consumed) when one of `action`'s keys was pressed this frame
/// and may fire now ([`allowed`]). The letter or space a plain key would type is taken out
/// too, so it does not land in a text box the action opens.
pub fn take(ctx: &Context, bindings: &Bindings, action: ActionId, mode: UiMode) -> bool {
    if action.kind() != ActionKind::Key {
        return false;
    }
    let combos: Vec<KeyCombo> = bindings.keys(action).collect();
    if combos.is_empty() {
        return false;
    }
    let focus = Focus::of(ctx);
    ctx.input_mut(|i| {
        let mut fired: Option<KeyCombo> = None;
        i.events.retain(|e| {
            let Event::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } = e
            else {
                return true;
            };
            let hit = combos
                .iter()
                .find(|c| c.key == *key && c.mods.matches(*modifiers))
                .copied()
                .filter(|c| allowed(action, *c, mode, focus));
            match hit {
                Some(c) => {
                    fired = Some(c);
                    false
                }
                None => true,
            }
        });
        if let Some(text) = fired.and_then(KeyCombo::typed_text) {
            i.events
                .retain(|e| !matches!(e, Event::Text(t) if t.eq_ignore_ascii_case(text)));
        }
        fired.is_some()
    })
}

/// Runs every key action pressed this frame. Called from `SimpleSimApp::shortcuts`, after
/// the popups have had Esc.
pub fn handle(app: &mut SimpleSimApp, ctx: &Context) {
    let mode = app.settings.mode;
    for &action in ActionId::ordered() {
        if action.kind() != ActionKind::Key
            || matches!(action, ActionId::ViewCube | ActionId::ShortcutBox)
        {
            // The view cube and the shortcut box take their own keys (with their Esc).
            continue;
        }
        if take(ctx, &app.settings.bindings, action, mode) {
            run(app, ctx, action);
        }
    }
}

/// Does what `action` does.
pub fn run(app: &mut SimpleSimApp, ctx: &Context, action: ActionId) {
    match action {
        ActionId::Rotate | ActionId::Pan | ActionId::ZoomDrag | ActionId::SelectAdd => {}
        ActionId::New => app.request_new(),
        ActionId::Open => app.request_open(),
        ActionId::Save => {
            app.save();
        }
        ActionId::Undo => app.undo(),
        ActionId::Redo => app.redo(),
        ActionId::Help => {
            // Over a button: that button's page, otherwise Getting started.
            let page = crate::ui_help::hovered_help_page(ctx).unwrap_or(crate::help::FIRST_PAGE);
            app.open_help(page);
        }
        ActionId::Fit => {
            if app.compare.is_on() {
                app.compare.fit_pending = true;
            } else if !app.start.open {
                app.view.zoom_to_fit();
            }
        }
        ActionId::View(view) => {
            if app.compare.is_on() {
                app.compare.cameras.show_view(view);
                app.compare.fit_pending = true;
            } else if !app.start.open && !app.view.flat {
                app.view.show_view(view);
            }
        }
        ActionId::ViewCube => crate::view_cube::toggle_at_pointer(app, ctx),
        ActionId::ShortcutBox => crate::shortcut_box::toggle_at_pointer(app, ctx),
        ActionId::NextPlot | ActionId::PreviousPlot => {
            if app.results.is_showing() {
                let available = crate::simple_mode::visible_plots(
                    app.settings.mode,
                    &app.results.available_plots(),
                );
                app.results.step(action == ActionId::NextPlot, &available);
            }
        }
        ActionId::FoldWorkTree => app.toggle_work_tree(),
        ActionId::FoldStudyManager => app.toggle_study_manager(),
        ActionId::Tool(_) | ActionId::Plot(_) => {
            // The same route as a click on the toolbar button.
            app.pending_action = action.toolbar_action();
        }
    }
}

impl SimpleSimApp {
    /// Folds the work tree to a strip at the left edge, or brings it back (T by default).
    pub fn toggle_work_tree(&mut self) {
        self.work_tree_folded = !self.work_tree_folded;
    }

    /// Folds the study manager, or brings it back (M by default).
    pub fn toggle_study_manager(&mut self) {
        self.study_manager_folded = !self.study_manager_folded;
    }
}

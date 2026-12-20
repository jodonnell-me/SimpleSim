//! The state of the Settings "Keys and mouse" tab and the key capture behind it
//! (issue #279).
//!
//! While a key button of the tab waits for a key ("Press a key..."), [`run`] takes that key
//! out of the frame's events before any shortcut sees it, so it is bound and not also run.
//! Esc cancels the capture. A refused key (taken, Alt, Esc/Enter/Tab) leaves the old key
//! and leaves a plain message in [`KeysTabState::message`].

use egui::{Context, Event, Id};

use super::{ActionId, Bindings, Combo, KeyCombo, Slot};
use crate::app::SimpleSimApp;

/// What the tab remembers between frames (not saved).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct KeysTabState {
    /// The search box text.
    pub search: String,
    /// The key button waiting for a key, if any.
    pub capturing: Option<(ActionId, Slot)>,
    /// The last refusal, in plain English, shown above the list.
    pub message: Option<String>,
    /// The profile the user picked while own changes are unsaved: waiting for the answer to
    /// "Switching replaces your changes…" (#280).
    pub pending_switch: Option<String>,
    /// The new name being typed while renaming one's own profile.
    pub renaming: Option<String>,
    /// The name typed in the "Save as" box.
    pub save_name: String,
}

fn state_id() -> Id {
    Id::unique("simplesim_keys_tab_state")
}

/// The tab's state now.
pub fn state(ctx: &Context) -> KeysTabState {
    ctx.data(|d| d.get_temp::<KeysTabState>(state_id()))
        .unwrap_or_default()
}

/// Keeps the tab's state for the next frame.
pub fn set_state(ctx: &Context, state: KeysTabState) {
    ctx.data_mut(|d| d.insert_temp(state_id(), state));
}

/// True when `action` is shown for the search text `query` (empty shows all): the name or
/// one of its current keys contains the text, ignoring case.
pub fn matches(bindings: &Bindings, action: ActionId, query: &str) -> bool {
    let query = query.trim().to_lowercase();
    if query.is_empty() {
        return true;
    }
    if action.label().to_lowercase().contains(&query) {
        return true;
    }
    bindings
        .slots(action)
        .into_iter()
        .flatten()
        .any(|c| c.label(action.kind()).to_lowercase().contains(&query))
}

/// The actions the tab lists for the search text, in the fixed order.
pub fn rows(bindings: &Bindings, query: &str) -> Vec<ActionId> {
    ActionId::ordered()
        .iter()
        .copied()
        .filter(|&a| matches(bindings, a, query))
        .collect()
}

/// Looks at this frame's `events` for the key being captured. The first key press ends the
/// capture: it is bound, or refused with a message, or (Esc) cancels. All key and text
/// events are taken out so nothing else reacts to them.
pub fn capture_events(bindings: &mut Bindings, state: &mut KeysTabState, events: &mut Vec<Event>) {
    let Some((action, slot)) = state.capturing else {
        return;
    };
    let pressed = events.iter().find_map(|e| match e {
        Event::Key {
            key,
            pressed: true,
            modifiers,
            ..
        } => Some((*key, *modifiers)),
        _ => None,
    });
    let Some((key, modifiers)) = pressed else {
        return;
    };
    state.capturing = None;
    state.message = None;
    if key != egui::Key::Escape {
        let result = KeyCombo::from_egui(key, modifiers)
            .and_then(|combo| bindings.assign(action, slot, Combo::Key(combo)));
        if let Err(message) = result {
            state.message = Some(message);
        }
    }
    events.retain(|e| {
        !matches!(
            e,
            Event::Key { .. } | Event::Text(_) | Event::Copy | Event::Cut | Event::Paste(_)
        )
    });
}

/// Called first in every frame's shortcuts: finishes a key capture, if one is waiting.
pub fn run(app: &mut SimpleSimApp, ctx: &Context) {
    let mut state = state(ctx);
    if state.capturing.is_none() {
        return;
    }
    // A key may only be bound while the tab that asks for it is on screen.
    if !crate::layout::settings_window::keys_tab_visible(app, ctx) {
        state.capturing = None;
        set_state(ctx, state);
        return;
    }
    let before = state.clone();
    ctx.input_mut(|i| capture_events(&mut app.settings.bindings, &mut state, &mut i.events));
    if state != before {
        set_state(ctx, state);
    }
}

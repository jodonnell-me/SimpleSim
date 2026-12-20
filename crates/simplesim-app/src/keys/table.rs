//! The binding table, the mouse extras and how they are stored.

use std::collections::BTreeMap;

use glam::Vec2;
use serde::{Deserialize, Serialize};

use super::{ActionId, ActionKind, Combo, KeyCombo, Mods, MouseButton, MouseCombo, Slot};

/// Slowest and fastest rotate, pan and zoom speed (1.0 is the speed SimpleSim always had).
pub const SPEED_RANGE: (f32, f32) = (0.5, 2.0);

/// The mouse settings that are not bindings.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MouseExtras {
    /// Turn the wheel the other way round to zoom in (off by default).
    pub reverse_wheel: bool,
    /// Zoom towards the point under the cursor (on by default); off zooms to the middle of
    /// the view.
    pub zoom_at_cursor: bool,
    /// Rotate speed, [`SPEED_RANGE`], 1.0 by default.
    pub rotate_speed: f32,
    /// Pan speed, [`SPEED_RANGE`], 1.0 by default.
    pub pan_speed: f32,
    /// Zoom speed (wheel, pinch and drag), [`SPEED_RANGE`], 1.0 by default.
    pub zoom_speed: f32,
}

impl Default for MouseExtras {
    fn default() -> Self {
        Self {
            reverse_wheel: false,
            zoom_at_cursor: true,
            rotate_speed: 1.0,
            pan_speed: 1.0,
            zoom_speed: 1.0,
        }
    }
}

impl MouseExtras {
    /// The same with every speed inside [`SPEED_RANGE`] (a bad saved value becomes 1.0).
    pub fn clamped(mut self) -> Self {
        let clamp = |s: f32| {
            if s.is_finite() {
                s.clamp(SPEED_RANGE.0, SPEED_RANGE.1)
            } else {
                1.0
            }
        };
        self.rotate_speed = clamp(self.rotate_speed);
        self.pan_speed = clamp(self.pan_speed);
        self.zoom_speed = clamp(self.zoom_speed);
        self
    }
}

/// The key and mouse binding table: a main and a second binding for every
/// [`ActionId`], plus the [`MouseExtras`].
///
/// No two actions ever share a key or mouse combination ([`Bindings::assign`] refuses),
/// Esc, Enter and Tab are never bound, and Alt is never part of a binding. A whole table
/// can be swapped for another (profiles). Stored in `UiSettings::bindings` as the
/// differences from the SimpleSim defaults, so an old settings file loads with the
/// defaults.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(from = "Stored", into = "Stored")]
pub struct Bindings {
    /// One entry per action, in [`ActionId::ordered`] order.
    slots: Vec<[Option<Combo>; 2]>,
    /// Reverse wheel, zoom at cursor and the speeds.
    extras: MouseExtras,
}

impl Default for Bindings {
    fn default() -> Self {
        Self {
            slots: ActionId::ordered()
                .iter()
                .map(|a| a.default_slots())
                .collect(),
            extras: MouseExtras::default(),
        }
    }
}

impl Bindings {
    /// The SimpleSim defaults (the same as `Bindings::default()`).
    pub fn simplesim() -> Self {
        Self::default()
    }

    /// Every action in the fixed order of the Settings tab.
    pub fn actions(&self) -> &'static [ActionId] {
        ActionId::ordered()
    }

    fn index(action: ActionId) -> Option<usize> {
        ActionId::ordered().iter().position(|a| *a == action)
    }

    /// The main and second binding of `action`.
    pub fn slots(&self, action: ActionId) -> [Option<Combo>; 2] {
        Self::index(action)
            .and_then(|i| self.slots.get(i).copied())
            .unwrap_or([None, None])
    }

    /// The binding of `action` in `slot`.
    pub fn get(&self, action: ActionId, slot: Slot) -> Option<Combo> {
        self.slots(action)[slot.index()]
    }

    /// The key combinations of `action` (none for mouse actions).
    pub fn keys(&self, action: ActionId) -> impl Iterator<Item = KeyCombo> {
        self.slots(action)
            .into_iter()
            .flatten()
            .filter_map(|c| match c {
                Combo::Key(k) => Some(k),
                Combo::Mouse(_) => None,
            })
    }

    /// The mouse combinations of `action` (none for key actions).
    pub fn mouse(&self, action: ActionId) -> impl Iterator<Item = MouseCombo> {
        self.slots(action)
            .into_iter()
            .flatten()
            .filter_map(|c| match c {
                Combo::Mouse(m) => Some(m),
                Combo::Key(_) => None,
            })
    }

    /// The main binding of `action` as the user reads it ("Ctrl+Z", "Right drag"), or
    /// `None` when it has none. Tooltips, toolbar menus and S box rows show this.
    pub fn label_for(&self, action: ActionId) -> Option<String> {
        let [main, second] = self.slots(action);
        main.or(second).map(|c| c.label(action.kind()))
    }

    /// The action that uses `combo`, if any.
    pub fn action_for(&self, combo: Combo) -> Option<ActionId> {
        ActionId::ordered()
            .iter()
            .zip(&self.slots)
            .find(|(_, slots)| slots.contains(&Some(combo)))
            .map(|(a, _)| *a)
    }

    /// The action that uses the key `combo`, if any.
    pub fn action_for_key(&self, combo: KeyCombo) -> Option<ActionId> {
        self.action_for(Combo::Key(combo))
    }

    /// Why `combo` cannot go on `action`, or `Ok` when it can. Another action that uses it
    /// gives the plain message "Ctrl+M is already used by 'Measure'. Change that one first."
    pub fn check(&self, action: ActionId, combo: Combo) -> Result<(), String> {
        let kind = action.kind();
        match (kind, combo) {
            (ActionKind::Key, Combo::Key(k)) => {
                if super::is_fixed_key(k.key) {
                    return Err(super::FIXED_REFUSED.to_owned());
                }
            }
            (ActionKind::Key, Combo::Mouse(_)) => {
                return Err("This action needs a key, not a mouse button.".to_owned());
            }
            (_, Combo::Key(_)) => {
                return Err("This action needs a mouse button, not a key.".to_owned());
            }
            (ActionKind::Click, Combo::Mouse(m)) => {
                if m.button != MouseButton::Left {
                    return Err(
                        "Adding to the selection uses the left button, with Ctrl or Shift."
                            .to_owned(),
                    );
                }
                if m.mods == Mods::None {
                    return Err("A plain click picks a face. Add Ctrl or Shift.".to_owned());
                }
            }
            (ActionKind::Drag, Combo::Mouse(_)) => {}
        }
        match self.action_for(combo) {
            Some(other) if other != action => Err(format!(
                "{} is already used by '{}'. Change that one first.",
                combo.label(other.kind()),
                other.label()
            )),
            _ => Ok(()),
        }
    }

    /// Puts `combo` on `action` in `slot`, or refuses with a plain message (see
    /// [`Bindings::check`]); a refused combination changes nothing, the old one stays.
    pub fn assign(&mut self, action: ActionId, slot: Slot, combo: Combo) -> Result<(), String> {
        self.check(action, combo)?;
        let i = Self::index(action).ok_or_else(|| "Unknown action.".to_owned())?;
        let slots = self
            .slots
            .get_mut(i)
            .ok_or_else(|| "Unknown action.".to_owned())?;
        // The same combination in the other slot of this action moves here.
        for s in slots.iter_mut() {
            if *s == Some(combo) {
                *s = None;
            }
        }
        slots[slot.index()] = Some(combo);
        Ok(())
    }

    /// Puts both slots of `action` in one go, without the conflict check. Only the profile
    /// builder uses it, and it removes the clashes it causes itself.
    pub(super) fn set_slots(&mut self, action: ActionId, slots: [Option<Combo>; 2]) {
        if let Some(entry) = Self::index(action).and_then(|i| self.slots.get_mut(i)) {
            *entry = slots;
        }
    }

    /// Takes the binding in `slot` off `action`.
    pub fn clear(&mut self, action: ActionId, slot: Slot) {
        if let Some(slots) = Self::index(action).and_then(|i| self.slots.get_mut(i)) {
            slots[slot.index()] = None;
        }
    }

    /// Gives `action` its SimpleSim default bindings again. Refused (nothing changes) when
    /// another action now uses one of them.
    pub fn reset(&mut self, action: ActionId) -> Result<(), String> {
        let defaults = action.default_slots();
        for combo in defaults.into_iter().flatten() {
            self.check(action, combo)?;
        }
        if let Some(slots) = Self::index(action).and_then(|i| self.slots.get_mut(i)) {
            *slots = defaults;
        }
        Ok(())
    }

    /// Gives `action` the bindings it has in `reference` (the active profile). Refused
    /// (nothing changes) when another action now uses one of them.
    pub fn reset_to(&mut self, action: ActionId, reference: &Bindings) -> Result<(), String> {
        let wanted = reference.slots(action);
        for combo in wanted.into_iter().flatten() {
            self.check(action, combo)?;
        }
        self.set_slots(action, wanted);
        Ok(())
    }

    /// "Reset all to SimpleSim defaults": every binding and the mouse extras.
    pub fn reset_all(&mut self) {
        *self = Self::default();
    }

    /// True when nothing differs from the SimpleSim defaults.
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }

    /// Reverse wheel, zoom at cursor and the speeds.
    pub fn extras(&self) -> MouseExtras {
        self.extras
    }

    /// Sets the mouse extras (speeds are kept inside [`SPEED_RANGE`]).
    pub fn set_extras(&mut self, extras: MouseExtras) {
        self.extras = extras.clamped();
    }

    /// What the 3D view needs for its mouse controls.
    pub fn camera_controls(&self) -> CameraControls {
        let two = |action: ActionId| {
            let mut out = [None, None];
            for (slot, combo) in out.iter_mut().zip(self.mouse(action)) {
                *slot = Some(combo);
            }
            out
        };
        CameraControls {
            rotate: two(ActionId::Rotate),
            pan: two(ActionId::Pan),
            zoom: two(ActionId::ZoomDrag),
            select_add: self.mouse(ActionId::SelectAdd).map(|m| m.mods).collect(),
            extras: self.extras,
        }
    }
}

/// What a mouse drag in the 3D view does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DragAction {
    /// Turn the view.
    Rotate,
    /// Move the view sideways.
    Pan,
    /// Zoom (drag up and down).
    Zoom,
}

/// The mouse controls of a 3D view, made from the [`Bindings`] each frame. A copy lives in
/// every `ViewState` (the single view and each Compare pane).
#[derive(Debug, Clone, PartialEq)]
pub struct CameraControls {
    /// Drags that rotate.
    pub rotate: [Option<MouseCombo>; 2],
    /// Drags that pan.
    pub pan: [Option<MouseCombo>; 2],
    /// Drags that zoom.
    pub zoom: [Option<MouseCombo>; 2],
    /// The modifiers that make a left click add to the selection.
    pub select_add: Vec<Mods>,
    /// Reverse wheel, zoom at cursor and the speeds.
    pub extras: MouseExtras,
}

impl Default for CameraControls {
    fn default() -> Self {
        Bindings::default().camera_controls()
    }
}

/// Wheel zoom: `exp(-scroll · WHEEL_RATE)` is the factor SimpleSim always used.
const WHEEL_RATE: f32 = 0.0015;
/// Drag zoom: `exp(dy · DRAG_RATE)` per point dragged down.
const DRAG_RATE: f32 = 0.005;

impl CameraControls {
    /// What a drag with `button` and `modifiers` held does (exact match), if anything.
    pub fn drag_action(
        &self,
        button: MouseButton,
        modifiers: egui::Modifiers,
    ) -> Option<DragAction> {
        let hit = |list: &[Option<MouseCombo>; 2]| {
            list.iter()
                .flatten()
                .any(|c| c.button == button && c.mods.matches(modifiers))
        };
        if hit(&self.pan) {
            Some(DragAction::Pan)
        } else if hit(&self.rotate) {
            Some(DragAction::Rotate)
        } else if hit(&self.zoom) {
            Some(DragAction::Zoom)
        } else {
            None
        }
    }

    /// True when a left click with `modifiers` adds to the selection.
    pub fn adds_to_selection(&self, modifiers: egui::Modifiers) -> bool {
        self.select_add.iter().any(|m| m.matches(modifiers))
    }

    /// The camera turn for a drag of `delta` points.
    pub fn rotate_delta(&self, delta: Vec2) -> Vec2 {
        delta * self.extras.rotate_speed
    }

    /// The camera move for a drag of `delta` points.
    pub fn pan_delta(&self, delta: Vec2) -> Vec2 {
        delta * self.extras.pan_speed
    }

    /// The zoom factor (below 1 zooms in) for a wheel turn of `scroll` points (egui:
    /// positive is away from the user).
    pub fn wheel_zoom_factor(&self, scroll: f32) -> f32 {
        let sign = if self.extras.reverse_wheel { 1.0 } else { -1.0 };
        (sign * scroll * WHEEL_RATE * self.extras.zoom_speed).exp()
    }

    /// The zoom factor for a pinch of `pinch` (egui's `zoom_delta`, above 1 zooms in).
    pub fn pinch_zoom_factor(&self, pinch: f32) -> f32 {
        (1.0 / pinch.max(1e-3)).powf(self.extras.zoom_speed)
    }

    /// The zoom factor for a zoom drag of `dy` points (down zooms out).
    pub fn drag_zoom_factor(&self, dy: f32) -> f32 {
        (dy * DRAG_RATE * self.extras.zoom_speed).exp()
    }

    /// Where zooming is centred, in view coordinates (-1 to 1): the cursor, or the middle
    /// of the view when "Zoom at cursor" is off.
    pub fn zoom_anchor(&self, cursor: Vec2) -> Vec2 {
        if self.extras.zoom_at_cursor {
            cursor
        } else {
            Vec2::ZERO
        }
    }
}

/// How [`Bindings`] is written to the settings file: only the actions that differ from
/// the SimpleSim defaults (by name; "" is an empty slot), and the mouse extras.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Stored {
    changed: BTreeMap<String, [String; 2]>,
    extras: MouseExtras,
}

impl From<Bindings> for Stored {
    fn from(b: Bindings) -> Self {
        let text = |c: Option<Combo>| match c {
            Some(Combo::Key(k)) => k.stored(),
            Some(Combo::Mouse(m)) => m.stored(),
            None => String::new(),
        };
        let changed = ActionId::ordered()
            .iter()
            .zip(&b.slots)
            .filter(|(a, slots)| **slots != a.default_slots())
            .map(|(a, [main, second])| (a.name().to_owned(), [text(*main), text(*second)]))
            .collect();
        Stored {
            changed,
            extras: b.extras,
        }
    }
}

impl From<Stored> for Bindings {
    /// Unknown actions and unreadable or refused combinations are skipped. A changed
    /// action keeps its combination; a default that now clashes with it is dropped.
    fn from(s: Stored) -> Self {
        let mut out = Bindings {
            slots: vec![[None, None]; ActionId::ordered().len()],
            extras: s.extras.clamped(),
        };
        let parse = |action: ActionId, text: &str| -> Option<Combo> {
            if text.is_empty() {
                return None;
            }
            match action.kind() {
                ActionKind::Key => KeyCombo::parse(text).map(Combo::Key),
                ActionKind::Drag | ActionKind::Click => MouseCombo::parse(text).map(Combo::Mouse),
            }
        };
        let mut changed = vec![false; out.slots.len()];
        for (name, texts) in &s.changed {
            let Some(action) = ActionId::from_name(name) else {
                continue;
            };
            if let Some(i) = Bindings::index(action) {
                changed[i] = true;
            }
            for (slot, text) in [Slot::Main, Slot::Second].into_iter().zip(texts) {
                if let Some(combo) = parse(action, text) {
                    // A clash between two changed actions: the first one keeps it.
                    let _ = out.assign(action, slot, combo);
                }
            }
        }
        for (i, action) in ActionId::ordered().iter().enumerate() {
            if changed.get(i).copied().unwrap_or(true) {
                continue;
            }
            let [main, second] = action.default_slots();
            for (slot, combo) in [(Slot::Main, main), (Slot::Second, second)] {
                if let Some(combo) = combo {
                    let _ = out.assign(*action, slot, combo);
                }
            }
        }
        out
    }
}

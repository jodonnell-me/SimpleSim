//! One central table of key and mouse bindings (issue #278, `docs/UI.md` "0.9.1 — owner
//! decisions 2026-12-20", part 9).
//!
//! * [`ActionId`] names everything a key or a mouse button can do: every toolbar command
//!   (the search bar and S box list), the app commands that have keys (undo, save, fit,
//!   the standard views, the view cube, …), folding the work tree and the study manager,
//!   and the mouse controls of the 3D view (rotate, pan, zoom, add to the selection).
//! * [`KeyCombo`] is a key alone or with Ctrl, Shift or Ctrl+Shift (never Alt);
//!   [`MouseCombo`] is the left, middle or right button with optional Ctrl/Shift.
//! * [`Bindings`] is the table: each action has a main and a second slot. It refuses a
//!   combination that another action already uses (strict conflicts) with a plain message,
//!   and keeps Esc, Enter and Tab fixed. It is a personal app setting (stored in
//!   `UiSettings::bindings`), not project data and not an undoable command.
//! * [`dispatch`] is the one place that turns key presses into actions each frame.
//!   [`CameraControls`] is what the 3D view reads for its mouse controls.

mod action;
pub mod capture;
pub mod dispatch;
pub mod print;
pub mod profiles;
mod table;

pub use action::{ActionId, ActionKind, FIXED_CONTROLS};
pub use table::{Bindings, CameraControls, DragAction, MouseExtras, SPEED_RANGE};

use egui::Key;

/// The modifier keys a binding may use. Alt is never allowed (owner decision 2026-12-20).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Mods {
    /// The key or button alone.
    #[default]
    None,
    /// With Ctrl (Cmd on a Mac).
    Ctrl,
    /// With Shift.
    Shift,
    /// With Ctrl and Shift.
    CtrlShift,
}

/// The plain message when Alt is pressed while choosing a key.
pub const ALT_REFUSED: &str = "Alt cannot be used in a shortcut. Use Ctrl or Shift instead.";

/// The plain message when Esc, Enter or Tab is chosen.
pub const FIXED_REFUSED: &str = "Esc, Enter and Tab are fixed and cannot be changed.";

impl Mods {
    /// Ctrl and Shift as two flags.
    pub fn from_flags(ctrl: bool, shift: bool) -> Self {
        match (ctrl, shift) {
            (false, false) => Self::None,
            (true, false) => Self::Ctrl,
            (false, true) => Self::Shift,
            (true, true) => Self::CtrlShift,
        }
    }

    /// The modifiers egui reports, or the plain message when Alt is held.
    pub fn from_egui(m: egui::Modifiers) -> Result<Self, String> {
        if m.alt {
            return Err(ALT_REFUSED.to_owned());
        }
        Ok(Self::from_flags(m.ctrl || m.command, m.shift))
    }

    /// True when Ctrl is part of it.
    pub fn ctrl(self) -> bool {
        matches!(self, Self::Ctrl | Self::CtrlShift)
    }

    /// True when Shift is part of it.
    pub fn shift(self) -> bool {
        matches!(self, Self::Shift | Self::CtrlShift)
    }

    /// True when the modifiers held are exactly these (Alt held never matches).
    pub fn matches(self, m: egui::Modifiers) -> bool {
        !m.alt && (m.ctrl || m.command) == self.ctrl() && m.shift == self.shift()
    }

    /// "", "Ctrl+", "Shift+" or "Ctrl+Shift+".
    pub fn prefix(self) -> &'static str {
        match self {
            Self::None => "",
            Self::Ctrl => "Ctrl+",
            Self::Shift => "Shift+",
            Self::CtrlShift => "Ctrl+Shift+",
        }
    }

    /// Splits "Ctrl+Shift+F" into the modifiers and "F".
    fn split(text: &str) -> (Self, &str) {
        let (ctrl, rest) = match text.strip_prefix("Ctrl+") {
            Some(rest) if !rest.is_empty() => (true, rest),
            _ => (false, text),
        };
        let (shift, rest) = match rest.strip_prefix("Shift+") {
            Some(rest) if !rest.is_empty() => (true, rest),
            _ => (false, rest),
        };
        (Self::from_flags(ctrl, shift), rest)
    }
}

/// A key alone or with Ctrl, Shift or Ctrl+Shift.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct KeyCombo {
    /// The key.
    pub key: Key,
    /// The modifiers held with it.
    pub mods: Mods,
}

impl KeyCombo {
    /// The key alone.
    pub const fn plain(key: Key) -> Self {
        Self {
            key,
            mods: Mods::None,
        }
    }

    /// Ctrl + the key.
    pub const fn ctrl(key: Key) -> Self {
        Self {
            key,
            mods: Mods::Ctrl,
        }
    }

    /// Shift + the key.
    pub const fn shift(key: Key) -> Self {
        Self {
            key,
            mods: Mods::Shift,
        }
    }

    /// Ctrl+Shift + the key.
    pub const fn ctrl_shift(key: Key) -> Self {
        Self {
            key,
            mods: Mods::CtrlShift,
        }
    }

    /// The combination a key press makes, as the Settings tab captures it. Refused with a
    /// plain message when Alt is held or the key is Esc, Enter or Tab.
    pub fn from_egui(key: Key, modifiers: egui::Modifiers) -> Result<Self, String> {
        if is_fixed_key(key) {
            return Err(FIXED_REFUSED.to_owned());
        }
        Ok(Self {
            key,
            mods: Mods::from_egui(modifiers)?,
        })
    }

    /// What the user reads: "Ctrl+Z", "F5", "Space", "Right arrow", "Ctrl+Shift+F".
    pub fn label(self) -> String {
        format!("{}{}", self.mods.prefix(), key_label(self.key))
    }

    /// How it is stored in the settings file: like the label, with egui's key names.
    pub fn stored(self) -> String {
        format!("{}{}", self.mods.prefix(), self.key.name())
    }

    /// Reads a stored combination. `None` for anything unknown, and for Esc, Enter, Tab.
    pub fn parse(text: &str) -> Option<Self> {
        let (mods, name) = Mods::split(text.trim());
        let key = Key::from_name(name)?;
        (!is_fixed_key(key)).then_some(Self { key, mods })
    }

    /// True for F1 to F35: they work while a text box has the keyboard (for the actions
    /// that allow it), as Ctrl combinations do.
    pub fn is_function_key(self) -> bool {
        let name = self.key.name();
        name.len() >= 2 && name.starts_with('F') && name[1..].chars().all(|c| c.is_ascii_digit())
    }

    /// The text the key types when pressed alone, which must not reach a text box that the
    /// key opens (the S box): the letter or digit, or a space.
    pub(crate) fn typed_text(self) -> Option<&'static str> {
        if self.mods.ctrl() {
            return None;
        }
        if self.key == Key::Space {
            return Some(" ");
        }
        let name = self.key.name();
        (name.len() == 1 && name.chars().all(|c| c.is_ascii_alphanumeric())).then_some(name)
    }
}

/// True for the keys that are fixed and can never be bound: Esc, Enter and Tab.
pub fn is_fixed_key(key: Key) -> bool {
    matches!(key, Key::Escape | Key::Enter | Key::Tab)
}

/// The plain-English name of a key.
fn key_label(key: Key) -> &'static str {
    match key {
        Key::ArrowLeft => "Left arrow",
        Key::ArrowRight => "Right arrow",
        Key::ArrowUp => "Up arrow",
        Key::ArrowDown => "Down arrow",
        Key::Escape => "Esc",
        other => other.name(),
    }
}

/// A mouse button for a binding.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MouseButton {
    /// The left (main) button.
    Left,
    /// The middle button or wheel press.
    Middle,
    /// The right button.
    Right,
}

impl MouseButton {
    /// All three, left first.
    pub const ALL: [MouseButton; 3] = [Self::Left, Self::Middle, Self::Right];

    /// "Left", "Middle" or "Right".
    pub fn name(self) -> &'static str {
        match self {
            Self::Left => "Left",
            Self::Middle => "Middle",
            Self::Right => "Right",
        }
    }

    /// The egui button.
    pub fn egui(self) -> egui::PointerButton {
        match self {
            Self::Left => egui::PointerButton::Primary,
            Self::Middle => egui::PointerButton::Middle,
            Self::Right => egui::PointerButton::Secondary,
        }
    }
}

/// A mouse button with optional Ctrl/Shift.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct MouseCombo {
    /// The button.
    pub button: MouseButton,
    /// The modifiers held with it.
    pub mods: Mods,
}

impl MouseCombo {
    /// The button alone.
    pub const fn plain(button: MouseButton) -> Self {
        Self {
            button,
            mods: Mods::None,
        }
    }

    /// Ctrl + the button.
    pub const fn ctrl(button: MouseButton) -> Self {
        Self {
            button,
            mods: Mods::Ctrl,
        }
    }

    /// A combination from the button and the modifiers held, as the Settings tab captures
    /// it. Refused with a plain message when Alt is held.
    pub fn from_egui(button: MouseButton, modifiers: egui::Modifiers) -> Result<Self, String> {
        Ok(Self {
            button,
            mods: Mods::from_egui(modifiers)?,
        })
    }

    /// How it is stored: "Ctrl+Middle".
    pub fn stored(self) -> String {
        format!("{}{}", self.mods.prefix(), self.button.name())
    }

    /// Reads a stored combination.
    pub fn parse(text: &str) -> Option<Self> {
        let (mods, name) = Mods::split(text.trim());
        let button = MouseButton::ALL.into_iter().find(|b| b.name() == name)?;
        Some(Self { button, mods })
    }

    /// What the user reads, for a drag ("Right drag", "Ctrl+Middle drag") or a click
    /// ("Ctrl+click").
    pub fn label(self, kind: ActionKind) -> String {
        match (kind, self.button) {
            (ActionKind::Click, MouseButton::Left) => format!("{}click", self.mods.prefix()),
            (ActionKind::Click, b) => format!("{}{} click", self.mods.prefix(), b.name()),
            _ => format!("{}{} drag", self.mods.prefix(), self.button.name()),
        }
    }
}

/// One binding: a key combination or a mouse combination.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Combo {
    /// A key.
    Key(KeyCombo),
    /// A mouse button.
    Mouse(MouseCombo),
}

impl Combo {
    /// What the user reads (see [`KeyCombo::label`] and [`MouseCombo::label`]).
    pub fn label(self, kind: ActionKind) -> String {
        match self {
            Self::Key(k) => k.label(),
            Self::Mouse(m) => m.label(kind),
        }
    }
}

/// Which of an action's two bindings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Slot {
    /// The main binding, shown in tooltips and menus.
    Main,
    /// The second binding.
    Second,
}

impl Slot {
    /// 0 for the main slot, 1 for the second (for widget ids).
    pub fn index_for_id(self) -> usize {
        self.index()
    }

    fn index(self) -> usize {
        match self {
            Self::Main => 0,
            Self::Second => 1,
        }
    }
}

#[cfg(test)]
mod source_scan_tests;
#[cfg(test)]
mod tab_tests;
#[cfg(test)]
mod tests;

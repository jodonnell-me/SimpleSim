//! Key profiles (issue #280, `docs/UI.md` "0.9.1", part 9): ready-made sets of bindings that
//! follow the program the user is used to, and the user's own saved sets.
//!
//! * Four built-in, read-only profiles: SimpleSim, SolidWorks-like, Fusion-like and
//!   Ansys-like ([`built_in`]). Each one is a whole [`Bindings`] value.
//! * [`Profiles`] is the personal setting (in `UiSettings::profiles`): which profile the
//!   current bindings came from, the user's own profiles, and whether the first-start
//!   question "Which program are you used to?" has been asked.
//! * Editing a built-in profile never changes it: the profile name becomes
//!   "<name> (my copy)" ([`Profiles::note_edit`]). That copy is only saved when the user
//!   saves it, so switching away from it asks first ([`PROMPT`]).

use egui::Key;
use serde::{Deserialize, Serialize};

use super::{ActionId, Bindings, Combo, KeyCombo, MouseButton, MouseCombo};
use crate::actions::Action;
use crate::view3d::StandardView;

/// The SimpleSim profile (the defaults).
pub const SIMPLESIM: &str = "SimpleSim";
/// The SolidWorks-like profile.
pub const SOLIDWORKS: &str = "SolidWorks-like";
/// The Fusion-like profile.
pub const FUSION: &str = "Fusion-like";
/// The Ansys-like profile.
pub const ANSYS: &str = "Ansys-like";
/// The four built-in profiles, in the order the drop-down lists them.
pub const BUILT_IN: [&str; 4] = [SIMPLESIM, SOLIDWORKS, FUSION, ANSYS];

/// The name "Save and switch" saves the user's changes under.
pub const MY_KEYS: &str = "My keys";
/// The question when the user switches while own changes are not saved.
pub const PROMPT: &str = "Switching replaces your changes. Save them as 'My keys' first?";
/// The longest profile name.
pub const MAX_NAME: usize = 40;

/// What the user answered to [`PROMPT`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SwitchAnswer {
    /// Save the changes as "My keys", then switch.
    SaveAndSwitch,
    /// Switch and lose the changes.
    Switch,
    /// Stay where we are.
    Cancel,
}

/// A profile the user saved.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UserProfile {
    /// The name shown in the drop-down.
    pub name: String,
    /// Its keys and mouse settings.
    pub bindings: Bindings,
}

/// The personal profile settings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Profiles {
    /// True once the first-start question has been answered. Settings saved by 0.9.0 have
    /// no such flag, so they are asked once.
    pub asked: bool,
    /// The profile the current bindings started from. A name that is neither built in nor
    /// saved is a copy that has not been saved yet.
    pub active: String,
    /// The user's own profiles, in the order they were saved.
    pub user: Vec<UserProfile>,
}

impl Default for Profiles {
    fn default() -> Self {
        Self {
            asked: false,
            active: SIMPLESIM.to_owned(),
            user: Vec::new(),
        }
    }
}

/// True for the four built-in names.
pub fn is_built_in(name: &str) -> bool {
    BUILT_IN.contains(&name)
}

/// The bindings of a built-in profile.
pub fn built_in(name: &str) -> Option<Bindings> {
    match name {
        SIMPLESIM => Some(Bindings::simplesim()),
        SOLIDWORKS => Some(solidworks()),
        FUSION => Some(fusion()),
        ANSYS => Some(ansys()),
        _ => None,
    }
}

type Slots = [Option<Combo>; 2];

fn mouse(button: MouseButton, mods: super::Mods) -> Option<Combo> {
    Some(Combo::Mouse(MouseCombo { button, mods }))
}

fn key(k: KeyCombo) -> Slots {
    [Some(Combo::Key(k)), None]
}

/// The SimpleSim defaults with `changes` put on top. Another action that held one of the
/// new combinations loses it (our own commands keep their keys unless they would clash).
fn with_changes(changes: &[(ActionId, Slots)]) -> Bindings {
    let mut b = Bindings::simplesim();
    for (action, slots) in changes {
        b.set_slots(*action, *slots);
    }
    for action in ActionId::ordered() {
        if changes.iter().any(|(a, _)| a == action) {
            continue;
        }
        let mut slots = b.slots(*action);
        for slot in slots.iter_mut() {
            let clash = slot.is_some_and(|c| {
                changes
                    .iter()
                    .any(|(_, taken)| taken.iter().flatten().any(|t| *t == c))
            });
            if clash {
                *slot = None;
            }
        }
        b.set_slots(*action, slots);
    }
    b
}

/// SolidWorks: middle-drag rotates, Ctrl+middle pans, Shift+middle zooms, no right-drag
/// rotate and no Shift+S. Its views (Ctrl+1 to Ctrl+7), F, Space, S and Ctrl+Z/Y match ours.
fn solidworks() -> Bindings {
    use super::Mods;
    with_changes(&[
        (
            ActionId::Rotate,
            [mouse(MouseButton::Middle, Mods::None), None],
        ),
        (
            ActionId::Pan,
            [mouse(MouseButton::Middle, Mods::Ctrl), None],
        ),
        (
            ActionId::ZoomDrag,
            [mouse(MouseButton::Middle, Mods::Shift), None],
        ),
        (ActionId::ShortcutBox, key(KeyCombo::plain(Key::S))),
    ])
}

/// Fusion: Shift+middle-drag orbits, middle-drag pans, Ctrl+Shift+middle-drag zooms, I
/// measures, C and L add a fixed support and a force (its Simulation workspace).
fn fusion() -> Bindings {
    use super::Mods;
    with_changes(&[
        (
            ActionId::Rotate,
            [mouse(MouseButton::Middle, Mods::Shift), None],
        ),
        (
            ActionId::Pan,
            [mouse(MouseButton::Middle, Mods::None), None],
        ),
        (
            ActionId::ZoomDrag,
            [mouse(MouseButton::Middle, Mods::CtrlShift), None],
        ),
        (
            ActionId::Tool(Action::Measure),
            key(KeyCombo::plain(Key::I)),
        ),
        (
            ActionId::Tool(Action::AddFixed),
            key(KeyCombo::plain(Key::C)),
        ),
        (
            ActionId::Tool(Action::AddForce),
            key(KeyCombo::plain(Key::L)),
        ),
    ])
}

/// Ansys Mechanical: middle-drag rotates, Ctrl+middle pans, Shift+middle zooms, F7 fits,
/// F5 solves, H is the isometric view and the number keys are the standard views
/// (1 front, 2 bottom, 3 right, 7 left, 8 top, 9 back).
fn ansys() -> Bindings {
    use super::Mods;
    let view = |v: StandardView, k: Key| (ActionId::View(v), key(KeyCombo::plain(k)));
    with_changes(&[
        (
            ActionId::Rotate,
            [mouse(MouseButton::Middle, Mods::None), None],
        ),
        (
            ActionId::Pan,
            [mouse(MouseButton::Middle, Mods::Ctrl), None],
        ),
        (
            ActionId::ZoomDrag,
            [mouse(MouseButton::Middle, Mods::Shift), None],
        ),
        (ActionId::Fit, key(KeyCombo::plain(Key::F7))),
        view(StandardView::Front, Key::Num1),
        view(StandardView::Bottom, Key::Num2),
        view(StandardView::Right, Key::Num3),
        view(StandardView::Left, Key::Num7),
        view(StandardView::Top, Key::Num8),
        view(StandardView::Back, Key::Num9),
        (
            ActionId::View(StandardView::Isometric),
            [
                Some(Combo::Key(KeyCombo::plain(Key::H))),
                Some(Combo::Key(KeyCombo::plain(Key::Num0))),
            ],
        ),
    ])
}

impl Profiles {
    /// Every profile name, built-in first, then the user's own.
    pub fn names(&self) -> Vec<String> {
        BUILT_IN
            .iter()
            .map(|n| (*n).to_owned())
            .chain(self.user.iter().map(|p| p.name.clone()))
            .collect()
    }

    /// True when `name` is one of the user's own saved profiles.
    pub fn is_user(&self, name: &str) -> bool {
        self.user.iter().any(|p| p.name == name)
    }

    /// The saved bindings of `name` (built in or the user's own).
    pub fn saved(&self, name: &str) -> Option<Bindings> {
        built_in(name).or_else(|| {
            self.user
                .iter()
                .find(|p| p.name == name)
                .map(|p| p.bindings.clone())
        })
    }

    /// True when the current bindings differ from the saved active profile, or the active
    /// profile is a copy that has not been saved.
    pub fn is_modified(&self, current: &Bindings) -> bool {
        self.saved(&self.active).is_none_or(|b| b != *current)
    }

    /// A name that is free: `base`, else `base 2`, `base 3`…
    pub fn unique_name(&self, base: &str) -> String {
        let taken = |n: &str| is_built_in(n) || self.is_user(n);
        if !taken(base) {
            return base.to_owned();
        }
        (2..)
            .map(|i| format!("{base} {i}"))
            .find(|n| !taken(n))
            .unwrap_or_else(|| base.to_owned())
    }

    /// Call after the bindings may have been edited. Editing a built-in profile makes a
    /// copy: the name becomes "SolidWorks-like (my copy)" (not saved yet).
    pub fn note_edit(&mut self, current: &Bindings) {
        if is_built_in(&self.active) && self.is_modified(current) {
            self.active = self.unique_name(&format!("{} (my copy)", self.active));
        }
    }

    /// Why `name` cannot be used as a profile name (for `except`, the profile being renamed).
    fn check_name(&self, name: &str, except: Option<&str>) -> Result<String, String> {
        let name = name.trim();
        if name.is_empty() {
            return Err("Give the profile a name.".to_owned());
        }
        if name.chars().count() > MAX_NAME {
            return Err(format!("The name can be at most {MAX_NAME} letters."));
        }
        if is_built_in(name) {
            return Err(format!(
                "'{name}' is a built-in profile. Pick another name."
            ));
        }
        if Some(name) != except && self.is_user(name) {
            return Err(format!("There is already a profile called '{name}'."));
        }
        Ok(name.to_owned())
    }

    /// Saves the current bindings as the user's profile `name` (a new one, or the one of
    /// that name replaced) and makes it the active one.
    pub fn save_as(&mut self, name: &str, current: &Bindings) -> Result<(), String> {
        let name = self.check_name(name, Some(name.trim()))?;
        match self.user.iter_mut().find(|p| p.name == name) {
            Some(p) => p.bindings = current.clone(),
            None => self.user.push(UserProfile {
                name: name.clone(),
                bindings: current.clone(),
            }),
        }
        self.active = name;
        Ok(())
    }

    /// Saves the current bindings under the active name (a copy not saved yet becomes a
    /// profile). A built-in profile cannot be saved over.
    pub fn save(&mut self, current: &Bindings) -> Result<(), String> {
        let name = self.active.clone();
        self.save_as(&name, current)
    }

    /// Renames one of the user's own profiles.
    pub fn rename(&mut self, old: &str, new: &str) -> Result<(), String> {
        if !self.is_user(old) {
            return Err("Only your own profiles can be renamed.".to_owned());
        }
        let new = self.check_name(new, Some(old))?;
        if let Some(p) = self.user.iter_mut().find(|p| p.name == old) {
            p.name = new.clone();
        }
        if self.active == old {
            self.active = new;
        }
        Ok(())
    }

    /// Deletes one of the user's own profiles. The bindings in use stay as they are (the
    /// active profile then counts as an unsaved copy).
    pub fn delete(&mut self, name: &str) -> Result<(), String> {
        if !self.is_user(name) {
            return Err("Only your own profiles can be deleted.".to_owned());
        }
        self.user.retain(|p| p.name != name);
        Ok(())
    }

    /// Switches to the saved profile `name`: the bindings are replaced (changes are lost).
    pub fn switch_to(&mut self, name: &str, current: &mut Bindings) -> Result<(), String> {
        let Some(bindings) = self.saved(name) else {
            return Err(format!("There is no profile called '{name}'."));
        };
        *current = bindings;
        self.active = name.to_owned();
        Ok(())
    }

    /// Switches to `name`, asking first when there are own changes: `answer` is what the
    /// user said to [`PROMPT`]. Without changes the answer is not needed and the switch
    /// just happens. Returns true when the switch happened.
    pub fn switch_with_answer(
        &mut self,
        name: &str,
        current: &mut Bindings,
        answer: SwitchAnswer,
    ) -> Result<bool, String> {
        match answer {
            SwitchAnswer::Cancel => return Ok(false),
            SwitchAnswer::SaveAndSwitch => {
                let keep = self.unique_name(MY_KEYS);
                self.save_as(&keep, current)?;
            }
            SwitchAnswer::Switch => {}
        }
        self.switch_to(name, current)?;
        Ok(true)
    }

    /// Answers the first-start question: uses the chosen built-in profile and remembers
    /// that the question was asked.
    pub fn answer_first_start(&mut self, name: &str, current: &mut Bindings) {
        let _ = self.switch_to(name, current);
        self.asked = true;
    }
}

#[cfg(test)]
mod tests;

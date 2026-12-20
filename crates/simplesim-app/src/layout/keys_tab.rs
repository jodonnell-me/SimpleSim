//! Settings > "Keys and mouse" (issue #279, `docs/UI.md` "0.9.1", part 9): search box,
//! every action in the fixed most-used order (mouse first, then keyboard) with its main and
//! second key, Reset per row, the mouse extras, "Reset all to SimpleSim defaults" and
//! "Print key list". The binding rules (conflicts, fixed keys) live in `crate::keys`.

use egui::{RichText, Ui};

use crate::glyphs::glyphs;
use crate::keys::capture::{self, KeysTabState};
use crate::keys::profiles::{self, Profiles, SwitchAnswer};
use crate::keys::{
    ActionId, ActionKind, Bindings, Combo, FIXED_CONTROLS, Mods, MouseButton, MouseCombo,
    SPEED_RANGE, Slot, print,
};
use crate::settings::UiSettings;

/// Text of the reset-everything button.
pub const RESET_ALL: &str = "Reset all to SimpleSim defaults";
/// Text of the print button.
pub const PRINT: &str = "Print key list";
/// What a waiting key button says.
pub const PRESS_A_KEY: &str = "Press a key...";

/// Draws the tab: the profile row, then the bindings of `settings.bindings`.
pub fn show(ui: &mut Ui, settings: &mut UiSettings) {
    let ctx = ui.ctx().clone();
    let mut state = capture::state(&ctx);
    let UiSettings {
        bindings, profiles, ..
    } = settings;
    profile_row(ui, profiles, bindings, &mut state);
    // "Reset" on a row goes back to the active profile (SimpleSim defaults for a copy that
    // is not saved).
    let reference = profiles.saved(&profiles.active).unwrap_or_default();
    ui.horizontal(|ui| {
        ui.label("Search");
        ui.text_edit_singleline(&mut state.search);
        if ui.button(PRINT).clicked() {
            state.message = print::print(bindings).err();
        }
        if ui.button(RESET_ALL).clicked() {
            bindings.reset_all();
            profiles.active = profiles::SIMPLESIM.to_owned();
            state.capturing = None;
            state.message = None;
        }
    });
    if let Some(message) = &state.message {
        ui.colored_label(ui.visuals().warn_fg_color, glyphs(message));
    }
    ui.separator();
    egui::ScrollArea::vertical()
        .max_height(ui.available_height())
        .auto_shrink([false, false])
        .show(ui, |ui| list(ui, bindings, &reference, &mut state));
    // Editing a built-in profile makes a copy of it.
    profiles.note_edit(bindings);
    capture::set_state(&ctx, state);
}

/// The profile drop-down with Save, Save as, Rename, Delete and the switch question.
fn profile_row(
    ui: &mut Ui,
    profiles: &mut Profiles,
    bindings: &mut Bindings,
    state: &mut KeysTabState,
) {
    let modified = profiles.is_modified(bindings);
    let active = profiles.active.clone();
    let shown = if modified && !profiles::is_built_in(&active) {
        format!("{active} (changed)")
    } else {
        active.clone()
    };
    ui.horizontal(|ui| {
        ui.label("Profile");
        egui::ComboBox::from_id_salt("keys_profile")
            .selected_text(glyphs(&shown))
            .width(220.0)
            .show_ui(ui, |ui| {
                for name in profiles.names() {
                    if ui.selectable_label(name == active, glyphs(&name)).clicked()
                        && name != active
                    {
                        state.capturing = None;
                        state.message = None;
                        if modified {
                            state.pending_switch = Some(name);
                        } else {
                            state.message = profiles.switch_to(&name, bindings).err();
                        }
                    }
                }
            });
        let own = profiles.is_user(&active);
        let can_save = modified && !profiles::is_built_in(&active);
        if ui
            .add_enabled(can_save, egui::Button::new("Save"))
            .on_hover_text("Keep these keys under this profile name")
            .clicked()
        {
            state.message = profiles.save(bindings).err();
        }
        if ui
            .add_enabled(own, egui::Button::new("Rename"))
            .on_hover_text("Only your own profiles can be renamed")
            .clicked()
        {
            state.renaming = Some(active.clone());
        }
        if ui
            .add_enabled(own, egui::Button::new("Delete"))
            .on_hover_text("Only your own profiles can be deleted")
            .clicked()
        {
            state.message = profiles.delete(&active).err();
            if state.message.is_none() && active == profiles.active {
                state.message = profiles.switch_to(profiles::SIMPLESIM, bindings).err();
            }
        }
    });
    if let Some(name) = state.pending_switch.clone() {
        ui.horizontal(|ui| {
            ui.colored_label(ui.visuals().warn_fg_color, profiles::PROMPT);
        });
        ui.horizontal(|ui| {
            for (text, answer) in [
                ("Save and switch", SwitchAnswer::SaveAndSwitch),
                ("Switch", SwitchAnswer::Switch),
                ("Cancel", SwitchAnswer::Cancel),
            ] {
                if ui.button(text).clicked() {
                    state.message = profiles.switch_with_answer(&name, bindings, answer).err();
                    state.pending_switch = None;
                }
            }
        });
    }
    if let Some(new_name) = state.renaming.clone() {
        let mut text = new_name;
        let mut done = false;
        ui.horizontal(|ui| {
            ui.label("New name");
            ui.text_edit_singleline(&mut text);
            if ui.button("OK").clicked() {
                state.message = profiles.rename(&active, &text).err();
                done = state.message.is_none();
            }
            if ui.button("Cancel").clicked() {
                done = true;
            }
        });
        state.renaming = (!done).then_some(text);
    }
    ui.horizontal(|ui| {
        ui.label("Save these keys as");
        ui.text_edit_singleline(&mut state.save_name);
        if ui
            .add_enabled(
                !state.save_name.trim().is_empty(),
                egui::Button::new("Save as"),
            )
            .clicked()
        {
            state.message = profiles.save_as(&state.save_name, bindings).err();
            if state.message.is_none() {
                state.save_name.clear();
            }
        }
    });
}

fn list(ui: &mut Ui, bindings: &mut Bindings, reference: &Bindings, state: &mut KeysTabState) {
    let query = state.search.clone();
    let (mouse, keys): (Vec<ActionId>, Vec<ActionId>) = capture::rows(bindings, &query)
        .into_iter()
        .partition(|a| a.kind() != ActionKind::Key);
    let searching = !query.trim().is_empty();
    if !mouse.is_empty() {
        ui.label(RichText::new("Mouse").strong());
        action_grid(ui, "keys_grid_mouse", bindings, reference, state, &mouse);
    }
    if !searching {
        ui.add_space(4.0);
        extras(ui, bindings);
        ui.add_space(8.0);
    }
    if !keys.is_empty() {
        ui.label(RichText::new("Keyboard").strong());
        action_grid(ui, "keys_grid_keys", bindings, reference, state, &keys);
    }
    if searching && mouse.is_empty() && keys.is_empty() {
        ui.label("No command or key matches that.");
    }
    if !searching {
        ui.add_space(8.0);
        ui.label(RichText::new("Fixed (cannot be changed)").strong());
        egui::Grid::new("keys_fixed").num_columns(2).show(ui, |ui| {
            for (control, what) in FIXED_CONTROLS {
                ui.add_enabled(false, egui::Label::new(*control));
                ui.add_enabled(false, egui::Label::new(*what));
                ui.end_row();
            }
        });
    }
}

fn action_grid(
    ui: &mut Ui,
    id: &str,
    bindings: &mut Bindings,
    reference: &Bindings,
    state: &mut KeysTabState,
    actions: &[ActionId],
) {
    egui::Grid::new(id)
        .num_columns(4)
        .striped(true)
        .spacing([12.0, 4.0])
        .show(ui, |ui| {
            for &action in actions {
                row(ui, bindings, reference, state, action);
                ui.end_row();
            }
        });
}

fn row(
    ui: &mut Ui,
    bindings: &mut Bindings,
    reference: &Bindings,
    state: &mut KeysTabState,
    action: ActionId,
) {
    ui.horizontal(|ui| {
        ui.label(glyphs(&action.label()));
        if action.is_advanced() {
            ui.label(RichText::new("Advanced").weak().size(10.0));
        }
    });
    for slot in [Slot::Main, Slot::Second] {
        if action.kind() == ActionKind::Key {
            key_cell(ui, bindings, state, action, slot);
        } else {
            mouse_cell(ui, bindings, state, action, slot);
        }
    }
    let default = bindings.slots(action) == reference.slots(action);
    if ui
        .add_enabled(!default, egui::Button::new("Reset"))
        .clicked()
    {
        state.capturing = None;
        state.message = bindings.reset_to(action, reference).err();
    }
}

fn key_cell(
    ui: &mut Ui,
    bindings: &mut Bindings,
    state: &mut KeysTabState,
    action: ActionId,
    slot: Slot,
) {
    let waiting = state.capturing == Some((action, slot));
    let current = bindings.get(action, slot);
    ui.horizontal(|ui| {
        let text = if waiting {
            PRESS_A_KEY.to_owned()
        } else {
            current.map_or_else(|| "(none)".to_owned(), |c| c.label(action.kind()))
        };
        let button = egui::Button::new(text).min_size(egui::vec2(96.0, 0.0));
        if ui
            .add(button)
            .on_hover_text("Click, then press the key. Esc cancels.")
            .clicked()
        {
            state.capturing = (!waiting).then_some((action, slot));
            state.message = None;
        }
        if current.is_some()
            && ui
                .small_button(egui_phosphor::regular::X)
                .on_hover_text("Remove this key")
                .clicked()
        {
            bindings.clear(action, slot);
            state.capturing = None;
            state.message = None;
        }
    });
}

/// The mouse choices of one slot: none, or a button with optional Ctrl/Shift.
fn mouse_choices() -> Vec<Option<MouseCombo>> {
    let mut out = vec![None];
    for mods in [Mods::None, Mods::Ctrl, Mods::Shift, Mods::CtrlShift] {
        for button in MouseButton::ALL {
            out.push(Some(MouseCombo { button, mods }));
        }
    }
    out
}

fn mouse_cell(
    ui: &mut Ui,
    bindings: &mut Bindings,
    state: &mut KeysTabState,
    action: ActionId,
    slot: Slot,
) {
    let kind = action.kind();
    let current = match bindings.get(action, slot) {
        Some(Combo::Mouse(m)) => Some(m),
        _ => None,
    };
    let text = current.map_or_else(|| "(none)".to_owned(), |m| m.label(kind));
    egui::ComboBox::from_id_salt((action.name(), slot.index_for_id()))
        .selected_text(text)
        .width(130.0)
        .show_ui(ui, |ui| {
            for choice in mouse_choices() {
                let label = choice.map_or_else(|| "(none)".to_owned(), |m| m.label(kind));
                if ui.selectable_label(choice == current, label).clicked() && choice != current {
                    state.capturing = None;
                    state.message = match choice {
                        Some(m) => bindings.assign(action, slot, Combo::Mouse(m)).err(),
                        None => {
                            bindings.clear(action, slot);
                            None
                        }
                    };
                }
            }
        });
}

fn extras(ui: &mut Ui, bindings: &mut Bindings) {
    let mut x = bindings.extras();
    let before = x;
    ui.checkbox(&mut x.reverse_wheel, "Reverse wheel zoom");
    ui.checkbox(
        &mut x.zoom_at_cursor,
        "Zoom at cursor (off zooms to the middle of the view)",
    );
    for (name, value) in [
        ("Rotate speed", &mut x.rotate_speed),
        ("Pan speed", &mut x.pan_speed),
        ("Zoom speed", &mut x.zoom_speed),
    ] {
        ui.horizontal(|ui| {
            ui.label(name);
            ui.add(
                egui::Slider::new(value, SPEED_RANGE.0..=SPEED_RANGE.1)
                    .logarithmic(true)
                    .suffix("\u{d7}"),
            );
            if ui
                .add_enabled(
                    (*value - 1.0).abs() > f32::EPSILON,
                    egui::Button::new("Reset"),
                )
                .clicked()
            {
                *value = 1.0;
            }
        });
    }
    if x != before {
        bindings.set_extras(x);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_mouse_action_offers_all_twelve_combinations_and_none() {
        assert_eq!(mouse_choices().len(), 13);
    }
}

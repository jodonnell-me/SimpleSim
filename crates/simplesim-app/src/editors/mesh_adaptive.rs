//! The adaptive meshing part of the Mesh editor (docs/UI.md, "0.9.3 — owner decisions
//! 2026-12-21", part 1): the tick box "Improve the mesh automatically" in both modes, and
//! the target error, the passes and the size limit in Advanced mode. The values typed stay
//! while the box is unticked and ticked again. OK sets them with the rest of the mesh
//! settings, in one undo step.

use egui::{RichText, TextEdit, Ui};
use simplesim_core::{AdaptiveSettings, ElementOrder};

use crate::settings::UiMode;
use crate::ui_help::{meta, more::ids};

/// The tick box.
pub const TICK: &str = "Improve the mesh automatically";
/// Shown under the tick box when ticking it changed the element type.
pub const NOW_HIGH_QUALITY: &str = "The elements changed to high quality. Draft elements often \
                                    give a stress that is too low.";

/// The entries of this part of the editor.
#[derive(Debug, Clone, PartialEq)]
pub struct AdaptiveDraft {
    /// The box is ticked.
    pub on: bool,
    /// Target error (%), as typed.
    pub target: String,
    /// Most passes, as typed.
    pub passes: String,
    /// Most nodes, as typed (spaces are allowed: "300 000").
    pub nodes: String,
    /// The element type before ticking changed it.
    element_before: Option<ElementOrder>,
}

impl AdaptiveDraft {
    /// The entries for the stored setting; the default values while it is off.
    pub fn new(stored: Option<AdaptiveSettings>) -> Self {
        let v = stored.unwrap_or_default();
        Self {
            on: stored.is_some(),
            target: v.target_percent.to_string(),
            passes: v.max_passes.to_string(),
            nodes: v.max_nodes.to_string(),
            element_before: None,
        }
    }

    /// Ticks or unticks. Ticking changes `element` to high quality; unticking puts back
    /// the type that ticking changed, unless it was changed again by hand.
    pub fn set_on(&mut self, on: bool, element: &mut ElementOrder) {
        if on == self.on {
            return;
        }
        self.on = on;
        if on {
            if *element != ElementOrder::Quadratic {
                self.element_before = Some(*element);
                *element = ElementOrder::Quadratic;
            }
        } else if let Some(before) = self.element_before.take()
            && *element == ElementOrder::Quadratic
        {
            *element = before;
        }
    }

    /// The setting OK would store: `None` when off, or the reason an entry is wrong.
    pub fn settings(&self) -> Result<Option<AdaptiveSettings>, String> {
        if !self.on {
            return Ok(None);
        }
        let target_percent = super::value_of(&self.target)
            .ok_or_else(|| "Type the target error as a number (%).".to_owned())?;
        let max_passes = self
            .passes
            .trim()
            .parse()
            .map_err(|_| "Type the passes as a whole number.".to_owned())?;
        let max_nodes = self
            .nodes
            .split_whitespace()
            .collect::<String>()
            .parse()
            .map_err(|_| "Type the largest number of nodes as a whole number.".to_owned())?;
        Ok(Some(AdaptiveSettings {
            target_percent,
            max_passes,
            max_nodes,
        }))
    }

    /// Draws the tick box and, in Advanced mode, the three limits.
    pub fn draw(&mut self, ui: &mut Ui, mode: UiMode, element: &mut ElementOrder) {
        let mut on = self.on;
        let response = ui.checkbox(&mut on, TICK);
        if meta(ui, response, ids::EDITOR_MESH_ADAPTIVE).changed() {
            self.set_on(on, element);
        }
        if !self.on {
            return;
        }
        if self.element_before.is_some() && *element == ElementOrder::Quadratic {
            ui.label(RichText::new(NOW_HIGH_QUALITY).weak());
        }
        ui.label(RichText::new("The study is then not re-run by itself.").weak());
        if mode != UiMode::Advanced {
            return;
        }
        egui::Grid::new("adaptive_limits")
            .num_columns(2)
            .show(ui, |ui| {
                for (label, text, id) in [
                    (
                        "Target error (%)",
                        &mut self.target,
                        ids::EDITOR_MESH_TARGET,
                    ),
                    ("Most passes", &mut self.passes, ids::EDITOR_MESH_PASSES),
                    ("Most nodes", &mut self.nodes, ids::EDITOR_MESH_NODES),
                ] {
                    ui.label(label);
                    let field = ui.add(TextEdit::singleline(text).desired_width(90.0));
                    meta(ui, field, id);
                    ui.end_row();
                }
            });
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn ticking_changes_to_high_quality_and_keeps_the_typed_values() {
        let mut element = ElementOrder::Linear;
        let mut draft = AdaptiveDraft::new(None);
        assert_eq!(draft.settings().unwrap(), None);
        draft.set_on(true, &mut element);
        assert_eq!(element, ElementOrder::Quadratic);
        assert_eq!(draft.settings().unwrap(), Some(AdaptiveSettings::default()));
        draft.target = "3".into();
        draft.passes = "4".into();
        draft.nodes = "150 000".into();
        draft.set_on(false, &mut element);
        assert_eq!(element, ElementOrder::Linear);
        assert_eq!(draft.settings().unwrap(), None);
        draft.set_on(true, &mut element);
        let v = draft.settings().unwrap().unwrap();
        assert_eq!(
            (v.target_percent, v.max_passes, v.max_nodes),
            (3.0, 4, 150_000)
        );
        // Changed back to draft by hand: unticking leaves it.
        element = ElementOrder::Linear;
        draft.set_on(false, &mut element);
        assert_eq!(element, ElementOrder::Linear);
        draft.set_on(true, &mut element);
        draft.passes = "two".into();
        assert!(draft.settings().unwrap_err().contains("passes"));
    }
}

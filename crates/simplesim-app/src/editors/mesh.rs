//! The Mesh editor: Draft (Tet4, fast) or High quality (Tet10). OK sets the element order
//! of the study's mesh settings with `SetMeshSettings`; other mesh settings are kept.

use egui::{RichText, Ui};
use simplesim_core::{Command, ElementOrder, MeshSettings, Project, Study};

use super::{Click, Verdict, header};

/// The state of the Mesh editor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MeshEditor {
    /// The element order chosen.
    pub element: ElementOrder,
}

impl MeshEditor {
    /// The editor showing the study's current element order.
    pub fn new(project: &Project, study: &Study) -> Self {
        let element = project
            .mesh_cell(study.mesh_cell)
            .map(|c| c.settings.element)
            .unwrap_or_default();
        Self { element }
    }

    /// The command OK applies. `Ok(None)` when the choice is the one already set.
    pub fn command(&self, project: &Project, study: &Study) -> Verdict {
        let current = project
            .mesh_cell(study.mesh_cell)
            .map(|c| c.settings.clone())
            .unwrap_or_default();
        if current.element == self.element {
            return Ok(None);
        }
        let settings = MeshSettings {
            element: self.element,
            ..current
        };
        Ok(Some(Command::SetMeshSettings {
            study: study.id,
            settings,
        }))
    }
}

/// Draws the editor: OK / Cancel and the two choices.
pub fn draw(editor: &mut MeshEditor, ui: &mut Ui, verdict: &Verdict) -> Click {
    let click = header(ui, "Mesh", verdict);
    ui.add_space(4.0);
    ui.radio_value(&mut editor.element, ElementOrder::Linear, "Draft (fast)")
        .on_hover_text("Tet4 elements: quick to make and solve, approximate results");
    ui.radio_value(&mut editor.element, ElementOrder::Quadratic, "High quality")
        .on_hover_text("Tet10 elements: slower, more accurate results");
    ui.add_space(4.0);
    ui.label(
        RichText::new("Draft results are approximate. Run again at high quality to check them.")
            .weak(),
    );
    click
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::document::Document;

    #[test]
    fn ok_sets_the_element_order_and_keeps_the_other_settings() {
        let mut doc = Document::new();
        let study = doc.active_study().unwrap().clone();
        let mut editor = MeshEditor::new(doc.project(), &study);
        assert_eq!(editor.element, ElementOrder::Linear);
        assert_eq!(editor.command(doc.project(), &study), Ok(None));

        editor.element = ElementOrder::Quadratic;
        let command = editor.command(doc.project(), &study).unwrap().unwrap();
        doc.apply(command).unwrap();
        let cell = doc.project().mesh_cell(study.mesh_cell).unwrap();
        assert_eq!(cell.settings.element, ElementOrder::Quadratic);
        assert_eq!(cell.settings.controls, Vec::new());
    }

    #[test]
    fn the_editor_opens_on_the_current_choice() {
        let mut doc = Document::new();
        let study = doc.active_study().unwrap().clone();
        let settings = MeshSettings {
            element: ElementOrder::Quadratic,
            ..MeshSettings::default()
        };
        doc.apply(Command::SetMeshSettings {
            study: study.id,
            settings,
        })
        .unwrap();
        let study = doc.active_study().unwrap().clone();
        assert_eq!(
            MeshEditor::new(doc.project(), &study).element,
            ElementOrder::Quadratic
        );
    }

    #[test]
    fn the_change_undoes_in_one_step() {
        let mut doc = Document::new();
        let study = doc.active_study().unwrap().clone();
        let before = doc.project().clone();
        let editor = MeshEditor {
            element: ElementOrder::Quadratic,
        };
        doc.apply(editor.command(doc.project(), &study).unwrap().unwrap())
            .unwrap();
        doc.undo().unwrap();
        assert_eq!(doc.project(), &before);
    }
}

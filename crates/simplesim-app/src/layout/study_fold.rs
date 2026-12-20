//! Folding the study manager to a thin summary bar (key M by default). The fold state is
//! `SimpleSimApp::study_manager_folded`; it is not saved. This file holds the summary text,
//! the ▾ button on the heading and the folded bar.

use egui::{RichText, Sense, Ui};
use egui_phosphor::regular as icon;
use simplesim_core::StudyId;

use crate::app::SimpleSimApp;
use crate::keys::ActionId;
use crate::layout::study_drag::{ColumnModel, Mark, columns};
use crate::layout::study_manager::mark_look;

/// Height of the folded bar (points), with its margins.
pub const BAR_HEIGHT: f32 = 26.0;

/// What the folded bar says.
#[derive(Debug, Clone, PartialEq)]
pub struct Summary {
    /// How many studies there are.
    pub count: usize,
    /// The active study: its number (from 1), name and the mark of its results.
    pub active: Option<(usize, String, Mark)>,
    /// True when any study's results are out of date (shown as an amber mark).
    pub needs_rerun: bool,
}

impl Summary {
    /// Reads the summary from the study columns.
    pub fn of(cols: &[ColumnModel], active: Option<StudyId>) -> Self {
        let results_mark = |c: &ColumnModel| c.cells.last().map_or(Mark::NotRun, |cell| cell.mark);
        Self {
            count: cols.len(),
            active: cols
                .iter()
                .enumerate()
                .find(|(_, c)| Some(c.id) == active)
                .map(|(i, c)| (i + 1, c.name.clone(), results_mark(c))),
            needs_rerun: cols.iter().any(|c| results_mark(c) == Mark::ReRun),
        }
    }

    /// The text before the status icon: "Studies (3) · Active: 2 Bracket heavy load".
    pub fn text(&self) -> String {
        match &self.active {
            Some((n, name, _)) => format!("Studies ({}) \u{b7} Active: {n} {name}", self.count),
            None => format!("Studies ({})", self.count),
        }
    }
}

/// The hover text of the fold button and the bar, with the current key.
fn hover(app: &SimpleSimApp, what: &str) -> String {
    match app.settings.bindings.label_for(ActionId::FoldStudyManager) {
        Some(key) => format!("{what} ({key})"),
        None => what.to_owned(),
    }
}

/// The ▾ button at the left of the heading: folds the manager.
pub fn fold_button(app: &mut SimpleSimApp, ui: &mut Ui) {
    let button = egui::Button::new(RichText::new(icon::CARET_DOWN).size(12.0)).frame(false);
    let r = ui
        .add(button)
        .on_hover_text(hover(app, "Fold the study manager to a thin bar"));
    if r.clicked() {
        app.toggle_study_manager();
    }
}

/// The folded bar. Click it to unfold.
pub fn folded_bar(app: &mut SimpleSimApp, ui: &mut Ui) {
    let cols = columns(app);
    let active = app.doc.active_study().map(|s| s.id);
    let summary = Summary::of(&cols, active);
    let dark = app.settings.dark;
    let tip = hover(app, "Unfold the study manager");
    let response = ui
        .horizontal_centered(|ui| {
            ui.label(RichText::new(icon::CARET_UP).size(12.0));
            ui.label(RichText::new(crate::glyphs::glyphs(&summary.text())).strong());
            if let Some((_, _, mark)) = &summary.active {
                let (picture, colour) = mark_look(*mark, dark);
                ui.label(RichText::new(picture).color(colour));
            }
            if summary.needs_rerun {
                let (_, amber) = mark_look(Mark::ReRun, dark);
                ui.label(RichText::new(icon::ARROWS_CLOCKWISE).color(amber))
                    .on_hover_text("A study needs a re-run.");
            }
            // The rest of the bar is part of the click target.
            ui.allocate_response(ui.available_size(), Sense::click())
        })
        .inner;
    let bar = ui.min_rect();
    let hit = ui.interact(bar, egui::Id::NULL.with("study_fold_bar"), Sense::click());
    if (response.clicked() || hit.clicked()) && ui.rect_contains_pointer(bar) {
        app.toggle_study_manager();
    }
    hit.on_hover_text(tip);
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::layout::study_drag::CellModel;

    fn col(id: u64, name: &str, mark: Mark) -> ColumnModel {
        ColumnModel {
            id: StudyId(id),
            name: name.into(),
            tag: "3D",
            status: "",
            cells: vec![CellModel {
                kind: None,
                title: "Results",
                summary: String::new(),
                mark,
                shared_with: vec![],
                hover: String::new(),
                unlink_blocked: None,
            }],
        }
    }

    #[test]
    fn summary_text_for_none_one_and_three_studies() {
        let none = Summary::of(&[], None);
        assert_eq!(none.text(), "Studies (0)");
        assert!(!none.needs_rerun);
        let one = Summary::of(&[col(1, "Study 1", Mark::Ready)], Some(StudyId(1)));
        assert_eq!(one.text(), "Studies (1) \u{b7} Active: 1 Study 1");
        assert_eq!(one.active.as_ref().unwrap().2, Mark::Ready);
        let three = vec![
            col(1, "A", Mark::Ready),
            col(2, "Bracket heavy load", Mark::Ready),
            col(3, "C", Mark::Ready),
        ];
        let s = Summary::of(&three, Some(StudyId(2)));
        assert_eq!(s.text(), "Studies (3) \u{b7} Active: 2 Bracket heavy load");
        assert!(!s.needs_rerun);
    }

    #[test]
    fn a_stale_study_gives_the_amber_mark() {
        let cols = vec![
            col(1, "A", Mark::Ready),
            col(2, "B", Mark::ReRun),
            col(3, "C", Mark::NotRun),
        ];
        assert!(Summary::of(&cols, Some(StudyId(1))).needs_rerun);
        // A study never run is not stale.
        assert!(!Summary::of(&cols[2..], Some(StudyId(3))).needs_rerun);
    }

    fn frame_with(app: &mut SimpleSimApp, ctx: &egui::Context, events: Vec<egui::Event>) {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(800.0, 300.0),
            )),
            events,
            ..Default::default()
        };
        let mut output = ctx.run_ui(input, |ui| {
            crate::layout::study_manager::show(app, ui);
        });
        output.textures_delta.clear();
    }

    fn click(app: &mut SimpleSimApp, ctx: &egui::Context, at: egui::Pos2) {
        let button = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        frame_with(app, ctx, vec![egui::Event::PointerMoved(at)]);
        frame_with(app, ctx, vec![button(true)]);
        frame_with(app, ctx, vec![button(false)]);
    }

    #[test]
    fn the_button_and_the_bar_fold_and_unfold() {
        let mut app = SimpleSimApp::with_settings(crate::settings::UiSettings::default());
        let ctx = egui::Context::default();
        frame_with(&mut app, &ctx, vec![]);
        // The fold button sits at the left of the heading row.
        click(&mut app, &ctx, egui::pos2(6.0, 8.0));
        assert!(app.study_manager_folded);
        frame_with(&mut app, &ctx, vec![]);
        // A click anywhere on the bar brings the manager back.
        click(&mut app, &ctx, egui::pos2(300.0, 10.0));
        assert!(!app.study_manager_folded);
    }

    #[test]
    fn the_toggle_works_with_and_without_studies() {
        let mut app = SimpleSimApp::with_settings(crate::settings::UiSettings::default());
        let ctx = egui::Context::default();
        app.toggle_study_manager();
        assert!(app.study_manager_folded);
        frame_with(&mut app, &ctx, vec![]);
        app.toggle_study_manager();
        assert!(!app.study_manager_folded);
    }
}

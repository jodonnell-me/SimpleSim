//! "Ask AI about this" in the window (issue #194): the one function every right-click menu
//! calls, and the helpers that turn a result plot, a hot-spot row or a work tree item into
//! an [`AskSubject`]. The words and numbers come from `simplesim_core::assistant_ask`;
//! nothing here changes the project.

use std::time::Instant;

use egui::{Context, Ui};
use simplesim_core::results_sampling::mesh_size;
use simplesim_core::{AskSubject, FaceId, Spot, StudyId, Target, assistant_ask};

use super::Toast;
use crate::app::SimpleSimApp;
use crate::results::Freshness;
use crate::results::hot_spots::Row;

/// The menu entry's text.
pub const ENTRY: &str = "Ask AI about this";
/// First line of the toast after asking.
pub const TOAST_TITLE: &str = "Copied \u{2014} paste it into Claude";
/// Second line of the toast.
pub const TOAST_NOTE: &str = "Also added to Questions for the AI";

impl SimpleSimApp {
    /// Adds the subject (with its details) to "Questions for the AI", copies the ready-made
    /// question to the clipboard and shows the toast. Returns false, and does nothing,
    /// when the subject means nothing (no study, no such item). The project and the undo
    /// history are never touched.
    pub fn ask_ai(&mut self, ctx: &Context, subject: AskSubject) -> bool {
        let Some(study) = self.doc.active_study().map(|s| s.id) else {
            return false;
        };
        let asked = assistant_ask::ask(
            &mut self.agent.assistant,
            self.doc.project(),
            study,
            &subject,
        );
        let Some((_, text)) = asked else {
            return false;
        };
        ctx.copy_text(text);
        self.agent.toast = Some(Toast {
            text: format!("{TOAST_TITLE}\n{TOAST_NOTE}"),
            since: Instant::now(),
        });
        true
    }

    /// True when the subject has something to say in the open study.
    pub fn can_ask_ai(&self, subject: &AskSubject) -> bool {
        self.doc.active_study().is_some_and(|s| {
            simplesim_core::ask_details(self.doc.project(), s.id, subject).is_some()
        })
    }

    /// Draws the "Ask AI about this" entry of a right-click menu and asks when it is
    /// clicked. Draws nothing when the subject means nothing.
    pub fn ask_ai_entry(&mut self, ui: &mut Ui, subject: AskSubject) {
        if !self.can_ask_ai(&subject) {
            return;
        }
        if ui
            .button(ENTRY)
            .on_hover_text("Add this to Questions for the AI and copy a question to paste")
            .clicked()
        {
            ui.close();
            let ctx = ui.ctx().clone();
            self.ask_ai(&ctx, subject);
        }
    }

    /// The shown result plot as a subject: its name, unit and the value to watch (the
    /// lowest factor of safety, the highest value of any other plot) with its place. `None`
    /// while no current results are shown.
    pub fn results_subject(&mut self) -> Option<AskSubject> {
        // A question names the study's results; a fine model's are not asked about.
        if self.results.fine_model().is_some() {
            return None;
        }
        if self.results.freshness() != Freshness::Current || self.results.results().is_none() {
            return None;
        }
        let plot = self.results.plots().current();
        self.results.refresh_hot_spots();
        let size = self.results.results().map(|r| mesh_size(&r.mesh))?;
        let lowest = self.results.hot_extreme() == simplesim_core::hot_spots::Extreme::Smallest;
        let spot = self
            .results
            .hot_rows()
            .ok()
            .and_then(|rows| rows.first())
            .map(|row| spot_of(row, lowest, size));
        Some(AskSubject::Results {
            field: plot.label().to_owned(),
            unit: plot.unit().to_owned(),
            spot,
            warning: crate::convergence::shown_warning(self).map(str::to_owned),
        })
    }

    /// One row of the hot-spot list as a subject.
    pub fn hot_spot_subject(&mut self, rank: usize) -> Option<AskSubject> {
        if self.results.fine_model().is_some() || self.results.freshness() != Freshness::Current {
            return None;
        }
        let plot = self.results.plots().current();
        self.results.refresh_hot_spots();
        let size = self.results.results().map(|r| mesh_size(&r.mesh))?;
        let lowest = self.results.hot_extreme() == simplesim_core::hot_spots::Extreme::Smallest;
        let row = self
            .results
            .hot_rows()
            .ok()?
            .iter()
            .find(|r| r.rank == rank)?;
        Some(AskSubject::HotSpot {
            field: plot.label().to_owned(),
            unit: plot.unit().to_owned(),
            rank,
            spot: spot_of(row, lowest, size),
        })
    }

    /// The fixtures and loads of the open study that act on `face`, as menu choices
    /// (label, subject), for the face menu in the 3D view.
    pub fn face_ask_choices(&self, face: FaceId) -> Vec<(String, AskSubject)> {
        let Some(study) = self.doc.active_study() else {
            return Vec::new();
        };
        let project = self.doc.project();
        // With several parts the face number alone does not say which part.
        let clicked = self.view.menu_part.filter(|_| study.is_assembly());
        let on_face = |t: &Target| {
            matches!(t, Target::Faces { part, faces }
                if faces.contains(&face) && clicked.is_none_or(|p| p == *part))
        };
        let mut out = Vec::new();
        if let Some(cell) = project.fixture_cell(study.fixture_cell) {
            for f in cell.fixtures.iter().filter(|f| on_face(&f.target)) {
                out.push((format!("Fixture '{}'", f.name), AskSubject::Fixture(f.id)));
            }
        }
        if let Some(cell) = project.load_cell(study.load_cell) {
            for l in cell.loads.iter().filter(|l| on_face(&l.target)) {
                out.push((format!("Load '{}'", l.name), AskSubject::Load(l.id)));
            }
        }
        out
    }

    /// The active study's id, if there is one.
    pub fn active_study_id(&self) -> Option<StudyId> {
        self.doc.active_study().map(|s| s.id)
    }
}

/// A hot-spot row as a spot of the plot.
fn spot_of(row: &Row, lowest: bool, part_size: f64) -> Spot {
    Spot {
        value: row.spot.value,
        value_text: row.value.clone(),
        lowest,
        point: row.spot.point,
        part: row.spot.part,
        face: row.spot.face,
        edge: row.spot.edge,
        on_boundary: row.spot.distance_to_boundary <= 0.01 * part_size,
    }
}

#[cfg(test)]
#[path = "ask_tests.rs"]
mod tests;

//! What the results panel does with shells and beams (0.9.6, issue #372): the drawing it
//! keeps, which side of the sheets is shown, the title that says so and the probe.

use std::sync::Arc;

use simplesim_core::Project;
use simplesim_core::stress::FosCriterion;

use super::thin_draw::{self, Drawn, SideShown, has_sides};
use super::{Plot, Probe, ResultsPanel, ShownKey, shown_parts};
use crate::view3d::{ColorMap, ViewState};

/// The drawing on screen and what it was made for.
pub(super) struct Cache {
    revision: u64,
    plot: Plot,
    criterion: FosCriterion,
    side: SideShown,
    choice: shown_parts::Choice,
    pub(super) drawn: Arc<Drawn>,
}

impl ResultsPanel {
    /// Tells the panel which mode the window is in.
    pub fn set_advanced(&mut self, advanced: bool) {
        self.advanced = advanced;
    }

    /// The side chosen in the list.
    pub fn side(&self) -> SideShown {
        self.side
    }

    /// Chooses which side of the sheets is shown.
    pub fn set_side(&mut self, side: SideShown) {
        if side != self.side {
            self.side = side;
            self.probe = None;
        }
    }

    /// The side that is shown: Simple mode has no list, so it shows the higher of both.
    pub fn effective_side(&self) -> SideShown {
        if self.advanced {
            self.side
        } else {
            SideShown::Highest
        }
    }

    /// True when the results have sheets.
    pub fn has_sheets(&self) -> bool {
        (self.results.as_ref())
            .and_then(|r| r.thin.as_ref())
            .is_some_and(|t| !t.shells.is_empty())
    }

    /// The title of the colour bar with the words for the side of the sheets.
    pub(super) fn with_side(&self, title: String) -> String {
        if !self.has_sheets() || !has_sides(self.plots.current()) {
            return title;
        }
        let words = self.effective_side().title_words();
        let solids = (self.results.as_ref()).is_some_and(|r| !r.mesh.tets.is_empty());
        if solids {
            format!("{title}, sheets: {words}")
        } else {
            format!("{title}, {words}")
        }
    }

    /// The drawing of the shown plot for a run with shells or beams: the one on screen, or a
    /// new one when the choice changed since the last frame. `None` for solids only.
    pub fn thin_drawn(&self) -> Option<Arc<Drawn>> {
        let results = self.results.as_deref()?;
        results.thin.as_ref()?;
        let current = |c: &&Cache| {
            c.revision == self.revision
                && c.plot == self.plots.current()
                && c.criterion == self.criterion
                && c.side == self.effective_side()
                && c.choice == self.choice
                && c.plot != Plot::Component
        };
        if let Some(c) = self.thin.as_ref().filter(current) {
            return Some(Arc::clone(&c.drawn));
        }
        self.draw_thin(None, ColorMap::Viridis).map(Arc::new)
    }

    fn draw_thin(&self, project: Option<&Project>, color_map: ColorMap) -> Option<Drawn> {
        let results = self.results.as_deref()?;
        let placing = &self.placing;
        let (draws, offset) = (|n| placing.draws(n), |n| placing.offset(n));
        let shown = thin_draw::Shown {
            only: self.choice.only,
            draws: &draws,
            offset: &offset,
        };
        thin_draw::draw(
            results,
            project,
            self.plots.current(),
            self.criterion,
            color_map,
            self.component.as_ref(),
            self.effective_side(),
            &shown,
        )
    }

    /// Makes the drawing that the view shows for `key`.
    pub(super) fn build_thin(&mut self, project: &Project, key: &ShownKey, view: &mut ViewState) {
        let Some(drawn) = self.draw_thin(Some(project), key.color_map) else {
            return;
        };
        if drawn.view.element_values.is_some() {
            view.plain_faces.clone_from(&drawn.plain_faces);
        }
        self.thin = Some(Cache {
            revision: self.revision,
            plot: key.plot,
            criterion: key.criterion,
            side: key.side,
            choice: self.choice.clone(),
            drawn: Arc::new(drawn),
        });
    }

    /// The probe on the drawing of shells and beams: the value of the drawn corner.
    pub(super) fn set_thin_probe(&mut self, node: usize, point: [f64; 3], value: Option<f64>) {
        let Some(drawn) = self.thin_drawn() else {
            return;
        };
        let value = value.or_else(|| drawn.data.values.get(node).copied());
        let (Some(value), Some(&of)) = (value.filter(|v| v.is_finite()), drawn.node_of.get(node))
        else {
            return;
        };
        self.probe = Some(Probe {
            node: of,
            point,
            text: self.value_text(value),
        });
    }

    /// The node of the mesh that a node of the drawing stands for.
    pub fn mesh_node(&self, drawn: usize) -> usize {
        (self.thin.as_ref())
            .and_then(|c| c.drawn.node_of.get(drawn).copied())
            .unwrap_or(drawn)
    }
}

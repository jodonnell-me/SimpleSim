//! What the results panel does with shells and beams (0.9.6, issue #372): the drawing it
//! keeps, which side of the sheets is shown, the title that says so and the probe.

use std::cell::RefCell;
use std::sync::Arc;

use simplesim_core::coords::Frame;
use simplesim_core::report::ResultComponent;
use simplesim_core::stress::FosCriterion;

use super::picked_thin;
use super::thin_draw::{self, Drawn, Materials, SideShown, has_sides};
use super::{Plot, Probe, ResultsPanel, ShownKey, shown_parts};
use crate::view3d::{ColorMap, ViewState};

/// The drawing on screen and what it was made for.
pub(super) struct Cache {
    revision: u64,
    plot: Plot,
    criterion: FosCriterion,
    side: SideShown,
    choice: shown_parts::Choice,
    materials: Materials,
    component: Option<(ResultComponent, Frame)>,
    color_map: ColorMap,
    pub(super) drawn: Arc<Drawn>,
}

/// A colour bar's title with the words for the side of the sheets (the Results tab and
/// Compare). `sheets` and `solids` say what the results shown have.
pub(crate) fn side_title(
    title: String,
    plot: Plot,
    side: SideShown,
    sheets: bool,
    solids: bool,
) -> String {
    if !sheets || !has_sides(plot) {
        return title;
    }
    let words = side.title_words();
    if solids {
        format!("{title}, sheets: {words}")
    } else {
        format!("{title}, {words}")
    }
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
        side_title(
            title,
            self.plots.current(),
            self.effective_side(),
            self.has_sheets(),
            (self.results.as_ref()).is_some_and(|r| !r.mesh.tets.is_empty()),
        )
    }

    /// The component of the drawing, for the component plot only.
    fn drawn_component(&self) -> Option<(ResultComponent, Frame)> {
        (self.plots.current() == Plot::Component)
            .then(|| self.component.as_ref().map(|c| (c.rc, c.frame)))
            .flatten()
    }

    /// The drawing of the shown plot for a run with shells or beams: the one that was made
    /// before, or a new one when the choice changed since. `None` for solids only.
    pub fn thin_drawn(&self) -> Option<Arc<Drawn>> {
        self.drawn_into(&self.thin, &self.choice, &self.placing)
    }

    /// The same with every part, where it is.
    pub(super) fn whole_drawn(&self) -> Option<Arc<Drawn>> {
        let all = shown_parts::Choice::default();
        if self.choice == all {
            return self.thin_drawn();
        }
        self.drawn_into(&self.whole, &all, &shown_parts::Placing::default())
    }

    fn drawn_into(
        &self,
        slot: &RefCell<Option<Cache>>,
        choice: &shown_parts::Choice,
        placing: &shown_parts::Placing,
    ) -> Option<Arc<Drawn>> {
        let results = self.results.as_deref()?;
        results.thin.as_ref()?;
        let component = self.drawn_component();
        let color_map = self.color_map;
        let current = |c: &&Cache| {
            c.revision == self.revision
                && c.plot == self.plots.current()
                && c.criterion == self.criterion
                && c.side == self.effective_side()
                && c.choice == *choice
                && c.materials == self.materials
                && c.component == component
                && c.color_map == color_map
        };
        if let Some(c) = slot.borrow().as_ref().filter(current) {
            return Some(Arc::clone(&c.drawn));
        }
        let (draws, offset) = (|n| placing.draws(n), |n| placing.offset(n));
        let shown = thin_draw::Shown {
            only: choice.only,
            draws: &draws,
            offset: &offset,
        };
        let drawn = Arc::new(thin_draw::draw(
            results,
            &self.materials,
            self.plots.current(),
            self.criterion,
            color_map,
            self.component.as_ref(),
            self.effective_side(),
            &shown,
        )?);
        *slot.borrow_mut() = Some(Cache {
            revision: self.revision,
            plot: self.plots.current(),
            criterion: self.criterion,
            side: self.effective_side(),
            choice: choice.clone(),
            materials: self.materials.clone(),
            component,
            color_map,
            drawn: Arc::clone(&drawn),
        });
        Some(drawn)
    }

    /// Makes the drawing that the view shows for `key`.
    pub(super) fn build_thin(&mut self, key: &ShownKey, view: &mut ViewState) {
        self.color_map = key.color_map;
        if let Some(drawn) = self.thin_drawn()
            && drawn.view.element_values.is_some()
        {
            view.plain_faces.clone_from(&drawn.plain_faces);
        }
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
        let offset = self.placing.offset(of);
        let place =
            (drawn.view.mesh.nodes.get(node)).map(|p| std::array::from_fn(|k| p[k] - offset[k]));
        if let (Some(place), Some(results)) = (place, self.results.as_deref()) {
            self.probe_on = picked_thin::anchor(results, &drawn, node, place);
            self.probe_place = place;
        }
        self.probe = Some(Probe {
            node: of,
            point,
            text: self.value_text(value),
        });
    }

    /// The node of the mesh that a node of the drawing stands for.
    pub fn mesh_node(&self, drawn: usize) -> usize {
        (self.thin.borrow().as_ref())
            .and_then(|c| c.drawn.node_of.get(drawn).copied())
            .unwrap_or(drawn)
    }
}

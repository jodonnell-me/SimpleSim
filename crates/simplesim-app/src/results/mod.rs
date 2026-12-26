//! Result plots: which plot is shown, the plot cycle, the probe and whether the results
//! still match the project.
//!
//! The pure parts (cycle, out-of-date test) are unit-tested here; the numbers and labels
//! are in [`plots`], the colour bar in [`legend`] and the probe label in [`probe`], the max/min pins in [`maxmin`].
//! [`ResultsPanel::sync`] decides what the 3D view draws each frame.

pub mod component;
pub mod groups;
pub mod hot_spots;
pub mod legend;
pub mod maxmin;
pub mod picked;
pub mod picked_thin;
pub mod plane2d;
pub mod plot_buttons;
pub mod plots;
pub mod probe;
pub mod reactions;
pub mod refine;
pub mod shown_parts;
pub mod spin;
pub mod store;
pub mod strain;
#[cfg(test)]
mod tests2d;
#[cfg(test)]
mod tests_component_plot;
#[cfg(test)]
mod tests_components;
#[cfg(test)]
mod tests_section_pins;
#[cfg(test)]
mod tests_store;
#[cfg(test)]
mod tests_thin;
#[cfg(test)]
mod tests_thin_review;
pub mod thin_draw;
mod thin_hot;
mod thin_view;
pub(crate) use thin_view::side_title;

use std::cell::RefCell;
use std::sync::Arc;

use egui::{Rect, Ui};
use simplesim_core::run::{RunResults, study_inputs_hash};
use simplesim_core::stress::FosCriterion;
use simplesim_core::{Dimension, Project};
use simplesim_core::{FineModelId, PartId, fine_model};

use crate::app::SimpleSimApp;
use crate::layout::attention_color;
use crate::view3d::{ColorMap, ViewState};

pub use plane2d::Shape;
pub use plots::{Plot, PlotData};
pub use probe::Probe;
pub use spin::Spin;
pub use store::{ResultsStore, StoredRun};

/// Shown instead of the plots when the project changed since the run.
pub const OUT_OF_DATE: &str = "Out of date – Run to update";

/// Whether the results shown match the project.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Freshness {
    /// No run yet.
    NoResults,
    /// The results match the project.
    Current,
    /// The project changed after the run (or the study is gone).
    OutOfDate,
}

/// Compares the hash saved with a run to the project's current hash.
pub fn freshness(run_hash: &str, current_hash: Option<&str>) -> Freshness {
    match current_hash {
        Some(now) if now == run_hash => Freshness::Current,
        _ => Freshness::OutOfDate,
    }
}

/// The plots in the cycle, which of them are ticked and which one is shown.
///
/// Von Mises is always ticked. The other three of the top four (displacement, factor of
/// safety, mesh quality) are ticked at first; the rest are not, so the cycle stays short
/// until the user adds them. The cycle runs in the order of [`groups::cycle_order`] (the top
/// four, then the others), wrapping round; the arrow keys and ◀ ▶ step through the ticked
/// plots.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlotCycle {
    ticked: [bool; Plot::ALL.len()],
    current: Plot,
}

impl Default for PlotCycle {
    fn default() -> Self {
        Self {
            ticked: Plot::ALL.map(|p| groups::TOP_FOUR.contains(&p)),
            current: Plot::VonMises,
        }
    }
}

impl PlotCycle {
    /// The plot being shown.
    pub fn current(&self) -> Plot {
        self.current
    }

    /// True if `plot` is in the cycle.
    pub fn is_ticked(&self, plot: Plot) -> bool {
        self.ticked[plot.index()]
    }

    /// Ticks or unticks `plot`. Von Mises stays ticked. Unticking the plot on screen
    /// moves to the first ticked plot.
    pub fn set_ticked(&mut self, plot: Plot, on: bool) {
        if plot == Plot::VonMises {
            return;
        }
        self.ticked[plot.index()] = on;
        if !on && self.current == plot {
            self.current = self
                .ticked_plots()
                .first()
                .copied()
                .unwrap_or(Plot::VonMises);
        }
    }

    /// The ticked plots, in cycle order.
    pub fn ticked_plots(&self) -> Vec<Plot> {
        groups::cycle_order()
            .into_iter()
            .filter(|p| self.is_ticked(*p))
            .collect()
    }

    /// Shows `plot` and ticks it (Plot ▾ menu).
    pub fn select(&mut self, plot: Plot) {
        self.current = plot;
        self.ticked[plot.index()] = true;
    }

    /// Shows von Mises stress again (a new run).
    pub fn reset_current(&mut self) {
        self.current = Plot::VonMises;
    }

    /// Steps to the next (or previous) plot that is ticked and in `available`, wrapping
    /// round. If the shown plot is not in that list, shows the first one.
    pub fn step(&mut self, forward: bool, available: &[Plot]) {
        let list: Vec<Plot> = groups::cycle_order()
            .into_iter()
            .filter(|p| self.is_ticked(*p) && available.contains(p))
            .collect();
        let n = list.len();
        if n == 0 {
            return;
        }
        self.current = match list.iter().position(|p| *p == self.current) {
            Some(i) if forward => list[(i + 1) % n],
            Some(i) => list[(i + n - 1) % n],
            None => list[0],
        };
    }
}

/// What the 3D view is currently drawing from the results.
#[derive(Debug, Clone, Copy, PartialEq)]
struct ShownKey {
    plot: Plot,
    criterion: FosCriterion,
    color_map: ColorMap,
    shape: Shape,
    /// Which side of the sheets is shown.
    side: thin_draw::SideShown,
    /// For [`Plot::Component`]: the component and the frame of its system, so the plot is
    /// drawn again when the system changes.
    component: Option<(
        simplesim_core::report::ResultComponent,
        simplesim_core::coords::Frame,
    )>,
}

/// The latest run's results and everything shown about them.
#[derive(Default)]
pub struct ResultsPanel {
    results: Option<Arc<RunResults>>,
    freshness: Option<Freshness>,
    /// The shown results are a design study run (made on a scratch copy of the project),
    /// so they count as current although their inputs differ from the project's.
    design_run: bool,
    /// The shown results are those of this fine model (on its fine mesh).
    fine: Option<FineModelId>,
    /// The results shown for `fine` are the full run that drove it, not those of the fine
    /// model: the fingerprint of the fine model's run, which they are current with.
    fine_full: Option<String>,
    plots: PlotCycle,
    /// How the factor of safety is worked out. A display choice for this session, not
    /// saved in the project (so no command).
    criterion: FosCriterion,
    probe: Option<Probe>,
    /// What the probe is on, for "Keep this point".
    probe_on: picked_thin::On,
    /// The clicked surface of a sheet or beam that the probe is on (mm).
    probe_place: [f64; 3],
    /// The drawing of the whole study that kept points are read from, when the one on screen
    /// leaves parts out or moves them apart.
    whole: RefCell<Option<thin_view::Cache>>,
    extremes: Option<maxmin::Extremes>,
    shown: Option<ShownKey>,
    legend_range: [f64; 2],
    /// How many elements are worse than 10:1, counted once per run.
    poor_elements: Option<usize>,
    /// Which stress of the sheets is shown: a view choice for this session, like the
    /// criterion (no command). Only Advanced mode has the list.
    side: thin_draw::SideShown,
    /// The window is in Advanced mode.
    advanced: bool,
    /// The drawing of shells and beams that was made last.
    thin: RefCell<Option<thin_view::Cache>>,
    /// What that drawing takes from the project, as of the last frame.
    materials: thin_draw::Materials,
    /// The colour map of the last frame.
    color_map: ColorMap,
    /// Spin into 3D (axisymmetric results). A view setting for this session, not saved.
    spin: Spin,
    /// Show thickness (plane-stress results). A view setting for this session, not saved.
    show_thickness: bool,
    /// For a spun or slab view: the 2D node of each drawn node.
    source: Option<Arc<Vec<usize>>>,
    /// The shape the camera was last pointed at (2D results), so it turns only when the
    /// shape changes or new results arrive.
    aimed: Option<Shape>,
    /// Counts how many times the shown results were replaced or removed, so a window that
    /// was made from the old ones can tell.
    revision: u64,
    /// The Reactions table's state (moments on or off, the clicked fixture).
    reactions: reactions::ReactionState,
    /// The Hot spots list's state (rows shown, the pinned row).
    hot: hot_spots::HotState,
    /// The hot spots of the shown plot, found again only when the plot, the criterion, the
    /// row count or the results change.
    hot_rows: Option<HotCache>,
    /// The points kept with "Keep this point" (this session, not saved).
    picked: picked::PickedPoints,
    /// The "refine here" hint of the shown results, worked out once per results revision.
    hint_cache: Option<(u64, Option<simplesim_core::error_estimate::RefineHint>)>,
    /// The last frame in which the pointer was on the hint (or the hint was kept on by a
    /// click), so the overlay draws its faces for as long as that holds.
    hint_frame: Option<u64>,
    /// What "Components in a coordinate system" shows (a view setting, not saved).
    component: Option<component::ComponentPlot>,
    /// What the component pickers of the Results tab say now (shown or not).
    component_draft: Option<simplesim_core::report::ResultComponent>,
    /// "Show results for": one part of an assembly.
    shown_part: Option<PartId>,
    /// What of the parts is drawn now.
    choice: shown_parts::Choice,
    /// Where the parts are drawn now.
    placing: shown_parts::Placing,
}

/// The hot spots found for one plot and row count.
#[derive(Debug, Clone, PartialEq)]
struct HotCache {
    revision: u64,
    plot: Plot,
    criterion: FosCriterion,
    count: usize,
    extreme: simplesim_core::hot_spots::Extreme,
    side: thin_draw::SideShown,
    rows: Result<Vec<hot_spots::Row>, String>,
}

impl ResultsPanel {
    /// Changes whenever the shown results are replaced or removed.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Nothing shown yet.
    pub fn new() -> Self {
        Self::default()
    }

    /// Forgets the results and the probe (another project was opened or started).
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// The "refine here" hint of the shown results ([`refine::WORST_COUNT`] worst elements,
    /// target [`simplesim_core::error_estimate::DEFAULT_TARGET_PERCENT`]); `None` without
    /// an error estimate or when no face or edge is near the worst elements. Worked out
    /// once per set of results. Whether to show it is [`refine::shows_hint`].
    pub fn refine_hint(&mut self) -> Option<&simplesim_core::error_estimate::RefineHint> {
        let revision = self.revision;
        if self.hint_cache.as_ref().is_none_or(|(r, _)| *r != revision) {
            let hint = self.results.as_deref().and_then(|r| {
                let estimate = r.error_estimate.as_ref()?;
                let hint = estimate.refine_hint(
                    &r.mesh,
                    refine::WORST_COUNT,
                    simplesim_core::error_estimate::DEFAULT_TARGET_PERCENT,
                );
                (!hint.faces.is_empty() || !hint.edges.is_empty()).then_some(hint)
            });
            self.hint_cache = Some((revision, hint));
        }
        self.hint_cache.as_ref().and_then(|(_, h)| h.as_ref())
    }

    /// The hint worked out by [`Self::refine_hint`] for the shown results, if any (for the
    /// overlay, which only reads).
    pub fn cached_refine_hint(&self) -> Option<&simplesim_core::error_estimate::RefineHint> {
        match &self.hint_cache {
            Some((r, h)) if *r == self.revision => h.as_ref(),
            _ => None,
        }
    }

    /// Marks the hint's faces to be drawn in the 3D view in frame `frame` (and the next).
    pub fn show_hint_faces(&mut self, frame: u64) {
        self.hint_frame = Some(frame);
    }

    /// True if the hint's faces are to be drawn in frame `frame`.
    pub fn hint_faces_shown(&self, frame: u64) -> bool {
        self.hint_frame.is_some_and(|f| frame <= f + 1)
    }

    /// The Reactions table's state.
    pub fn reactions(&self) -> &reactions::ReactionState {
        &self.reactions
    }

    /// The Reactions table's state, to change.
    pub fn reactions_mut(&mut self) -> &mut reactions::ReactionState {
        &mut self.reactions
    }

    /// The Hot spots list's state.
    pub fn hot(&self) -> &hot_spots::HotState {
        &self.hot
    }

    /// The Hot spots list's state, to change.
    pub fn hot_mut(&mut self) -> &mut hot_spots::HotState {
        &mut self.hot
    }

    /// The end of the plot the hot-spot list shows now (the user's choice or the plot's own).
    pub fn hot_extreme(&self) -> simplesim_core::hot_spots::Extreme {
        hot_spots::effective_extreme(self.plots.current(), self.hot.chosen)
    }

    /// The hot spots of the shown plot as last found (see [`ResultsPanel::refresh_hot_spots`]),
    /// or the plain-English reason there are none.
    pub fn hot_rows(&self) -> Result<&[hot_spots::Row], &str> {
        match &self.hot_rows {
            Some(c) => c.rows.as_deref().map_err(String::as_str),
            None => Err("No results."),
        }
    }

    /// Finds the hot spots of the shown plot again when something they depend on changed.
    pub fn refresh_hot_spots(&mut self) {
        let Some(results) = &self.results else {
            self.hot_rows = None;
            return;
        };
        let key = (
            self.revision,
            self.plots.current(),
            self.criterion,
            self.hot.rows,
            hot_spots::effective_extreme(self.plots.current(), self.hot.chosen),
        );
        // Another side of the sheets gives other rows.
        let side = self.effective_side();
        if self.hot_rows.as_ref().is_some_and(|c| {
            (c.revision, c.plot, c.criterion, c.count, c.extreme) == key && c.side == side
        }) {
            return;
        }
        self.hot_rows = Some(HotCache {
            revision: key.0,
            plot: key.1,
            criterion: key.2,
            count: key.3,
            extreme: key.4,
            side,
            rows: match self.thin_drawn() {
                Some(d) => {
                    thin_hot::list(results, &d, key.1, self.component.as_ref(), key.3, key.4)
                }
                None => hot_spots::list_for(results, &self.choice, key.1, key.2, key.3, key.4),
            },
        });
    }

    /// The points kept with "Keep this point".
    pub fn picked(&self) -> &picked::PickedPoints {
        &self.picked
    }

    /// Keeps what the probe is on as a picked point. Returns its number, or `None` without a
    /// probe or results.
    pub fn keep_probe(&mut self) -> Option<usize> {
        let probe = self.probe.as_ref()?;
        let point = match self.probe_on {
            picked_thin::On::Solid => *self.results.as_ref()?.mesh.nodes.get(probe.node)?,
            // The clicked surface, not the middle of the sheet or the beam's line.
            _ => self.probe_place,
        };
        Some(self.picked.keep_on(point, self.probe_on))
    }

    /// The rows of the picked-points table for the shown plot.
    pub fn picked_rows(&self, fine_area: bool) -> Vec<picked::Row> {
        let Some(results) = self.results.as_deref() else {
            return Vec::new();
        };
        if self.picked.is_empty() {
            return Vec::new();
        }
        let whole = results.thin.as_ref().and_then(|_| self.whole_drawn());
        let shown = picked::Shown {
            plot: self.plots.current(),
            criterion: self.criterion,
            component: self.component.as_ref(),
            drawn: whole.as_deref(),
        };
        picked::rows(&self.picked, results, &shown, fine_area)
    }

    /// Keeps a point (mm) in the picked-points table. Returns its number.
    pub fn keep_point(&mut self, point: [f64; 3]) -> usize {
        self.picked.keep(point)
    }

    /// Forgets the kept points.
    pub fn clear_picked(&mut self) {
        self.picked.clear();
    }

    /// The latest results to keep hold of, if any.
    pub fn shared_results(&self) -> Option<Arc<RunResults>> {
        self.results.clone()
    }

    /// The latest results, if any (they may be out of date).
    pub fn results(&self) -> Option<&RunResults> {
        self.results.as_deref()
    }

    /// Whether the results match the project as of the last frame.
    pub fn freshness(&self) -> Freshness {
        self.freshness.unwrap_or(Freshness::NoResults)
    }

    /// True while plots are drawn in the 3D view.
    pub fn is_showing(&self) -> bool {
        self.shown.is_some()
    }

    /// How many elements of the latest run's mesh have an aspect ratio worse than 10:1.
    pub fn poor_elements(&self) -> Option<usize> {
        self.poor_elements
    }

    /// The plot cycle (ticks and the shown plot).
    pub fn plots(&self) -> &PlotCycle {
        &self.plots
    }

    /// The plot cycle, to change ticks.
    pub fn plots_mut(&mut self) -> &mut PlotCycle {
        &mut self.plots
    }

    /// The probe, if one is placed.
    pub fn probe(&self) -> Option<&Probe> {
        self.probe.as_ref()
    }

    /// The max and min pins of the shown plot (drawn only when the pins are on).
    pub fn extremes(&self) -> Option<&maxmin::Extremes> {
        self.extremes.as_ref()
    }

    /// Range of the colour bar of the shown plot.
    pub fn legend_range(&self) -> [f64; 2] {
        self.legend_range
    }

    /// True if `plot` can be shown: the factor of safety needs the strengths its
    /// criterion uses, and the 2D stress plots need results of their kind of study.
    pub fn is_available(&self, plot: Plot) -> bool {
        match plot {
            Plot::FactorOfSafety => self.unavailable_reason(plot).is_none(),
            p if p.is_strain() => {
                self.applies(p) && self.results.as_deref().is_some_and(strain::has_strain)
            }
            Plot::ErrorEstimate | Plot::Component | Plot::MeshQuality => {
                self.unavailable_reason(plot).is_none() && self.applies(plot)
            }
            _ => self.applies(plot),
        }
    }

    /// True if `plot` belongs to the latest results' kind of study (see
    /// [`Plot::applies_to`]); for plots of every study also without results.
    pub fn applies(&self, plot: Plot) -> bool {
        match &self.results {
            Some(r) => plot.applies_to(r.dimension),
            None => plot.applies_to(Dimension::Solid3d),
        }
    }

    /// The kind of study of the latest results.
    pub fn dimension(&self) -> Option<Dimension> {
        self.results.as_ref().map(|r| r.dimension)
    }

    /// Spin into 3D (used for axisymmetric results).
    pub fn spin(&self) -> Spin {
        self.spin
    }

    /// Chooses how an axisymmetric result is spun. View only.
    pub fn set_spin(&mut self, spin: Spin) {
        self.spin = spin;
    }

    /// Show thickness (used for plane-stress results).
    pub fn show_thickness(&self) -> bool {
        self.show_thickness
    }

    /// Shows a plane-stress result as a plate of its thickness, or flat. View only.
    pub fn set_show_thickness(&mut self, on: bool) {
        self.show_thickness = on;
    }

    /// Why `plot` cannot be shown, in plain English, or `None` when it can. Only the
    /// factor of safety can be missing (the material lacks a strength the criterion
    /// needs).
    pub fn unavailable_reason(&self, plot: Plot) -> Option<String> {
        match (plot, &self.results) {
            (Plot::FactorOfSafety, Some(r)) => r
                .check_strengths(self.criterion)
                .err()
                .map(|e| e.to_string()),
            (Plot::FactorOfSafety, None) => Some("Run the study first.".into()),
            (Plot::ErrorEstimate, Some(r)) if beams_only(&r.mesh) => {
                Some("Beams have no error estimate.".into())
            }
            (Plot::MeshQuality, Some(r)) if !has_quality(&r.mesh) => {
                Some("Mesh quality is worked out for solids only.".into())
            }
            (Plot::ErrorEstimate, Some(r)) if r.error_estimate.is_none() => {
                Some(refine::NO_ESTIMATE.into())
            }
            (Plot::ErrorEstimate, None) => Some("Run the study first.".into()),
            (Plot::Component, None) => Some("Run the study first.".into()),
            (Plot::Component, _) if !self.applies(plot) => {
                Some(component::NOT_AXISYMMETRIC.into())
            }
            (Plot::Component, _) if self.component.is_none() => Some(
                "Choose a component under \"Components in a coordinate system\", then Show the plot."
                    .into(),
            ),
            (Plot::HoopStress | Plot::RadialStress | Plot::AxialStress, _)
                if !self.applies(plot) =>
            {
                Some("Only for axisymmetric 2D studies.".into())
            }
            (Plot::StressU | Plot::StressV, _) if !self.applies(plot) => {
                Some("Only for plane stress and plane strain 2D studies.".into())
            }
            (Plot::StrainU | Plot::StrainV, _) if !self.applies(plot) => {
                Some("Only for plane stress and plane strain 2D studies.".into())
            }
            (Plot::StrainRadial | Plot::StrainAxial | Plot::StrainHoop, _)
                if !self.applies(plot) =>
            {
                Some("Only for axisymmetric 2D studies.".into())
            }
            (
                Plot::StressX
                | Plot::StressY
                | Plot::StressZ
                | Plot::StressXY
                | Plot::StressYZ
                | Plot::StressZX,
                _,
            ) if !self.applies(plot) => Some(
                "Only for 3D studies (the 2D studies have stress in the u and v directions)."
                    .into(),
            ),
            (Plot::DisplacementX | Plot::DisplacementY | Plot::DisplacementZ, _)
                if !self.applies(plot) =>
            {
                Some(
                    "Not for axisymmetric 2D studies (the displacement plot shows the total)."
                        .into(),
                )
            }
            (p, _) if p.is_strain() && !self.applies(p) => {
                Some("Only for 3D studies (the 2D studies have their own strain plots).".into())
            }
            (p, Some(r)) if p.is_strain() && !strain::has_strain(r) => {
                Some("This run holds no strain. Run the study again.".into())
            }
            _ => None,
        }
    }

    /// What "Components in a coordinate system" shows, once chosen.
    pub fn component(&self) -> Option<&component::ComponentPlot> {
        self.component.as_ref()
    }

    /// The component the pickers of the Results tab show: the draft, else what is shown,
    /// else the default for `project`.
    pub fn component_draft(&self, project: &Project) -> simplesim_core::report::ResultComponent {
        self.component_draft
            .or(self.component.as_ref().map(|c| c.rc))
            .unwrap_or_else(|| component::default_choice(project))
    }

    /// Remembers what the pickers of the Results tab say.
    pub fn set_component_draft(&mut self, rc: simplesim_core::report::ResultComponent) {
        self.component_draft = Some(rc);
    }

    /// Chooses the component and shows its plot. Refused in plain English when it cannot be
    /// shown (a displacement has no shear component, the system is gone).
    pub fn show_component(
        &mut self,
        project: &Project,
        rc: simplesim_core::report::ResultComponent,
    ) -> Result<(), String> {
        let plot = component::ComponentPlot::new(project, rc)?;
        self.component_draft = Some(rc);
        if self.results.is_none() {
            return Err("Run the study first.".into());
        }
        if !self.applies(Plot::Component) {
            return Err(component::NOT_AXISYMMETRIC.into());
        }
        self.component = Some(plot);
        self.select(Plot::Component);
        Ok(())
    }

    /// Looks the frame of the chosen component's system up again (it may have been
    /// changed, or deleted: then the choice is dropped and the plot goes back to von Mises).
    fn refresh_component(&mut self, project: &Project) {
        let Some(shown) = &self.component else {
            return;
        };
        match component::ComponentPlot::new(project, shown.rc) {
            Ok(now) => {
                if now != *shown {
                    self.component = Some(now);
                }
            }
            Err(_) => {
                self.component = None;
                if self.plots.current() == Plot::Component {
                    self.plots.reset_current();
                }
            }
        }
    }

    /// The title of the colour bar of the shown plot.
    pub fn legend_title(&self) -> String {
        let title = match (self.plots.current(), &self.component) {
            (Plot::Component, Some(c)) => c.legend_title(),
            (plot, _) => plots::legend_title(plot, self.criterion),
        };
        self.with_side(title)
    }

    /// The name of the shown plot (the component's own name for a component plot).
    pub fn plot_name(&self) -> String {
        match (self.plots.current(), &self.component) {
            (Plot::Component, Some(c)) => c.label(),
            (plot, _) => plot.label().to_owned(),
        }
    }

    /// A value of the shown plot with its unit.
    pub fn value_text(&self, value: f64) -> String {
        match (self.plots.current(), &self.component) {
            (Plot::Component, Some(c)) => component::value_text(c, value),
            (plot, _) => plots::value_text(plot, value),
        }
    }

    /// The values of the shown plot.
    pub fn current_plot_data(&self) -> Option<PlotData> {
        let results = self.results.as_deref()?;
        if results.thin.is_some() {
            return self.thin_drawn().map(|d| d.data.clone());
        }
        let data = plots::plot_data_with(
            results,
            self.plots.current(),
            self.criterion,
            self.component.as_ref(),
        )?;
        Some(shown_parts::limit(
            &results.mesh,
            &self.choice,
            self.plots.current(),
            data,
        ))
    }

    /// "Show results for": one part of an assembly, or all.
    pub fn shown_part(&self) -> Option<PartId> {
        self.shown_part
    }

    /// Sets "Show results for".
    pub fn show_part(&mut self, part: Option<PartId>) {
        self.shown_part = part;
    }

    /// Where the parts of the results are drawn.
    pub fn placing(&self) -> &shown_parts::Placing {
        &self.placing
    }

    /// The factor-of-safety criterion in use.
    pub fn criterion(&self) -> FosCriterion {
        self.criterion
    }

    /// Chooses the factor-of-safety criterion. When the factor of safety is shown and
    /// the new criterion cannot be used with this material, von Mises stress is shown
    /// instead (the Results tab says why).
    pub fn set_criterion(&mut self, criterion: FosCriterion) {
        if criterion == self.criterion {
            return;
        }
        self.criterion = criterion;
        self.probe = None;
        if self.plots.current() == Plot::FactorOfSafety && !self.is_available(Plot::FactorOfSafety)
        {
            self.plots.reset_current();
        }
    }

    /// The plots that can be shown now.
    pub fn available_plots(&self) -> Vec<Plot> {
        Plot::ALL
            .into_iter()
            .filter(|p| self.is_available(*p))
            .collect()
    }

    /// Shows `plot` (Plot ▾ menu). The caller checks [`ResultsPanel::is_available`].
    pub fn select(&mut self, plot: Plot) {
        self.plots.select(plot);
        self.probe = None;
    }

    /// Steps through the plots (arrow keys, ◀ ▶).
    pub fn step(&mut self, forward: bool, available: &[Plot]) {
        self.plots.step(forward, available);
        self.probe = None;
    }

    /// Takes new results from a finished run. The 3D view is set up on the next
    /// [`ResultsPanel::sync`]. The deformed shape is scaled to suit the new results (the
    /// user can then choose the true scale).
    pub fn set_results(&mut self, results: RunResults, view: &mut ViewState) {
        self.set_shared_results(Arc::new(results), view);
    }

    /// Like [`ResultsPanel::set_results`] for results held in the [`ResultsStore`].
    pub fn set_shared_results(&mut self, results: Arc<RunResults>, view: &mut ViewState) {
        view.deform_scale = plots::rounded_scale(plots::suggested_scale(&results));
        // New results: a running animation stops.
        view.animate = false;
        self.poor_elements =
            has_quality(&results.mesh).then(|| plots::poor_element_count(&results));
        self.results = Some(results);
        self.fine = None;
        self.fine_full = None;
        self.revision += 1;
        self.plots.reset_current();
        self.probe = None;
        self.reactions.focus = None;
        self.hot.pin = None;
        self.shown = None;
        // New results: point the camera at them again (2D results only).
        self.aimed = None;
    }

    /// Makes the panel show the results of a design study run (made on a scratch copy of
    /// the project): they count as current although the project's inputs differ.
    pub fn show_design_run(&mut self, results: Arc<RunResults>, view: &mut ViewState) {
        let same = self
            .results
            .as_ref()
            .is_some_and(|shown| Arc::ptr_eq(&results, shown));
        if !same || !self.design_run {
            self.set_shared_results(results, view);
        }
        self.design_run = true;
    }

    /// Goes back to showing the study's own results (see `show_design_run`).
    pub fn end_design_run(&mut self) {
        if self.design_run {
            self.design_run = false;
            // Forget the design run's results so the study's own are shown again.
            self.results = None;
            self.shown = None;
            self.revision += 1;
            self.probe = None;
        }
    }

    /// Makes the panel show the results of the fine model `model`, on its fine mesh, or,
    /// with `full`, the full run that drove it (`full` is then the fingerprint of the fine
    /// model's run). Either is current only while that fingerprint is the fine model's.
    /// The deformed shape of both is scaled alike, by the full run (`scale_from`), and
    /// going from one to the other keeps the plot and the scale.
    pub fn show_fine(
        &mut self,
        model: FineModelId,
        results: Arc<RunResults>,
        full: Option<String>,
        scale_from: Option<&RunResults>,
        view: &mut ViewState,
    ) {
        let again = self.fine == Some(model);
        if again
            && self.fine_full == full
            && self
                .results
                .as_ref()
                .is_some_and(|shown| Arc::ptr_eq(&results, shown))
        {
            return;
        }
        let switched = again && self.fine_full.is_some() != full.is_some();
        let kept = switched.then(|| (self.plots.current(), view.deform_scale));
        self.set_shared_results(results, view);
        self.fine = Some(model);
        self.fine_full = full;
        match kept {
            Some((plot, scale)) => {
                view.deform_scale = scale;
                if self.is_available(plot) {
                    self.plots.select(plot);
                }
            }
            None => {
                if let Some(full) = scale_from {
                    view.deform_scale = plots::rounded_scale(plots::suggested_scale(full));
                }
            }
        }
    }

    /// The shown results as they are held.
    #[cfg(test)]
    pub(crate) fn results_arc(&self) -> Option<&Arc<RunResults>> {
        self.results.as_ref()
    }

    /// The fine model whose results, or whose full run, are shown.
    pub fn fine_model(&self) -> Option<FineModelId> {
        self.fine
    }

    /// The fine model whose own results (on its fine mesh) are shown.
    pub fn fine_area(&self) -> Option<FineModelId> {
        self.fine.filter(|_| self.fine_full.is_none())
    }

    /// Makes the panel show `stored` (the active study's entry in the store, or `None`
    /// for a study that has not run). Does nothing when it already shows those results,
    /// so the plot, ticks and probe stay put from frame to frame.
    pub fn show_stored(&mut self, stored: Option<&StoredRun>, view: &mut ViewState) {
        if self.fine.take().is_some() {
            self.fine_full = None;
            self.forget_shown(view);
        }
        match (stored, &self.results) {
            (Some(run), Some(shown)) if Arc::ptr_eq(&run.results, shown) => {}
            (Some(run), _) => self.set_shared_results(Arc::clone(&run.results), view),
            (None, None) => {}
            (None, Some(_)) => self.forget_shown(view),
        }
    }

    /// Takes the shown results away.
    fn forget_shown(&mut self, view: &mut ViewState) {
        self.results = None;
        self.revision += 1;
        self.reactions.focus = None;
        self.hot.pin = None;
        self.poor_elements = None;
        self.plots.reset_current();
        self.probe = None;
        self.shown = None;
        self.aimed = None;
        view.animate = false;
    }

    /// Places the probe at a node picked in the 3D view. `value` is the value at the point
    /// itself when it is on the section view's cut face; otherwise the value of the node
    /// is shown. Ignored without results.
    pub fn set_probe(&mut self, node: usize, point: [f64; 3], value: Option<f64>) {
        let Some(results) = &self.results else {
            return;
        };
        if !self.is_showing() {
            return;
        }
        self.probe_on = picked_thin::On::Solid;
        if results.thin.is_some() {
            self.set_thin_probe(node, point, value);
            return;
        }
        let Some(data) = plots::plot_data_with(
            results,
            self.plots.current(),
            self.criterion,
            self.component.as_ref(),
        ) else {
            return;
        };
        // A spun or slab view: the drawn node stands for a 2D node.
        let node = match &self.source {
            Some(source) => match source.get(node) {
                Some(&n) => n,
                None => return,
            },
            None => node,
        };
        let Some(value) = value.or_else(|| data.values.get(node).copied()) else {
            return;
        };
        self.probe = Some(Probe {
            node,
            point,
            text: self.value_text(value),
        });
    }

    /// Removes the probe (Esc).
    pub fn clear_probe(&mut self) {
        self.probe = None;
    }

    /// Once per frame, before drawing: checks the results against the project and makes
    /// the 3D view show the shown plot (or the plain part when the results are out of
    /// date or missing). Only changes the view when something changed, so the picture is
    /// not rebuilt every frame.
    /// `hidden`: draw the plain part instead (while a set-up editor is open, so clicks pick
    /// faces rather than probe results).
    pub fn sync(
        &mut self,
        project: &Project,
        view: &mut ViewState,
        color_map: ColorMap,
        hidden: bool,
    ) {
        let state = match &self.results {
            None => Freshness::NoResults,
            Some(_) if self.design_run => Freshness::Current,
            Some(r) => freshness(
                self.fine_full.as_ref().unwrap_or(&r.inputs_hash),
                match self.fine {
                    Some(model) => fine_model::fine_model_inputs_hash(project, model),
                    None => study_inputs_hash(project, r.study),
                }
                .as_deref(),
            ),
        };
        self.freshness = Some(state);
        self.refresh_component(project);
        // Another material or unit: the drawing of shells and beams is made again.
        if state == Freshness::Current
            && let Some(r) = &self.results
            && r.thin.is_some()
        {
            let materials = thin_draw::Materials::of(project, r);
            if materials != self.materials {
                self.materials = materials;
                self.shown = None;
            }
        }

        let shape = self.results.as_ref().map_or(Shape::Solid, |r| {
            Shape::choose(r.dimension, self.spin, self.show_thickness)
        });
        let key = (state == Freshness::Current && !hidden).then(|| ShownKey {
            plot: self.plots.current(),
            criterion: self.criterion,
            color_map,
            shape,
            side: self.effective_side(),
            component: (self.plots.current() == Plot::Component)
                .then(|| self.component.as_ref().map(|c| (c.rc, c.frame)))
                .flatten(),
        });
        let choice = self.results.as_ref().map_or_else(Default::default, |r| {
            shown_parts::Choice::new(&r.mesh, self.shown_part, &view.parts_view)
        });
        if key == self.shown && choice == self.choice {
            return;
        }
        let only_changed = choice.only != self.choice.only;
        self.placing = self.results.as_ref().map_or_else(Default::default, |r| {
            shown_parts::Placing::new(&r.mesh, &choice)
        });
        self.choice = choice;
        self.shown = key;
        self.probe = None;
        self.extremes = None;
        self.source = None;
        view.plain_faces.clear();
        if let Some(k) = key {
            self.build_thin(&k, view);
        }
        let built = match (key, &self.results) {
            (Some(k), Some(r)) => {
                if self.aimed != Some(k.shape) {
                    plane2d::aim_camera(r, k.shape, view);
                    self.aimed = Some(k.shape);
                }
                if r.thin.is_some() {
                    // Drawn and placed already, above.
                    self.thin_drawn().map(|d| d.view.clone())
                } else {
                    plots::build_view_with(
                        r,
                        k.plot,
                        k.criterion,
                        k.color_map,
                        self.component.as_ref(),
                    )
                    .map(|flat| {
                        let shaped = plane2d::shaped_view(flat, k.shape);
                        self.source = shaped.source;
                        self.placing.arrange(shaped.view)
                    })
                }
            }
            _ => None,
        };
        if let Some(k) = key
            && let Some(data) = self.current_plot_data()
        {
            self.legend_range = data.range;
            self.extremes = maxmin::find(&data.values, k.plot);
            let node_of = self.thin_drawn().map(|d| Arc::clone(&d.node_of));
            let of = |n: usize| {
                (node_of.as_ref())
                    .and_then(|m| m.get(n).copied())
                    .unwrap_or(n)
            };
            let component = self.component.as_ref().map(|c| c.rc.quantity);
            if let Some(pins) = &mut self.extremes
                && let Some(r) = self.results.as_deref()
                && crate::convergence::follows_stress(k.plot, component)
            {
                let maximum = crate::convergence::unreliable_maximum(r);
                let corner = crate::convergence::at_sharp_corner(r, of(pins.min.node));
                maxmin::mark_unreliable(pins, k.plot, maximum, corner);
            }
            // Pins in areas the solver marked: joint edges, near bolts and pins.
            if let Some(pins) = &mut self.extremes
                && let Some(a) = self.results.as_ref().and_then(|r| r.assembly.as_ref())
                && crate::convergence::follows_stress(k.plot, component)
            {
                for pin in [&mut pins.max, &mut pins.min] {
                    let marked = a.unreliable_nodes.get(of(pin.node)) == Some(&true)
                        && !pin.text.ends_with(crate::convergence::UNRELIABLE_MARK);
                    if marked {
                        pin.text = format!("{} {}", pin.text, crate::convergence::UNRELIABLE_MARK);
                    }
                }
            }
        }
        if only_changed {
            self.hot_rows = None;
        }
        view.set_results(built);
        // A new plot has other hot spots: a pin from the old list would point at the wrong
        // place.
        self.hot.pin = None;
    }
}

/// True for a mesh of frames of beams alone.
pub(crate) fn beams_only(mesh: &simplesim_core::run::FeMesh) -> bool {
    mesh.tets.is_empty() && mesh.shells.tris.is_empty() && !mesh.beams.elements.is_empty()
}

/// Whether the mesh quality is worked out: for solids and 2D shapes, not for sheets or beams.
pub(crate) fn has_quality(mesh: &simplesim_core::run::FeMesh) -> bool {
    mesh.is_2d() || !mesh.tets.is_empty() || !mesh.has_shells_or_beams()
}

/// The shape without what lies on hidden parts.
fn shown_only(
    placing: &shown_parts::Placing,
    shape: &reactions::FocusShape,
) -> reactions::FocusShape {
    let mut shape = shape.clone();
    shape.triangles.retain(|t| placing.draws(t[0]));
    shape.segments.retain(|s| placing.draws(s[0]));
    shape
}

/// The note over out-of-date results: "Out of date – re-running…" while an automatic
/// re-run is on its way, otherwise "Out of date – Run to update".
pub fn out_of_date_text(app: &SimpleSimApp) -> &'static str {
    if app.results.fine_model().is_some() {
        return crate::fine::OUT_OF_DATE;
    }
    if app.auto.rerunning {
        crate::auto_rerun::RERUNNING
    } else {
        OUT_OF_DATE
    }
}

/// Where the colour bar's panel is drawn (the same place as `legend::draw`), when it is
/// shown; the viewport makes it right-clickable ("Ask AI about this").
pub fn legend_rect(app: &SimpleSimApp, ui: &Ui, area: Rect) -> Option<Rect> {
    if crate::editors::is_open(app)
        || app.measure.open
        || app.results.freshness() != Freshness::Current
        || app.results.results().is_none()
    {
        return None;
    }
    let title = app.results.legend_title();
    let width = ui
        .painter()
        .layout_no_wrap(
            title,
            egui::FontId::proportional(13.0),
            egui::Color32::WHITE,
        )
        .size()
        .x;
    Some(legend::panel_rect(
        legend::bar_area(area),
        width,
        app.view.shows_deformation(),
    ))
}

/// Draws what sits over the 3D view: the colour bar, the probe label and the
/// "Out of date" note. Called from the viewport.
pub fn draw_overlays(app: &mut SimpleSimApp, ui: &Ui, area: Rect) {
    if crate::editors::is_open(app) || app.measure.open {
        return;
    }
    let painter = ui.painter_at(area);
    let dark = app.settings.dark;
    match app.results.freshness() {
        Freshness::NoResults => {}
        Freshness::OutOfDate => {
            let color = attention_color(dark);
            painter.text(
                area.center_bottom() - egui::vec2(0.0, 12.0),
                egui::Align2::CENTER_BOTTOM,
                out_of_date_text(app),
                egui::FontId::proportional(15.0),
                color,
            );
        }
        Freshness::Current => {
            // The face tints go first so the colour bar is drawn over them, not under.
            if let Some(focus) = &app.results.reactions().focus
                && let Some(shape) = &focus.shape
            {
                let now = ui.ctx().input(|i| i.time);
                let age = now - focus.since;
                let shape = shown_only(app.results.placing(), shape);
                reactions::draw_focus(&painter, area, &app.view, &shape, &focus.label, age, dark);
                if age < reactions::FLASH_SECONDS {
                    ui.ctx().request_repaint();
                }
            }
            if let Some(hint) = app.results.cached_refine_hint()
                && let Some(results) = app.results.results()
                && app.results.hint_faces_shown(ui.ctx().cumulative_frame_nr())
            {
                // The steady light tint, no arrow.
                let shape = refine::highlight_shape(results, hint);
                let shape = shown_only(app.results.placing(), &shape);
                reactions::draw_focus(
                    &painter,
                    area,
                    &app.view,
                    &shape,
                    "",
                    reactions::FLASH_SECONDS,
                    dark,
                );
            }
            if app.results.results().is_some() {
                let plot = app.results.plots().current();
                let deform = app
                    .view
                    .shows_deformation()
                    .then(|| plots::deform_label(app.view.deform_scale));
                legend::draw(
                    &painter,
                    legend::bar_area(area),
                    plot,
                    &app.results.legend_title(),
                    app.results.legend_range(),
                    app.settings.color_map,
                    dark,
                    deform.as_deref(),
                );
            }
            if app.settings.max_min_pins
                && let Some(pins) = app.results.extremes()
            {
                // A pin on a hidden part is not drawn; its value stays in the Results tab.
                let placing = app.results.placing();
                let drawn = [&pins.max, &pins.min].map(|p| placing.draws(p.node));
                maxmin::draw_some(&painter, area, &app.view, pins, drawn, dark);
            }
            if let Some(rank) = app.results.hot().pin
                && let Ok(rows) = app.results.hot_rows()
                && let Some(row) = rows.iter().find(|r| r.rank == rank)
                && app.results.placing().draws(row.spot.node)
            {
                // Marked like the max pin: at a sharp corner, or the top of the list
                // (the watched end) when the maximum is not reliable.
                let watched = hot_spots::effective_extreme(app.results.plots().current(), None);
                let top = row.rank == 1 && app.results.hot_extreme() == watched;
                let marked = crate::convergence::shown_warning(app).is_some()
                    && (top
                        || app.results.results().is_some_and(|r| {
                            crate::convergence::at_sharp_corner(
                                r,
                                app.results.mesh_node(row.spot.node),
                            )
                        }));
                hot_spots::draw_pin(&painter, area, &app.view, row, marked, dark);
            }
            if let Some(warning) = crate::convergence::shown_warning(app) {
                painter.text(
                    area.center_bottom() - egui::vec2(0.0, 12.0),
                    egui::Align2::CENTER_BOTTOM,
                    warning,
                    egui::FontId::proportional(15.0),
                    attention_color(dark),
                );
            }
            if let Some(probe) = app.results.probe() {
                probe::draw(&painter, area, &app.view, probe, dark);
            }
            crate::convergence::marks::draw(app, ui, area);
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::document::Document;
    use simplesim_core::run::FeMesh;
    use simplesim_core::{Command, ElementOrder, MeshSettings, StudyId};
    use std::sync::Arc;

    fn dummy_results(study: StudyId, hash: &str) -> RunResults {
        RunResults {
            error_estimate: None,
            adaptive: None,
            assembly: None,
            thin: None,
            strain: Vec::new(),
            reactions: Vec::new(),
            dimension: simplesim_core::Dimension::Solid3d,
            study,
            inputs_hash: hash.to_string(),
            mesh: Arc::new(FeMesh::default()),
            displacement: vec![],
            stress: vec![],
            von_mises: vec![1.0, 2.0],
            yield_strength: Some(250.0),
            ultimate_strength: None,
            compressive_strength: None,
            reaction_total: [0.0; 3],
            applied_total: [0.0; 3],
            checks: Default::default(),
            mesh_seconds: 0.0,
            solve_seconds: 0.0,
        }
    }

    #[test]
    fn plot_cycle_order_and_arrow_stepping() {
        let mut cycle = PlotCycle::default();
        let all = Plot::ALL.to_vec();
        assert_eq!(cycle.current(), Plot::VonMises);
        cycle.step(true, &all);
        assert_eq!(cycle.current(), Plot::Displacement);
        cycle.step(true, &all);
        assert_eq!(cycle.current(), Plot::FactorOfSafety);
        cycle.step(true, &all);
        assert_eq!(cycle.current(), Plot::MeshQuality);
        cycle.step(true, &all);
        assert_eq!(cycle.current(), Plot::VonMises, "wraps round");
        cycle.step(false, &all);
        assert_eq!(cycle.current(), Plot::MeshQuality, "left goes back");
    }

    #[test]
    fn unticked_plots_are_skipped_and_von_mises_stays_ticked() {
        let mut cycle = PlotCycle::default();
        cycle.set_ticked(Plot::Displacement, false);
        cycle.set_ticked(Plot::VonMises, false);
        assert!(cycle.is_ticked(Plot::VonMises));
        let all = Plot::ALL.to_vec();
        cycle.step(true, &all);
        assert_eq!(cycle.current(), Plot::FactorOfSafety);
        cycle.step(true, &all);
        assert_eq!(cycle.current(), Plot::MeshQuality);
        cycle.step(true, &all);
        assert_eq!(cycle.current(), Plot::VonMises);
    }

    #[test]
    fn unticking_the_shown_plot_moves_to_the_first_ticked() {
        let mut cycle = PlotCycle::default();
        cycle.select(Plot::FactorOfSafety);
        cycle.set_ticked(Plot::FactorOfSafety, false);
        assert_eq!(cycle.current(), Plot::VonMises);
    }

    #[test]
    fn stepping_skips_plots_that_are_not_available() {
        let mut cycle = PlotCycle::default();
        let no_fos = [Plot::VonMises, Plot::Displacement];
        cycle.step(true, &no_fos);
        assert_eq!(cycle.current(), Plot::Displacement);
        cycle.step(true, &no_fos);
        assert_eq!(cycle.current(), Plot::VonMises);
    }

    #[test]
    fn out_of_date_when_the_hash_differs() {
        assert_eq!(freshness("abc", Some("abc")), Freshness::Current);
        assert_eq!(freshness("abc", Some("xyz")), Freshness::OutOfDate);
        assert_eq!(freshness("abc", None), Freshness::OutOfDate);
    }

    #[test]
    fn an_edit_makes_results_out_of_date_and_undo_restores_them() {
        let mut doc = Document::new();
        let study = doc.active_study().unwrap().id;
        let hash = study_inputs_hash(doc.project(), study).unwrap();
        let results = dummy_results(study, &hash);
        let check = |doc: &Document| {
            freshness(
                &results.inputs_hash,
                study_inputs_hash(doc.project(), results.study).as_deref(),
            )
        };
        assert_eq!(check(&doc), Freshness::Current);

        doc.apply(Command::SetMeshSettings {
            study,
            settings: MeshSettings {
                element: ElementOrder::Quadratic,
                ..MeshSettings::default()
            },
        })
        .unwrap();
        assert_eq!(check(&doc), Freshness::OutOfDate);

        assert!(doc.undo().is_some());
        assert_eq!(check(&doc), Freshness::Current);
    }

    #[test]
    fn panel_shows_nothing_without_results_and_plain_part_when_out_of_date() {
        let mut doc = Document::new();
        let study = doc.active_study().unwrap().id;
        let mut view = ViewState::new();
        let mut panel = ResultsPanel::new();
        panel.sync(doc.project(), &mut view, ColorMap::Viridis, false);
        assert_eq!(panel.freshness(), Freshness::NoResults);
        assert!(!view.showing_results());

        let hash = study_inputs_hash(doc.project(), study).unwrap();
        panel.set_results(dummy_results(study, &hash), &mut view);
        panel.sync(doc.project(), &mut view, ColorMap::Viridis, false);
        assert_eq!(panel.freshness(), Freshness::Current);
        assert!(panel.is_showing());

        // While a set-up editor is open the plain part is drawn (clicks pick faces).
        panel.sync(doc.project(), &mut view, ColorMap::Viridis, true);
        assert!(!view.showing_results());
        panel.sync(doc.project(), &mut view, ColorMap::Viridis, false);
        assert!(view.showing_results());

        doc.apply(Command::SetMeshSettings {
            study,
            settings: MeshSettings {
                element: ElementOrder::Quadratic,
                ..MeshSettings::default()
            },
        })
        .unwrap();
        panel.sync(doc.project(), &mut view, ColorMap::Viridis, false);
        assert_eq!(panel.freshness(), Freshness::OutOfDate);
        assert!(!view.showing_results(), "the plain part is drawn");
    }

    #[test]
    fn plot_titles_have_units() {
        assert_eq!(Plot::VonMises.legend_title(), "Von Mises stress (MPa)");
        assert_eq!(Plot::Displacement.legend_title(), "Displacement (mm)");
        assert_eq!(Plot::FactorOfSafety.legend_title(), "Factor of safety");
    }

    #[test]
    fn the_default_cycle_is_the_top_four_then_the_ticked_extras() {
        let mut cycle = PlotCycle::default();
        let all = Plot::ALL.to_vec();
        for p in groups::TOP_FOUR {
            assert!(cycle.is_ticked(p), "{p:?}");
        }
        assert_eq!(cycle.ticked_plots(), groups::TOP_FOUR.to_vec());
        let mut seen = vec![cycle.current()];
        for _ in 0..3 {
            cycle.step(true, &all);
            seen.push(cycle.current());
        }
        assert_eq!(seen, groups::TOP_FOUR.to_vec());
        cycle.step(true, &all);
        assert_eq!(cycle.current(), Plot::VonMises, "wraps round");
        // An extra plot joins after the top four.
        cycle.select(Plot::Tresca);
        cycle.select(Plot::VonMises);
        cycle.step(false, &all);
        assert_eq!(
            cycle.current(),
            Plot::Tresca,
            "extras come after mesh quality"
        );
        cycle.step(false, &all);
        assert_eq!(cycle.current(), Plot::MeshQuality);
    }

    #[test]
    fn new_results_stop_the_animation_and_count_poor_elements() {
        let mut panel = ResultsPanel::new();
        let mut view = ViewState::new();
        view.animate = true;
        panel.set_results(dummy_results(StudyId(1), "a"), &mut view);
        assert!(!view.animate);
        assert_eq!(panel.poor_elements(), Some(0));
    }
}

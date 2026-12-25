//! Compare: 2 to 4 studies side by side (`docs/UI.md`, "Compare"; owner decision
//! 2026-12-18, `docs/OPEN_QUESTIONS.md` question 8).
//!
//! The toolbar's Compare button splits the 3D view into one pane per ticked study. Every
//! pane draws its study's stored results (see [`crate::results::ResultsStore`]) with the
//! same plot and **one shared colour scale** (never a scale per pane), the cameras move
//! together ([`camera::LinkedCameras`]) and a click reads the same point in every pane
//! ([`probe::read_at`]). 2D and 3D studies can be compared; there is no difference plot.
//!
//! Compare is a view mode only: it is not saved and changes nothing in the project, so it
//! is not a command. Esc or Compare again leaves it.
//!
//! The parts that need no window (ticks, plot list, shared scale, pane views, cameras,
//! probe) are here and in the submodules, and are unit-tested; [`view`] draws the panes in
//! the window and [`screenshot`] for `simplesim --screenshot` with `SIMPLESIM_COMPARE=1`.

pub mod camera;
pub mod layout;
pub mod probe;
pub mod scale;
pub mod screenshot;
pub mod view;

use std::sync::Arc;

use glam::Vec3;
use simplesim_core::run::{PlaneFrame, Point, RunResults};
use simplesim_core::stress::FosCriterion;
use simplesim_core::{Dimension, FineModelId, PartId, Project, StudyId, StudyItem};

use crate::results::plots::{self, Plot, PlotData};
use crate::results::thin_draw::{DrawnOn, SideShown, has_sides};
use crate::results::{ResultsStore, Shape, Spin};
use crate::view3d::{ColorMap, DisplayStyle, ResultsView, SectionPlane, StandardView, ViewState};

pub use camera::LinkedCameras;
pub use probe::Reading;

/// Plots with a value per element, not per node.
fn per_element(plot: Plot) -> bool {
    matches!(plot, Plot::MeshQuality | Plot::ErrorEstimate)
}

/// Hover text of the greyed Compare button while the project has only one study.
pub const NEEDS_TWO: &str = "Needs two studies";
/// Shown when a fifth study is ticked.
pub const AT_MOST_FOUR: &str = "Compare shows at most four studies. Untick one first.";
/// Shown when the last but one study is unticked.
pub const AT_LEAST_TWO: &str = "Compare needs at least two studies.";
/// Shown in a pane whose study has no up-to-date results.
pub const RUN_TO_COMPARE: &str = "Run to compare";
/// The most panes Compare shows.
pub const MAX_PANES: usize = 4;

/// One run of a design study shown as a Compare pane (its results are in memory only; it
/// is not a study of the project).
#[derive(Debug, Clone)]
pub struct DesignRun {
    /// The pane's id: not a real study (see [`synthetic_study`]).
    pub id: StudyId,
    /// "Run 3: 500".
    pub label: String,
    /// The run's results.
    pub results: Arc<RunResults>,
}

/// The two panes of a fine model: the full run and the fine model, the same place. Panes
/// are [`DesignRun`]s; this says what else holds for them.
#[derive(Debug, Clone)]
pub struct FinePair {
    /// The fine model.
    pub model: FineModelId,
    /// Its name.
    pub name: String,
    /// The fingerprint of the fine model's run that is shown.
    pub inputs_hash: String,
    /// The lowest and highest corner of its box (mm): what of the full run is drawn.
    pub area: (Point, Point),
}

/// The id of design-run pane `k`: counted down from the largest id, which no study has.
pub fn synthetic_study(k: usize) -> StudyId {
    StudyId(u64::MAX - k as u64)
}

/// True when the project has at least two studies, so Compare can be used.
pub fn can_compare(project: &Project) -> bool {
    project.studies.len() >= 2
}

/// The studies ticked when Compare opens: the active study and the next study (in the
/// study manager's order, going round) that has results; if no other study has results,
/// simply the next study.
pub fn default_ticks(
    project: &Project,
    store: &ResultsStore,
    active: Option<StudyId>,
) -> Vec<StudyId> {
    let ids: Vec<StudyId> = project.studies.iter().map(|s| s.id).collect();
    if ids.len() < 2 {
        return ids;
    }
    let start = active
        .and_then(|a| ids.iter().position(|id| *id == a))
        .unwrap_or(0);
    let others = (1..ids.len()).map(|k| ids[(start + k) % ids.len()]);
    let next = others
        .clone()
        .find(|id| store.get(*id).is_some())
        .or_else(|| others.clone().next());
    let mut ticked = vec![ids[start]];
    ticked.extend(next);
    in_study_order(project, ticked)
}

/// Ticks or unticks `study`. At most [`MAX_PANES`] and at least two studies stay ticked;
/// a refused change returns the plain-English reason.
pub fn toggle_tick(
    project: &Project,
    ticked: &mut Vec<StudyId>,
    study: StudyId,
) -> Result<(), &'static str> {
    if let Some(i) = ticked.iter().position(|s| *s == study) {
        if ticked.len() <= 2 {
            return Err(AT_LEAST_TWO);
        }
        ticked.remove(i);
    } else {
        if ticked.len() >= MAX_PANES {
            return Err(AT_MOST_FOUR);
        }
        ticked.push(study);
        *ticked = in_study_order(project, std::mem::take(ticked));
    }
    Ok(())
}

/// `ticked` sorted as the studies are listed in the project, without studies that are gone.
fn in_study_order(project: &Project, ticked: Vec<StudyId>) -> Vec<StudyId> {
    project
        .studies
        .iter()
        .map(|s| s.id)
        .filter(|id| ticked.contains(id))
        .collect()
}

/// The view settings every pane shares (session settings of the single view).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PaneSettings {
    /// Factor-of-safety criterion.
    pub criterion: FosCriterion,
    /// Colour map.
    pub color_map: ColorMap,
    /// Spin into 3D (axisymmetric panes).
    pub spin: Spin,
    /// Show thickness (plane-stress panes).
    pub show_thickness: bool,
    /// Deformed shape on.
    pub show_deformed: bool,
    /// True when the single view shows the deformed shape at true size.
    pub true_scale: bool,
    /// The single view's scale of the deformed shape.
    pub scale: Option<f64>,
    /// Animation on, and where it is (0 to 1).
    pub animate: Option<f64>,
    /// Display style.
    pub style: DisplayStyle,
    /// Section view (not used on flat 2D panes, which a cut would hide).
    pub section: Option<SectionPlane>,
    /// Which side of the sheets every pane shows (as the single view).
    pub side: SideShown,
}

impl Default for PaneSettings {
    fn default() -> Self {
        Self {
            criterion: FosCriterion::default(),
            color_map: ColorMap::Viridis,
            spin: Spin::Off,
            show_thickness: false,
            show_deformed: false,
            true_scale: false,
            scale: None,
            animate: None,
            style: DisplayStyle::default(),
            section: None,
            side: SideShown::default(),
        }
    }
}

/// What a pane's built view was made from; when it changes the view is built again.
#[derive(Debug, Clone, PartialEq)]
struct BuiltKey {
    results: usize,
    plot: Plot,
    criterion: FosCriterion,
    shape: Shape,
    /// The side of the sheets drawn; always the highest of both where no sheet has one.
    side: SideShown,
}

/// Whether the results have sheets.
fn has_sheets(results: &RunResults) -> bool {
    results.thin.as_ref().is_some_and(|t| !t.shells.is_empty())
}

/// One study's pane.
pub struct Pane {
    /// The study shown.
    pub study: StudyId,
    /// The pane's own 3D view (camera set from [`LinkedCameras`] each frame).
    pub view: ViewState,
    /// The study's up-to-date results, if it has them.
    pub results: Option<Arc<RunResults>>,
    /// The shown plot's numbers for this study (of the 2D result for 2D studies).
    pub data: Option<PlotData>,
    /// How the result is drawn (3D, flat, spun, slab).
    pub shape: Shape,
    /// The largest displacement (mm).
    pub max_displacement: Option<f64>,
    key: Option<BuiltKey>,
    /// The drawn view with the pane's own range (the shared range is put in when drawn).
    built: Option<ResultsView>,
    /// For shells and beams: what each drawn node is on.
    on: Option<Arc<Vec<DrawnOn>>>,
    /// For a spun or slab view: the 2D node of each drawn node.
    source: Option<Arc<Vec<usize>>>,
    /// The range and colour map the view was last given.
    applied: Option<([u64; 2], ColorMap)>,
}

impl Pane {
    /// The mesh the probe reads: the drawn one for shells and beams, whose values are per
    /// drawn node.
    fn probed<'a>(&'a self, results: &'a RunResults) -> &'a simplesim_core::run::FeMesh {
        match &self.built {
            Some(b) if results.thin.is_some() => &b.mesh,
            _ => &results.mesh,
        }
    }

    fn new(study: StudyId) -> Self {
        let mut view = ViewState::new();
        view.show_symbols = false;
        Self {
            study,
            view,
            results: None,
            data: None,
            shape: Shape::Solid,
            max_displacement: None,
            key: None,
            built: None,
            on: None,
            source: None,
            applied: None,
        }
    }

    /// True for a 2D result drawn flat (its camera stays face-on in its own frame).
    pub fn is_flat(&self) -> bool {
        self.shape == Shape::Flat
    }

    /// The face-on direction of a flat pane (towards the viewer, screen up).
    pub fn face_on(&self) -> Option<(Vec3, Vec3)> {
        let frame: PlaneFrame = self.results.as_ref()?.mesh.plane?;
        self.shape.camera(&frame)
    }

    /// Centre and radius (mm) of what the pane draws, undeformed.
    pub fn bounds(&self) -> Option<(Vec3, f32)> {
        let nodes = &self.built.as_ref()?.mesh.nodes;
        let (lo, hi) = simplesim_core::run::bounds_of(nodes)?;
        let v = |p: Point| Vec3::new(p[0] as f32, p[1] as f32, p[2] as f32);
        let (lo, hi) = (v(lo), v(hi));
        Some(((lo + hi) * 0.5, ((hi - lo).length() * 0.5).max(1e-6)))
    }

    /// The part or set of beams that a drawn node of shells and beams belongs to.
    fn body(&self, node: usize) -> Option<StudyItem> {
        match *self.on.as_ref()?.get(node)? {
            DrawnOn::Sheet(part, _) => Some(StudyItem::Part(part)),
            DrawnOn::Beam(frame, ..) => Some(StudyItem::Frame(frame)),
            DrawnOn::Mesh => (self.results.as_ref()?.mesh.parts.iter())
                .find(|p| p.nodes.contains(&node))
                .map(|p| StudyItem::Part(p.keys.part)),
        }
    }

    /// What the pane reads at `point`. Where bodies touch, that of `body` (the one clicked) is
    /// read when this pane has it; `part` does the same for results of solids only.
    fn read(&self, point: Point, part: Option<PartId>, body: Option<StudyItem>) -> Reading {
        let (Some(results), Some(data)) = (&self.results, &self.data) else {
            return Reading::Outside;
        };
        let own: Option<Vec<f64>> = body
            .filter(|b| (0..data.values.len()).any(|n| self.body(n) == Some(*b)))
            .map(|b| {
                (data.values.iter().enumerate())
                    .map(|(n, v)| {
                        if self.body(n) == Some(b) {
                            *v
                        } else {
                            f64::NAN
                        }
                    })
                    .collect()
            });
        probe::read_at(
            self.probed(results),
            results.dimension,
            own.as_deref().unwrap_or(&data.values),
            point,
            part,
        )
    }

    /// The position of a drawn node where it is drawn (deformed by `scale` if given).
    fn drawn_position(&self, node: usize, scale: Option<f64>) -> Option<Point> {
        let built = self.built.as_ref()?;
        let p = *built.mesh.nodes.get(node)?;
        let d = scale
            .and_then(|s| built.displacement.get(node).map(|u| u.map(|c| c * s)))
            .unwrap_or([0.0; 3]);
        Some([p[0] + d[0], p[1] + d[1], p[2] + d[2]])
    }
}

/// The probe of Compare: the point that was clicked and what every pane reads there.
#[derive(Debug, Clone, PartialEq)]
pub struct CompareProbe {
    /// The study whose pane was clicked.
    pub clicked: StudyId,
    /// The world point every other pane reads (mm, undeformed).
    pub point: Point,
    /// Where the clicked pane drew its marker (the hit on the drawn surface).
    pub hit: Point,
    /// Each ticked study's reading, in pane order.
    pub readings: Vec<(StudyId, Reading)>,
}

/// Compare mode: which studies are ticked, the chosen plot, the panes, cameras and probe.
pub struct CompareState {
    on: bool,
    ticked: Vec<StudyId>,
    plot: Plot,
    /// A short note in the bar (a refused tick).
    pub note: Option<String>,
    /// The panes, one per ticked study in study order.
    pub panes: Vec<Pane>,
    /// The linked cameras.
    pub cameras: LinkedCameras,
    /// Fit every pane on the next frame.
    pub fit_pending: bool,
    /// The shared colour range of the shown plot, once a pane has results.
    pub shared_range: Option<[f64; 2]>,
    /// The deformed-shape scale every pane uses.
    pub deform_scale: f64,
    probe: Option<CompareProbe>,
    /// "Smooth view changes" and the window's clock (seconds), set each frame by the app.
    motion: (bool, f64),
    /// Runs of a design study instead of studies (`enter_design`).
    design: Option<Vec<DesignRun>>,
    /// The two panes are those of a fine model (`enter_fine`).
    fine: Option<FinePair>,
    /// The side of the sheets the panes were last built with.
    side: SideShown,
}

impl Default for CompareState {
    fn default() -> Self {
        Self {
            on: false,
            ticked: Vec::new(),
            plot: Plot::VonMises,
            note: None,
            panes: Vec::new(),
            cameras: LinkedCameras::new(crate::view3d::Camera::default()),
            fit_pending: false,
            shared_range: None,
            deform_scale: 1.0,
            motion: (false, 0.0),
            probe: None,
            design: None,
            fine: None,
            side: SideShown::default(),
        }
    }
}

impl CompareState {
    /// True while Compare is shown.
    pub fn is_on(&self) -> bool {
        self.on
    }

    /// The ticked studies, in study order.
    pub fn ticked(&self) -> &[StudyId] {
        &self.ticked
    }

    /// The plot every pane shows.
    pub fn plot(&self) -> Plot {
        self.plot
    }

    /// The title of the one colour bar: with sheets in a pane it says which side is shown,
    /// in the words of the Results tab.
    pub fn legend_title(&self, criterion: FosCriterion) -> String {
        let results = || self.panes.iter().filter_map(|p| p.results.as_deref());
        crate::results::side_title(
            plots::legend_title(self.plot, criterion),
            self.plot,
            self.side,
            results().any(has_sheets),
            results().any(|r| !r.mesh.tets.is_empty()),
        )
    }

    /// The probe, if one is placed.
    pub fn probe(&self) -> Option<&CompareProbe> {
        self.probe.as_ref()
    }

    /// Opens Compare with the default ticks, the plot of the single view (von Mises when
    /// that plot does not apply to every ticked study) and the cameras looking the way
    /// `start` looks.
    pub fn enter(
        &mut self,
        project: &Project,
        store: &ResultsStore,
        active: Option<StudyId>,
        (plot, criterion): (Plot, FosCriterion),
        start: crate::view3d::Camera,
    ) {
        *self = Self {
            on: true,
            ticked: default_ticks(project, store, active),
            plot,
            cameras: LinkedCameras::new(start),
            fit_pending: true,
            ..Self::default()
        };
        if !self.plots(project, store, criterion).contains(&plot) {
            self.plot = Plot::VonMises;
        }
    }

    /// Opens Compare with runs of a design study (2 to [`MAX_PANES`]) instead of studies.
    /// The runs' results are in memory only; the tick boxes are not used.
    pub fn enter_design(
        &mut self,
        runs: Vec<DesignRun>,
        (plot, _criterion): (Plot, FosCriterion),
        start: crate::view3d::Camera,
    ) {
        let plot = if runs.iter().all(|r| plot.applies_to(r.results.dimension)) {
            plot
        } else {
            Plot::VonMises
        };
        *self = Self {
            on: true,
            ticked: runs.iter().map(|r| r.id).collect(),
            plot,
            cameras: LinkedCameras::new(start),
            fit_pending: true,
            design: Some(runs),
            ..Self::default()
        };
    }

    /// Opens Compare with the full run and a fine model of the same place.
    pub fn enter_fine(
        &mut self,
        pair: FinePair,
        runs: Vec<DesignRun>,
        plot: Plot,
        start: crate::view3d::Camera,
    ) {
        // A plot with a value per element cannot be cut to the box.
        let plot = if per_element(plot) {
            Plot::VonMises
        } else {
            plot
        };
        self.enter_design(runs, (plot, FosCriterion::default()), start);
        self.fine = Some(pair);
    }

    /// The fine model whose two panes are shown.
    pub fn fine_pair(&self) -> Option<&FinePair> {
        self.fine.as_ref()
    }

    /// The design runs shown, when Compare shows runs of a design study.
    pub fn design_runs(&self) -> Option<&[DesignRun]> {
        self.design.as_deref()
    }

    /// Leaves Compare and frees the panes (their meshes and drawing buffers).
    pub fn leave(&mut self) {
        *self = Self::default();
    }

    /// Ticks or unticks a study (the bar's tick boxes). A refusal is kept in
    /// [`CompareState::note`].
    pub fn toggle(&mut self, project: &Project, study: StudyId) {
        if self.design.is_some() {
            self.note = Some("Pick other runs in the Design study window.".into());
            return;
        }
        match toggle_tick(project, &mut self.ticked, study) {
            Ok(()) => {
                self.note = None;
                self.probe = None;
                self.fit_pending = true;
            }
            Err(reason) => self.note = Some(reason.to_string()),
        }
    }

    /// Chooses the plot every pane shows.
    pub fn set_plot(&mut self, plot: Plot) {
        if plot != self.plot {
            self.plot = plot;
            self.probe = None;
        }
    }

    /// Steps the plot every pane shows to the next (or previous) one in the same order the
    /// Results tab cycles, among the `available` plots. Does nothing when none applies.
    pub fn step_plot(&mut self, forward: bool, available: &[Plot]) {
        let list: Vec<Plot> = crate::results::groups::cycle_order()
            .into_iter()
            .filter(|p| available.contains(p))
            .collect();
        let n = list.len();
        if n == 0 {
            return;
        }
        let next = match list.iter().position(|p| *p == self.plot) {
            Some(i) if forward => list[(i + 1) % n],
            Some(i) => list[(i + n - 1) % n],
            None => list[0],
        };
        self.set_plot(next);
    }

    /// Removes the probe.
    pub fn clear_probe(&mut self) {
        self.probe = None;
    }

    /// The plots every ticked study can show (see [`scale::common_plots`]); the factor of
    /// safety only when every study with results has the strengths `criterion` needs.
    pub fn plots(
        &self,
        project: &Project,
        store: &ResultsStore,
        criterion: FosCriterion,
    ) -> Vec<Plot> {
        let dims: Vec<Dimension> = match &self.design {
            Some(runs) => runs.iter().map(|r| r.results.dimension).collect(),
            None => self
                .ticked
                .iter()
                .filter_map(|id| project.study(*id).map(|s| s.dimension))
                .collect(),
        };
        let fos_ok = match &self.design {
            Some(runs) => runs
                .iter()
                .all(|r| r.results.check_strengths(criterion).is_ok()),
            None => self.ticked.iter().all(|id| {
                store
                    .get(*id)
                    .is_none_or(|r| r.results.check_strengths(criterion).is_ok())
            }),
        };
        let mut plots = scale::common_plots(&dims, fos_ok);
        if self.fine.is_some() {
            plots.retain(|p| !per_element(*p));
        }
        plots
    }

    /// Once per frame: matches the panes to the ticked studies, builds each pane's plot
    /// from its study's up-to-date results, works out the shared colour range and gives
    /// it to every pane, and passes on the shared view settings. Only changes a pane's
    /// view when something changed.
    pub fn sync(&mut self, project: &Project, store: &ResultsStore, settings: &PaneSettings) {
        if self.design.is_none() {
            self.ticked = in_study_order(project, std::mem::take(&mut self.ticked));
        }
        // A newly ticked study may not have the shown plot (hoop stress next to a 3D study).
        if !self
            .plots(project, store, settings.criterion)
            .contains(&self.plot)
        {
            self.set_plot(Plot::VonMises);
        }
        let mut old = std::mem::take(&mut self.panes);
        for study in &self.ticked {
            let pane = match old.iter().position(|p| p.study == *study) {
                Some(i) => old.swap_remove(i),
                None => Pane::new(*study),
            };
            self.panes.push(pane);
        }
        self.side = settings.side;
        let plot = self.plot;
        let design = self.design.clone();
        let area = self.fine.as_ref().map(|f| f.area);
        for (index, pane) in self.panes.iter_mut().enumerate() {
            // The full run of a fine model's pair is drawn in the box only.
            let crop = area.filter(|_| index == 0);
            let fresh = match &design {
                Some(runs) => runs
                    .iter()
                    .find(|r| r.id == pane.study)
                    .map(|r| Arc::clone(&r.results)),
                None => store
                    .is_fresh(project, pane.study)
                    .then(|| store.get(pane.study).map(|r| Arc::clone(&r.results)))
                    .flatten(),
            };
            let key = fresh.as_ref().map(|r| {
                let shape = Shape::choose(r.dimension, settings.spin, settings.show_thickness);
                BuiltKey {
                    results: Arc::as_ptr(r) as usize,
                    plot,
                    criterion: settings.criterion,
                    shape,
                    side: if has_sheets(r) && has_sides(plot) {
                        settings.side
                    } else {
                        SideShown::default()
                    },
                }
            });
            if key == pane.key {
                continue;
            }
            pane.key = key.clone();
            pane.applied = None;
            pane.results = fresh;
            pane.data = None;
            pane.built = None;
            pane.on = None;
            pane.source = None;
            pane.max_displacement = None;
            pane.shape = key.as_ref().map_or(Shape::Solid, |k| k.shape);
            if let (Some(r), Some(k)) = (&pane.results, &key) {
                pane.data = scale::pane_data(r, k.plot, k.criterion);
                // Shells and beams: what is drawn and its numbers, over its own nodes, made
                // with the project's materials as the single view does.
                let thin = r.thin.is_some().then(|| {
                    crate::results::thin_draw::draw(
                        r,
                        &crate::results::thin_draw::Materials::of(project, r),
                        k.plot,
                        k.criterion,
                        settings.color_map,
                        None,
                        k.side,
                        &crate::results::thin_draw::Shown::all(),
                    )
                });
                if let Some(drawn) = &thin {
                    pane.data = drawn.as_ref().map(|d| d.data.clone());
                    pane.on = drawn.as_ref().map(|d| Arc::clone(&d.on));
                }
                pane.max_displacement = scale::max_displacement(r);
                let flat = match thin {
                    Some(drawn) => drawn.map(|d| d.view),
                    None => plots::build_view(r, k.plot, k.criterion, settings.color_map),
                };
                if let Some(flat) = flat {
                    let mut shaped = crate::results::plane2d::shaped_view(flat, k.shape);
                    if let Some((lo, hi)) = crop {
                        shaped.view = crate::fine::crop::crop(&shaped.view, lo, hi);
                        // The scale and the numbers are those of what is drawn.
                        if let Some(data) = &mut pane.data {
                            scale::keep_drawn(k.plot, data, &shaped.view);
                        }
                        pane.max_displacement = (shaped.view.displacement.iter())
                            .map(|u| u.iter().map(|c| c * c).sum::<f64>().sqrt())
                            .reduce(f64::max);
                    }
                    pane.built = Some(shaped.view);
                    pane.source = shaped.source;
                }
            }
            // The probe was read from the old results.
            self.probe = None;
        }

        let shared = scale::shared_range(
            self.panes
                .iter()
                .filter_map(|p| p.data.as_ref())
                .map(|d| d.range),
        );
        self.shared_range = shared;
        self.deform_scale = if settings.true_scale {
            1.0
        } else if let Some(scale) = settings.scale.filter(|_| self.fine.is_some()) {
            // As the single view shows the fine area.
            scale
        } else {
            self.panes
                .iter()
                .filter_map(|p| p.results.as_ref())
                .map(|r| plots::rounded_scale(plots::suggested_scale(r)))
                .reduce(f64::min)
                .unwrap_or(1.0)
        };

        for pane in &mut self.panes {
            let wanted = shared.map(|r| (r.map(f64::to_bits), settings.color_map));
            match (&pane.built, shared) {
                (Some(built), Some(range)) => {
                    if pane.applied != wanted {
                        let mut view = built.clone();
                        view.range = range;
                        view.color_map = settings.color_map;
                        pane.view.set_results(Some(view));
                        pane.applied = wanted;
                    }
                }
                _ => {
                    if pane.view.showing_results() {
                        pane.view.set_results(None);
                    }
                    pane.applied = None;
                }
            }
            let flat = pane.is_flat();
            let view = &mut pane.view;
            view.flat = flat;
            view.style = settings.style;
            view.show_symbols = false;
            view.show_deformed = settings.show_deformed;
            view.deform_scale = self.deform_scale;
            view.animate = settings.animate.is_some();
            view.animation_phase = settings.animate.unwrap_or(0.0);
            let section = settings.section.filter(|_| !flat);
            view.section_on = section.is_some();
            if let Some(plane) = section {
                view.section = plane;
            }
        }
    }

    /// Fits the shared 3D camera round every 3D pane, and each flat 2D pane face-on round
    /// its own shape: on entering, after a tick change, after F, or when a pane first has
    /// results. `aspects` are the panes' width / height, in pane order.
    /// Then starts or moves along a glide of the shared camera; returns true while it
    /// glides (draw again).
    pub fn fit_cameras(&mut self, aspects: &[f32]) -> bool {
        if self.fit_pending {
            self.cameras.shared_fitted = false;
            self.cameras.forget_flat();
            self.fit_pending = false;
        }
        let solid: Vec<(Vec3, f32)> = self
            .panes
            .iter()
            .filter(|p| !p.is_flat())
            .filter_map(Pane::bounds)
            .collect();
        if !self.cameras.shared_fitted
            && let Some(aspect) = aspects.first()
            && !solid.is_empty()
        {
            self.cameras.fit_shared(&solid, *aspect);
        }
        for (pane, aspect) in self.panes.iter().zip(aspects) {
            if pane.is_flat()
                && !self.cameras.has_flat(pane.study)
                && let (Some(dir), Some(bounds)) = (pane.face_on(), pane.bounds())
            {
                self.cameras.fit_flat(pane.study, dir, bounds, *aspect);
            }
        }
        let (smooth, now) = self.motion;
        self.cameras.advance_glide(now, smooth)
    }

    /// Stops the panes' glide at once (a click or drag in a pane).
    pub fn stop_glide(&mut self) {
        let cameras = &mut self.cameras;
        cameras.glide.stop(&mut cameras.shared);
    }

    /// Sets "Smooth view changes" and the window's clock (seconds) for this frame. Called
    /// by the app every frame.
    pub fn set_motion(&mut self, smooth: bool, now: f64) {
        self.motion = (smooth, now);
    }

    /// F (or Fit) in Compare: fits every pane again; the 3D panes glide there together
    /// when "Smooth view changes" is on (flat 2D panes are fitted at once).
    pub fn glide_to_fit(&mut self) {
        self.cameras.begin_glide();
        self.fit_pending = true;
    }

    /// Ctrl+1 to Ctrl+7 in Compare: the 3D panes turn to a standard view and every pane is
    /// fitted again; the 3D panes glide there together when "Smooth view changes" is on.
    pub fn show_view(&mut self, view: StandardView) {
        self.cameras.show_view(view);
        self.fit_pending = true;
    }

    /// Gives each pane's view its camera from the linked cameras (before drawing it).
    pub fn place_cameras(&mut self) {
        for pane in &mut self.panes {
            pane.view.camera = self.cameras.camera(pane.study, pane.is_flat());
            // The cameras are fitted by `fit_cameras`, not by each pane.
            pane.view.fit_done();
        }
    }

    /// A click in the pane of `study` hit drawn node `node` at `hit` (`value`: the value
    /// at the point when it is on a section's cut face). Reads the same point in every
    /// pane: the clicked pane its own value; every other pane at the point (the clicked
    /// node's place, or the point itself on a cut face when the shape is not deformed).
    pub fn probe_click(&mut self, study: StudyId, node: usize, hit: Point, value: Option<f64>) {
        let Some(clicked) = self.panes.iter().find(|p| p.study == study) else {
            return;
        };
        let Some(data) = &clicked.data else {
            return;
        };
        // A fine model's pair: both panes read the same place of the part.
        if self.fine.is_some() {
            let scale = clicked.view.drawn_scale().unwrap_or(0.0);
            let drawn = clicked.built.as_ref();
            let moved = (drawn.and_then(|b| b.displacement.get(node)))
                .map_or([0.0; 3], |u| u.map(|c| c * scale));
            let point = std::array::from_fn(|k| hit[k] - moved[k]);
            self.probe_point(point);
            if let Some(probe) = &mut self.probe {
                probe.hit = hit;
            }
            return;
        }
        let deformed = clicked.view.drawn_scale().is_some();
        let own_node = match &clicked.source {
            Some(source) => match source.get(node) {
                Some(n) => *n,
                None => return,
            },
            None => node,
        };
        let Some(own_value) = value.or_else(|| data.values.get(own_node).copied()) else {
            return;
        };
        let point = match value {
            Some(_) if !deformed => hit,
            _ => match clicked.drawn_position(node, None) {
                Some(p) => p,
                None => return,
            },
        };
        let part = clicked.results.as_ref().and_then(|r| {
            let own = r.mesh.parts.iter().find(|p| p.nodes.contains(&own_node));
            own.map(|p| p.keys.part)
        });
        // Shells and beams have no ranges of nodes per part in what is drawn.
        let body = clicked.body(node);
        let readings = self
            .panes
            .iter()
            .map(|p| {
                let reading = if p.study == study {
                    Reading::Value {
                        node: own_node,
                        value: own_value,
                        distance: 0.0,
                        far: false,
                    }
                } else {
                    p.read(point, part, body)
                };
                (p.study, reading)
            })
            .collect();
        self.probe = Some(CompareProbe {
            clicked: study,
            point,
            hit,
            readings,
        });
    }

    /// Reads a world point in every pane (the screenshot hook `SIMPLESIM_COMPARE_PROBE`):
    /// like a click, but no pane is the clicked one.
    pub fn probe_point(&mut self, point: Point) {
        let readings = self
            .panes
            .iter()
            .map(|p| (p.study, p.read(point, None, None)))
            .collect();
        self.probe = Some(CompareProbe {
            clicked: StudyId(0),
            point,
            hit: point,
            readings,
        });
    }

    /// The line under the panes: "1: 152 MPa · 2: 149 MPa".
    pub fn probe_line(&self) -> Option<String> {
        let probe = self.probe.as_ref()?;
        let parts: Vec<String> = probe
            .readings
            .iter()
            .enumerate()
            .map(|(i, (_, r))| probe::reading_text(i + 1, self.plot, r))
            .collect();
        Some(parts.join(" \u{b7} "))
    }

    /// Where each pane draws the probe marker and its label: the clicked pane at the hit,
    /// the others at the node they read (deformed as drawn). `None` for a pane that read
    /// nothing.
    pub fn probe_marker(&self, index: usize) -> Option<(Point, String)> {
        let probe = self.probe.as_ref()?;
        let pane = self.panes.get(index)?;
        let (_, reading) = probe.readings.iter().find(|(s, _)| *s == pane.study)?;
        let text = probe::reading_text(index + 1, self.plot, reading);
        // One camera and the same place: both panes mark the point that was clicked.
        if pane.study == probe.clicked || self.fine.is_some() {
            return Some((probe.hit, text));
        }
        let Reading::Value { node, .. } = reading else {
            return None;
        };
        let results = pane.results.as_ref()?;
        if results.mesh.is_2d() && !pane.is_flat() {
            // Spun or slab: the 2D node lies in the section plane, maybe far round the
            // axis from the point; the point itself is where this pane reads.
            return Some((probe.point, text));
        }
        // Where the pane draws the node it read: for shells and beams that node is one of
        // the drawing, not of the mesh.
        let at = pane.drawn_position(*node, pane.view.drawn_scale())?;
        Some((at, text))
    }
}

#[cfg(test)]
mod tests;

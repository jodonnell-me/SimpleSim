//! The Mesh editor: element choice (Draft Tet4 / High quality Tet10), an overall size
//! slider (Coarse to Fine, centre = Automatic) and, in Advanced mode, local sizes: on
//! faces (edges in a 2D study), in a ball (a circle in 2D) or in a box (a rectangle).
//! OK sets the study's mesh settings with one `SetMeshSettings`; the minimum size and
//! the curvature setting are kept.
//!
//! The listed local sizes are drawn in the view while the editor is open: faces and
//! edges are tinted (the picks of the editor), balls and boxes are drawn as outlines
//! (see [`draw_overlay`]). Ball and box corners are typed; dragging handles in the view
//! is not built.

use std::collections::BTreeSet;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use egui::{Color32, DragValue, Painter, Pos2, RichText, Slider, Stroke, Ui};
use simplesim_core::{
    Command, DisplayUnits, EdgeId, ElementOrder, FaceId, MeshControl, MeshRegion, MeshSettings,
    MeshSize, PartId, Project, Quantity, SectionId, Study, Target, Vec3,
};

use super::mesh_adaptive::AdaptiveDraft;
use super::section::BgJob;
use super::{Click, HelpArea, Verdict, header};
use crate::settings::UiMode;
use crate::summary::fmt_number;

/// Slider factor at the Coarse end (elements this many times the automatic size).
pub const COARSEST: f64 = 3.0;
/// Slider factor at the Fine end.
pub const FINEST: f64 = 0.25;
/// Slider position of the automatic size (the centre).
pub const CENTRE: f64 = 0.5;
/// How close to the centre the slider snaps to Automatic.
const SNAP: f64 = 0.015;
/// Growth a new local size starts with (1.1 fine ... 2 fast).
const DEFAULT_GROWTH: f64 = 1.3;

/// Colours of the local sizes (swatch in the list, outline in the view).
const COLOURS: [Color32; 6] = [
    Color32::from_rgb(38, 90, 200),
    Color32::from_rgb(232, 120, 16),
    Color32::from_rgb(120, 50, 170),
    Color32::from_rgb(30, 150, 80),
    Color32::from_rgb(200, 40, 60),
    Color32::from_rgb(20, 150, 160),
];

/// The factor of the automatic size at slider position `s` (0 = Coarse, 1 = Fine),
/// logarithmic on both sides of the centre: [`COARSEST`] at 0, 1 at [`CENTRE`] and
/// [`FINEST`] at 1.
pub fn slider_factor(s: f64) -> f64 {
    let s = s.clamp(0.0, 1.0);
    if s <= CENTRE {
        COARSEST.powf((CENTRE - s) / CENTRE)
    } else {
        FINEST.powf((s - CENTRE) / (1.0 - CENTRE))
    }
}

/// The slider position of a factor of the automatic size, or `None` outside the range
/// [`FINEST`] to [`COARSEST`]. The inverse of [`slider_factor`].
pub fn factor_slider(f: f64) -> Option<f64> {
    if !(f.is_finite() && f > 0.0) {
        return None;
    }
    let eps = 1e-9;
    if f > COARSEST * (1.0 + eps) || f < FINEST * (1.0 - eps) {
        None
    } else if f >= 1.0 {
        Some(CENTRE - CENTRE * f.ln() / COARSEST.ln())
    } else {
        Some(CENTRE + (1.0 - CENTRE) * f.ln() / FINEST.ln())
    }
}

/// Three significant figures, so a slider size reads and stores as a plain number.
fn round3(v: f64) -> f64 {
    if v <= 0.0 || !v.is_finite() {
        return v;
    }
    let p = 10f64.powf(v.log10().floor() - 2.0);
    (v / p).round() * p
}

/// What one local size acts on.
#[derive(Debug, Clone, PartialEq)]
pub enum DraftRegion {
    /// Picked faces (3D).
    Faces(BTreeSet<FaceId>),
    /// Picked edges of the 2D shape.
    Edges(BTreeSet<EdgeId>),
    /// A face or edge group, kept as it is (not edited here).
    Group(Target),
    /// A ball (a circle in 2D): centre and radius (mm).
    Ball {
        /// Centre (mm).
        centre: [f64; 3],
        /// Radius (mm).
        radius: f64,
    },
    /// A box (a rectangle in 2D): corners (mm).
    Box {
        /// Smallest corner (mm).
        min: [f64; 3],
        /// Largest corner (mm).
        max: [f64; 3],
    },
}

/// One local size being edited.
#[derive(Debug, Clone, PartialEq)]
pub struct Draft {
    /// Where it applies.
    pub region: DraftRegion,
    /// The part whose faces these are (a size on faces only).
    pub part: Option<PartId>,
    /// Element size there (mm).
    pub size: f64,
    /// Growth away from it.
    pub growth: f64,
}

impl Draft {
    fn from_control(c: &MeshControl) -> Self {
        let region = match &c.region {
            MeshRegion::Target {
                target: Target::Faces { faces, .. },
            } => DraftRegion::Faces(faces.iter().copied().collect()),
            MeshRegion::Target {
                target: Target::Edges { edges, .. },
            } => DraftRegion::Edges(edges.iter().copied().collect()),
            MeshRegion::Target { target } => DraftRegion::Group(target.clone()),
            MeshRegion::Sphere { centre, radius } => DraftRegion::Ball {
                centre: centre.to_array(),
                radius: *radius,
            },
            MeshRegion::Box { min, max } => DraftRegion::Box {
                min: min.to_array(),
                max: max.to_array(),
            },
        };
        let part = match &c.region {
            MeshRegion::Target {
                target: Target::Faces { part, .. },
            } => Some(*part),
            _ => None,
        };
        Self {
            region,
            part,
            size: c.size,
            growth: c.growth,
        }
    }

    /// Plain-English name for the list: "Faces: 2 faces", "Ball at (40, 0, 10) r 8 mm".
    pub fn label(&self, units: DisplayUnits, two_d: bool) -> String {
        let u = units.unit_label(Quantity::Length);
        let n = |v: f64| fmt_number(units.to_display(Quantity::Length, v));
        match &self.region {
            DraftRegion::Faces(f) => match f.len() {
                0 => "Faces: none picked yet".into(),
                1 => "Faces: 1 face".into(),
                k => format!("Faces: {k} faces"),
            },
            DraftRegion::Edges(e) => match e.len() {
                0 => "Edges: none picked yet".into(),
                1 => "Edges: 1 edge".into(),
                k => format!("Edges: {k} edges"),
            },
            DraftRegion::Group(Target::FaceGroup { .. }) => "Faces: a face group".into(),
            DraftRegion::Group(_) => "Edges: an edge group".into(),
            DraftRegion::Ball { centre, radius } => format!(
                "{} at ({}, {}, {}) r {} {u}",
                if two_d { "Circle" } else { "Ball" },
                n(centre[0]),
                n(centre[1]),
                n(centre[2]),
                n(*radius)
            ),
            DraftRegion::Box { min, max } => format!(
                "{} ({},{},{})-({},{},{})",
                if two_d { "Rectangle" } else { "Box" },
                n(min[0]),
                n(min[1]),
                n(min[2]),
                n(max[0]),
                n(max[1]),
                n(max[2])
            ),
        }
    }
}

/// The last element estimate asked for and its answer (made on another thread because
/// opening the part in Gmsh takes a moment and may have to wait for a run).
#[derive(Debug, Clone, Default)]
struct Estimate {
    /// The settings (as text) the running or last job was for.
    key: String,
    /// The answer of the job, once it has one.
    slot: Arc<Mutex<Option<Result<usize, String>>>>,
    /// The last good count.
    shown: Option<usize>,
    /// A job is running (only one at a time).
    running: bool,
}

/// The automatic size being read from the part on another thread.
#[derive(Default)]
struct AutoJob(Option<BgJob<Result<Vec<f64>, String>>>);

impl std::fmt::Debug for AutoJob {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "AutoJob({})",
            if self.0.is_some() { "running" } else { "idle" }
        )
    }
}

/// What an automatic size was read for: the CAD file and the body of it.
fn auto_key(part: &simplesim_core::Part) -> String {
    format!("{}:{:?}", part.step.sha256, part.body)
}

/// Automatic sizes already read, by [`auto_key`].
fn auto_cache() -> &'static Mutex<HashMap<String, f64>> {
    static CACHE: OnceLock<Mutex<HashMap<String, f64>>> = OnceLock::new();
    CACHE.get_or_init(Mutex::default)
}

/// The state of the Mesh editor.
#[derive(Debug)]
pub struct MeshEditor {
    /// The element order chosen.
    pub element: ElementOrder,
    /// The overall size as stored when the editor opened. It stays what OK sets until the
    /// user moves the slider or types (`touched`), so OK without edits changes nothing.
    pub stored: MeshSize,
    /// The user changed the overall size.
    pub touched: bool,
    /// Slider position, 0 (Coarse) to 1 (Fine); [`CENTRE`] is Automatic.
    pub slider: f64,
    /// "Type a size instead" is on.
    pub typed: bool,
    /// The typed size, as the user sees it (display units).
    pub typed_text: String,
    /// The automatic size (mm), when known: the slider's reference.
    pub auto_size: Option<f64>,
    /// Every part's own automatic size (mm), in the order of the study's parts. The
    /// mesher gives each part its own; [`Self::auto_size`] is the finest of them.
    pub auto_each: Vec<f64>,
    /// The automatic size is only the plain rule (2D studies).
    pub auto_is_approximate: bool,
    /// Shells have draft elements (high quality at the start, unlike solids).
    pub draft_shells: bool,
    /// Adaptive meshing: the tick box and its limits.
    pub adaptive: AdaptiveDraft,
    /// The local sizes.
    pub drafts: Vec<Draft>,
    /// The local size being edited.
    pub selected: Option<usize>,
    /// The study is 2D.
    pub two_d: bool,
    /// The study's part (3D) for face picks.
    pub part: Option<PartId>,
    /// The study's 2D shape for edge picks.
    pub section: Option<SectionId>,
    /// A point near the part, where a new ball or box starts (mm).
    pub anchor: [f64; 3],
    estimate: Estimate,
    auto_job: AutoJob,
}

impl MeshEditor {
    /// The editor showing the study's current mesh settings. The automatic size is not
    /// known yet: call [`Self::set_auto_size`].
    pub fn new(project: &Project, study: &Study) -> Self {
        let settings = project
            .mesh_cell(study.mesh_cell)
            .map(|c| c.settings.clone())
            .unwrap_or_default();
        let units = project.display_units;
        let (typed, typed_text) = match settings.size {
            MeshSize::Value { size } => {
                (true, fmt_number(units.to_display(Quantity::Length, size)))
            }
            MeshSize::Auto => (false, String::new()),
        };
        let mut editor = Self {
            element: settings.element,
            draft_shells: settings.draft_shells,
            stored: settings.size,
            touched: false,
            slider: CENTRE,
            typed,
            typed_text,
            auto_size: None,
            auto_each: Vec::new(),
            auto_is_approximate: false,
            adaptive: AdaptiveDraft::new(settings.adaptive),
            drafts: settings.controls.iter().map(Draft::from_control).collect(),
            selected: None,
            two_d: study.dimension.is_2d(),
            part: study.part,
            section: study.section,
            anchor: [0.0; 3],
            estimate: Estimate::default(),
            auto_job: AutoJob::default(),
        };
        if editor.two_d
            && let Some((origin, _)) = study
                .section
                .and_then(|s| project.section(s))
                .and_then(|s| project.section_plane(s))
        {
            editor.anchor = origin.to_array();
        }
        editor
    }

    /// Tells the editor the automatic size (mm). A stored size within the slider's range
    /// (3 times coarser to 4 times finer) is shown on the slider; the stored size itself is
    /// not changed (see [`Self::stored`]).
    pub fn set_auto_size(&mut self, auto: Option<f64>, approximate: bool) {
        self.auto_size = auto.filter(|a| *a > 0.0 && a.is_finite());
        self.auto_is_approximate = approximate;
        if self.touched {
            return;
        }
        if let Some(a) = self.auto_size {
            match self.stored {
                MeshSize::Value { size } => {
                    if let Some(s) = factor_slider(size / a) {
                        self.slider = s;
                        self.typed = false;
                    }
                }
                MeshSize::Auto => self.slider = CENTRE,
            }
        }
    }

    /// Starts reading the automatic size of every part of the study on another thread
    /// (the answer is picked up by [`Self::poll_auto`]); sizes read before for the same
    /// CAD files are used at once.
    pub fn start_auto(&mut self, parts: &[simplesim_core::Part]) {
        if let Ok(cache) = auto_cache().lock()
            && let Some(sizes) = (parts.iter())
                .map(|p| cache.get(&auto_key(p)).copied())
                .collect::<Option<Vec<_>>>()
        {
            self.set_auto_sizes(sizes);
            return;
        }
        let parts = parts.to_vec();
        self.auto_job = AutoJob(BgJob::start("auto-size", move || {
            (parts.iter())
                .map(|part| {
                    let size =
                        simplesim_mesh::automatic_element_size(part).map_err(|e| e.to_string())?;
                    if let Ok(mut c) = auto_cache().lock() {
                        c.insert(auto_key(part), size);
                    }
                    Ok(size)
                })
                .collect()
        }));
    }

    /// Tells the editor every part's own automatic size (mm). The slider is measured from
    /// the finest, so that a finer size is finer in every part.
    fn set_auto_sizes(&mut self, sizes: Vec<f64>) {
        let finest = sizes.iter().copied().reduce(f64::min);
        self.auto_each = sizes;
        self.set_auto_size(finest, false);
    }

    /// The automatic size as text: one value, or the finest to the coarsest part's.
    fn auto_text(&self, units: DisplayUnits, auto: f64) -> String {
        let show = |v: f64| fmt_number(units.to_display(Quantity::Length, v));
        let coarsest = self.auto_each.iter().copied().fold(auto, f64::max);
        if show(coarsest) == show(auto) {
            show(auto)
        } else {
            format!("{} to {}", show(auto), show(coarsest))
        }
    }

    /// Picks up the automatic size when its thread has finished. True while it is still
    /// being read.
    pub fn poll_auto(&mut self) -> bool {
        let Some(job) = &self.auto_job.0 else {
            return false;
        };
        match job.poll() {
            Ok(None) => true,
            Ok(Some(r)) => {
                self.auto_job = AutoJob(None);
                match r {
                    Ok(sizes) => self.set_auto_sizes(sizes),
                    Err(_) => self.set_auto_size(None, false),
                }
                false
            }
            Err(()) => {
                self.auto_job = AutoJob(None);
                false
            }
        }
    }

    /// Where a new ball or box starts (mm), for example the middle of the part.
    pub fn set_anchor(&mut self, anchor: [f64; 3]) {
        self.anchor = anchor;
    }

    /// Shows `n` as the element estimate without working it out (for screenshots).
    pub(crate) fn preset_estimate(&mut self, n: usize) {
        self.estimate.shown = Some(n);
    }

    fn typed_size_mm(&self, units: DisplayUnits) -> Option<f64> {
        let v = super::value_of(&self.typed_text)?;
        let mm = units.from_display(Quantity::Length, v);
        (mm > 0.0).then_some(mm)
    }

    /// The overall size the editor stands for: `Auto` at the centre of the slider.
    pub fn overall(&self, units: DisplayUnits) -> Result<MeshSize, String> {
        if !self.touched {
            return Ok(self.stored);
        }
        if self.typed {
            return self
                .typed_size_mm(units)
                .map(|size| MeshSize::Value { size })
                .ok_or_else(|| "Type an element size above zero.".to_owned());
        }
        match self.auto_size {
            Some(auto) if (self.slider - CENTRE).abs() > SNAP => Ok(MeshSize::Value {
                size: round3(auto * slider_factor(self.slider)),
            }),
            _ => Ok(MeshSize::Auto),
        }
    }

    /// The overall size in mm when it is known (Automatic needs the automatic size).
    fn overall_mm(&self, units: DisplayUnits) -> Option<f64> {
        match self.overall(units).ok()? {
            MeshSize::Value { size } => Some(size),
            MeshSize::Auto => self.auto_size,
        }
    }

    /// One control per local size, in order.
    fn controls(&self) -> Result<Vec<MeshControl>, String> {
        let mut out = Vec::with_capacity(self.drafts.len());
        for (i, d) in self.drafts.iter().enumerate() {
            let n = i + 1;
            let region = match &d.region {
                DraftRegion::Faces(f) => {
                    if f.is_empty() {
                        return Err(format!("Pick the faces for local size {n} in the view."));
                    }
                    let part = d.part.or(self.part).ok_or("This study has no part yet.")?;
                    MeshRegion::Target {
                        target: Target::Faces {
                            part,
                            faces: f.iter().copied().collect(),
                        },
                    }
                }
                DraftRegion::Edges(e) => {
                    if e.is_empty() {
                        return Err(format!("Pick the edges for local size {n} in the view."));
                    }
                    let section = self.section.ok_or("This study has no 2D shape yet.")?;
                    MeshRegion::Target {
                        target: Target::Edges {
                            section,
                            edges: e.iter().copied().collect(),
                        },
                    }
                }
                DraftRegion::Group(t) => MeshRegion::Target { target: t.clone() },
                DraftRegion::Ball { centre, radius } => MeshRegion::Sphere {
                    centre: Vec3::new(centre[0], centre[1], centre[2]),
                    radius: *radius,
                },
                DraftRegion::Box { min, max } => MeshRegion::Box {
                    min: Vec3::new(min[0], min[1], min[2]),
                    max: Vec3::new(max[0], max[1], max[2]),
                },
            };
            out.push(MeshControl {
                region,
                size: d.size,
                growth: d.growth,
            });
        }
        Ok(out)
    }

    /// The mesh settings OK would set: the current ones with this editor's element,
    /// size and local sizes.
    pub fn settings(&self, project: &Project, study: &Study) -> Result<MeshSettings, String> {
        let current = project
            .mesh_cell(study.mesh_cell)
            .map(|c| c.settings.clone())
            .unwrap_or_default();
        let mut settings = MeshSettings {
            element: self.element,
            draft_shells: self.draft_shells,
            size: self.overall(project.display_units)?,
            controls: self.controls()?,
            adaptive: self.adaptive.settings()?,
            ..current
        };
        // Refused by the command; said here, so that it shows as soon as both are chosen.
        if settings.adaptive.is_some() && settings.draft_shells {
            if crate::thin_scene::has_shell(project, study) {
                return Err(simplesim_core::adaptive::NO_DRAFT_SHELLS.into());
            }
            // Without a shell there is no choice on screen, and nothing that it would change.
            settings.draft_shells = false;
        }
        if let Some(problem) = simplesim_core::mesh_control_problems(&settings, "Mesh").first() {
            return Err(problem.clone());
        }
        Ok(settings)
    }

    /// The command OK applies. `Ok(None)` when nothing changed.
    pub fn command(&self, project: &Project, study: &Study) -> Verdict {
        let settings = self.settings(project, study)?;
        let current = project
            .mesh_cell(study.mesh_cell)
            .map(|c| &c.settings)
            .cloned()
            .unwrap_or_default();
        if current == settings {
            return Ok(None);
        }
        Ok(Some(Command::SetMeshSettings {
            study: study.id,
            settings,
        }))
    }

    /// The faces of the selected local size, for picking (3D, selected on faces).
    pub fn faces(&self) -> Option<&BTreeSet<FaceId>> {
        match self.drafts.get(self.selected?)?.region {
            DraftRegion::Faces(ref f) => Some(f),
            _ => None,
        }
    }

    /// The faces of the selected local size, mutably.
    pub fn faces_mut(&mut self) -> Option<&mut BTreeSet<FaceId>> {
        match self.drafts.get_mut(self.selected?)?.region {
            DraftRegion::Faces(ref mut f) => Some(f),
            _ => None,
        }
    }

    /// The edges of the selected local size, mutably (2D, selected on edges).
    pub fn edges_mut(&mut self) -> Option<&mut BTreeSet<EdgeId>> {
        match self.drafts.get_mut(self.selected?)?.region {
            DraftRegion::Edges(ref mut e) => Some(e),
            _ => None,
        }
    }

    /// Every face of every local size, to tint in the view.
    pub fn all_faces(&self) -> BTreeSet<FaceId> {
        self.drafts
            .iter()
            .filter_map(|d| match &d.region {
                DraftRegion::Faces(f) => Some(f.iter().copied()),
                _ => None,
            })
            .flatten()
            .collect()
    }

    /// Every picked face of every local size with its part, to tint in an assembly.
    pub fn all_face_picks(&self) -> Vec<(PartId, FaceId)> {
        (self.drafts.iter())
            .filter_map(|d| match &d.region {
                DraftRegion::Faces(f) => Some((d.part.or(self.part)?, f)),
                _ => None,
            })
            .flat_map(|(part, faces)| faces.iter().map(move |f| (part, *f)))
            .collect()
    }

    /// The part whose faces are being picked: that of the selected local size.
    pub fn pick_part(&self) -> Option<PartId> {
        (self.selected)
            .and_then(|i| self.drafts.get(i))
            .and_then(|d| d.part)
            .or(self.part)
    }

    /// Lets the selected local size, with nothing picked yet, take faces of `part`.
    pub fn set_pick_part(&mut self, part: PartId) -> bool {
        match self.selected.and_then(|i| self.drafts.get_mut(i)) {
            Some(d) if matches!(&d.region, DraftRegion::Faces(f) if f.is_empty()) => {
                d.part = Some(part);
                true
            }
            _ => false,
        }
    }

    /// Every edge of every local size, to tint in the 2D view.
    pub fn all_edges(&self) -> BTreeSet<EdgeId> {
        self.drafts
            .iter()
            .filter_map(|d| match &d.region {
                DraftRegion::Edges(e) => Some(e.iter().copied()),
                _ => None,
            })
            .flatten()
            .collect()
    }

    /// Adds a local size on faces (edges in 2D) and selects it.
    pub fn add_on_picks(&mut self, units: DisplayUnits) {
        let region = if self.two_d {
            DraftRegion::Edges(BTreeSet::new())
        } else {
            DraftRegion::Faces(BTreeSet::new())
        };
        self.push(region, units);
    }

    /// Adds a ball (a circle in 2D) at the anchor and selects it.
    pub fn add_ball(&mut self, units: DisplayUnits) {
        let radius = self.starting_radius(units);
        self.push(
            DraftRegion::Ball {
                centre: self.anchor,
                radius,
            },
            units,
        );
    }

    /// Adds a box (a rectangle in 2D) round the anchor and selects it.
    pub fn add_box(&mut self, units: DisplayUnits) {
        let r = self.starting_radius(units);
        let a = self.anchor;
        self.push(
            DraftRegion::Box {
                min: [a[0] - r, a[1] - r, a[2] - r],
                max: [a[0] + r, a[1] + r, a[2] + r],
            },
            units,
        );
    }

    fn starting_radius(&self, units: DisplayUnits) -> f64 {
        round3(self.overall_mm(units).unwrap_or(5.0) * 2.0)
    }

    fn push(&mut self, region: DraftRegion, units: DisplayUnits) {
        let size = round3(self.overall_mm(units).map_or(1.0, |s| s / 2.0));
        self.drafts.push(Draft {
            part: self.part,
            region,
            size,
            growth: DEFAULT_GROWTH,
        });
        self.selected = Some(self.drafts.len() - 1);
    }

    /// The colour of local size `i`.
    pub fn colour(i: usize) -> Color32 {
        COLOURS[i % COLOURS.len()]
    }

    /// What to estimate: each part of the study with the settings the mesher would use for
    /// it. `None` until the automatic sizes of an assembly are known.
    fn estimate_asked(
        &self,
        project: &Project,
        study: &Study,
        settings: &MeshSettings,
    ) -> Option<Vec<(simplesim_core::Part, MeshSettings)>> {
        let parts: Vec<&simplesim_core::Part> = (study.parts().into_iter())
            .filter_map(|p| project.part(p))
            .collect();
        if !study.is_assembly() {
            return Some(vec![((*parts.first()?).clone(), settings.clone())]);
        }
        let auto = settings.size == MeshSize::Auto;
        if auto && self.auto_each.len() != parts.len() {
            return None;
        }
        // A ball or box is counted once: with the part whose middle is nearest.
        let nearest = |centre: [f64; 3]| {
            let away = |p: &simplesim_core::Part| {
                let (middle, moved) = (p.file_middle().to_array(), p.typed_place().0.to_array());
                (0..3)
                    .map(|k| (middle[k] + moved[k] - centre[k]).powi(2))
                    .sum::<f64>()
            };
            (parts.iter())
                .min_by(|a, b| away(a).total_cmp(&away(b)))
                .map(|p| p.id)
        };
        Some(
            (parts.iter().enumerate())
                .map(|(i, part)| {
                    let mut own = settings.clone();
                    if auto {
                        own.size = MeshSize::Value {
                            size: self.auto_each[i],
                        };
                    }
                    own.controls.retain(|c| match &c.region {
                        MeshRegion::Target {
                            target: Target::Faces { part: p, .. },
                        } => *p == part.id,
                        MeshRegion::Sphere { centre, .. } => {
                            nearest(centre.to_array()) == Some(part.id)
                        }
                        MeshRegion::Box { min, max } => {
                            let (min, max) = (min.to_array(), max.to_array());
                            nearest([0, 1, 2].map(|k| (min[k] + max[k]) / 2.0)) == Some(part.id)
                        }
                        _ => false,
                    });
                    ((*part).clone(), own)
                })
                .collect(),
        )
    }

    /// "≈ 35 000 elements" for the settings now, or `None` (2D, no Gmsh, not worked out
    /// yet). Starts a job on another thread when the settings changed and the mouse is up.
    fn estimate_text(&mut self, ui: &Ui, project: &Project, study: &Study) -> Option<String> {
        if self.two_d {
            return None;
        }
        let mut settings = self.settings(project, study).ok()?;
        settings = project.resolve_mesh_settings(&settings);
        let asked = self.estimate_asked(project, study, &settings)?;
        let key = format!(
            "{:?}",
            (asked.iter())
                .map(|(p, s)| (p.id, &s.size, &s.controls))
                .collect::<Vec<_>>()
        );
        if key != self.estimate.key && !self.estimate.running && !ui.input(|i| i.pointer.any_down())
        {
            self.estimate.running = true;
            self.estimate.key = key;
            self.estimate.slot = Arc::new(Mutex::new(None));
            let slot = self.estimate.slot.clone();
            let ctx = ui.ctx().clone();
            // A thread that cannot start drops the sender, which the window notices.
            let _ = simplesim_mesh::background::spawn("mesh-estimate", move || {
                let r = (asked.iter())
                    .map(|(part, settings)| {
                        simplesim_mesh::estimate_element_count(part, settings)
                            .map_err(|e| e.to_string())
                    })
                    .sum::<Result<usize, String>>();
                if let Ok(mut s) = slot.lock() {
                    *s = Some(r);
                }
                ctx.request_repaint();
            });
        }
        if let Ok(mut s) = self.estimate.slot.lock()
            && let Some(r) = s.take()
        {
            self.estimate.shown = r.ok();
            self.estimate.running = false;
        }
        if self.estimate.shown.is_none() || self.estimate.running {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(300));
        }
        self.estimate.shown.map(element_text)
    }
}

/// "≈ 35 000 elements": rounded to two significant figures, in groups of three digits.
pub fn element_text(n: usize) -> String {
    let n = n.max(1) as f64;
    let p = 10f64.powf((n.log10().floor() - 1.0).max(0.0));
    let rounded = ((n / p).round() * p) as u64;
    let digits = rounded.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(' ');
        }
        out.push(c);
    }
    format!("\u{2248} {out} elements")
}

/// A length field in display units that edits a value in mm.
fn length_field(ui: &mut Ui, units: DisplayUnits, mm: &mut f64, speed: f64) {
    let mut shown = units.to_display(Quantity::Length, *mm);
    if ui.add(DragValue::new(&mut shown).speed(speed)).changed() {
        *mm = units.from_display(Quantity::Length, shown);
    }
}

fn point_fields(ui: &mut Ui, units: DisplayUnits, p: &mut [f64; 3], speed: f64) {
    for (name, v) in ["X", "Y", "Z"].iter().zip(p.iter_mut()) {
        ui.label(*name);
        length_field(ui, units, v, speed);
    }
}

/// Draws the editor: OK / Cancel, the element choice, the overall size and, in Advanced
/// mode, the local sizes.
pub fn draw(
    editor: &mut MeshEditor,
    project: &Project,
    study: Option<&Study>,
    ui: &mut Ui,
    mode: UiMode,
    verdict: &Verdict,
) -> Click {
    let click = header(ui, "Mesh", verdict, HelpArea::Mesh);
    if editor.poll_auto() {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(200));
    }
    if mode != UiMode::Advanced {
        // A hidden local size cannot be picked into.
        editor.selected = None;
    }
    let units = project.display_units;
    let u = units.unit_label(Quantity::Length);
    ui.add_space(4.0);
    // Only what the study has is offered.
    let solids = study
        .is_none_or(|s| s.dimension.is_2d() || s.parts().iter().any(|p| !project.is_shell(*p)));
    let shells = study.is_some_and(|s| crate::thin_scene::has_shell(project, s));
    if !solids && !shells && study.is_some_and(|s| !s.frames().is_empty()) {
        ui.label(
            RichText::new("Beams need no choice of elements: each line is cut into pieces.").weak(),
        );
    }
    ui.horizontal(|ui| {
        if !solids && (shells || study.is_some_and(|s| !s.frames().is_empty())) {
            return;
        }
        ui.label("Element:");
        use crate::ui_help::{meta_text, more::ids};
        // The table holds the 3D texts; a 2D study has triangles instead of tetrahedra.
        let draft = ui.radio_value(&mut editor.element, ElementOrder::Linear, "Draft (fast)");
        meta_text(
            ui,
            draft,
            ids::EDITOR_MESH_DRAFT,
            editor
                .two_d
                .then_some("Tri3 elements: quick to make and solve, approximate results."),
        );
        let high = ui.radio_value(&mut editor.element, ElementOrder::Quadratic, "High quality");
        meta_text(
            ui,
            high,
            ids::EDITOR_MESH_QUALITY,
            editor
                .two_d
                .then_some("Tri6 elements: slower, more accurate results."),
        );
    });
    // Shells have their own choice: they start at high quality, solids at draft.
    if shells {
        ui.horizontal(|ui| {
            ui.label("Shells:");
            ui.radio_value(&mut editor.draft_shells, true, "Draft (fast)");
            ui.radio_value(&mut editor.draft_shells, false, "High quality");
        });
        let solid_note = if solids {
            "\"Element\" above is for the solids. "
        } else {
            ""
        };
        ui.label(
            RichText::new(format!(
                "{solid_note}Draft shells have flat elements, which are not exact enough for \
                 curved sheets. Adaptive meshing needs High quality shells."
            ))
            .weak(),
        );
    }
    editor.adaptive.draw(ui, mode, &mut editor.element);
    ui.add_space(6.0);
    ui.label(RichText::new("Overall size").strong());
    ui.add_enabled_ui(!editor.typed && editor.auto_size.is_some(), |ui| {
        ui.horizontal(|ui| {
            ui.label("Coarse");
            if ui
                .add(Slider::new(&mut editor.slider, 0.0..=1.0).show_value(false))
                .changed()
            {
                editor.touched = true;
            }
            ui.label("Fine");
        });
    });
    // The label under the slider.
    let size_text = match editor.overall(units) {
        Ok(MeshSize::Value { size }) => {
            let shown = fmt_number(units.to_display(Quantity::Length, size));
            match editor.auto_size {
                Some(a) => format!(
                    "Element size {shown} {u}{}  (Auto: {}{} {u})",
                    if editor.auto_each.len() > 1 {
                        " in all parts"
                    } else {
                        ""
                    },
                    if editor.auto_is_approximate {
                        "about "
                    } else {
                        ""
                    },
                    editor.auto_text(units, a)
                ),
                None => format!("Element size {shown} {u}"),
            }
        }
        Ok(MeshSize::Auto) => match editor.auto_size {
            Some(a) => format!(
                "Element size Auto  ({}{} {u}{})",
                if editor.auto_is_approximate {
                    "about "
                } else {
                    ""
                },
                editor.auto_text(units, a),
                if editor.auto_each.len() > 1 {
                    ", each part its own"
                } else {
                    ""
                }
            ),
            None => "Element size Auto".to_owned(),
        },
        Err(_) => "Element size: type a number above zero".to_owned(),
    };
    let estimate = study.and_then(|s| editor.estimate_text(ui, project, s));
    ui.label(RichText::new(size_text).weak());
    if let Some(e) = estimate {
        ui.label(RichText::new(e).weak());
    }
    if editor.auto_size.is_none() && !editor.typed {
        ui.label(
            RichText::new("The automatic size is not known here, so the slider is off. Type a size to change it.")
                .weak(),
        );
    }
    let shown_mm = editor.overall_mm(units);
    if ui
        .checkbox(&mut editor.typed, "Type a size instead")
        .changed()
    {
        editor.touched = true;
        if editor.typed
            && let Some(mm) = shown_mm
        {
            // Start from the size shown now.
            editor.typed_text = fmt_number(units.to_display(Quantity::Length, mm));
        }
    }
    if editor.typed {
        if editor.typed_text.is_empty()
            && let Some(mm) = editor.overall_mm(units)
        {
            editor.typed_text = fmt_number(units.to_display(Quantity::Length, mm));
        }
        ui.horizontal(|ui| {
            if ui
                .add(egui::TextEdit::singleline(&mut editor.typed_text).desired_width(70.0))
                .changed()
            {
                editor.touched = true;
            }
            ui.label(u);
        });
    }

    if mode == UiMode::Advanced {
        draw_local_sizes(editor, project, ui, units);
    } else if !editor.drafts.is_empty() {
        ui.add_space(6.0);
        ui.label(
            RichText::new(format!(
                "{} local size{} set (shown in Advanced mode).",
                editor.drafts.len(),
                if editor.drafts.len() == 1 { "" } else { "s" }
            ))
            .weak(),
        );
    }
    if solids && editor.element == ElementOrder::Linear || shells && editor.draft_shells {
        ui.add_space(6.0);
        ui.label(
            RichText::new(
                "Draft results are approximate. Run again at high quality to check them.",
            )
            .weak(),
        );
    }
    click
}

/// The three entries of the "+ Add local size" menu.
pub fn add_menu_words(two_d: bool) -> (&'static str, &'static str, &'static str) {
    if two_d {
        ("On edges", "In a circle", "In a rectangle")
    } else {
        ("On faces", "In a ball", "In a box")
    }
}

fn draw_local_sizes(editor: &mut MeshEditor, project: &Project, ui: &mut Ui, units: DisplayUnits) {
    let u = units.unit_label(Quantity::Length);
    ui.add_space(8.0);
    ui.label(RichText::new("Local sizes").strong());
    let mut delete = None;
    for i in 0..editor.drafts.len() {
        let mut label = editor.drafts[i].label(units, editor.two_d);
        if project.parts.len() > 1
            && let Some(part) = editor.drafts[i].part
        {
            label = format!("{label} on {}", project.part_name(part));
        }
        let size = fmt_number(units.to_display(Quantity::Length, editor.drafts[i].size));
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(egui::vec2(12.0, 12.0), egui::Sense::hover());
            ui.painter().rect_filled(rect, 0.0, MeshEditor::colour(i));
            let on = editor.selected == Some(i);
            if ui
                .selectable_label(on, format!("{label}   {size} {u}"))
                .clicked()
            {
                editor.selected = Some(i);
            }
            if ui.small_button("edit").clicked() {
                editor.selected = Some(i);
            }
            if ui.small_button("delete").clicked() {
                delete = Some(i);
            }
        });
    }
    if let Some(i) = delete {
        editor.drafts.remove(i);
        editor.selected = match editor.selected {
            Some(s) if s == i => None,
            Some(s) if s > i => Some(s - 1),
            other => other,
        };
    }
    let (on_picks, ball, rect) = add_menu_words(editor.two_d);
    ui.menu_button("+ Add local size", |ui| {
        if ui.button(on_picks).clicked() {
            editor.add_on_picks(units);
            ui.close();
        }
        if ui.button(ball).clicked() {
            editor.add_ball(units);
            ui.close();
        }
        if ui.button(rect).clicked() {
            editor.add_box(units);
            ui.close();
        }
    });
    let Some(i) = editor.selected.filter(|i| *i < editor.drafts.len()) else {
        ui.label(RichText::new("Click a local size to change it.").weak());
        return;
    };
    ui.add_space(6.0);
    ui.label(RichText::new(format!("Selected: local size {}", i + 1)).strong());
    let part = editor.pick_part();
    let section = editor.section;
    let two_d = editor.two_d;
    let draft = &mut editor.drafts[i];
    match &mut draft.region {
        DraftRegion::Faces(f) => super::face_box(project, part, f, ui),
        DraftRegion::Edges(e) => super::edges::edge_box(project, section, e, ui),
        DraftRegion::Group(_) => {
            ui.label(RichText::new("This size is on a group; change the group to move it.").weak());
        }
        DraftRegion::Ball { centre, radius } => {
            ui.label(if two_d {
                "Circle centre"
            } else {
                "Ball centre"
            });
            ui.horizontal(|ui| point_fields(ui, units, centre, 0.5));
            ui.horizontal(|ui| {
                ui.label("Radius");
                length_field(ui, units, radius, 0.2);
                ui.label(u);
            });
            if two_d {
                ui.label(
                    RichText::new("The 2D shape cuts the ball: its circle is what is refined.")
                        .weak(),
                );
            }
        }
        DraftRegion::Box { min, max } => {
            ui.label("Smallest corner");
            ui.horizontal(|ui| point_fields(ui, units, min, 0.5));
            ui.label("Largest corner");
            ui.horizontal(|ui| point_fields(ui, units, max, 0.5));
            if two_d {
                ui.label(
                    RichText::new("The 2D shape cuts the box: its rectangle is what is refined.")
                        .weak(),
                );
            }
        }
    }
    ui.horizontal(|ui| {
        ui.label("Size here");
        length_field(ui, units, &mut draft.size, 0.05);
        ui.label(u);
    });
    ui.horizontal(|ui| {
        ui.label("Growth away");
        ui.add(
            DragValue::new(&mut draft.growth)
                .speed(0.01)
                .range(1.01..=5.0),
        );
        ui.label(RichText::new("(1.1 fine ... 2 fast)").weak());
    });
}

/// Draws the balls and boxes of the editor's local sizes as coloured outlines (three
/// rings for a ball, twelve edges for a box) with their size, over the view. Faces and
/// edges are tinted by the view itself (the editor's picks).
pub fn draw_overlay(
    painter: &Painter,
    camera: &crate::view3d::Camera,
    rect: egui::Rect,
    editor: &MeshEditor,
    units: DisplayUnits,
) {
    let proj = |p: [f64; 3]| -> Option<Pos2> {
        crate::view3d::section2d::project_point(
            camera,
            rect,
            glam::Vec3::new(p[0] as f32, p[1] as f32, p[2] as f32),
        )
    };
    let u = units.unit_label(Quantity::Length);
    // A label spot 18 points beyond `edge`, on the line from the centre through it, so
    // the outline never runs through the text.
    let outside = |centre: Option<Pos2>, edge: Option<Pos2>| -> Option<Pos2> {
        let (c, e) = (centre?, edge?);
        let dir = (e - c).normalized();
        let dir = if dir.x.is_finite() && dir.y.is_finite() {
            dir
        } else {
            egui::vec2(0.0, 1.0)
        };
        Some(e + dir * 18.0)
    };
    for (i, d) in editor.drafts.iter().enumerate() {
        let colour = MeshEditor::colour(i);
        let width = if editor.selected == Some(i) { 3.0 } else { 1.8 };
        let stroke = Stroke::new(width, colour);
        let text = format!(
            "{} {u}",
            fmt_number(units.to_display(Quantity::Length, d.size))
        );
        let mut label_at = None;
        match &d.region {
            DraftRegion::Ball { centre, radius } => {
                for axis in 0..3 {
                    let pts: Vec<Pos2> = (0..=48)
                        .filter_map(|k| {
                            let a = std::f64::consts::TAU * f64::from(k) / 48.0;
                            let (c, s) = (a.cos() * radius, a.sin() * radius);
                            let mut p = *centre;
                            p[(axis + 1) % 3] += c;
                            p[(axis + 2) % 3] += s;
                            proj(p)
                        })
                        .collect();
                    painter.add(egui::Shape::line(pts, stroke));
                }
                label_at = outside(
                    proj(*centre),
                    proj([centre[0], centre[1], centre[2] - radius]),
                );
            }
            DraftRegion::Box { min, max } => {
                let c = |k: usize| -> [f64; 3] {
                    [
                        if k & 1 == 0 { min[0] } else { max[0] },
                        if k & 2 == 0 { min[1] } else { max[1] },
                        if k & 4 == 0 { min[2] } else { max[2] },
                    ]
                };
                for a in 0..8usize {
                    for bit in [1usize, 2, 4] {
                        let b = a | bit;
                        if b != a
                            && let (Some(p), Some(q)) = (proj(c(a)), proj(c(b)))
                        {
                            painter.line_segment([p, q], stroke);
                        }
                    }
                }
                let mid = [
                    (min[0] + max[0]) / 2.0,
                    (min[1] + max[1]) / 2.0,
                    (min[2] + max[2]) / 2.0,
                ];
                label_at = outside(proj(mid), proj([min[0], min[1], min[2]]));
            }
            _ => {}
        }
        if let Some(at) = label_at {
            painter.text(
                at,
                egui::Align2::CENTER_CENTER,
                text,
                egui::FontId::proportional(13.0),
                colour,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::document::Document;

    const MM: DisplayUnits = DisplayUnits::MmNMpa;

    fn open() -> (Document, Study) {
        let doc = Document::new();
        let study = doc.active_study().unwrap().clone();
        (doc, study)
    }

    #[test]
    fn slider_mapping_round_trips_and_has_the_right_ends() {
        assert!((slider_factor(0.0) - COARSEST).abs() < 1e-12);
        assert!((slider_factor(CENTRE) - 1.0).abs() < 1e-12);
        assert!((slider_factor(1.0) - FINEST).abs() < 1e-12);
        for k in 0..=100 {
            let s = f64::from(k) / 100.0;
            let back = factor_slider(slider_factor(s)).unwrap();
            assert!((back - s).abs() < 1e-9, "{s} -> {back}");
        }
        assert_eq!(factor_slider(3.5), None);
        assert_eq!(factor_slider(0.2), None);
        assert_eq!(factor_slider(f64::NAN), None);
    }

    #[test]
    fn the_centre_is_automatic_and_other_positions_scale_the_automatic_size() {
        let (doc, study) = open();
        let mut e = MeshEditor::new(doc.project(), &study);
        e.set_auto_size(Some(4.0), false);
        assert_eq!(e.overall(MM), Ok(MeshSize::Auto));
        e.touched = true;
        e.slider = 1.0;
        assert_eq!(e.overall(MM), Ok(MeshSize::Value { size: 1.0 }));
        e.slider = 0.0;
        assert_eq!(e.overall(MM), Ok(MeshSize::Value { size: 12.0 }));
    }

    #[test]
    fn a_typed_size_is_in_display_units_and_must_be_positive() {
        let (doc, study) = open();
        let mut e = MeshEditor::new(doc.project(), &study);
        e.typed = true;
        e.touched = true;
        e.typed_text = "0.5".into();
        assert_eq!(
            e.overall(DisplayUnits::MmNMpa),
            Ok(MeshSize::Value { size: 0.5 })
        );
        // In inches the same text is 12.7 mm.
        let inch = e.overall(DisplayUnits::Ips).unwrap();
        assert_eq!(inch, MeshSize::Value { size: 12.7 });
        e.typed_text = "0".into();
        assert!(e.overall(MM).is_err());
        e.typed_text = "abc".into();
        assert!(e.overall(MM).is_err());
    }

    #[test]
    fn an_existing_size_opens_on_the_slider_when_it_fits() {
        let (doc, study) = with_size(2.0);
        let mut e = MeshEditor::new(doc.project(), &study);
        assert!(e.typed);
        e.set_auto_size(Some(4.0), false);
        assert!(!e.typed);
        assert_eq!(e.overall(MM), Ok(MeshSize::Value { size: 2.0 }));
        // Out of range stays typed.
        let mut far = MeshEditor::new(doc.project(), &study);
        far.set_auto_size(Some(100.0), false);
        assert!(far.typed);
    }

    #[test]
    fn ok_sets_the_element_order_and_keeps_the_other_settings() {
        let (mut doc, study) = open();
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
    fn local_sizes_become_controls_in_one_undo_step() {
        let (mut doc, study) = open();
        let before = doc.project().clone();
        let mut e = MeshEditor::new(doc.project(), &study);
        e.set_auto_size(Some(4.0), false);
        e.add_ball(MM);
        e.add_box(MM);
        assert_eq!(e.drafts.len(), 2);
        let c = e.command(doc.project(), &study).unwrap().unwrap();
        doc.apply(c).unwrap();
        let cell = doc.project().mesh_cell(study.mesh_cell).unwrap();
        assert_eq!(cell.settings.controls.len(), 2);
        assert!(matches!(
            cell.settings.controls[0].region,
            MeshRegion::Sphere { .. }
        ));
        assert_eq!(cell.settings.controls[0].size, 2.0);
        assert_eq!(cell.settings.controls[0].growth, 1.3);
        // The editor opens on them again.
        let study = doc.active_study().unwrap().clone();
        assert_eq!(MeshEditor::new(doc.project(), &study).drafts.len(), 2);
        doc.undo().unwrap();
        assert_eq!(doc.project(), &before);
    }

    #[test]
    fn a_local_size_on_faces_needs_picks_and_bad_numbers_are_refused() {
        let (doc, study) = open();
        let mut e = MeshEditor::new(doc.project(), &study);
        e.add_on_picks(MM);
        assert!(matches!(e.drafts[0].region, DraftRegion::Faces(_)));
        let hint = e.command(doc.project(), &study).unwrap_err();
        assert!(hint.contains("Pick the faces for local size 1"), "{hint}");
        e.drafts.clear();
        e.add_ball(MM);
        e.drafts[0].growth = 1.0;
        let hint = e.command(doc.project(), &study).unwrap_err();
        assert!(hint.contains("growth rate above 1"), "{hint}");
        e.drafts[0].growth = 1.3;
        e.drafts[0].size = 0.0;
        assert!(e.command(doc.project(), &study).is_err());
    }

    #[test]
    fn local_sizes_can_be_deleted_and_picks_follow_the_selection() {
        let (doc, study) = open();
        let mut e = MeshEditor::new(doc.project(), &study);
        assert!(e.faces().is_none());
        e.add_on_picks(MM);
        assert!(e.faces().is_some() && e.edges_mut().is_none());
        e.faces_mut().unwrap().insert(FaceId(3));
        e.add_ball(MM);
        assert!(e.faces().is_none());
        assert_eq!(e.all_faces(), BTreeSet::from([FaceId(3)]));
    }

    #[test]
    fn labels_are_plain_and_follow_the_study_kind() {
        let ball = Draft {
            part: None,
            region: DraftRegion::Ball {
                centre: [40.0, 0.0, 10.0],
                radius: 8.0,
            },
            size: 0.8,
            growth: 1.3,
        };
        assert_eq!(ball.label(MM, false), "Ball at (40, 0, 10) r 8 mm");
        assert!(ball.label(MM, true).starts_with("Circle at"));
        let boxed = Draft {
            part: None,
            region: DraftRegion::Box {
                min: [0.0; 3],
                max: [20.0, 30.0, 10.0],
            },
            size: 2.0,
            growth: 1.3,
        };
        assert_eq!(boxed.label(MM, false), "Box (0,0,0)-(20,30,10)");
        assert!(boxed.label(MM, true).starts_with("Rectangle"));
        assert_eq!(element_text(35_212), "\u{2248} 35 000 elements");
        assert_eq!(element_text(12), "\u{2248} 12 elements");
    }

    fn with_size(size: f64) -> (Document, Study) {
        let (mut doc, study) = open();
        doc.apply(Command::SetMeshSettings {
            study: study.id,
            settings: MeshSettings {
                size: MeshSize::Value { size },
                ..MeshSettings::default()
            },
        })
        .unwrap();
        let study = doc.active_study().unwrap().clone();
        (doc, study)
    }

    #[test]
    fn opening_and_pressing_ok_without_edits_changes_nothing() {
        // 1.2345 mm would round to 1.23 on the slider; 1.01 x Auto is within the snap
        // of the centre; Auto stays Auto.
        for size in [1.2345, 4.04, 0.8165] {
            let (doc, study) = with_size(size);
            let mut e = MeshEditor::new(doc.project(), &study);
            assert_eq!(e.command(doc.project(), &study), Ok(None));
            e.set_auto_size(Some(4.0), false);
            assert_eq!(e.command(doc.project(), &study), Ok(None), "size {size}");
            assert_eq!(e.overall(MM), Ok(MeshSize::Value { size }));
        }
        let (doc, study) = open();
        let mut e = MeshEditor::new(doc.project(), &study);
        e.set_auto_size(Some(4.0), false);
        assert_eq!(e.command(doc.project(), &study), Ok(None));
    }

    #[test]
    fn moving_the_slider_afterwards_does_change_the_size() {
        let (doc, study) = with_size(1.2345);
        let mut e = MeshEditor::new(doc.project(), &study);
        e.set_auto_size(Some(4.0), false);
        e.touched = true;
        e.slider = CENTRE;
        assert_eq!(e.overall(MM), Ok(MeshSize::Auto));
        assert!(e.command(doc.project(), &study).unwrap().is_some());
    }

    #[test]
    fn cancel_changes_nothing_and_simple_mode_leaves_local_sizes_alone() {
        let (doc, study) = open();
        let before = doc.project().clone();
        let mut e = MeshEditor::new(doc.project(), &study);
        e.add_ball(MM);
        drop(e); // Cancel: the editor is simply dropped.
        assert_eq!(doc.project(), &before);

        // Drawing in Simple mode deselects and keeps every draft as it is.
        let mut e = MeshEditor::new(doc.project(), &study);
        e.add_ball(MM);
        e.add_on_picks(MM);
        let drafts = e.drafts.clone();
        let ctx = egui::Context::default();
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            draw(
                &mut e,
                doc.project(),
                Some(&study),
                ui,
                UiMode::Simple,
                &Ok(None),
            );
        });
        out.textures_delta.clear();
        assert_eq!(e.selected, None);
        assert_eq!(e.drafts, drafts);
        assert!(e.faces().is_none());
    }

    #[test]
    fn the_add_menu_words_follow_the_study_kind() {
        assert_eq!(add_menu_words(false), ("On faces", "In a ball", "In a box"));
        assert_eq!(
            add_menu_words(true),
            ("On edges", "In a circle", "In a rectangle")
        );
    }

    #[test]
    fn the_change_undoes_in_one_step() {
        let (mut doc, study) = open();
        let before = doc.project().clone();
        let mut editor = MeshEditor::new(doc.project(), &study);
        editor.element = ElementOrder::Quadratic;
        doc.apply(editor.command(doc.project(), &study).unwrap().unwrap())
            .unwrap();
        doc.undo().unwrap();
        assert_eq!(doc.project(), &before);
    }
}

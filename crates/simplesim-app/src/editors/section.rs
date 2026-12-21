//! New 2D study and the **2D shape** panel (`docs/UI.md`, "2D studies").
//!
//! The panel is a set-up editor like the others: OK applies one undo step, Cancel changes
//! nothing. It has two modes:
//!
//! * [`PanelMode::New`]: the toolbar's **New study ▾** chose plane stress, plane strain or
//!   axisymmetric. OK applies `Command::NewStudy2d` (the study and its 2D shape together).
//! * [`PanelMode::Edit`]: double-click on "2D shape" in the work tree. OK applies
//!   `Command::UpdateSection` (and `SetStudyDimension` when the plate thickness changed) as
//!   one undo step. The command refuses, naming them, when a fixture or load uses an edge
//!   the new shape does not have; the message is shown and the panel stays open.
//!
//! Cutting the part needs Gmsh, so [`compute`] runs on a background thread
//! ([`ShapeFeed`]). The panel state, the request it makes and the command it builds are
//! plain data and are unit-tested without Gmsh; the tests that cut a real part skip
//! when Gmsh is not installed.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::Duration;

use egui::{Button, RichText, Slider, Ui};
use egui_phosphor::regular as icons;
use simplesim_core::{
    Axis, Command, Dimension, EdgeId, FaceId, FaceKind, InPlaneAxes, Part, PartId, Project,
    Quantity, Section, SectionId, SectionSource, Study, StudyId, Vec3,
};
use simplesim_mesh::SectionShape;

use crate::actions::Action;
use crate::app::SimpleSimApp;
use crate::editors::{self, Click, Verdict, input_text, next_name, value_of};
use crate::view3d::ViewEvent;

/// The thickness a new plane-stress study starts with (mm) when the part's height is not
/// known; otherwise it starts as tall as the part.
pub const DEFAULT_THICKNESS: f64 = 10.0;

/// Two directions this close (unit vectors, dot product) count as the same direction.
const SAME_DIRECTION: f64 = 1.0 - 1e-9;

/// A calculation on its own thread. Poll it every frame.
pub struct BgJob<T> {
    rx: Receiver<T>,
}

impl<T: Send + 'static> BgJob<T> {
    /// Starts `work` on a thread called `name`; `None` if the thread cannot start.
    pub fn start(name: &str, work: impl FnOnce() -> T + Send + 'static) -> Option<Self> {
        let (tx, rx) = channel();
        std::thread::Builder::new()
            .name(name.into())
            .spawn(move || {
                let _ = tx.send(work());
            })
            .ok()?;
        Some(Self { rx })
    }

    /// The answer if it is ready; `Err(())` if the thread ended without one.
    #[allow(clippy::result_unit_err)]
    pub fn poll(&self) -> Result<Option<T>, ()> {
        match self.rx.try_recv() {
            Ok(v) => Ok(Some(v)),
            Err(TryRecvError::Empty) => Ok(None),
            Err(TryRecvError::Disconnected) => Err(()),
        }
    }
}

/// Which kind of 2D study the panel makes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StudyType {
    /// Thin plate.
    PlaneStress,
    /// Long body, per 1 mm of thickness.
    PlaneStrain,
    /// Body of revolution.
    Axisymmetric,
}

impl StudyType {
    /// The dimension for a new study (`thickness` in mm, used by plane stress only).
    pub fn dimension(self, thickness: f64) -> Dimension {
        match self {
            Self::PlaneStress => Dimension::PlaneStress { thickness },
            Self::PlaneStrain => Dimension::PlaneStrain,
            Self::Axisymmetric => Dimension::Axisymmetric,
        }
    }

    /// The type of an existing 2D dimension; `None` for 3D.
    pub fn of(dimension: &Dimension) -> Option<Self> {
        match dimension {
            Dimension::Solid3d => None,
            Dimension::PlaneStress { .. } => Some(Self::PlaneStress),
            Dimension::PlaneStrain => Some(Self::PlaneStrain),
            Dimension::Axisymmetric => Some(Self::Axisymmetric),
        }
    }

    /// Plain-English name for headings.
    pub fn title(self) -> &'static str {
        match self {
            Self::PlaneStress => "plane stress (thin plate)",
            Self::PlaneStrain => "plane strain (long body)",
            Self::Axisymmetric => "axisymmetric (round body)",
        }
    }
}

/// Where the shape comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceChoice {
    /// A plane through the part.
    Plane,
    /// A flat face of the part.
    FlatFace,
}

/// The cutting plane.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PlaneChoice {
    /// Across X, Y or Z, at the typed position.
    Across(WorldAxis),
    /// The plane that holds the symmetry axis (axisymmetric studies only).
    ThroughAxis,
    /// A plane set another way (the command line, an AI tool); kept as it is.
    Kept {
        /// A point on the plane (mm).
        origin: Vec3,
        /// The plane's normal.
        normal: Vec3,
    },
}

/// X, Y or Z.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorldAxis {
    /// The X axis.
    X,
    /// The Y axis.
    Y,
    /// The Z axis (up).
    Z,
}

impl WorldAxis {
    /// All three.
    pub const ALL: [WorldAxis; 3] = [Self::X, Self::Y, Self::Z];

    /// The letter.
    pub fn name(self) -> &'static str {
        match self {
            Self::X => "X",
            Self::Y => "Y",
            Self::Z => "Z",
        }
    }

    /// The unit vector.
    pub fn unit(self) -> Vec3 {
        match self {
            Self::X => Vec3::new(1.0, 0.0, 0.0),
            Self::Y => Vec3::new(0.0, 1.0, 0.0),
            Self::Z => Vec3::new(0.0, 0.0, 1.0),
        }
    }

    fn index(self) -> usize {
        match self {
            Self::X => 0,
            Self::Y => 1,
            Self::Z => 2,
        }
    }
}

/// The symmetry axis an axisymmetric study turns about (always picked by the user).
#[derive(Debug, Clone, PartialEq)]
pub enum AxisChoice {
    /// X, Y or Z through the origin.
    World(WorldAxis),
    /// The axis of a round face or a straight edge the user clicked. `label` says which.
    Picked {
        /// The line.
        axis: Axis,
        /// Plain-English description, for example "Axis of face 4 (cylinder)".
        label: String,
    },
    /// "Click a round face or a straight edge" chosen, nothing clicked yet.
    Waiting,
    /// Nothing chosen yet. A new axisymmetric panel starts here: the user always picks
    /// the axis, so OK stays greyed until they do.
    None,
}

/// What the panel does when OK is clicked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PanelMode {
    /// A new study of this type.
    New(StudyType),
    /// The shape of an existing study.
    Edit {
        /// The study.
        study: StudyId,
        /// Its section.
        section: SectionId,
        /// Its type.
        kind: StudyType,
    },
}

/// What to cut: the inputs of [`compute`]. Two equal requests give the same shape.
#[derive(Debug, Clone, PartialEq)]
pub struct ShapeRequest {
    /// The part.
    pub part: PartId,
    /// How it is cut.
    pub source: SectionSource,
    /// The symmetry axis (axisymmetric only).
    pub axis: Option<Axis>,
    /// In-plane axes when they are known (an existing section); `None` finds them.
    pub axes: Option<InPlaneAxes>,
    /// The stored section when it has split points, so that its edges come back as their
    /// pieces; `None` for a shape without them (and for the shape panel, which works with
    /// whole edges).
    pub split: Option<Section>,
}

/// A finished cut: everything `NewStudy2d` and `UpdateSection` need, and the drawing.
#[derive(Debug, Clone)]
pub struct Computed {
    /// How it was cut.
    pub source: SectionSource,
    /// The in-plane axes used.
    pub axes: InPlaneAxes,
    /// The symmetry axis.
    pub axis: Option<Axis>,
    /// The shape, its edges and its drawing.
    pub shape: SectionShape,
}

/// Cuts the part: finds the in-plane axes (unless the request has them) and the shape.
/// Runs Gmsh, so call it on a background thread. Errors are plain English.
pub fn compute(part: &Part, request: &ShapeRequest) -> Result<Computed, String> {
    let axes = match request.axes {
        Some(axes) => axes,
        None => simplesim_mesh::suggest_axes(part, &request.source, request.axis.as_ref())
            .map_err(|e| e.to_string())?,
    };
    let shape = match &request.split {
        Some(section) => simplesim_mesh::split::divided_section_shape(part, section),
        None => simplesim_mesh::section_shape(part, &request.source, &axes, request.axis.as_ref()),
    }
    .map_err(|e| e.to_string())?;
    Ok(Computed {
        source: request.source.clone(),
        axes,
        axis: request.axis,
        shape,
    })
}

/// What a [`ShapeFeed`] holds for a request.
#[derive(Debug)]
pub enum FeedView<'a> {
    /// The shape is being worked out (or has not been asked for yet).
    Working,
    /// The shape is ready.
    Ready(&'a Arc<Computed>),
    /// The cut failed; the plain-English reason.
    Failed(&'a str),
}

enum Feed {
    Idle,
    Loading(ShapeRequest, BgJob<Result<Computed, String>>),
    Ready(ShapeRequest, Arc<Computed>),
    Failed(ShapeRequest, String),
}

/// Keeps one cut up to date on a background thread: ask with [`ShapeFeed::sync`] every
/// frame, read the answer with [`ShapeFeed::view`].
pub struct ShapeFeed {
    state: Feed,
}

impl Default for ShapeFeed {
    fn default() -> Self {
        Self { state: Feed::Idle }
    }
}

impl ShapeFeed {
    /// Takes a finished job's answer, then starts a job for `wanted` if the feed does not
    /// hold it already (one job at a time). Returns true while a job is running.
    pub fn sync(&mut self, wanted: Option<(&ShapeRequest, &Part)>) -> bool {
        if let Feed::Loading(request, job) = &self.state {
            match job.poll() {
                Ok(Some(Ok(done))) => self.state = Feed::Ready(request.clone(), Arc::new(done)),
                Ok(Some(Err(message))) => self.state = Feed::Failed(request.clone(), message),
                Err(()) => {
                    self.state = Feed::Failed(
                        request.clone(),
                        "Working out the 2D shape stopped unexpectedly.".into(),
                    );
                }
                Ok(None) => return true,
            }
        }
        let Some((request, part)) = wanted else {
            self.state = Feed::Idle;
            return false;
        };
        let held = match &self.state {
            Feed::Idle => None,
            Feed::Loading(r, _) | Feed::Ready(r, _) | Feed::Failed(r, _) => Some(r),
        };
        if held == Some(request) {
            return false;
        }
        let (work_part, work_request) = (part.clone(), request.clone());
        match BgJob::start("section-shape", move || compute(&work_part, &work_request)) {
            Some(job) => {
                self.state = Feed::Loading(request.clone(), job);
                true
            }
            None => {
                self.state = Feed::Failed(
                    request.clone(),
                    "Could not start working out the 2D shape.".into(),
                );
                false
            }
        }
    }

    /// What the feed holds for `request`: [`FeedView::Working`] when it holds something
    /// else.
    pub fn view(&self, request: &ShapeRequest) -> FeedView<'_> {
        match &self.state {
            Feed::Ready(r, c) if r == request => FeedView::Ready(c),
            Feed::Failed(r, m) if r == request => FeedView::Failed(m),
            _ => FeedView::Working,
        }
    }

    /// Fills the feed with a finished cut (after OK, so the view needs no second cut).
    pub fn set_ready(&mut self, request: ShapeRequest, computed: Arc<Computed>) {
        self.state = Feed::Ready(request, computed);
    }

    /// True while a job runs.
    pub fn is_busy(&self) -> bool {
        matches!(self.state, Feed::Loading(..))
    }
}

/// The CAD edges and corners of the part, read while the user is picking a symmetry axis.
pub enum AxisEdges {
    /// Not asked for yet.
    None,
    /// Being read.
    Loading(BgJob<Result<simplesim_mesh::CadTopology, String>>),
    /// Ready for picking.
    Ready(simplesim_mesh::CadTopology),
    /// Could not be read (plain English); round faces can still be picked.
    Failed(String),
}

/// The open 2D shape panel.
pub struct SectionPanel {
    /// New study or change of an existing shape.
    pub mode: PanelMode,
    /// The part that is cut.
    pub part: PartId,
    /// Plane or flat face.
    pub source: SourceChoice,
    /// The cutting plane (when `source` is `Plane`).
    pub plane: PlaneChoice,
    /// Position of the plane along its axis (mm). Shown in display units.
    pub position: f64,
    /// Keep / look from the other side.
    pub flip: bool,
    /// The flat face (when `source` is `FlatFace`).
    pub face: Option<FaceId>,
    /// The symmetry axis (axisymmetric only).
    pub axis: AxisChoice,
    /// Plate thickness as typed, in display units (plane stress only).
    pub thickness: String,
    /// Lowest and highest corner of the part (mm), for the slider.
    pub bounds: Option<(Vec3, Vec3)>,
    /// The preview cut.
    pub feed: ShapeFeed,
    /// The CAD edges, while picking an axis.
    pub edges: AxisEdges,
}

impl SectionPanel {
    /// A panel for a new study of `kind` on `part`. The plane starts across Z in the
    /// middle of the part; an axisymmetric study starts on the plane through its axis
    /// (Z).
    pub fn new(
        project: &Project,
        part: PartId,
        kind: StudyType,
        bounds: Option<(Vec3, Vec3)>,
    ) -> Self {
        let axisymmetric = kind == StudyType::Axisymmetric;
        let middle = bounds.map_or(0.0, |(lo, hi)| 0.5 * (lo.z + hi.z));
        // A plate is as thick as the part is tall (the plane starts across Z).
        let thickness = bounds
            .map(|(lo, hi)| hi.z - lo.z)
            .filter(|t| *t > 0.0)
            .unwrap_or(DEFAULT_THICKNESS);
        Self {
            mode: PanelMode::New(kind),
            part,
            source: SourceChoice::Plane,
            plane: if axisymmetric {
                PlaneChoice::ThroughAxis
            } else {
                PlaneChoice::Across(WorldAxis::Z)
            },
            position: middle,
            flip: false,
            face: None,
            axis: if axisymmetric {
                AxisChoice::None
            } else {
                AxisChoice::World(WorldAxis::Z)
            },
            thickness: input_text(
                project
                    .display_units
                    .to_display(Quantity::Length, thickness),
            ),
            bounds,
            feed: ShapeFeed::default(),
            edges: AxisEdges::None,
        }
    }

    /// A panel that shows the shape of an existing study and changes it on OK. `None`
    /// when the study has no section.
    pub fn edit(project: &Project, study: &Study, bounds: Option<(Vec3, Vec3)>) -> Option<Self> {
        let section = project.section(study.section?)?;
        let kind = StudyType::of(&study.dimension)?;
        let mut panel = Self::new(project, section.part, kind, bounds);
        panel.mode = PanelMode::Edit {
            study: study.id,
            section: section.id,
            kind,
        };
        if let Dimension::PlaneStress { thickness } = study.dimension {
            panel.thickness = input_text(
                project
                    .display_units
                    .to_display(Quantity::Length, thickness),
            );
        }
        panel.axis = match &section.axis {
            Some(axis) => axis_choice_of(axis),
            None => AxisChoice::World(WorldAxis::Z),
        };
        match &section.source {
            SectionSource::FlatFace { face } => {
                panel.source = SourceChoice::FlatFace;
                panel.face = Some(*face);
            }
            SectionSource::Plane { origin, normal } => {
                panel.source = SourceChoice::Plane;
                panel.set_plane_from(*origin, *normal, section.axis.as_ref());
            }
        }
        Some(panel)
    }

    /// Reads a stored plane back into the panel's choices.
    fn set_plane_from(&mut self, origin: Vec3, normal: Vec3, axis: Option<&Axis>) {
        let Some(n) = normal.normalized() else {
            return;
        };
        if let Some(axis) = axis
            && let Some(SectionSource::Plane { normal: m, .. }) =
                simplesim_mesh::plane_from_axis(axis)
            && let Some(m) = m.normalized()
        {
            let d = n.dot(m);
            if d.abs() >= SAME_DIRECTION {
                self.plane = PlaneChoice::ThroughAxis;
                self.flip = d < 0.0;
                return;
            }
        }
        for a in WorldAxis::ALL {
            let d = n.dot(a.unit());
            if d.abs() >= SAME_DIRECTION {
                self.plane = PlaneChoice::Across(a);
                self.position = origin.dot(a.unit());
                self.flip = d < 0.0;
                return;
            }
        }
        self.plane = PlaneChoice::Kept { origin, normal };
    }

    /// The kind of study.
    pub fn kind(&self) -> StudyType {
        match self.mode {
            PanelMode::New(kind) | PanelMode::Edit { kind, .. } => kind,
        }
    }

    /// True for the axisymmetric kind.
    pub fn is_axisymmetric(&self) -> bool {
        self.kind() == StudyType::Axisymmetric
    }

    /// The symmetry axis as a line, once one is chosen.
    pub fn axis_line(&self) -> Option<Axis> {
        if !self.is_axisymmetric() {
            return None;
        }
        match &self.axis {
            AxisChoice::World(a) => Some(Axis {
                origin: Vec3::new(0.0, 0.0, 0.0),
                direction: a.unit(),
            }),
            AxisChoice::Picked { axis, .. } => Some(*axis),
            AxisChoice::Waiting | AxisChoice::None => None,
        }
    }

    /// What to cut, or the plain-English reason nothing can be cut yet.
    pub fn request(&self, project: &Project) -> Result<ShapeRequest, String> {
        let part = project
            .part(self.part)
            .ok_or_else(|| "Import a part first.".to_owned())?;
        let axis = self.axis_line();
        if self.is_axisymmetric() && axis.is_none() {
            return Err(match self.axis {
                AxisChoice::Waiting => "Click a round face or a straight edge to set the axis.",
                _ => {
                    "Pick the axis: X, Y or Z through the origin, or click a round face or a \
                     straight edge."
                }
            }
            .into());
        }
        let source = match self.source {
            SourceChoice::FlatFace => {
                let face = self
                    .face
                    .ok_or_else(|| "Click a flat face in the view.".to_owned())?;
                let known = part.find_face(face);
                if known.is_some_and(|f| f.kind != FaceKind::Plane) {
                    return Err("That face is not flat. Click a flat face.".into());
                }
                SectionSource::FlatFace { face }
            }
            SourceChoice::Plane => {
                let (origin, mut normal) = match self.plane {
                    PlaneChoice::Across(a) => {
                        let mut o = [0.0; 3];
                        o[a.index()] = self.position;
                        (Vec3::new(o[0], o[1], o[2]), a.unit())
                    }
                    PlaneChoice::ThroughAxis => {
                        let axis = axis.ok_or_else(|| {
                            "Pick the axis first, then the plane through it.".to_owned()
                        })?;
                        match simplesim_mesh::plane_from_axis(&axis) {
                            Some(SectionSource::Plane { origin, normal }) => (origin, normal),
                            _ => return Err("The axis needs a direction.".into()),
                        }
                    }
                    PlaneChoice::Kept { origin, normal } => (origin, normal),
                };
                if self.flip {
                    normal = Vec3::new(-normal.x, -normal.y, -normal.z);
                }
                SectionSource::Plane { origin, normal }
            }
        };
        Ok(ShapeRequest {
            part: self.part,
            source,
            axis,
            axes: None,
            split: None,
        })
    }

    /// The plate thickness in mm (plane stress only).
    pub fn thickness_mm(&self, project: &Project) -> Result<f64, String> {
        let bad = || "The thickness must be a number above zero.".to_owned();
        let shown = value_of(&self.thickness).ok_or_else(bad)?;
        let mm = project.display_units.from_display(Quantity::Length, shown);
        if mm > 0.0 { Ok(mm) } else { Err(bad()) }
    }

    /// What OK does with the entries as they are: the cut (found by the feed) and the
    /// plain-English reason OK is greyed, if any.
    pub fn check(&self, project: &Project) -> Result<Arc<Computed>, String> {
        let request = self.request(project)?;
        if self.bounds.is_none()
            && self.source == SourceChoice::Plane
            && matches!(self.plane, PlaneChoice::Across(_))
        {
            return Err("Waiting for the part to load.".into());
        }
        if self.kind() == StudyType::PlaneStress {
            self.thickness_mm(project)?;
        }
        match self.feed.view(&request) {
            FeedView::Ready(c) => Ok(Arc::clone(c)),
            FeedView::Failed(m) => Err(m.to_owned()),
            FeedView::Working => Err("Working out the 2D shape…".into()),
        }
    }

    /// The commands OK applies for a finished cut, as one undo step.
    pub fn commands(&self, project: &Project, computed: &Computed) -> Result<Vec<Command>, String> {
        let kind = self.kind();
        let thickness = if kind == StudyType::PlaneStress {
            self.thickness_mm(project)?
        } else {
            DEFAULT_THICKNESS
        };
        let dimension = kind.dimension(thickness);
        let edges = computed.shape.edges.clone();
        match self.mode {
            PanelMode::New(_) => {
                let studies = project.studies.iter().map(|s| s.name.as_str());
                let sections = project.sections.iter().map(|s| s.name.as_str());
                Ok(vec![Command::NewStudy2d {
                    name: next_name("Study", studies),
                    dimension,
                    part: self.part,
                    section_name: next_name("2D shape", sections),
                    source: computed.source.clone(),
                    axes: computed.axes,
                    axis: computed.axis,
                    edges,
                }])
            }
            PanelMode::Edit { study, section, .. } => {
                let mut commands = vec![Command::UpdateSection {
                    id: section,
                    source: computed.source.clone(),
                    axes: computed.axes,
                    axis: computed.axis,
                    edges,
                }];
                let current = project.study(study).map(|s| s.dimension);
                if current != Some(dimension) {
                    commands.push(Command::SetStudyDimension {
                        study,
                        dimension,
                        section: Some(section),
                    });
                }
                Ok(commands)
            }
        }
    }

    /// The name of the undo step when OK makes more than one command.
    pub fn description(&self) -> &'static str {
        "Change the 2D shape"
    }
}

/// The panel's axis choice for a stored axis: X, Y or Z through the origin when it is one,
/// otherwise a picked line.
fn axis_choice_of(axis: &Axis) -> AxisChoice {
    if let Some(d) = axis.direction.normalized()
        && axis.origin.length() < 1e-9
    {
        for a in WorldAxis::ALL {
            if d.dot(a.unit()).abs() >= SAME_DIRECTION {
                return AxisChoice::World(a);
            }
        }
    }
    AxisChoice::Picked {
        axis: *axis,
        label: "The axis set before".into(),
    }
}

/// The request for the shape of a study's stored section, to draw it. `None` for a 3D
/// study, a study without a section, or a section whose part is gone.
pub fn display_request(project: &Project, study: &Study) -> Option<ShapeRequest> {
    if !study.dimension.is_2d() {
        return None;
    }
    let section = project.section(study.section?)?;
    project.part(section.part)?;
    Some(ShapeRequest {
        part: section.part,
        source: section.source.clone(),
        axis: section.axis,
        axes: Some(section.axes),
        // The name does not change the shape.
        split: section.division.is_some().then(|| Section {
            name: String::new(),
            ..section.clone()
        }),
    })
}

/// Everything the 2D shape features keep between frames. Lives in the app.
#[derive(Default)]
pub struct SectionState {
    /// The 2D shape panel, while it is open.
    pub panel: Option<SectionPanel>,
    /// The shape of the active 2D study's stored section, for drawing.
    pub display: ShapeFeed,
    /// The section the camera was last turned face-on to.
    pub aligned: Option<SectionId>,
    /// The edge under the pointer in the face-on view.
    pub hover_edge: Option<EdgeId>,
    /// The edges selected while no editor is open.
    pub idle_edges: BTreeSet<EdgeId>,
    /// The edges drawn as selected: the open editor's picks, else `idle_edges`.
    pub edge_selection: BTreeSet<EdgeId>,
    /// The section the edge selection belongs to.
    pub edges_for: Option<SectionId>,
}

impl SectionState {
    /// Forgets everything (a project was opened or started).
    pub fn reset(&mut self) {
        *self = Self::default();
    }
}

/// The face-on view of the active 2D study is on: the study is 2D and the panel is closed.
pub fn flat_view(app: &SimpleSimApp) -> bool {
    app.section.panel.is_none()
        && app.doc.active_study().is_some_and(|s| {
            // Spun and slab results are 3D views with their own camera.
            let flat_result = !app.view.showing_results()
                || crate::results::plane2d::Shape::choose(
                    s.dimension,
                    app.results.spin(),
                    app.results.show_thickness(),
                ) == crate::results::plane2d::Shape::Flat;
            s.dimension.is_2d() && s.section.is_some() && flat_result
        })
}

/// The shape to draw in the face-on view, once it is ready.
pub fn displayed_shape(app: &SimpleSimApp) -> Option<Arc<Computed>> {
    let study = app.doc.active_study()?;
    let request = display_request(app.doc.project(), study)?;
    match app.section.display.view(&request) {
        FeedView::Ready(c) => Some(Arc::clone(c)),
        _ => None,
    }
}

/// The cut the open panel found, to draw over the 3D part.
pub fn preview(app: &SimpleSimApp) -> Option<Arc<Computed>> {
    let panel = app.section.panel.as_ref()?;
    let request = panel.request(app.doc.project()).ok()?;
    match panel.feed.view(&request) {
        FeedView::Ready(c) => Some(Arc::clone(c)),
        _ => None,
    }
}

/// What the face-on view says while there is no shape to draw: working, or why not.
pub fn display_message(app: &SimpleSimApp) -> Option<(String, bool)> {
    let study = app.doc.active_study()?;
    let Some(request) = display_request(app.doc.project(), study) else {
        return Some(("Pick the 2D shape for this study.".into(), false));
    };
    match app.section.display.view(&request) {
        FeedView::Ready(_) => None,
        FeedView::Working => Some(("Working out the 2D shape…".into(), false)),
        FeedView::Failed(m) => Some((m.to_owned(), true)),
    }
}

/// Starts the toolbar action if it is a New study entry. Returns false otherwise.
pub fn handle_action(app: &mut SimpleSimApp, action: Action) -> bool {
    let kind = match action {
        Action::NewStudy3d => {
            new_study_3d(app);
            return true;
        }
        Action::NewStudyPlaneStress => StudyType::PlaneStress,
        Action::NewStudyPlaneStrain => StudyType::PlaneStrain,
        Action::NewStudyAxisymmetric => StudyType::Axisymmetric,
        _ => return false,
    };
    open_new(app, kind);
    true
}

/// The part a new study would analyse: the active study's, else the first.
fn target_part(app: &SimpleSimApp) -> Option<PartId> {
    crate::view3d::shown_part(app.doc.project(), app.doc.active_study())
}

/// The part's lowest and highest corner, once its drawing is ready.
fn part_bounds(app: &SimpleSimApp, part: PartId) -> Option<(Vec3, Vec3)> {
    match app.parts.get(part)? {
        crate::view3d::PartState::Ready(p) => p.bounding_box().map(|(lo, hi)| {
            (
                Vec3::new(f64::from(lo.x), f64::from(lo.y), f64::from(lo.z)),
                Vec3::new(f64::from(hi.x), f64::from(hi.y), f64::from(hi.z)),
            )
        }),
        _ => None,
    }
}

/// Opens the 2D shape panel for a new study.
fn open_new(app: &mut SimpleSimApp, kind: StudyType) {
    let Some(part) = target_part(app) else {
        app.error = Some("Import a part first, then add a 2D study.".into());
        return;
    };
    let bounds = part_bounds(app, part);
    editors::close_for_panel(app);
    let panel = SectionPanel::new(app.doc.project(), part, kind, bounds);
    app.status_note = format!("Pick the 2D shape ({})", kind.title());
    app.section.panel = Some(panel);
}

/// Opens the panel for the shape of an existing study (double-click in the work tree).
pub fn open_edit(app: &mut SimpleSimApp, section: SectionId) {
    let Some(study) = app
        .doc
        .project()
        .studies
        .iter()
        .find(|s| s.section == Some(section))
        .cloned()
    else {
        return;
    };
    let part = app.doc.project().section(section).map(|s| s.part);
    let bounds = part.and_then(|p| part_bounds(app, p));
    editors::close_for_panel(app);
    clear_edge_marks(app);
    app.section.panel = SectionPanel::edit(app.doc.project(), &study, bounds);
}

/// Adds a 3D study for the shown part (New study ▾ → Static (3D)), as one undo step.
fn new_study_3d(app: &mut SimpleSimApp) {
    let Some(part) = target_part(app) else {
        app.error = Some("Import a part first, then add a study.".into());
        return;
    };
    let name = next_name(
        "Study",
        app.doc.project().studies.iter().map(|s| s.name.as_str()),
    );
    let command = Command::NewStudy {
        name,
        dimension: Dimension::Solid3d,
        part: Some(part),
        section: None,
    };
    match app.doc.apply(command) {
        Ok(outcome) => {
            if let Some(id) = outcome.created.first() {
                app.doc.set_active_study(StudyId(*id));
            }
            app.status_note = outcome.description;
        }
        Err(e) => app.error = Some(e.to_string()),
    }
}

/// Advances the 2D shape features one frame: face and edge clicks for the panel, the
/// background cuts, and the camera turning face-on. Call every frame, before
/// [`editors::frame`].
pub fn frame(app: &mut SimpleSimApp, ctx: &egui::Context) {
    // The panel's part or section may have gone (undo, a new project).
    let gone = app.section.panel.as_ref().is_some_and(|p| {
        let project = app.doc.project();
        project.part(p.part).is_none()
            || matches!(p.mode, PanelMode::Edit { section, .. } if project.section(section).is_none())
    });
    if gone {
        close_panel(app);
    }

    // Opening any other editor closes the panel: its face and edge clicks are the
    // editor's.
    if app.setup.editor.is_some() && app.section.panel.is_some() {
        close_panel(app);
    }
    // The part's drawing may arrive after the panel opened: take its size then.
    if let Some(panel) = app.section.panel.as_ref()
        && panel.bounds.is_none()
        && let Some(b) = part_bounds(app, panel.part)
        && let Some(panel) = app.section.panel.as_mut()
    {
        panel.bounds = Some(b);
        if matches!(panel.mode, PanelMode::New(_))
            && let PlaneChoice::Across(a) = panel.plane
        {
            panel.position = 0.5 * (component(b.0, a) + component(b.1, a));
        }
    }
    // The Measure tool and the panel both use the view's pick overlay; Measure wins.
    if crate::measure::is_open(app) && app.section.panel.is_some() {
        app.section.panel = None;
        app.setup.idle_selection.clear();
    }

    let mut busy = false;
    if app.section.panel.is_some() {
        panel_clicks(app);
        busy |= sync_panel(app);
    }
    busy |= sync_display(app);
    if busy {
        ctx.request_repaint_after(Duration::from_millis(100));
    }
    app.view.flat = flat_view(app);
    align_camera(app);
    super::edges::frame(app);
}

/// Forgets the edge selection and hover (the edge ids may have changed).
pub fn clear_edge_marks(app: &mut SimpleSimApp) {
    app.section.idle_edges.clear();
    app.section.edge_selection.clear();
    app.section.hover_edge = None;
}

/// Closes the panel and the axis picking it started.
pub fn close_panel(app: &mut SimpleSimApp) {
    app.section.panel = None;
    app.view.measure = None;
    app.setup.idle_selection.clear();
}

/// Face clicks (flat face, round face) and edge clicks (straight edge) for the panel.
/// Clicks the panel does not use go back to the queue for the other editors.
fn panel_clicks(app: &mut SimpleSimApp) {
    let events = app.view.take_events();
    let Some(panel) = app.section.panel.as_mut() else {
        for e in events {
            app.view.push_event(e);
        }
        return;
    };
    let project = app.doc.project();
    let part = project.part(panel.part);
    let mut note = None;
    for event in events {
        match event {
            ViewEvent::FaceClick {
                part: clicked,
                face: Some(face),
                hide: false,
                ..
            } if clicked == panel.part
                && (panel.source == SourceChoice::FlatFace || axis_picking(panel)) =>
            {
                let kind = part.and_then(|p| p.find_face(face).map(|f| f.kind));
                if panel.source == SourceChoice::FlatFace && kind == Some(FaceKind::Plane) {
                    panel.face = Some(face);
                } else if axis_picking(panel) {
                    // Round faces give the axis even while the CAD edges are still loading.
                    match axis_from_pick(part, &panel.edges, simplesim_mesh::Pick::Face(face)) {
                        Ok(choice) => panel.axis = choice,
                        Err(message) => note = Some(message),
                    }
                } else {
                    note = Some("That face is not flat. Click a flat face.");
                }
            }
            ViewEvent::MeasureClick {
                part: clicked,
                pick: Some(pick),
                ..
            } if clicked == panel.part && axis_picking(panel) => {
                match axis_from_pick(part, &panel.edges, pick) {
                    Ok(choice) => panel.axis = choice,
                    Err(message) => note = Some(message),
                }
            }
            // Clicks on empty space or with Alt do nothing here.
            ViewEvent::FaceClick { .. } | ViewEvent::MeasureClick { .. } => {}
            other => app.view.push_event(other),
        }
    }
    if let Some(note) = note {
        app.status_note = note.into();
    }
}

/// True while the panel waits for a click on a round face or straight edge.
fn axis_picking(panel: &SectionPanel) -> bool {
    panel.is_axisymmetric() && matches!(panel.axis, AxisChoice::Waiting | AxisChoice::Picked { .. })
}

/// The axis a click on a round face or a straight edge gives, or the plain-English reason
/// it gives none.
fn axis_from_pick(
    part: Option<&Part>,
    edges: &AxisEdges,
    pick: simplesim_mesh::Pick,
) -> Result<AxisChoice, &'static str> {
    match pick {
        simplesim_mesh::Pick::Face(id) => {
            let face = part
                .and_then(|p| p.find_face(id))
                .ok_or("That face is not known.")?;
            let axis = match (face.kind, face.axis) {
                (FaceKind::Cylinder | FaceKind::Cone, Some(axis)) => axis,
                _ => return Err("That face is not round. Click a round face or a straight edge."),
            };
            Ok(AxisChoice::Picked {
                axis,
                label: format!("Axis of {}", editors::face_label(id, Some(face.kind))),
            })
        }
        simplesim_mesh::Pick::Edge(id) => {
            let AxisEdges::Ready(topology) = edges else {
                return Err("The part's edges are not ready yet.");
            };
            let edge = topology
                .edges
                .iter()
                .find(|e| e.id == id)
                .ok_or("That edge is not known.")?;
            let (Some(a), Some(b)) = (edge.points.first(), edge.points.last()) else {
                return Err("That edge has no points.");
            };
            if edge.kind != simplesim_mesh::EdgeKind::Line {
                return Err("That edge is not straight. Click a straight edge.");
            }
            let origin = Vec3::new(a[0], a[1], a[2]);
            let direction = Vec3::new(b[0] - a[0], b[1] - a[1], b[2] - a[2]);
            if direction.normalized().is_none() {
                return Err("That edge has no length.");
            }
            Ok(AxisChoice::Picked {
                axis: Axis { origin, direction },
                label: format!("Straight edge {id}"),
            })
        }
        simplesim_mesh::Pick::Vertex(_) => Err("Click a round face or a straight edge."),
    }
}

/// Keeps the preview cut of the panel up to date, reads the CAD edges while an axis is
/// picked, and sets what the view draws. Returns true while something runs.
fn sync_panel(app: &mut SimpleSimApp) -> bool {
    let Some(panel) = app.section.panel.as_mut() else {
        return false;
    };
    let project = app.doc.project();
    let request = panel.request(project).ok();
    let part = project.part(panel.part);
    let mut busy = panel.feed.sync(match (&request, part) {
        (Some(r), Some(p)) => Some((r, p)),
        _ => None,
    });

    // CAD edges, only while an axis is being picked.
    if axis_picking(panel) {
        if matches!(panel.edges, AxisEdges::None)
            && let Some(part) = part.cloned()
        {
            panel.edges = match BgJob::start("axis-edges", move || {
                simplesim_mesh::topology(&part).map_err(|e| e.to_string())
            }) {
                Some(job) => AxisEdges::Loading(job),
                None => AxisEdges::Failed("Could not start reading the part's edges.".into()),
            };
        }
        if let AxisEdges::Loading(job) = &panel.edges {
            match job.poll() {
                Ok(Some(Ok(topology))) => {
                    let radius = match app.parts.get(panel.part) {
                        Some(crate::view3d::PartState::Ready(p)) => p.radius,
                        _ => 1.0,
                    };
                    app.view.measure = Some(crate::measure::overlay::Overlay::new(
                        panel.part, &topology, radius,
                    ));
                    panel.edges = AxisEdges::Ready(topology);
                }
                Ok(Some(Err(message))) => panel.edges = AxisEdges::Failed(message),
                Err(()) => {
                    panel.edges =
                        AxisEdges::Failed("Reading the part's edges stopped unexpectedly.".into());
                }
                Ok(None) => busy = true,
            }
        }
    } else if app.view.measure.is_some() {
        app.view.measure = None;
    }

    // The picked flat face is drawn as selected.
    app.setup.idle_selection = panel.face.into_iter().collect();
    busy
}

/// Keeps the stored section's shape up to date for the face-on view.
fn sync_display(app: &mut SimpleSimApp) -> bool {
    let project = app.doc.project();
    let wanted = app
        .doc
        .active_study()
        .and_then(|s| display_request(project, s));
    let part = wanted.as_ref().and_then(|r| project.part(r.part));
    app.section.display.sync(match (&wanted, part) {
        (Some(r), Some(p)) => Some((r, p)),
        _ => None,
    })
}

/// Turns the camera face-on to the active 2D study's shape the first time the shape is
/// ready (and again after the shape is changed with the panel).
fn align_camera(app: &mut SimpleSimApp) {
    if !app.view.flat {
        app.section.aligned = None;
        return;
    }
    let Some(section) = app.doc.active_study().and_then(|s| s.section) else {
        return;
    };
    if app.section.aligned == Some(section) {
        return;
    }
    // Results set their own camera.
    if app.view.showing_results() {
        return;
    }
    if let Some(computed) = displayed_shape(app) {
        crate::view3d::section2d::face_on(&mut app.view.camera, &computed.shape.frame);
        app.view.zoom_to_fit();
        app.section.aligned = Some(section);
    }
}

/// Applies OK of the panel: one undo step. On success the panel closes; on a refusal
/// (for example edges in use that the new shape lacks) the message is shown and the
/// panel stays open.
fn apply_ok(app: &mut SimpleSimApp, panel: SectionPanel, computed: Arc<Computed>) {
    let commands = match panel.commands(app.doc.project(), &computed) {
        Ok(c) => c,
        Err(message) => {
            app.error = Some(message);
            app.section.panel = Some(panel);
            return;
        }
    };
    let outcome = match panel.mode {
        PanelMode::New(_) => {
            let Some(command) = commands.into_iter().next() else {
                app.section.panel = Some(panel);
                return;
            };
            app.doc.apply(command).map(|o| (o.description, o.created))
        }
        PanelMode::Edit { .. } => {
            let description = panel.description().to_owned();
            app.doc
                .apply_group(description.clone(), |g| {
                    for c in commands {
                        g.apply(c)?;
                    }
                    Ok(())
                })
                .map(|()| (description, Vec::new()))
        }
    };
    match outcome {
        Ok((description, created)) => {
            // [section, study, cells...]: the new study becomes the active one.
            if matches!(panel.mode, PanelMode::New(_))
                && let Some(id) = created.get(1)
            {
                app.doc.set_active_study(StudyId(*id));
            }
            if let Some(section) = app
                .doc
                .active_study()
                .and_then(|s| display_request(app.doc.project(), s))
                // The panel cut the whole edges; pieces are worked out again.
                && section.split.is_none()
            {
                app.section.display.set_ready(section, computed);
            }
            app.section.aligned = None;
            // UpdateSection may have given the edges new ids: forget what was selected.
            clear_edge_marks(app);
            app.status_note = description;
            close_panel(app);
        }
        Err(e) => {
            app.error = Some(e.to_string());
            app.section.panel = Some(panel);
        }
    }
}

/// Draws the panel in place of the right-hand tabs while it is open. Returns false (and
/// draws nothing) when it is closed.
pub fn show(app: &mut SimpleSimApp, ui: &mut Ui) -> bool {
    let Some(mut panel) = app.section.panel.take() else {
        return false;
    };
    let project = app.doc.project();
    let check = panel.check(project);
    let verdict: Verdict = check.as_ref().map(|_| None).map_err(Clone::clone);
    let title = match panel.mode {
        PanelMode::New(_) => "2D shape",
        PanelMode::Edit { .. } => "Change the 2D shape",
    };
    let click = editors::header(ui, title, &verdict, editors::HelpArea::TwoD);
    ui.label(RichText::new(format!("Study type: {}", panel.kind().title())).weak());
    ui.add_space(6.0);
    draw_body(&mut panel, project, ui, &check);
    crate::ui_help::register(ui.ctx(), crate::ui_help::ids::SECTION_PANEL, ui.min_rect());
    match click {
        Click::None => app.section.panel = Some(panel),
        Click::Cancel => {
            app.section.panel = Some(panel);
            close_panel(app);
        }
        Click::Ok => match check {
            Ok(computed) => apply_ok(app, panel, computed),
            Err(_) => app.section.panel = Some(panel),
        },
    }
    true
}

fn draw_body(
    panel: &mut SectionPanel,
    project: &Project,
    ui: &mut Ui,
    check: &Result<Arc<Computed>, String>,
) {
    ui.label(RichText::new("Take the shape from").strong());
    ui.radio_value(
        &mut panel.source,
        SourceChoice::Plane,
        "A plane through the part",
    );
    ui.radio_value(
        &mut panel.source,
        SourceChoice::FlatFace,
        "A flat face (click it)",
    );
    ui.add_space(4.0);
    match panel.source {
        SourceChoice::Plane => draw_plane(panel, project, ui),
        SourceChoice::FlatFace => {
            let text = match panel.face {
                Some(face) => {
                    let kind = project
                        .part(panel.part)
                        .and_then(|p| p.find_face(face).map(|f| f.kind));
                    format!("{} picked.", editors::face_label(face, kind))
                }
                None => "Click a flat face in the view.".to_owned(),
            };
            ui.label(text);
        }
    }
    if panel.is_axisymmetric() {
        ui.add_space(8.0);
        draw_axis(panel, ui);
    }
    if panel.kind() == StudyType::PlaneStress {
        ui.add_space(8.0);
        let units = project.display_units;
        ui.label(RichText::new("Thickness").strong());
        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(&mut panel.thickness).desired_width(80.0));
            ui.label(units.unit_label(Quantity::Length));
        });
    }
    ui.add_space(8.0);
    draw_check(panel, ui, check);
}

fn draw_plane(panel: &mut SectionPanel, project: &Project, ui: &mut Ui) {
    let units = project.display_units;
    ui.horizontal(|ui| {
        ui.label("Plane");
        for a in WorldAxis::ALL {
            let on = panel.plane == PlaneChoice::Across(a);
            if ui.selectable_label(on, a.name()).clicked() && !on {
                panel.plane = PlaneChoice::Across(a);
                if let Some((lo, hi)) = panel.bounds {
                    panel.position = 0.5 * (component(lo, a) + component(hi, a));
                }
            }
        }
        if panel.is_axisymmetric() {
            let on = panel.plane == PlaneChoice::ThroughAxis;
            let through = ui.selectable_label(on, "Through axis");
            if crate::ui_help::meta(ui, through, crate::ui_help::more::ids::EDITOR_THROUGH_AXIS)
                .clicked()
            {
                panel.plane = PlaneChoice::ThroughAxis;
            }
        }
    });
    match panel.plane {
        PlaneChoice::Across(a) => {
            let (lo, hi) = match panel.bounds {
                Some((lo, hi)) => (component(lo, a), component(hi, a)),
                None => (-1000.0, 1000.0),
            };
            let (lo, hi) = if hi > lo {
                (lo, hi)
            } else {
                (lo - 1.0, lo + 1.0)
            };
            let shown_lo = units.to_display(Quantity::Length, lo);
            let shown_hi = units.to_display(Quantity::Length, hi);
            let mut shown = units
                .to_display(Quantity::Length, panel.position)
                .clamp(shown_lo, shown_hi);
            ui.label(format!(
                "Position along {} ({})",
                a.name(),
                units.unit_label(Quantity::Length)
            ));
            let slider = ui.add(
                Slider::new(&mut shown, shown_lo..=shown_hi)
                    .suffix(format!(" {}", units.unit_label(Quantity::Length)))
                    .trailing_fill(true),
            );
            let changed = crate::ui_help::meta(
                ui,
                slider,
                crate::ui_help::more::ids::EDITOR_SECTION_POSITION,
            )
            .changed();
            if changed {
                panel.position = units.from_display(Quantity::Length, shown);
            }
        }
        PlaneChoice::ThroughAxis => {
            ui.label(RichText::new("The plane that holds the axis.").weak());
        }
        PlaneChoice::Kept { .. } => {
            ui.label(RichText::new("A plane set outside the window; kept as it is.").weak());
        }
    }
    let flip =
        ui.add(Button::new(format!("{} Flip side", icons::ARROWS_LEFT_RIGHT)).selected(panel.flip));
    if crate::ui_help::meta(ui, flip, crate::ui_help::more::ids::EDITOR_SECTION_FLIP).clicked() {
        panel.flip = !panel.flip;
    }
}

fn component(v: Vec3, a: WorldAxis) -> f64 {
    v.to_array()[a.index()]
}

fn draw_axis(panel: &mut SectionPanel, ui: &mut Ui) {
    ui.label(RichText::new("Axis").strong());
    for a in WorldAxis::ALL {
        let on = panel.axis == AxisChoice::World(a);
        if ui
            .radio(on, format!("{} through the origin", a.name()))
            .clicked()
        {
            panel.axis = AxisChoice::World(a);
        }
    }
    let picking = matches!(panel.axis, AxisChoice::Waiting | AxisChoice::Picked { .. });
    if ui
        .radio(picking, "Click a round face or a straight edge")
        .clicked()
        && !picking
    {
        panel.axis = AxisChoice::Waiting;
    }
    match &panel.axis {
        AxisChoice::Picked { label, .. } => {
            ui.label(label.as_str());
        }
        AxisChoice::Waiting => {
            let text = match &panel.edges {
                AxisEdges::Loading(_) => "Reading the part's edges…".to_owned(),
                AxisEdges::Failed(m) => format!("{m} Round faces can still be clicked."),
                _ => "Click a round face or a straight edge in the view.".to_owned(),
            };
            ui.label(RichText::new(text).weak());
        }
        AxisChoice::World(_) => {}
        AxisChoice::None => {
            ui.label(RichText::new("Choose the axis the part turns about.").weak());
        }
    }
}

/// The live line under the entries: the shape found, or what is wrong.
fn draw_check(panel: &SectionPanel, ui: &mut Ui, check: &Result<Arc<Computed>, String>) {
    match check {
        Ok(computed) => {
            let text = if panel.is_axisymmetric() {
                "The shape is all on one side of the axis."
            } else {
                "The 2D shape is ready."
            };
            ui.colored_label(
                crate::layout::ready_color(ui.visuals().dark_mode),
                format!("{} {text}", icons::CHECK),
            );
            for note in &computed.shape.notes {
                ui.label(RichText::new(note).weak());
            }
        }
        Err(message) => {
            let working = message.ends_with('…');
            let color = if working {
                ui.visuals().weak_text_color()
            } else {
                crate::layout::attention_color(ui.visuals().dark_mode)
            };
            let mark = if working { icons::HOURGLASS } else { icons::X };
            ui.colored_label(color, format!("{mark} {message}"));
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::testing::WaitForGmsh;
    use simplesim_core::{DisplayUnits, Face, StepFile};

    fn face(id: u32, kind: FaceKind) -> Face {
        Face {
            id: FaceId(id),
            kind,
            area: 100.0,
            centroid: Vec3::new(0.0, 0.0, 0.0),
            normal: (kind == FaceKind::Plane).then(|| Vec3::new(0.0, 0.0, 1.0)),
            axis: (kind == FaceKind::Cylinder).then(|| Axis {
                origin: Vec3::new(1.0, 2.0, 3.0),
                direction: Vec3::new(0.0, 0.0, 1.0),
            }),
            radius: None,
            fingerprint: format!("f{id}"),
        }
    }

    fn project() -> (Project, PartId) {
        let mut p = Project::new("t");
        let mut s = simplesim_core::Session::new(p.clone());
        let created = s
            .apply(Command::AddPart {
                name: "Plate".into(),
                step: StepFile::new("plate.step", b"x".to_vec()),
                faces: vec![face(1, FaceKind::Plane), face(2, FaceKind::Cylinder)],
                edges: Vec::new(),
            })
            .unwrap();
        p = s.project().clone();
        (p, PartId(created.created[0]))
    }

    fn bounds() -> Option<(Vec3, Vec3)> {
        Some((Vec3::new(0.0, 0.0, 0.0), Vec3::new(100.0, 50.0, 20.0)))
    }

    fn plane(project: &Project, part: PartId, kind: StudyType) -> SectionPanel {
        SectionPanel::new(project, part, kind, bounds())
    }

    fn request(panel: &SectionPanel, project: &Project) -> ShapeRequest {
        panel.request(project).unwrap()
    }

    #[test]
    fn a_new_plane_study_starts_across_z_in_the_middle() {
        let (p, part) = project();
        let panel = plane(&p, part, StudyType::PlaneStress);
        let r = request(&panel, &p);
        assert_eq!(
            r.source,
            SectionSource::Plane {
                origin: Vec3::new(0.0, 0.0, 10.0),
                normal: Vec3::new(0.0, 0.0, 1.0)
            }
        );
        assert_eq!(r.axis, None);
        assert_eq!(r.axes, None);
    }

    #[test]
    fn plane_x_y_z_position_and_flip_make_the_cutting_plane() {
        let (p, part) = project();
        let mut panel = plane(&p, part, StudyType::PlaneStrain);
        for (a, normal) in [
            (WorldAxis::X, Vec3::new(1.0, 0.0, 0.0)),
            (WorldAxis::Y, Vec3::new(0.0, 1.0, 0.0)),
            (WorldAxis::Z, Vec3::new(0.0, 0.0, 1.0)),
        ] {
            panel.plane = PlaneChoice::Across(a);
            panel.position = 12.5;
            panel.flip = false;
            let mut origin = [0.0; 3];
            origin[a.index()] = 12.5;
            assert_eq!(
                request(&panel, &p).source,
                SectionSource::Plane {
                    origin: Vec3::new(origin[0], origin[1], origin[2]),
                    normal
                }
            );
            panel.flip = true;
            assert_eq!(
                request(&panel, &p).source,
                SectionSource::Plane {
                    origin: Vec3::new(origin[0], origin[1], origin[2]),
                    normal: Vec3::new(-normal.x, -normal.y, -normal.z)
                }
            );
        }
    }

    #[test]
    fn a_flat_face_needs_a_click_and_must_be_flat() {
        let (p, part) = project();
        let mut panel = plane(&p, part, StudyType::PlaneStress);
        panel.source = SourceChoice::FlatFace;
        assert_eq!(
            panel.request(&p).unwrap_err(),
            "Click a flat face in the view."
        );
        panel.face = Some(FaceId(2));
        assert_eq!(
            panel.request(&p).unwrap_err(),
            "That face is not flat. Click a flat face."
        );
        panel.face = Some(FaceId(1));
        assert_eq!(
            request(&panel, &p).source,
            SectionSource::FlatFace { face: FaceId(1) }
        );
    }

    #[test]
    fn axisymmetric_axis_choices() {
        let (p, part) = project();
        let mut panel = plane(&p, part, StudyType::Axisymmetric);
        // The user always picks the axis: nothing is chosen at first, so there is
        // nothing to cut and OK stays greyed.
        assert_eq!(panel.axis, AxisChoice::None);
        assert_eq!(
            panel.request(&p).unwrap_err(),
            "Pick the axis: X, Y or Z through the origin, or click a round face or a straight edge."
        );
        assert_eq!(
            panel.check(&p).unwrap_err(),
            "Pick the axis: X, Y or Z through the origin, or click a round face or a straight edge."
        );
        panel.axis = AxisChoice::World(WorldAxis::Z);
        let r = request(&panel, &p);
        assert_eq!(
            r.axis,
            Some(Axis {
                origin: Vec3::new(0.0, 0.0, 0.0),
                direction: Vec3::new(0.0, 0.0, 1.0)
            })
        );
        assert!(matches!(r.source, SectionSource::Plane { .. }));
        // X, Y or Z through the origin.
        panel.axis = AxisChoice::World(WorldAxis::X);
        assert_eq!(
            request(&panel, &p).axis.unwrap().direction,
            Vec3::new(1.0, 0.0, 0.0)
        );
        // Nothing clicked yet: no request.
        panel.axis = AxisChoice::Waiting;
        assert_eq!(
            panel.request(&p).unwrap_err(),
            "Click a round face or a straight edge to set the axis."
        );
        // A click on the cylinder gives its axis.
        let choice = axis_from_pick(
            p.part(part),
            &AxisEdges::None,
            simplesim_mesh::Pick::Face(FaceId(2)),
        )
        .unwrap();
        panel.axis = choice;
        assert_eq!(
            request(&panel, &p).axis.unwrap().origin,
            Vec3::new(1.0, 2.0, 3.0)
        );
        // A flat face is not an axis.
        assert!(
            axis_from_pick(
                p.part(part),
                &AxisEdges::None,
                simplesim_mesh::Pick::Face(FaceId(1))
            )
            .is_err()
        );
    }

    #[test]
    fn a_straight_edge_gives_an_axis_and_a_curve_does_not() {
        let (p, part) = project();
        let line = simplesim_mesh::CadEdge {
            id: 7,
            kind: simplesim_mesh::EdgeKind::Line,
            length: 10.0,
            points: vec![[0.0, 0.0, 0.0], [0.0, 10.0, 0.0]],
            vertices: Vec::new(),
            circle: None,
        };
        let arc = simplesim_mesh::CadEdge {
            id: 8,
            kind: simplesim_mesh::EdgeKind::Circle,
            ..line.clone()
        };
        let topology = simplesim_mesh::CadTopology {
            edges: vec![line, arc],
            vertices: Vec::new(),
        };
        let edges = AxisEdges::Ready(topology);
        let choice = axis_from_pick(p.part(part), &edges, simplesim_mesh::Pick::Edge(7)).unwrap();
        let AxisChoice::Picked { axis, .. } = choice else {
            panic!("expected a picked axis");
        };
        assert_eq!(axis.direction, Vec3::new(0.0, 10.0, 0.0));
        assert!(axis_from_pick(p.part(part), &edges, simplesim_mesh::Pick::Edge(8)).is_err());
    }

    #[test]
    fn thickness_is_typed_in_display_units_and_kept_in_mm() {
        let (mut p, part) = project();
        p.display_units = DisplayUnits::Ips;
        let mut panel = plane(&p, part, StudyType::PlaneStress);
        // The part is 20 mm tall (bounds); that is the starting thickness, shown in inches.
        assert_eq!(value_of(&panel.thickness).unwrap(), 20.0 / 25.4);
        panel.thickness = "0.5".into();
        assert!((panel.thickness_mm(&p).unwrap() - 12.7).abs() < 1e-12);
        panel.thickness = "0".into();
        assert!(panel.thickness_mm(&p).is_err());
        panel.thickness = "abc".into();
        assert!(panel.thickness_mm(&p).is_err());
    }

    fn computed() -> Computed {
        let axes = InPlaneAxes {
            u: Vec3::new(1.0, 0.0, 0.0),
            v: Vec3::new(0.0, 1.0, 0.0),
        };
        Computed {
            source: SectionSource::Plane {
                origin: Vec3::new(0.0, 0.0, 10.0),
                normal: Vec3::new(0.0, 0.0, 1.0),
            },
            axes,
            axis: None,
            shape: SectionShape {
                frame: simplesim_core::run::PlaneFrame {
                    origin: [0.0; 3],
                    u: [1.0, 0.0, 0.0],
                    v: [0.0, 1.0, 0.0],
                },
                area: 1.0,
                edges: Vec::new(),
                outline: Vec::new(),
                positions: Vec::new(),
                triangles: Vec::new(),
                notes: Vec::new(),
            },
        }
    }

    #[test]
    fn ok_on_a_new_panel_is_one_new_study_2d_command_with_the_thickness_in_mm() {
        let (p, part) = project();
        let mut panel = plane(&p, part, StudyType::PlaneStress);
        assert_eq!(panel.thickness, "20");
        panel.thickness = "4".into();
        let commands = panel.commands(&p, &computed()).unwrap();
        let [
            Command::NewStudy2d {
                dimension,
                part: cmd_part,
                section_name,
                name,
                ..
            },
        ] = commands.as_slice()
        else {
            panic!("expected one NewStudy2d");
        };
        assert_eq!(*dimension, Dimension::PlaneStress { thickness: 4.0 });
        assert_eq!(*cmd_part, part);
        assert_eq!(section_name, "2D shape 1");
        assert_eq!(name, "Study 1");
        // Plane strain and axisymmetric have no thickness.
        let panel = plane(&p, part, StudyType::PlaneStrain);
        let commands = panel.commands(&p, &computed()).unwrap();
        assert!(matches!(
            commands[0],
            Command::NewStudy2d {
                dimension: Dimension::PlaneStrain,
                ..
            }
        ));
    }

    #[test]
    fn new_study_2d_is_one_undo_step_that_removes_study_and_section() {
        let (p, part) = project();
        let panel = plane(&p, part, StudyType::PlaneStrain);
        let commands = panel.commands(&p, &computed()).unwrap();
        let mut doc = crate::document::Document::from_recovered(p.clone());
        for c in commands {
            doc.apply(c).unwrap();
        }
        assert_eq!(doc.project().sections.len(), 1);
        assert_eq!(doc.project().studies.len(), 1);
        assert!(doc.undo().is_some());
        assert!(doc.project().sections.is_empty());
        assert!(doc.project().studies.is_empty());
        assert!(doc.undo().is_none() || doc.project().studies.is_empty());
    }

    #[test]
    fn editing_a_shape_updates_the_section_and_the_thickness_together() {
        let (p, part) = project();
        let panel = plane(&p, part, StudyType::PlaneStress);
        let mut doc = crate::document::Document::from_recovered(p);
        for c in panel.commands(doc.project(), &computed()).unwrap() {
            doc.apply(c).unwrap();
        }
        let study = doc.project().studies[0].clone();
        let mut edit = SectionPanel::edit(doc.project(), &study, bounds()).unwrap();
        // Read back: across Z at 10 mm, thickness 20 (the part's height).
        assert_eq!(edit.plane, PlaneChoice::Across(WorldAxis::Z));
        assert_eq!(edit.position, 10.0);
        assert!(!edit.flip);
        edit.thickness = "3".into();
        edit.position = 5.0;
        let new = Computed {
            source: edit.request(doc.project()).unwrap().source,
            ..computed()
        };
        let commands = edit.commands(doc.project(), &new).unwrap();
        assert_eq!(commands.len(), 2);
        assert!(matches!(commands[0], Command::UpdateSection { .. }));
        assert!(matches!(
            commands[1],
            Command::SetStudyDimension {
                dimension: Dimension::PlaneStress { thickness: 3.0 },
                ..
            }
        ));
        // The same thickness gives only the section command.
        edit.thickness = "20".into();
        assert_eq!(edit.commands(doc.project(), &new).unwrap().len(), 1);
    }

    #[test]
    fn ok_is_greyed_until_the_shape_is_ready() {
        let (p, part) = project();
        let panel = plane(&p, part, StudyType::PlaneStrain);
        assert_eq!(panel.check(&p).unwrap_err(), "Working out the 2D shape…");
        let mut panel = panel;
        panel.thickness = "abc".into();
        // Plane strain has no thickness, so it does not matter there.
        assert!(panel.check(&p).unwrap_err().starts_with("Working"));
        let mut stress = plane(&p, part, StudyType::PlaneStress);
        stress.thickness = "abc".into();
        assert_eq!(
            stress.check(&p).unwrap_err(),
            "The thickness must be a number above zero."
        );
    }

    #[test]
    fn a_ready_shape_opens_ok_and_a_failed_cut_shows_its_message() {
        let (p, part) = project();
        let mut panel = plane(&p, part, StudyType::Axisymmetric);
        panel.axis = AxisChoice::World(WorldAxis::Z);
        let request = request(&panel, &p);
        panel.feed.set_ready(request.clone(), Arc::new(computed()));
        assert!(panel.check(&p).is_ok());
        panel.feed.state = Feed::Failed(request, simplesim_mesh::CROSSES_AXIS.into());
        assert_eq!(
            panel.check(&p).unwrap_err(),
            "The 2D shape crosses the axis. Pick another axis or cut plane."
        );
    }

    #[test]
    fn the_display_request_follows_the_stored_section() {
        let (p, part) = project();
        let panel = plane(&p, part, StudyType::Axisymmetric);
        let mut doc = crate::document::Document::from_recovered(p);
        let mut c = computed();
        c.axis = Some(Axis {
            origin: Vec3::new(0.0, 0.0, 10.0),
            direction: Vec3::new(0.0, 1.0, 0.0),
        });
        for cmd in panel.commands(doc.project(), &c).unwrap() {
            doc.apply(cmd).unwrap();
        }
        let study = doc.project().studies[0].clone();
        let r = display_request(doc.project(), &study).unwrap();
        assert_eq!(r.part, part);
        assert_eq!(r.axes, Some(c.axes));
        assert_eq!(r.axis, c.axis);
        // A 3D study has none.
        let mut three_d = study;
        three_d.dimension = Dimension::Solid3d;
        assert!(display_request(doc.project(), &three_d).is_none());
    }

    /// The thread helper gives the answer once and tells when the thread ended silently.
    #[test]
    fn a_background_job_answers_once() {
        let job = BgJob::start("test-job", || 7).unwrap();
        let mut answer = None;
        for _ in 0..200 {
            if let Ok(Some(v)) = job.poll() {
                answer = Some(v);
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(answer, Some(7));
    }

    #[test]
    fn the_toolbar_entries_open_the_panel() {
        let _idle = WaitForGmsh;
        let mut app = SimpleSimApp::with_settings(crate::settings::UiSettings::default());
        // No part yet: a plain message.
        app.pending_action = Some(Action::NewStudyAxisymmetric);
        app.handle_pending_action();
        assert!(app.error.is_some());
        assert!(app.section.panel.is_none());
    }

    /// Runs frames until the panel's cut is no longer being worked out.
    fn settle(app: &mut SimpleSimApp, ctx: &egui::Context) {
        for _ in 0..600 {
            frame(app, ctx);
            let project = app.doc.project();
            let panel = app.section.panel.as_ref().unwrap();
            let working = panel
                .request(project)
                .map(|r| matches!(panel.feed.view(&r), FeedView::Working))
                .unwrap_or(false);
            if !working {
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        panic!("the 2D shape was never worked out");
    }

    fn app_with_part(solid: &simplesim_mesh::Solid) -> Option<(SimpleSimApp, PartId)> {
        if !simplesim_mesh::is_available() {
            assert!(
                std::env::var("SIMPLESIM_REQUIRE_GMSH").is_err(),
                "Gmsh is required but could not be loaded"
            );
            eprintln!("SKIPPED: the Gmsh library is not available");
            return None;
        }
        let bytes = simplesim_mesh::build_step(solid).unwrap();
        let imported = simplesim_mesh::import_cad("part.step", &bytes).unwrap();
        let mut app = SimpleSimApp::with_settings(crate::settings::UiSettings::default());
        let part =
            crate::import::add_part(&mut app.doc, "part.step", bytes, imported.faces).unwrap();
        app.parts
            .insert_ready(app.doc.project(), part, Arc::new(imported.display));
        Some((app, part))
    }

    #[test]
    fn a_plate_with_a_hole_becomes_a_plane_stress_study_in_one_undo_step() {
        use simplesim_mesh::Solid;
        let _idle = WaitForGmsh;
        let plate = Solid::cuboid([0.0; 3], [100.0, 50.0, 10.0]).cut(Solid::cylinder(
            [50.0, 25.0, -1.0],
            [0.0, 0.0, 12.0],
            8.0,
        ));
        let Some((mut app, _part)) = app_with_part(&plate) else {
            return;
        };
        let ctx = egui::Context::default();
        let studies_before = app.doc.project().studies.len();
        app.pending_action = Some(Action::NewStudyPlaneStress);
        app.handle_pending_action();
        assert!(app.section.panel.is_some());
        // The slider starts in the middle of the part.
        assert!((app.section.panel.as_ref().unwrap().position - 5.0).abs() < 1e-6);
        settle(&mut app, &ctx);
        let panel = app.section.panel.take().unwrap();
        let computed = panel.check(app.doc.project()).unwrap();
        // Four sides and the hole.
        assert_eq!(computed.shape.edges.len(), 5);
        assert!((computed.shape.area - (5000.0 - std::f64::consts::PI * 64.0)).abs() < 1e-3);
        apply_ok(&mut app, panel, computed);
        assert!(app.section.panel.is_none());
        let project = app.doc.project();
        assert_eq!(project.studies.len(), studies_before + 1);
        let study = app.doc.active_study().unwrap();
        // The plate is 10 mm tall, so it starts 10 mm thick.
        assert_eq!(study.dimension, Dimension::PlaneStress { thickness: 10.0 });
        let section = project.section(study.section.unwrap()).unwrap();
        assert_eq!(section.edges.len(), 5);
        // The face-on view is on and draws the shape from the stored section.
        app.section.display.set_ready(
            display_request(project, study).unwrap(),
            Arc::new(Computed {
                source: section.source.clone(),
                axes: section.axes,
                axis: section.axis,
                shape: simplesim_mesh::section_shape(
                    project.part(section.part).unwrap(),
                    &section.source,
                    &section.axes,
                    None,
                )
                .unwrap(),
            }),
        );
        frame(&mut app, &ctx);
        assert!(app.view.flat);
        assert!(displayed_shape(&app).is_some());
        // One undo removes the study and its shape.
        assert!(app.doc.undo().is_some());
        assert_eq!(app.doc.project().studies.len(), studies_before);
        assert!(app.doc.project().sections.is_empty());
    }

    #[test]
    fn pieces_of_faces_and_edges_are_what_the_views_draw() {
        use simplesim_core::{PartAxis, SplitAt, SplitLineKind, SplitPlane, SplitPointPlace};
        use simplesim_mesh::{Solid, split};
        let _idle = WaitForGmsh;
        let plate = Solid::cuboid([0.0; 3], [100.0, 50.0, 10.0]);
        let Some((mut app, part)) = app_with_part(&plate) else {
            return;
        };
        let ctx = egui::Context::default();
        app.pending_action = Some(Action::NewStudyPlaneStress);
        app.handle_pending_action();
        settle(&mut app, &ctx);
        let panel = app.section.panel.take().unwrap();
        let computed = panel.check(app.doc.project()).unwrap();
        apply_ok(&mut app, panel, computed);

        // A split point: the drawing is worked out again, with the edge as two pieces.
        let study = app.doc.active_study().unwrap().clone();
        let section = study.section.unwrap();
        let edge = app.doc.project().section(section).unwrap().edges[0].id;
        let place = SplitPointPlace {
            edge,
            from: simplesim_core::EdgeEnd::Start,
            at: SplitAt::Percent { percent: 30.0 },
        };
        let command = split::add_point(app.doc.project(), section, "Split", place).unwrap();
        app.doc.apply(command).unwrap();
        let stored = app.doc.project().section(section).unwrap().clone();
        assert_eq!(stored.edges.len(), 5);
        let request = display_request(app.doc.project(), &study).unwrap();
        let shape = compute(app.doc.project().part(part).unwrap(), &request)
            .unwrap()
            .shape;
        assert_eq!(shape.edges.len(), shape.outline.len());
        let ids = |edges: &[simplesim_core::SectionEdge]| -> BTreeSet<EdgeId> {
            edges.iter().map(|e| e.id).collect()
        };
        assert_eq!(ids(&shape.edges), ids(&stored.edges));

        // A split line: the held drawing no longer fits, and the new one has the pieces.
        let faces = app.doc.project().part(part).unwrap().faces.clone();
        let top = faces
            .iter()
            .max_by(|a, b| a.centroid.z.total_cmp(&b.centroid.z));
        let kind = SplitLineKind::Plane {
            faces: vec![top.unwrap().id],
            plane: SplitPlane::Axis {
                axis: PartAxis::X,
                position: 25.0,
            },
        };
        let command = split::add_line(app.doc.project(), part, "Split", kind).unwrap();
        app.doc.apply(command).unwrap();
        for _ in 0..1500 {
            app.parts.sync(app.doc.project(), &ctx);
            app.parts.poll();
            if !app.parts.is_loading() {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let Some(crate::view3d::PartState::Ready(drawn)) = app.parts.get(part) else {
            panic!("the split part was never drawn");
        };
        let drawn: BTreeSet<FaceId> = drawn.mesh.triangle_faces.iter().copied().collect();
        let now = app.doc.project().part(part).unwrap();
        assert_eq!(now.faces.len(), 7);
        assert_eq!(drawn, now.faces.iter().map(|f| f.id).collect());
    }

    #[test]
    fn an_axisymmetric_shape_that_crosses_the_axis_greys_ok_with_the_message() {
        use simplesim_mesh::Solid;
        let _idle = WaitForGmsh;
        let shaft = Solid::cylinder([0.0, 0.0, 0.0], [0.0, 0.0, 30.0], 10.0);
        let Some((mut app, _part)) = app_with_part(&shaft) else {
            return;
        };
        let ctx = egui::Context::default();
        app.pending_action = Some(Action::NewStudyAxisymmetric);
        app.handle_pending_action();
        // A plane across Z with the axis along Z: the axis does not lie in the plane.
        {
            let panel = app.section.panel.as_mut().unwrap();
            assert_eq!(panel.axis, AxisChoice::None);
            panel.axis = AxisChoice::World(WorldAxis::Z);
            panel.plane = PlaneChoice::Across(WorldAxis::Z);
            panel.position = 15.0;
        }
        settle(&mut app, &ctx);
        let panel = app.section.panel.as_ref().unwrap();
        assert_eq!(
            panel.check(app.doc.project()).unwrap_err(),
            simplesim_mesh::CROSSES_AXIS
        );
        // The plane through the axis works, and the study is axisymmetric.
        app.section.panel.as_mut().unwrap().plane = PlaneChoice::ThroughAxis;
        settle(&mut app, &ctx);
        let panel = app.section.panel.take().unwrap();
        let computed = panel.check(app.doc.project()).unwrap();
        assert!(computed.axis.is_some());
        apply_ok(&mut app, panel, computed);
        let study = app.doc.active_study().unwrap();
        assert_eq!(study.dimension, Dimension::Axisymmetric);
        let section = app.doc.project().section(study.section.unwrap()).unwrap();
        assert!(section.axis.is_some());
        assert!(!section.edges.is_empty());
    }

    #[test]
    fn ok_waits_for_the_part_size_and_the_panel_takes_it_when_it_arrives() {
        let (p, part) = project();
        let mut panel = SectionPanel::new(&p, part, StudyType::PlaneStrain, None);
        panel
            .feed
            .set_ready(panel.request(&p).unwrap(), Arc::new(computed()));
        assert_eq!(
            panel.check(&p).unwrap_err(),
            "Waiting for the part to load."
        );
        panel.bounds = bounds();
        assert!(panel.check(&p).is_ok());
    }

    #[test]
    fn opening_another_editor_closes_the_panel() {
        let mut app = SimpleSimApp::with_settings(crate::settings::UiSettings::default());
        let (p, part) = project();
        app.doc = crate::document::Document::from_recovered(p);
        app.doc
            .apply(Command::NewStudy {
                name: "Study 1".into(),
                dimension: Dimension::Solid3d,
                part: Some(part),
                section: None,
            })
            .unwrap();
        let panel = SectionPanel::new(app.doc.project(), part, StudyType::PlaneStress, bounds());
        app.section.panel = Some(panel);
        app.pending_action = Some(Action::AddFixed);
        app.handle_pending_action();
        assert!(app.section.panel.is_none());
        assert!(app.setup.editor.is_some());
        // Also when an editor is opened some other way (a double-click in the tree).
        let panel = SectionPanel::new(app.doc.project(), part, StudyType::PlaneStress, bounds());
        app.section.panel = Some(panel);
        frame(&mut app, &egui::Context::default());
        assert!(app.section.panel.is_none());
    }

    #[test]
    fn a_round_face_click_sets_the_axis_even_while_the_edges_are_loading() {
        let mut app = SimpleSimApp::with_settings(crate::settings::UiSettings::default());
        let (p, part) = project();
        app.doc = crate::document::Document::from_recovered(p);
        let mut panel =
            SectionPanel::new(app.doc.project(), part, StudyType::Axisymmetric, bounds());
        panel.axis = AxisChoice::Waiting;
        app.section.panel = Some(panel);
        // A plain face click, as the view sends while no pick overlay is up.
        app.view.push_event(ViewEvent::FaceClick {
            part,
            face: Some(FaceId(2)),
            add: false,
            hide: false,
        });
        panel_clicks(&mut app);
        let axis = &app.section.panel.as_ref().unwrap().axis;
        assert!(matches!(axis, AxisChoice::Picked { label, .. } if label.contains("cylinder")));
        // A flat face is explained, not dropped.
        app.section.panel.as_mut().unwrap().axis = AxisChoice::Waiting;
        app.view.push_event(ViewEvent::FaceClick {
            part,
            face: Some(FaceId(1)),
            add: false,
            hide: false,
        });
        panel_clicks(&mut app);
        assert!(app.status_note.contains("not round"), "{}", app.status_note);
    }

    #[test]
    fn changing_the_shape_clears_the_selected_edges() {
        let (p, part) = project();
        let panel = plane(&p, part, StudyType::PlaneStress);
        let mut app = SimpleSimApp::with_settings(crate::settings::UiSettings::default());
        app.doc = crate::document::Document::from_recovered(p);
        for c in panel.commands(app.doc.project(), &computed()).unwrap() {
            app.doc.apply(c).unwrap();
        }
        let study = app.doc.project().studies[0].clone();
        app.doc.set_active_study(study.id);
        app.section.idle_edges.insert(EdgeId(2));
        app.section.edge_selection.insert(EdgeId(2));
        app.section.hover_edge = Some(EdgeId(2));
        let edit = SectionPanel::edit(app.doc.project(), &study, bounds()).unwrap();
        let computed = Arc::new(computed());
        app.section.panel = None;
        apply_ok(&mut app, edit, computed);
        assert!(app.section.idle_edges.is_empty());
        assert!(app.section.edge_selection.is_empty());
        assert_eq!(app.section.hover_edge, None);
    }
}

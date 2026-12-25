//! The set-up editors (`docs/UI.md`, "Left: work tree"). Opening one swaps the work tree
//! for an editor with ✓ OK and ✗ Cancel at the top, like the SolidWorks PropertyManager.
//!
//! The editors are Fixed support ([`fixture`]), Force and Pressure loads ([`load`]), Mesh
//! ([`mesh`]) and face groups ([`face_group`]). Each builds core commands when OK is clicked,
//! and they go through `Document::apply` (or `apply_group` for several), so they can be
//! undone. The window hooks are [`frame`] (each frame: CAD reads, face clicks, the rename
//! dialog), [`handle_action`] (toolbar buttons), [`show`] (the editor drawing, called from
//! the work tree), [`tree_menu`] / [`edit_item`] (the right-click menu and double-click on
//! a tree item) and [`face_menu`] (the right-click menu on a face in the 3D view).

pub mod beam;
pub mod centrifugal;
pub mod connector;
pub mod coord_system;
pub mod cross_section_editor;
pub mod cylindrical;
pub mod direction;
pub mod edges;
pub mod face_group;
pub mod face_menu;
pub mod fine_model;
pub mod fixture;
pub mod fixture_kinds;
pub mod frame_picks;
pub mod gravity;
pub mod joint;
pub mod load;
pub mod load_kinds;
pub mod magnitude;
pub mod mesh;
pub mod mesh_adaptive;
pub mod move_part;
pub mod number_box;
pub mod orthotropic;
pub mod part_edges;
pub mod picks;
pub mod plane_axes;
pub mod preview;
pub mod remote;
pub mod section;
pub mod shell;
pub mod split_line;
pub mod split_point;
pub mod splits;
pub mod unfinished;

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Duration;

use egui::{Button, RichText, Ui};
use egui_phosphor::regular as icons;
use simplesim_core::assembly::JointKind;
use simplesim_core::{
    Command, ConnectorId, FaceGroupId, FaceId, FaceKind, Fixture, FixtureKind, FrameId, JointId,
    Load, LoadKind, PartEdgeId, PartId, Project, Study,
};

use crate::actions::Action;
use crate::app::{RightTab, SimpleSimApp};
use crate::import::{self, ImportDone, ImportJob};
use crate::view3d::ViewEvent;

pub use beam::BeamEditor;
pub use centrifugal::CentrifugalEditor;
pub use connector::{ConnectorEditor, Which};
pub use coord_system::CoordSystemEditor;
pub use cross_section_editor::CrossSectionEditor;
pub use cylindrical::CylindricalEditor;
pub use direction::DirectionEditor;
pub use face_group::FaceGroupEditor;
pub use fine_model::FineModelEditor;
pub use fixture::{FixtureEditor, SupportType};
pub use fixture_kinds::{FixtureChoice, FixtureKindEditor};
pub use frame_picks::FramePicks;
pub use gravity::GravityEditor;
pub use joint::{GapEditor, JointEditor};
pub use load::{LoadChoice, LoadEditor};
pub use load_kinds::{LoadKindChoice, LoadKindEditor};
pub use mesh::MeshEditor;
pub use move_part::MovePartEditor;
pub use remote::RemoteEditor;
pub use shell::ShellEditor;
pub use split_line::SplitLineEditor;
pub use split_point::SplitPointEditor;

/// What an editor says about its current entries: the command OK would apply, `Ok(None)`
/// when nothing changed, or the plain-English reason OK is off.
pub type Verdict = Result<Option<Command>, String>;

/// Which button was clicked at the top of an editor this frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Click {
    /// Nothing was clicked.
    None,
    /// ✓ OK.
    Ok,
    /// ✗ Cancel.
    Cancel,
}

/// One open editor.
pub enum Editor {
    /// Fixed support on faces.
    Fixture(FixtureEditor),
    /// Force or pressure on faces.
    Load(LoadEditor),
    /// Hinge, prescribed displacement or elastic support on faces.
    FixtureKind(FixtureKindEditor),
    /// Torque or bearing load on faces.
    LoadKind(LoadKindEditor),
    /// A centrifugal load: the whole part spinning about an axis.
    Centrifugal(CentrifugalEditor),
    /// A cylindrical fixture on round faces.
    Cylindrical(CylindricalEditor),
    /// A remote load / mass joined to faces.
    Remote(RemoteEditor),
    /// The directions of an orthotropic material.
    Direction(Box<DirectionEditor>),
    /// Gravity on the whole part.
    Gravity(GravityEditor),
    /// Draft or high-quality mesh.
    Mesh(MeshEditor),
    /// A face group: a named set of faces.
    FaceGroup(FaceGroupEditor),
    /// Fixtures, loads and groups on the edges of a 2D shape (see [`edges`]).
    Edge(edges::EdgeEditor),
    /// A coordinate system (Advanced mode; see [`coord_system`]).
    CoordSystem(Box<CoordSystemEditor>),
    /// A split line on faces of the part (see [`split_line`]).
    SplitLine(Box<SplitLineEditor>),
    /// A split point on an edge of a 2D shape (see [`split_point`]).
    SplitPoint(Box<SplitPointEditor>),
    /// Moving and turning a part (see [`move_part`]).
    MovePart(Box<MovePartEditor>),
    /// A joint between two parts (see [`joint`]).
    Joint(Box<JointEditor>),
    /// The gap that counts as touching for the study.
    Gap(Box<GapEditor>),
    /// A rigid link, spring, pin or bolt (see [`connector`]).
    Connector(Box<ConnectorEditor>),
    /// A fine model: its box, mesh and limit (see [`fine_model`]).
    FineModel(Box<FineModelEditor>),
    /// A shell: its faces and thicknesses (see [`shell`]).
    Shell(Box<ShellEditor>),
    /// A frame of beams (see [`beam`]).
    Beams(Box<BeamEditor>),
    /// A cross-section of beams (see [`cross_section_editor`]).
    CrossSection(Box<CrossSectionEditor>),
}

impl Editor {
    /// The editor's heading.
    pub fn title(&self) -> &'static str {
        match self {
            Self::Fixture(e) => e.support.title(),
            Self::Load(e) => e.choice.title(),
            Self::FixtureKind(e) => e.choice.title(),
            Self::LoadKind(e) => e.choice.title(),
            Self::Centrifugal(_) => "Centrifugal load",
            Self::Cylindrical(_) => "Cylindrical fixture",
            Self::Remote(_) => "Remote load / mass",
            Self::Direction(_) => "Material direction",
            Self::Gravity(_) => "Gravity",
            Self::Mesh(_) => "Mesh",
            Self::FaceGroup(_) => "Face group",
            Self::Edge(e) => e.title(),
            Self::CoordSystem(_) => "Coordinate system",
            Self::SplitLine(_) => "Split line",
            Self::SplitPoint(_) => "Split point",
            Self::MovePart(_) => "Move part",
            Self::Joint(_) => "Joint",
            Self::Gap(_) => "Gap that counts as touching",
            Self::Connector(e) => e.which.title(),
            Self::FineModel(_) => "Fine model",
            Self::Shell(_) => "Shell",
            Self::Beams(_) => "Beams",
            Self::CrossSection(_) => "Cross-section",
        }
    }

    /// The faces picked in the viewport, for the editors that pick faces. `None` while
    /// the editor uses a face group instead (clicks then do nothing).
    pub fn picks(&self) -> Option<&BTreeSet<FaceId>> {
        match self {
            Self::Fixture(e) => e.group.is_none().then_some(&e.faces),
            Self::Load(e) => e.group.is_none().then_some(&e.faces),
            Self::FixtureKind(e) => e.group.is_none().then_some(&e.faces),
            Self::LoadKind(e) => e.group.is_none().then_some(&e.faces),
            Self::Centrifugal(e) => e.picks(),
            Self::Cylindrical(e) => e.group.is_none().then_some(&e.faces),
            Self::Remote(e) => e.group.is_none().then_some(&e.faces),
            Self::Direction(_) => None,
            Self::FaceGroup(e) => Some(&e.faces),
            Self::Gravity(e) => e.picks(),
            Self::Mesh(e) => e.faces(),
            Self::Shell(e) => Some(&e.faces),
            Self::Beams(_) | Self::CrossSection(_) => None,
            Self::Edge(_) | Self::CoordSystem(_) | Self::SplitLine(_) | Self::SplitPoint(_) => None,
            Self::MovePart(_) | Self::Joint(_) | Self::Gap(_) | Self::Connector(_) => None,
            Self::FineModel(_) => None,
        }
    }

    fn picks_mut(&mut self) -> Option<&mut BTreeSet<FaceId>> {
        match self {
            Self::Fixture(e) => e.group.is_none().then_some(&mut e.faces),
            Self::Load(e) => e.group.is_none().then_some(&mut e.faces),
            Self::FixtureKind(e) => e.group.is_none().then_some(&mut e.faces),
            Self::LoadKind(e) => e.group.is_none().then_some(&mut e.faces),
            Self::Centrifugal(e) => e.picks_mut(),
            Self::Cylindrical(e) => e.group.is_none().then_some(&mut e.faces),
            Self::Remote(e) => e.group.is_none().then_some(&mut e.faces),
            Self::Direction(_) => None,
            Self::FaceGroup(e) => Some(&mut e.faces),
            Self::Gravity(e) => e.picks_mut(),
            Self::Mesh(e) => e.faces_mut(),
            Self::Shell(e) => Some(&mut e.faces),
            Self::Beams(_) | Self::CrossSection(_) => None,
            Self::Edge(_) | Self::CoordSystem(_) | Self::SplitLine(_) | Self::SplitPoint(_) => None,
            Self::MovePart(_) | Self::Joint(_) | Self::Gap(_) | Self::Connector(_) => None,
            Self::FineModel(_) => None,
        }
    }

    /// The CAD edges picked in the viewport, for the editors that can hold a part along
    /// a line (a Fixed support and a prescribed displacement); `None` for the others.
    pub fn edge_picks(&self) -> Option<&BTreeSet<PartEdgeId>> {
        match self {
            Self::Fixture(e) => e.picks_edges().then_some(&e.edges),
            Self::FixtureKind(e) => e.picks_edges().then_some(&e.edges),
            Self::Centrifugal(e) => e.picks_edges().then_some(&e.edges),
            Self::Load(e) => e.on_shell.then_some(&e.edges),
            Self::LoadKind(e) => e.picks_edges().then_some(&e.edges),
            _ => None,
        }
    }

    fn edge_picks_mut(&mut self) -> Option<&mut BTreeSet<PartEdgeId>> {
        match self {
            Self::Fixture(e) => e.picks_edges().then_some(&mut e.edges),
            Self::FixtureKind(e) => e.picks_edges().then_some(&mut e.edges),
            Self::Centrifugal(e) => e.picks_edges().then_some(&mut e.edges),
            Self::Load(e) => e.on_shell.then_some(&mut e.edges),
            Self::LoadKind(e) => e.picks_edges().then_some(&mut e.edges),
            _ => None,
        }
    }

    /// Tells an editor that picks edges whether they are still being read (or could not
    /// be read), for the line under its edge list.
    fn set_edges_note(&mut self, note: Option<String>) {
        match self {
            Self::Fixture(e) => e.edges_note = note,
            Self::FixtureKind(e) => e.edges_note = note,
            Self::Centrifugal(e) => e.edges_note = note,
            Self::Load(e) => e.edges_note = note,
            Self::LoadKind(e) => e.edges_note = note,
            _ => {}
        }
    }

    /// The picked beams and points, for the editors that can act on beams.
    pub fn frame_picks(&self) -> Option<&FramePicks> {
        match self {
            Self::Fixture(e) if e.support == SupportType::Fixed => Some(&e.frame),
            Self::FixtureKind(e) if e.choice == FixtureChoice::Displacement => Some(&e.frame),
            Self::Load(e) if e.choice == LoadChoice::Force => Some(&e.frame),
            Self::LoadKind(e) if e.choice == LoadKindChoice::Torque => Some(&e.frame),
            _ => None,
        }
    }

    /// A click on a beam or a point. `None` when the editor takes neither.
    pub fn frame_clicked(&mut self, frame: FrameId, face: FaceId) -> Option<Result<(), String>> {
        self.frame_picks()?;
        let picks = match self {
            Self::Fixture(e) => &mut e.frame,
            Self::FixtureKind(e) => &mut e.frame,
            Self::Load(e) => &mut e.frame,
            Self::LoadKind(e) => &mut e.frame,
            _ => return None,
        };
        let out = picks.click(frame, face);
        // A beam has no round face for a torque's axis.
        if let Self::LoadKind(e) = self
            && !e.frame.is_empty()
            && e.axis == load_kinds::TorqueAxis::FromFace
        {
            e.axis = load_kinds::TorqueAxis::Z;
        }
        // Beams and points have no face to push on: a force gets a direction.
        if let Self::Load(e) = self
            && !e.frame.is_empty()
        {
            e.direction = load::Direction::Components;
        }
        Some(out)
    }

    /// The part whose faces can be picked (the study's part when the editor opened).
    pub fn part(&self) -> Option<PartId> {
        match self {
            Self::Fixture(e) => e.part,
            Self::Load(e) => e.part,
            Self::FixtureKind(e) => e.part,
            Self::LoadKind(e) => e.part,
            Self::Centrifugal(e) => e.part,
            Self::Cylindrical(e) => e.part,
            Self::Remote(e) => e.part,
            Self::Direction(e) => e.part,
            Self::Gravity(e) => e.part,
            Self::Mesh(e) => e.pick_part(),
            Self::Edge(_) | Self::SplitPoint(_) => None,
            Self::SplitLine(e) => Some(e.part),
            Self::MovePart(e) => Some(e.part),
            Self::CoordSystem(e) => e.part,
            Self::FaceGroup(e) => e.part,
            Self::Joint(_) | Self::Gap(_) | Self::Connector(_) | Self::FineModel(_) => None,
            Self::Shell(e) => Some(e.part),
            Self::Beams(_) | Self::CrossSection(_) => None,
        }
    }

    /// Lets an editor with nothing picked take faces of another part of an assembly.
    /// False when it cannot: something of the old part is already picked, or the editor
    /// does not pick faces.
    pub fn set_part(&mut self, part: PartId) -> bool {
        if self.picks().is_none_or(|p| !p.is_empty())
            || self.edge_picks().is_some_and(|e| !e.is_empty())
        {
            return false;
        }
        match self {
            Self::Fixture(e) => e.part = Some(part),
            Self::Load(e) => e.part = Some(part),
            Self::FixtureKind(e) => e.part = Some(part),
            Self::LoadKind(e) => e.part = Some(part),
            Self::Centrifugal(e) => e.part = Some(part),
            Self::Cylindrical(e) => e.part = Some(part),
            Self::Remote(e) => e.part = Some(part),
            Self::Gravity(e) => e.part = Some(part),
            Self::Mesh(e) => return e.set_pick_part(part),
            // An existing group stays on its part.
            Self::FaceGroup(e) if e.edit.is_none() => e.part = Some(part),
            _ => return false,
        }
        true
    }

    /// What OK would do with the current entries, as far as the header needs to know.
    pub fn verdict(&self, project: &Project, study: &Study) -> Verdict {
        match self {
            Self::Fixture(e) => e.command(project, study),
            Self::Load(e) => e.command(project, study),
            Self::FixtureKind(e) => e.command(project, study),
            Self::LoadKind(e) => e.command(project, study),
            Self::Centrifugal(e) => e.command(project, study),
            Self::Cylindrical(e) => e.command(project, study),
            Self::Remote(e) => e.command(project, study),
            Self::Direction(e) => e.command(project, study),
            Self::Gravity(e) => e.command(project, study),
            Self::Mesh(e) => e.command(project, study),
            Self::FaceGroup(e) => e.commands(project).map(|c| c.into_iter().next()),
            Self::Edge(e) => e.verdict(project, study),
            Self::CoordSystem(e) => e.verdict(project),
            Self::SplitLine(e) => e.verdict(project),
            Self::SplitPoint(e) => e.verdict(project),
            Self::MovePart(e) => e.verdict(project),
            Self::Joint(e) => e.verdict(project),
            Self::Gap(e) => e.verdict(project),
            Self::Connector(e) => e.verdict(project),
            Self::FineModel(e) => e.verdict(project),
            Self::Shell(e) => e.verdict(project),
            Self::Beams(e) => e.verdict(project),
            Self::CrossSection(e) => e.verdict(project),
        }
    }

    /// Every command OK applies, in order (none when nothing changed). A face group that
    /// is renamed and changed gives two; they become one undo step.
    pub fn commands(
        &self,
        project: &Project,
        study: Option<&Study>,
    ) -> Result<Vec<Command>, String> {
        if let Self::FaceGroup(e) = self {
            return e.commands(project);
        }
        // A coordinate system belongs to the project, not to a study.
        if let Self::CoordSystem(e) = self {
            return e.commands(project);
        }
        // So do the splits.
        if let Self::SplitLine(e) = self {
            return e.commands(project);
        }
        if let Self::SplitPoint(e) = self {
            return e.commands(project);
        }
        if let Self::MovePart(e) = self {
            return e.verdict(project).map(|c| c.into_iter().collect());
        }
        // A fine model names its study.
        if let Self::FineModel(e) = self {
            return e.verdict(project).map(|c| c.into_iter().collect());
        }
        // Joints and connectors name their study and give all their commands.
        match self {
            Self::Shell(e) => return e.commands(project),
            Self::Beams(e) => return e.commands(project),
            Self::CrossSection(e) => return e.commands(project),
            Self::Joint(e) => return e.commands(project),
            Self::Gap(e) => return e.commands(project),
            Self::Connector(e) => return e.commands(project),
            _ => {}
        }
        let study = study.ok_or_else(|| {
            "Add a study before setting up loads, supports or the mesh.".to_owned()
        })?;
        if let Self::Edge(e) = self {
            return e.commands(project, study);
        }
        self.verdict(project, study)
            .map(|c| c.into_iter().collect())
    }

    /// The name of the undo step when OK makes more than one command.
    fn description(&self, project: &Project) -> String {
        match self {
            Self::Shell(e) => e.description(project),
            Self::Beams(e) => e.description(),
            Self::CrossSection(e) => e.description(),
            Self::FaceGroup(e) => e.description(),
            Self::Edge(e) => e.description(),
            Self::CoordSystem(e) => e.description(),
            Self::SplitLine(e) => e.description(),
            Self::SplitPoint(e) => e.description(),
            Self::Joint(e) => e.description(),
            Self::Connector(e) => e.description(),
            _ => self.title().to_owned(),
        }
    }

    /// Keeps an open editor in step with the units and the study that is shown.
    fn follow(&mut self, project: &Project, shown: Option<&Study>) {
        match self {
            Self::Shell(e) => e.set_units(project.display_units),
            Self::CrossSection(e) => e.set_units(project.display_units),
            Self::Beams(e) => e.follow(project, shown),
            _ => {}
        }
    }

    pub(crate) fn draw(
        &mut self,
        project: &Project,
        study: Option<&Study>,
        ui: &mut Ui,
        mode: crate::settings::UiMode,
        verdict: &Verdict,
    ) -> Click {
        match self {
            Self::Edge(e) => e.draw(project, study, ui, mode, verdict),
            Self::Fixture(e) => fixture::draw(e, project, ui, verdict),
            Self::Load(e) => load::draw(e, project, ui, mode, verdict),
            Self::FixtureKind(e) => fixture_kinds::draw(e, project, ui, mode, verdict),
            Self::LoadKind(e) => load_kinds::draw(e, project, ui, verdict),
            Self::Centrifugal(e) => centrifugal::draw(e, project, ui, mode, verdict),
            Self::Cylindrical(e) => cylindrical::draw(e, project, ui, verdict),
            Self::Remote(e) => remote::draw(e, project, ui, verdict),
            Self::Direction(e) => direction::draw(e, project, ui, verdict),
            Self::Gravity(e) => gravity::draw(e, project, ui, verdict),
            Self::Mesh(e) => mesh::draw(e, project, study, ui, mode, verdict),
            Self::FaceGroup(e) => face_group::draw(e, project, ui, verdict),
            Self::CoordSystem(e) => coord_system::draw(e, project, ui, verdict),
            Self::SplitLine(e) => split_line::draw(e, project, ui, verdict),
            Self::SplitPoint(e) => split_point::draw(e, project, ui, verdict),
            Self::MovePart(e) => move_part::draw(e, project, study, ui, verdict),
            Self::Joint(e) => joint::draw(e, project, ui, mode, verdict),
            Self::Gap(e) => joint::draw_gap(e, project, ui, verdict),
            Self::Connector(e) => connector::draw(e, project, ui, mode, verdict),
            Self::FineModel(e) => fine_model::draw(e, project, ui, mode, verdict),
            Self::Shell(e) => {
                let mut solid_again = false;
                let click = shell::draw(e, project, ui, mode, verdict, &mut solid_again);
                if solid_again {
                    ui.ctx()
                        .data_mut(|d| d.insert_temp(solid_again_id(), e.part));
                }
                click
            }
            Self::Beams(e) => beam::draw(e, project, ui, mode, verdict),
            Self::CrossSection(e) => cross_section_editor::draw(e, project, ui, verdict),
        }
    }
}

/// Everything the set-up editors and the CAD import keep between frames. Lives in the app.
#[derive(Default)]
pub struct Setup {
    /// A CAD file being read on a background thread, if any.
    pub import: Option<ImportJob>,
    /// "Replace with a newer STEP file": the read in progress and the report dialog.
    pub reimport: crate::reimport::ReimportState,
    /// The editor that is open, if any.
    pub editor: Option<Editor>,
    /// A load or fixture editor put aside while its face or edge is split.
    pub suspended: Option<Box<Editor>>,
    /// A split being deleted.
    pub split_delete: Option<splits::Deleting>,
    /// The search text of the Materials tab.
    pub material_filter: String,
    /// The material the Materials tab highlights with its details open (set by a
    /// double-click on the tree's Material row).
    pub material_focus: Option<String>,
    /// The Materials tab scrolls to the focused material once.
    pub material_scroll: bool,
    /// The personal library ("My materials"), loaded when the app starts.
    pub user_library: crate::user_materials::UserLibrary,
    /// The material editor open in the Materials tab, if any.
    pub material_editor: Option<crate::user_materials::MaterialEditor>,
    /// The face group being renamed from the work tree, if any.
    pub rename: Option<face_group::RenameDialog>,
    /// The faces selected in the 3D view while no editor is open.
    pub idle_selection: BTreeSet<FaceId>,
    /// The part `idle_selection` is on.
    pub idle_part: Option<PartId>,
    /// The "Import parts" window of a file with several bodies, while it is open.
    pub choose_bodies: Option<crate::import_window::BodiesChoice>,
    /// The coordinate system picked in the work tree: its triad shows in the 3D view.
    pub selected_cs: Option<simplesim_core::CsId>,
    /// The CAD edges of the part, read for the editors that pick edges.
    pub part_edges: part_edges::EdgeReader,
    /// The colour preview of the formula in an open Pressure or Force per area editor.
    pub preview: Option<preview::Cache>,
    /// A copy of the unfinished drawing of beams that is open.
    pub drawing: Option<Box<BeamEditor>>,
    /// The "Keep the beams you are drawing?" question, while it is up.
    pub asking: Option<unfinished::Asking>,
}

impl Setup {
    /// Forgets the open editor and any import in progress (a project was opened or
    /// started, so their ids no longer mean anything).
    pub fn reset(&mut self) {
        self.import = None;
        self.reimport = crate::reimport::ReimportState::default();
        self.editor = None;
        self.suspended = None;
        self.split_delete = None;
        self.rename = None;
        self.choose_bodies = None;
        self.idle_selection.clear();
        self.idle_part = None;
        self.selected_cs = None;
        self.preview = None;
        self.drawing = None;
        self.asking = None;
    }

    /// Discards the open editor (its picked faces are cleared on the next frame). Used
    /// when undo or redo changes the project under it.
    pub fn close_editor(&mut self) {
        self.editor = None;
        self.suspended = None;
    }
}

/// Plain-English text for a face: "Face 12 (plane)".
pub fn face_label(id: FaceId, kind: Option<FaceKind>) -> String {
    let word = match kind {
        Some(FaceKind::Plane) => "plane",
        Some(FaceKind::Cylinder) => "cylinder",
        Some(FaceKind::Cone) => "cone",
        Some(FaceKind::Sphere) => "sphere",
        Some(FaceKind::Other) | None => "curved or other",
    };
    format!("Face {} ({word})", id.0)
}

/// A click on a face while an editor is open (SolidWorks style): the face is added to the
/// picks, or removed if it is already picked. Ctrl-click does the same.
pub fn toggle_pick(picks: &mut BTreeSet<FaceId>, face: FaceId) {
    if !picks.remove(&face) {
        picks.insert(face);
    }
}

/// A click on a face outside any editor: a plain click selects just that face; Ctrl-click
/// adds the face, or removes it if it is already selected.
pub fn apply_face_click(selection: &mut BTreeSet<FaceId>, face: FaceId, ctrl: bool) {
    if !ctrl {
        selection.clear();
        selection.insert(face);
    } else {
        toggle_pick(selection, face);
    }
}

/// The first name "base n" (n = 1, 2, ...) that none of `taken` uses.
pub fn next_name<'a>(base: &str, taken: impl Iterator<Item = &'a str>) -> String {
    let taken: Vec<&str> = taken.collect();
    (1..)
        .map(|n| format!("{base} {n}"))
        .find(|candidate| !taken.contains(&candidate.as_str()))
        .unwrap_or_else(|| base.to_owned())
}

/// Names of all fixtures in the project.
pub fn fixture_names(project: &Project) -> Vec<String> {
    project
        .fixture_cells
        .iter()
        .flat_map(|c| c.fixtures.iter().map(|f| f.name.clone()))
        .collect()
}

/// Names of all loads in the project.
pub fn load_names(project: &Project) -> Vec<String> {
    project
        .load_cells
        .iter()
        .flat_map(|c| c.loads.iter().map(|l| l.name.clone()))
        .collect()
}

/// Reads a number typed by the user; `None` if it is not a finite number.
pub fn value_of(text: &str) -> Option<f64> {
    text.trim().parse::<f64>().ok().filter(|v| v.is_finite())
}

/// Shows a number as the user would type it again (exact, without trailing zeros).
pub fn input_text(value: f64) -> String {
    format!("{value}")
}

/// Which help page an editor's OK button opens with F1.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HelpArea {
    /// Fixtures (supports): the Supports page.
    Supports,
    /// Loads and gravity: the Loads page.
    Loads,
    /// The mesh editor: the Mesh page.
    Mesh,
    /// Face and edge groups: the Face groups page.
    FaceGroup,
    /// The material direction editor: the Material page.
    Material,
    /// The 2D shape editor: the 2D studies page.
    TwoD,
    /// The Move part editor: the Parts page.
    Part,
    /// The shell, beam and cross-section editors: the Shells and beams page.
    Shells,
    /// The joint and gap editors: the Joints page.
    Joint,
    /// The connector editor: the Connectors page.
    Connector,
    /// The fine model editor: the Fine models page.
    FineModel,
}

impl HelpArea {
    /// The tooltip id of an OK button of this kind of editor.
    pub fn ok_id(self) -> crate::ui_help::UiId {
        use crate::ui_help::more::ids;
        match self {
            Self::Supports => ids::EDITOR_OK_SUPPORTS,
            Self::Loads => ids::EDITOR_OK_LOADS,
            Self::Mesh => ids::EDITOR_OK_MESH,
            Self::FaceGroup => ids::EDITOR_OK_FACE_GROUP,
            Self::Material => ids::EDITOR_OK_MATERIAL,
            Self::TwoD => ids::EDITOR_OK_TWO_D,
            Self::Part => ids::EDITOR_OK_PART,
            Self::Shells => ids::EDITOR_OK_SHELLS,
            Self::Joint => ids::EDITOR_OK_JOINT,
            Self::Connector => ids::EDITOR_OK_CONNECTOR,
            Self::FineModel => ids::EDITOR_OK_FINE_MODEL,
        }
    }
}

/// The ✓ OK and ✗ Cancel row at the top of every editor. OK is greyed out while
/// `verdict` says why it cannot be used, and the reason is shown under the row.
pub fn header(ui: &mut Ui, title: &str, verdict: &Verdict, area: HelpArea) -> Click {
    let mut click = Click::None;
    ui.label(RichText::new(title).strong().size(15.0));
    ui.horizontal(|ui| {
        let ok = ui.add_enabled(verdict.is_ok(), Button::new(format!("{} OK", icons::CHECK)));
        // OK keeps the tooltip of its editor; while it is greyed, it says why instead.
        let ok = crate::ui_help::meta(ui, ok, area.ok_id());
        let ok = match verdict {
            Err(hint) => ok.on_disabled_hover_text(hint.as_str()),
            Ok(_) => ok,
        };
        if ok.clicked() {
            click = Click::Ok;
        }
        let cancel = ui.button(format!("{} Cancel", icons::X));
        if crate::ui_help::meta(ui, cancel, crate::ui_help::more::ids::EDITOR_CANCEL).clicked() {
            click = Click::Cancel;
        }
    });
    if let Err(hint) = verdict {
        ui.label(RichText::new(hint).weak());
    }
    click
}

/// The picked faces: one line each with a × to remove it, and how to pick.
pub fn face_box(
    project: &Project,
    part: Option<PartId>,
    faces: &mut BTreeSet<FaceId>,
    ui: &mut Ui,
) {
    // Beams have no faces.
    if part.is_none() && !project.frames.is_empty() {
        return;
    }
    ui.add_space(6.0);
    ui.label(RichText::new("Faces").strong());
    if part.is_none() {
        ui.label(RichText::new("No part yet. Import a part first.").weak());
    }
    let mut remove = None;
    for id in faces.iter() {
        let kind = part
            .and_then(|p| project.part(p))
            .and_then(|p| p.faces.iter().find(|f| f.id == *id).map(|f| f.kind));
        ui.horizontal(|ui| {
            ui.label(face_label(*id, kind));
            let cross = ui.small_button("×");
            if crate::ui_help::meta(ui, cross, crate::ui_help::more::ids::EDITOR_REMOVE_FACE)
                .clicked()
            {
                remove = Some(*id);
            }
        });
    }
    if let Some(id) = remove {
        faces.remove(&id);
    }
    let count = faces.len();
    let summary = match count {
        0 => "No faces picked yet.".to_owned(),
        1 => "1 face picked.".to_owned(),
        n => format!("{n} faces picked."),
    };
    ui.label(RichText::new(summary).weak());
    ui.label(
        RichText::new(
            "Click a face to add it; click a picked face again to remove it. \
             Ctrl-click does the same. Alt-click hides a face so you can reach the ones behind it.",
        )
        .weak(),
    );
}

/// Advances an editor for one frame: CAD reads that finished, face clicks, and the
/// selection drawn in the viewport. Call every frame, before the panels are drawn.
pub fn frame(app: &mut SimpleSimApp, ctx: &egui::Context) {
    let finished = app.setup.import.as_mut().and_then(ImportJob::poll);
    if let Some(done) = finished {
        app.setup.import = None;
        finish_import(app, done);
    }
    if app.setup.import.is_some() {
        ctx.request_repaint_after(Duration::from_millis(200));
    }
    crate::import_window::show(app, ctx);
    crate::reimport::frame(app, ctx);
    follow(app);
    unfinished::check(app);
    // Hidden faces come back when the editor closes.
    if app.setup.editor.is_none() {
        app.view.hidden_faces.clear();
    }

    // Coordinate systems are Advanced mode only: switching to Simple mode closes the editor
    // and forgets the selected system.
    if app.settings.mode != crate::settings::UiMode::Advanced {
        if matches!(
            app.setup.editor,
            Some(Editor::CoordSystem(_) | Editor::Gap(_))
        ) {
            app.setup.editor = None;
        }
        app.setup.selected_cs = None;
    }

    let study_part = app.doc.active_study().and_then(|s| s.part);
    let mut study_parts =
        crate::parts_scene::assembly_parts(app.doc.project(), app.doc.active_study());
    if study_parts.is_empty() {
        study_parts.extend(study_part);
    }
    let frames: Vec<FrameId> = crate::thin_scene::frames(app)
        .iter()
        .map(|f| f.id)
        .collect();
    study_parts.extend(frames.iter().map(|f| crate::thin_scene::frame_part(*f)));
    app.view.point_clicks = matches!(app.setup.editor, Some(Editor::Beams(_)));
    for event in app.view.take_events() {
        if let ViewEvent::PointClick { origin, dir, hit } = &event {
            if let Some(Editor::Beams(e)) = app.setup.editor.as_mut() {
                let own = crate::thin_scene::frame_part(e.draft.id);
                let hit = hit.filter(|(part, _)| *part == own).map(|(_, face)| face);
                let unit = app
                    .doc
                    .project()
                    .display_units
                    .from_display(simplesim_core::Quantity::Length, 1.0);
                let step = if unit > 9.0 { unit / 10.0 } else { unit };
                e.clicked(app.doc.project(), hit, (*origin, *dir), step);
            }
            continue;
        }
        if let ViewEvent::MeasureClick { part, pick, hide } = &event {
            // The material direction editor picks edges and faces through the same overlay.
            if let Some(Editor::Direction(d)) = app.setup.editor.as_mut()
                && d.part == Some(*part)
                && let Some(pick) = pick
            {
                d.picked(*pick);
            }
            // The coordinate system editor picks corners, faces and edges.
            if let Some(Editor::CoordSystem(c)) = app.setup.editor.as_mut()
                && c.part == Some(*part)
                && let Some(pick) = pick
            {
                c.picked(*pick, app.doc.project());
            }
            // The Fixed and Prescribed displacement editors pick faces or edges; Alt-click
            // hides a face, as without the edges.
            if let Some(editor) = app.setup.editor.as_mut()
                && editor.edge_picks().is_some()
                && editor.part() == Some(*part)
                && study_parts.contains(part)
                && let Some(pick) = pick
            {
                match pick {
                    simplesim_mesh::Pick::Face(face) if *hide => {
                        app.view.hide_face(*part, *face);
                    }
                    _ => {
                        part_edges::picked(editor, *pick);
                    }
                }
            }
            // The split line editor picks corners, faces and edges.
            if let Some(Editor::SplitLine(e)) = app.setup.editor.as_mut()
                && e.part == *part
                && let Some(pick) = pick
            {
                match pick {
                    simplesim_mesh::Pick::Face(face) if *hide => {
                        app.view.hidden_faces.insert(*face);
                    }
                    _ => e.picked(*pick, app.doc.project()),
                }
            }
            continue;
        }
        // A round edge for the bolt editor.
        if let ViewEvent::EdgeOfPart { part, edge } = &event {
            if let Some(Editor::Connector(c)) = app.setup.editor.as_mut()
                && study_parts.contains(part)
                && let Err(why) = c.edge_clicked(app.doc.project(), *part, *edge)
            {
                app.status_note = why;
            }
            continue;
        }
        let ViewEvent::FaceClick {
            part,
            face: Some(face),
            add,
            hide,
        } = event
        else {
            continue;
        };
        // Move part: its face, or one of another part.
        if let Some(Editor::MovePart(m)) = app.setup.editor.as_mut() {
            if !hide {
                m.face_clicked(app.doc.project(), part, face);
            }
            continue;
        }
        if !study_parts.contains(&part) {
            continue;
        }
        // A beam or a point of a frame.
        if let Some(frame) = frames.iter().find(|f| f.0 == part.0).copied() {
            if let Some(editor) = app.setup.editor.as_mut() {
                match editor.frame_clicked(frame, face) {
                    Some(Err(why)) => app.status_note = why,
                    Some(Ok(())) => {}
                    None => app.status_note = NOT_ON_BEAMS.into(),
                }
            } else if !hide {
                if app.setup.idle_part != Some(part) {
                    app.setup.idle_selection.clear();
                    app.setup.idle_part = Some(part);
                }
                apply_face_click(&mut app.setup.idle_selection, face, add);
            }
            continue;
        }
        // Joints and connectors take faces of several parts.
        let taken = match app.setup.editor.as_mut() {
            Some(Editor::Joint(j)) => Some(j.face_clicked(part, face)),
            Some(Editor::Connector(c)) => Some(c.face_clicked(part, face)),
            Some(Editor::Gap(_)) => Some(Ok(())),
            _ => None,
        };
        if let Some(taken) = taken {
            if let (false, Err(why)) = (hide, taken) {
                app.status_note = why;
            }
            continue;
        }
        app.view.lit_part = None;
        if app.setup.editor.is_none() {
            if !hide {
                if app.setup.idle_part != Some(part) {
                    app.setup.idle_selection.clear();
                    app.setup.idle_part = Some(part);
                }
                apply_face_click(&mut app.setup.idle_selection, face, add);
            }
            continue;
        }
        // The material direction and coordinate system editors pick one thing: a face of
        // another part moves them to that part.
        match app.setup.editor.as_mut() {
            Some(Editor::Direction(d)) if !hide && d.part != Some(part) => {
                d.switch_part(part);
                d.picked(simplesim_mesh::Pick::Face(face));
                continue;
            }
            Some(Editor::CoordSystem(c)) if !hide && c.part != Some(part) => {
                c.switch_part(part);
                c.picked(simplesim_mesh::Pick::Face(face), app.doc.project());
                continue;
            }
            _ => {}
        }
        // Face numbers are only unique inside a part: an editor takes one part's faces.
        if study_parts.len() > 1
            && let Some(editor) = app.setup.editor.as_mut()
            && editor.part().is_some_and(|p| p != part)
            && !editor.set_part(part)
        {
            app.status_note = OTHER_PART.into();
            continue;
        }
        if hide {
            app.view.hide_face(part, face);
        } else if let Some(Editor::SplitLine(e)) = app.setup.editor.as_mut() {
            e.face_clicked(face, app.doc.project());
        } else if let Some(picks) = app.setup.editor.as_mut().and_then(Editor::picks_mut) {
            toggle_pick(picks, face);
        }
    }
    app.view.selected_faces = match app.setup.editor.as_ref() {
        // The mesh editor tints the faces of all its local sizes.
        Some(Editor::Mesh(m)) if app.settings.mode == crate::settings::UiMode::Advanced => {
            m.all_faces()
        }
        Some(Editor::Mesh(_)) => BTreeSet::new(),
        Some(editor) => editor.picks().cloned().unwrap_or_default(),
        None => app.setup.idle_selection.clone(),
    };
    parts_frame(app);
    crate::layout::tree_clicks::tick(app, ctx);
    face_group::rename_window(app, ctx);
    direction_frame(app, ctx);
    coord_system_frame(app, ctx);
    splits::frame(app, ctx);
    mark_on_shell(app);
    part_edges::frame(app, ctx);
    if let Some(Editor::Shell(e)) = app.setup.editor.as_mut() {
        e.measure(app.doc.project(), Some(ctx));
    }
    if matches!(app.setup.editor, Some(Editor::Beams(_))) {
        beam::repaint(ctx);
    }
    unfinished::remember(app);
    preview::update(app);
}

/// Tells the load editors whether their part is a shell, whose edges can carry loads.
fn mark_on_shell(app: &mut SimpleSimApp) {
    let project = app.doc.project();
    match app.setup.editor.as_mut() {
        Some(Editor::Load(e)) => {
            e.on_shell = e.part.is_some_and(|p| project.is_shell(p));
        }
        Some(Editor::LoadKind(e)) => {
            e.on_shell = e.part.is_some_and(|p| project.is_shell(p));
        }
        _ => {}
    }
}

/// Why a beam is not taken.
pub const NOT_ON_BEAMS: &str =
    "This cannot be put on beams. Use Fixed, Prescribed displacement, Force or Torque.";

/// Why a click on another part's face is not taken.
pub const OTHER_PART: &str =
    "Pick faces of one part only. Remove the picked faces to choose another part.";

/// Tells the view whose faces the marks are, and keeps the Move part editor's preview.
fn parts_frame(app: &mut SimpleSimApp) {
    let editor = app.setup.editor.as_ref();
    let marked = match editor {
        Some(e) => e.part(),
        None => app.setup.idle_part,
    }
    .or_else(|| app.doc.active_study().and_then(|s| s.part));
    if app.view.face_part.is_some() && app.view.face_part != marked {
        app.view.hidden_faces.clear();
    }
    app.view.face_part = marked;
    app.view.extra_selected.clear();
    if let Some(Editor::MovePart(m)) = editor {
        app.view.selected_faces = m.moving.into_iter().collect();
        app.view.extra_selected.extend(m.target);
    }
    if let Some(Editor::MovePart(m)) = app.setup.editor.as_mut() {
        m.update_preview(app.doc.project(), app.parts.get(m.part));
    }
    mark_picks(app);
    mark_frames(app);
}

/// Marks the picked beams and points in the drawing of their frame.
fn mark_frames(app: &mut SimpleSimApp) {
    let marked: Vec<(FrameId, FaceId)> = match app.setup.editor.as_ref() {
        Some(Editor::Beams(e)) => (e.picked.iter().map(|b| FaceId(b.0)))
            .chain(e.last.map(crate::view3d::thin::point_face))
            .map(|f| (e.draft.id, f))
            .collect(),
        Some(e) => e.frame_picks().map_or_else(Vec::new, |p| {
            let beams = p.beams.iter().map(|b| FaceId(b.0));
            let points = p.points.iter().map(|x| crate::view3d::thin::point_face(*x));
            beams
                .chain(points)
                .filter_map(|f| Some((p.frame?, f)))
                .collect()
        }),
        None => Vec::new(),
    };
    for (frame, face) in marked {
        app.view
            .extra_selected
            .insert((crate::thin_scene::frame_part(frame), face));
    }
}

/// The faces and round edges marked for the joint and connector editors.
pub(crate) fn mark_picks(app: &mut SimpleSimApp) {
    let faces: Vec<(PartId, FaceId)> = match app.setup.editor.as_ref() {
        Some(Editor::Joint(j)) => (j.picks.iter())
            .flat_map(|(p, f)| f.iter().map(|f| (*p, *f)))
            .collect(),
        Some(Editor::Connector(c)) => c.marked_faces(),
        Some(Editor::Mesh(m)) if app.settings.mode == crate::settings::UiMode::Advanced => {
            m.all_face_picks()
        }
        _ => Vec::new(),
    };
    app.view.round_edges = None;
    let Some(study) = app.doc.active_study() else {
        return;
    };
    // Local sizes can be on several parts, each tinted on its own part.
    if matches!(app.setup.editor, Some(Editor::Mesh(_))) && study.is_assembly() {
        app.view.selected_faces.clear();
        app.view.extra_selected = faces.clone().into_iter().collect();
    }
    if matches!(
        app.setup.editor,
        Some(Editor::Joint(_) | Editor::Connector(_) | Editor::Gap(_))
    ) {
        // One part: its marks go the single part's way. Several: per part.
        if study.is_assembly() {
            app.view.selected_faces.clear();
            app.view.extra_selected = faces.into_iter().collect();
        } else {
            app.view.selected_faces = faces.into_iter().map(|f| f.1).collect();
        }
    }
    if let Some(Editor::Connector(c)) = app.setup.editor.as_ref()
        && c.which == Which::Bolt
        && !app.view.showing_results()
    {
        let parts: Vec<(PartId, glam::Vec3)> = match &app.view.assembly {
            Some(scene) => (scene.parts.iter()).map(|p| (p.id, p.offset)).collect(),
            None => study
                .parts()
                .iter()
                .map(|p| (*p, glam::Vec3::ZERO))
                .collect(),
        };
        let picked: Vec<_> = [&c.head, &c.nut]
            .into_iter()
            .flatten()
            .flat_map(|(part, edges)| edges.iter().map(|e| (*part, *e)))
            .collect();
        app.view.round_edges = Some(crate::view3d::round_edges::of_parts(
            app.doc.project(),
            &parts,
            &picked,
        ));
    }
}

/// Puts an editor in place of the work tree, closing what would stay open with it.
pub(crate) fn show_editor(app: &mut SimpleSimApp, editor: Editor) {
    section::close_panel(app);
    crate::measure::close(app);
    app.setup.editor = Some(editor);
    app.setup.idle_selection.clear();
    app.view.lit_part = None;
}

/// The active study, when it is a 3D one.
fn solid_study(app: &SimpleSimApp) -> Option<&Study> {
    app.doc.active_study().filter(|s| !s.dimension.is_2d())
}

/// Why beams cannot be drawn in a 2D study.
pub const BEAMS_NOT_IN_2D: &str =
    "Beams work in 3D studies only. Choose a 3D study, or start one with New study.";

/// Opens the Beams editor on `frame`, or for new beams. In a project without a study, OK
/// makes one.
pub fn open_beams(app: &mut SimpleSimApp, frame: Option<FrameId>) {
    if app.doc.active_study().is_some_and(|s| s.dimension.is_2d()) {
        app.status_note = BEAMS_NOT_IN_2D.into();
        return;
    }
    // These beams are being changed already: the drawing stays.
    if frame.is_some() && matches!(&app.setup.editor, Some(Editor::Beams(e)) if e.frame == frame) {
        return;
    }
    let study = app.doc.active_study();
    let project = app.doc.project();
    let editor = match frame {
        Some(id) => BeamEditor::edit(project, study, id),
        None => Some(BeamEditor::new(project, study)),
    };
    let Some(editor) = editor else {
        return;
    };
    // With nothing to see, look at the space round the origin.
    if study.is_none_or(|s| s.parts().is_empty() && s.frames().is_empty()) {
        app.view.camera.fit(glam::Vec3::splat(100.0), 400.0, 1.4);
        app.view.fit_done();
    }
    show_editor(app, Editor::Beams(Box::new(editor)));
}

/// The toolbar's "Beams": pressing it again keeps the drawing that is open.
fn beams_action(app: &mut SimpleSimApp) {
    match (&app.setup.editor, app.setup.suspended.as_deref()) {
        (Some(Editor::Beams(_)), _) => {
            app.status_note = "You are drawing beams: OK or Cancel closes the editor.".into();
        }
        (Some(Editor::CrossSection(_)), Some(Editor::Beams(_))) => back_to_beams(app, None),
        _ => open_beams(app, None),
    }
}

/// Opens the editor of a cross-section (`None`: a new one).
pub fn open_cross_section(app: &mut SimpleSimApp, id: Option<simplesim_core::CrossSectionId>) {
    let project = app.doc.project();
    let editor = match id {
        Some(id) => CrossSectionEditor::edit(project, id),
        None => Some(CrossSectionEditor::new(project)),
    };
    if let Some(editor) = editor {
        // A drawing of beams waits behind it.
        if matches!(app.setup.editor, Some(Editor::Beams(_))) {
            app.setup.suspended = app.setup.editor.take().map(Box::new);
        }
        show_editor(app, Editor::CrossSection(Box::new(editor)));
    }
}

/// Opens the editor for a new joint.
pub fn open_new_joint(app: &mut SimpleSimApp) {
    if let Some(study) = solid_study(app) {
        let editor = Editor::Joint(Box::new(JointEditor::new(study)));
        show_editor(app, editor);
    }
}

/// Opens the study's gap limit (Advanced mode).
pub fn open_gap(app: &mut SimpleSimApp) {
    if let Some(study) = solid_study(app) {
        let editor = Editor::Gap(Box::new(GapEditor::new(app.doc.project(), study)));
        show_editor(app, editor);
    }
}

/// Opens the editor for a new connector. Simple mode makes bolts only.
pub fn open_new_connector(app: &mut SimpleSimApp, which: Which) {
    if which != Which::Bolt && app.settings.mode != crate::settings::UiMode::Advanced {
        return;
    }
    let materials = app.setup.user_library.materials().to_vec();
    if let Some(study) = solid_study(app) {
        let editor = ConnectorEditor::new(app.doc.project(), study, which, &materials);
        let mut editor = Box::new(editor);
        editor.ground = which == Which::Spring && !study.is_assembly();
        show_editor(app, Editor::Connector(editor));
    }
}

/// Opens the Move part editor on `part` (3D studies only).
pub fn open_move_part(app: &mut SimpleSimApp, part: PartId) {
    if app.doc.active_study().is_some_and(|s| s.dimension.is_2d()) {
        app.status_note = "Parts are moved in a 3D study, not in a 2D study.".into();
        return;
    }
    let Some(editor) = MovePartEditor::new(app.doc.project(), part) else {
        return;
    };
    section::close_panel(app);
    crate::measure::close(app);
    app.setup.editor = Some(Editor::MovePart(Box::new(editor)));
    app.setup.idle_selection.clear();
    app.view.lit_part = None;
}

/// The material direction editor reads the part's edges and shows them for picking.
fn direction_frame(app: &mut SimpleSimApp, ctx: &egui::Context) {
    let radius = app
        .setup
        .editor
        .as_ref()
        .and_then(Editor::part)
        .and_then(|id| match app.parts.get(id) {
            Some(crate::view3d::PartState::Ready(p)) => Some(p.radius),
            _ => None,
        })
        .unwrap_or(1.0);
    let Some(Editor::Direction(d)) = app.setup.editor.as_mut() else {
        return;
    };
    app.view.measure = d.frame(app.doc.project(), radius);
    if d.is_loading() {
        ctx.request_repaint_after(Duration::from_millis(100));
    }
}

/// The coordinate system editor reads the part's corners and edges and shows them for
/// picking.
fn coord_system_frame(app: &mut SimpleSimApp, ctx: &egui::Context) {
    let radius = app
        .setup
        .editor
        .as_ref()
        .and_then(Editor::part)
        .and_then(|id| match app.parts.get(id) {
            Some(crate::view3d::PartState::Ready(p)) => Some(p.radius),
            _ => None,
        })
        .unwrap_or(1.0);
    let Some(Editor::CoordSystem(c)) = app.setup.editor.as_mut() else {
        return;
    };
    app.view.measure = c.overlay(app.doc.project(), radius);
    if c.is_loading() {
        ctx.request_repaint_after(Duration::from_millis(100));
    }
}

/// Starts the toolbar action if it belongs to this module. Returns false otherwise.
pub fn handle_action(app: &mut SimpleSimApp, action: Action) -> bool {
    // In a 2D study the same buttons pick edges of the 2D shape.
    if edges::handle_action(app, action) {
        return true;
    }
    match action {
        Action::ImportPart => start_import(app),
        Action::Material => {
            app.right_tab = RightTab::Materials;
            app.status_note = "Pick a material, then click Assign".into();
        }
        Action::AddFixed => open(app, |p, s| Editor::Fixture(FixtureEditor::new(p, s))),
        Action::AddRoller => open(app, |p, s| {
            Editor::Fixture(FixtureEditor::new_of(p, s, SupportType::Roller))
        }),
        Action::AddForce => open(app, |p, s| {
            Editor::Load(LoadEditor::new(p, s, LoadChoice::Force))
        }),
        Action::AddPressure => open(app, |p, s| {
            Editor::Load(LoadEditor::new(p, s, LoadChoice::Pressure))
        }),
        Action::AddForcePerArea => open(app, |p, s| {
            Editor::Load(LoadEditor::new(p, s, LoadChoice::ForcePerArea))
        }),
        Action::AddCentrifugal => open(app, |p, s| {
            Editor::Centrifugal(CentrifugalEditor::new(p, s))
        }),
        Action::AddCylindrical => open(app, |p, s| {
            Editor::Cylindrical(CylindricalEditor::new(p, s))
        }),
        Action::AddHinge => open_kind(app, FixtureChoice::Hinge),
        Action::AddDisplacement => open_kind(app, FixtureChoice::Displacement),
        Action::AddElastic => open_kind(app, FixtureChoice::Elastic),
        Action::AddTorque => open(app, |p, s| {
            Editor::LoadKind(LoadKindEditor::new(p, s, LoadKindChoice::Torque))
        }),
        Action::AddBearing => open(app, |p, s| {
            Editor::LoadKind(LoadKindEditor::new(p, s, LoadKindChoice::Bearing))
        }),
        Action::AddRemote => open(app, |p, s| Editor::Remote(RemoteEditor::new(p, s))),
        Action::AddGravity => open(app, |p, s| Editor::Gravity(GravityEditor::new(p, s))),
        Action::Mesh => open_mesh(app),
        Action::FaceGroup => open(app, |p, s| Editor::FaceGroup(FaceGroupEditor::new(p, s))),
        Action::Shell => shell::open_for_selection(app),
        Action::Beams => beams_action(app),
        _ => return false,
    }
    true
}

/// Opens the material direction editor for the active study's Material cell.
pub fn open_direction(app: &mut SimpleSimApp) {
    open(app, |p, s| {
        Editor::Direction(Box::new(DirectionEditor::new(p, s)))
    });
}

/// Opens the editor for a new coordinate system (Advanced mode; the work tree folder's
/// double-click and menu).
pub fn open_coord_system(app: &mut SimpleSimApp) {
    if app.settings.mode != crate::settings::UiMode::Advanced {
        return;
    }
    section::close_panel(app);
    app.setup.editor = Some(Editor::CoordSystem(Box::new(CoordSystemEditor::new(
        app.doc.project(),
        app.doc.active_study(),
    ))));
    app.setup.idle_selection.clear();
}

/// Opens the Hinge, Prescribed displacement or Elastic support editor on faces.
fn open_kind(app: &mut SimpleSimApp, choice: FixtureChoice) {
    open(app, |p, s| {
        Editor::FixtureKind(FixtureKindEditor::new(p, s, choice))
    });
}

/// Closes the set-up editor and the Measure tool before the 2D shape panel opens.
pub fn close_for_panel(app: &mut SimpleSimApp) {
    // Also an editor that waits behind a split editor: it must not come back later.
    app.setup.close_editor();
    app.setup.idle_selection.clear();
    crate::measure::close(app);
}

/// Opens the Mesh editor with the automatic size (3D: as the mesher works it out, which
/// opens the part in Gmsh; 2D: the plain rule from the outline) and where a new ball or
/// box starts (the middle of the part).
fn open_mesh(app: &mut SimpleSimApp) {
    open(app, |p, s| Editor::Mesh(MeshEditor::new(p, s)));
    let bounds = app.view.gpu.bounds;
    let Some(study) = app.doc.active_study() else {
        return;
    };
    let project = app.doc.project();
    let two_d = study.dimension.is_2d();
    // 2D: the plain rule from the outline (no Gmsh). 3D: the mesher's own size, read on
    // another thread (Gmsh may be busy with a run), so the editor opens at once.
    let auto_2d = two_d.then(|| {
        study
            .section
            .and_then(|s| project.section(s))
            .and_then(|s| outline_diagonal(&s.edges))
            .map(simplesim_mesh::auto_size)
    });
    let parts: Vec<simplesim_core::Part> = (study.parts().into_iter())
        .filter(|_| !two_d)
        .filter_map(|p| project.part(p))
        .cloned()
        .collect();
    if let Some(Editor::Mesh(m)) = app.setup.editor.as_mut() {
        if let Some(auto) = auto_2d {
            m.set_auto_size(auto, true);
        }
        if !parts.is_empty() {
            m.start_auto(&parts);
        }
        if !two_d && let Some((lo, hi)) = bounds {
            let c = (lo + hi) * 0.5;
            m.set_anchor([f64::from(c.x), f64::from(c.y), f64::from(c.z)]);
        }
    }
}

/// The diagonal (mm) of the box round the end and middle points of the edges.
fn outline_diagonal(edges: &[simplesim_core::SectionEdge]) -> Option<f64> {
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for e in edges {
        for p in [e.start, e.end, e.midpoint] {
            for (k, v) in p.to_array().into_iter().enumerate() {
                lo[k] = lo[k].min(v);
                hi[k] = hi[k].max(v);
            }
        }
    }
    let d: f64 = (0..3).map(|k| (hi[k] - lo[k]).powi(2)).sum::<f64>().sqrt();
    (d.is_finite() && d > 0.0).then_some(d)
}

/// Opens a new editor for the active study, showing the work tree where it appears.
fn open(app: &mut SimpleSimApp, make: impl FnOnce(&Project, &Study) -> Editor) {
    let Some(study) = app.doc.active_study() else {
        app.error = Some("Add a study before setting up loads, supports or the mesh.".into());
        return;
    };
    let editor = make(app.doc.project(), study);
    // The 2D shape panel and an editor never stay open together.
    section::close_panel(app);
    app.setup.editor = Some(editor);
    app.setup.idle_selection.clear();
}

/// Opens a new editor with one face already picked (the face menu's "here" entries).
pub fn open_with_face(
    app: &mut SimpleSimApp,
    face: FaceId,
    make: impl FnOnce(&Project, &Study) -> Editor,
) {
    open(app, make);
    if let Some(part) = app.view.menu_part
        && let Some(editor) = app.setup.editor.as_mut()
    {
        if let Some(picks) = editor.picks_mut() {
            picks.clear();
        }
        editor.set_part(part);
    }
    if let Some(picks) = app.setup.editor.as_mut().and_then(Editor::picks_mut) {
        picks.clear();
        picks.insert(face);
    }
}

/// Opens the file dialog and starts reading the chosen CAD file.
fn start_import(app: &mut SimpleSimApp) {
    if app.setup.import.is_some() || app.setup.reimport.job.is_some() {
        app.status_note = "Wait for the current import to finish".into();
        return;
    }
    let Some(path) = import::pick_cad_path() else {
        return;
    };
    match ImportJob::start(&path) {
        Ok(job) => {
            app.status_note = format!("Importing {}…", job.file_name());
            app.setup.import = Some(job);
        }
        Err(message) => app.error = Some(message),
    }
}

/// Adds a finished CAD read to the project and frames the new part.
fn finish_import(app: &mut SimpleSimApp, done: ImportDone) {
    match done.result {
        // Surfaces and lines: the window says what was found and asks for a thickness.
        Ok(cad) if cad.surfaces.is_some() || cad.lines.is_some() => {
            app.setup.close_editor();
            crate::measure::close(app);
            app.setup.choose_bodies = Some(crate::import_window::BodiesChoice::of_file(
                done.file_name,
                done.bytes,
                cad,
            ));
            app.view.zoom_to_fit();
        }
        Ok(cad) => {
            let mut bodies = cad.bodies;
            let file_name = done.file_name.clone();
            // A file with one body opens directly; more open the "Import parts" window.
            let one = match bodies.len() {
                1 => bodies.pop(),
                _ => None,
            };
            let Some(body) = one else {
                app.setup.close_editor();
                crate::measure::close(app);
                app.setup.choose_bodies = Some(crate::import_window::BodiesChoice::new(
                    file_name, done.bytes, bodies,
                ));
                app.view.zoom_to_fit();
                return;
            };
            let simplesim_mesh::ImportedPart {
                faces,
                edges,
                display,
            } = body.part;
            match import::add_part_with_edges(&mut app.doc, &file_name, done.bytes, faces, edges) {
                Ok(part) => {
                    app.parts
                        .insert_ready(app.doc.project(), part, Arc::new(display));
                    app.view.zoom_to_fit();
                    let name = app.doc.project().part(part).map(|p| p.name.clone());
                    app.status_note = format!("Added part '{}'", name.unwrap_or_default());
                }
                Err(e) => app.error = Some(format!("Could not add '{file_name}'. {e}")),
            }
        }
        Err(message) => {
            app.status_note = "Import failed".into();
            app.error = Some(message);
        }
    }
}

/// True while an editor replaces the work tree.
pub fn is_open(app: &SimpleSimApp) -> bool {
    app.setup.editor.is_some()
}

/// Draws the open editor in place of the work tree. OK applies its commands through the
/// document (one undo step); Cancel closes it without changes.
pub fn show(app: &mut SimpleSimApp, ui: &mut Ui) {
    show_editor_panel(app, ui);
    unfinished::remember(app);
}

/// See [`Editor::follow`]; also the editor that waits behind another one.
fn follow(app: &mut SimpleSimApp) {
    let (project, shown) = (app.doc.project(), app.doc.active_study());
    let waiting = app.setup.suspended.as_deref_mut();
    for editor in app.setup.editor.iter_mut().chain(waiting) {
        editor.follow(project, shown);
    }
}

fn show_editor_panel(app: &mut SimpleSimApp, ui: &mut Ui) {
    follow(app);
    let Some(mut editor) = app.setup.editor.take() else {
        return;
    };
    let verdict = match (app.doc.active_study(), &editor) {
        (_, Editor::CoordSystem(e)) => e.verdict(app.doc.project()),
        (_, Editor::SplitLine(e)) => e.verdict(app.doc.project()),
        (_, Editor::SplitPoint(e)) => e.verdict(app.doc.project()),
        (_, Editor::MovePart(e)) => e.verdict(app.doc.project()),
        (_, Editor::Joint(e)) => e.verdict(app.doc.project()),
        (_, Editor::Gap(e)) => e.verdict(app.doc.project()),
        (_, Editor::Connector(e)) => e.verdict(app.doc.project()),
        (_, Editor::FineModel(e)) => e.verdict(app.doc.project()),
        (_, Editor::Shell(e)) => e.verdict(app.doc.project()),
        (_, Editor::Beams(e)) => e.verdict(app.doc.project()),
        (_, Editor::CrossSection(e)) => e.verdict(app.doc.project()),
        (Some(study), _) => editor.verdict(app.doc.project(), study),
        (None, _) => Err("Add a study before setting up loads, supports or the mesh.".to_owned()),
    };
    let click = editor.draw(
        app.doc.project(),
        app.doc.active_study(),
        ui,
        app.settings.mode,
        &verdict,
    );
    // What became of the loads and fixtures goes below the fine model's entries.
    if let Editor::FineModel(e) = &editor {
        crate::fine::panel::editor_items(app, e, ui);
    }
    let request = splits::take_request(ui.ctx());
    let again = ui.ctx().data_mut(|d| {
        let part = d.get_temp::<PartId>(solid_again_id());
        d.remove::<PartId>(solid_again_id());
        part
    });
    if let Some(part) = again {
        apply_and_report(app, Command::SetPartSolid { part });
        return;
    }
    // A new cross-section from the Beams editor: it waits behind the section editor.
    if let Editor::Beams(e) = &mut editor
        && e.request.take() == Some(beam::Request::NewSection)
    {
        let section = Box::new(CrossSectionEditor::new(app.doc.project()));
        app.setup.suspended = Some(Box::new(editor));
        app.setup.editor = Some(Editor::CrossSection(section));
        return;
    }
    let behind_section = matches!(editor, Editor::CrossSection(_));
    match click {
        Click::None => match request {
            Some(request) => splits::start_from_editor(app, editor, request),
            None => app.setup.editor = Some(editor),
        },
        Click::Cancel if behind_section => back_to_beams(app, None),
        Click::Cancel => {
            if matches!(editor, Editor::Beams(_)) {
                app.setup.drawing = None;
            }
            splits::resume(app, None);
        }
        Click::Ok => {
            let commands = editor.commands(app.doc.project(), app.doc.active_study());
            match commands {
                Ok(commands) => {
                    let description = editor.description(app.doc.project());
                    // For a load or fixture editor that waits behind a split editor.
                    let applied = app
                        .setup
                        .suspended
                        .is_some()
                        .then(|| (app.doc.project().clone(), commands.clone()));
                    let added = matches!(commands.as_slice(), [Command::AddFineModel { .. }]);
                    let new_section =
                        (commands.iter()).any(|c| matches!(c, Command::AddCrossSection { .. }));
                    match apply_commands(app, commands, &description) {
                        Ok(()) => {
                            if added {
                                app.status_note
                                    .push_str(". Press Run beside it in the work tree");
                            }
                            if matches!(editor, Editor::Beams(_)) {
                                app.setup.drawing = None;
                            }
                            if behind_section {
                                let last = app.doc.project().cross_sections.last();
                                let made = last.filter(|_| new_section).map(|s| s.id);
                                back_to_beams(app, made);
                            } else {
                                splits::resume(app, applied);
                            }
                        }
                        Err(message) => {
                            app.error = Some(message);
                            app.setup.editor = Some(editor);
                        }
                    }
                }
                Err(_) => app.setup.editor = Some(editor),
            }
        }
    }
}

/// Where the Shell editor leaves "Calculate as a solid again" for [`show`].
fn solid_again_id() -> egui::Id {
    egui::Id::unique("shell_solid_again")
}

/// Back to the Beams editor that waited for a cross-section; `made` is the new one.
fn back_to_beams(app: &mut SimpleSimApp, made: Option<simplesim_core::CrossSectionId>) {
    let Some(mut editor) = app.setup.suspended.take() else {
        return;
    };
    if let Editor::Beams(e) = editor.as_mut()
        && made.is_some()
    {
        e.section = made;
    }
    app.setup.editor = Some(*editor);
}

/// Applies the commands of one OK: nothing, one command, or several as one undo step
/// named `description`.
fn apply_commands(
    app: &mut SimpleSimApp,
    mut commands: Vec<Command>,
    description: &str,
) -> Result<(), String> {
    // A moved part changes the joints: they are found again in the same undo step.
    if (commands.iter()).any(|c| matches!(c, Command::SetPartPlacement { .. })) {
        let done = crate::part_edits::apply(&mut app.doc, commands).map_err(|e| e.to_string())?;
        app.status_note = (done.into_iter().next())
            .map(|o| o.description)
            .unwrap_or_default();
        return Ok(());
    }
    match commands.len() {
        0 => Ok(()),
        1 => {
            let command = commands.remove(0);
            let outcome = app.doc.apply(command).map_err(|e| e.to_string())?;
            app.status_note = outcome.text();
            Ok(())
        }
        _ => {
            let notes = app
                .doc
                .apply_group(description, |group| {
                    let mut notes = Vec::new();
                    for command in commands {
                        notes.extend(group.apply(command)?.notes);
                    }
                    Ok(notes)
                })
                .map_err(|e| e.to_string())?;
            app.status_note = simplesim_core::command::with_notes(description, &notes);
            Ok(())
        }
    }
}

/// A fixture or load in the project, looked up by its global id.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ItemKind {
    /// A fixture.
    Fixture,
    /// A load.
    Load,
}

/// The fixture with this id, if the project has it.
fn find_fixture(project: &Project, id: u64) -> Option<&Fixture> {
    project
        .fixture_cells
        .iter()
        .flat_map(|c| c.fixtures.iter())
        .find(|f| f.id.0 == id)
}

/// The load with this id, if the project has it.
fn find_load(project: &Project, id: u64) -> Option<&Load> {
    project
        .load_cells
        .iter()
        .flat_map(|c| c.loads.iter())
        .find(|l| l.id.0 == id)
}

/// Whether the id is a fixture or a load, and whether it is switched off.
fn item_state(project: &Project, id: u64) -> Option<(ItemKind, bool)> {
    if let Some(f) = find_fixture(project, id) {
        Some((ItemKind::Fixture, f.suppressed))
    } else {
        find_load(project, id).map(|l| (ItemKind::Load, l.suppressed))
    }
}

/// Opens the editor for an existing fixture or load (double-click, or Edit in the menu).
/// Items this milestone cannot edit get a plain message instead.
pub fn edit_item(app: &mut SimpleSimApp, id: u64) {
    if app
        .doc
        .project()
        .section(simplesim_core::SectionId(id))
        .is_some()
    {
        section::open_edit(app, simplesim_core::SectionId(id));
        return;
    }
    if let Some(system) = app
        .doc
        .project()
        .coordinate_system(simplesim_core::CsId(id))
    {
        let editor = CoordSystemEditor::edit(app.doc.project(), app.doc.active_study(), system);
        section::close_panel(app);
        app.setup.editor = Some(Editor::CoordSystem(Box::new(editor)));
        app.setup.idle_selection.clear();
        return;
    }
    if splits::edit_item(app, id) {
        return;
    }
    if edges::edit_item(app, id) {
        return;
    }
    if let Some(group) = app.doc.project().face_group(FaceGroupId(id)) {
        app.setup.editor = Some(Editor::FaceGroup(FaceGroupEditor::edit(group)));
        return;
    }
    if let Some(e) = JointEditor::edit(app.doc.project(), JointId(id)) {
        show_editor(app, Editor::Joint(Box::new(e)));
        return;
    }
    let materials = app.setup.user_library.materials().to_vec();
    if let Some(e) = ConnectorEditor::edit(app.doc.project(), ConnectorId(id), &materials) {
        show_editor(app, Editor::Connector(Box::new(e)));
        return;
    }
    let Some(study) = app.doc.active_study() else {
        return;
    };
    let project = app.doc.project();
    let editor = if let Some(f) = find_fixture(project, id) {
        match f.kind {
            FixtureKind::Hinge | FixtureKind::Displacement { .. } | FixtureKind::Elastic { .. } => {
                FixtureKindEditor::edit(project, f).map(Editor::FixtureKind)
            }
            FixtureKind::Cylindrical { .. } => {
                CylindricalEditor::edit(project, f).map(Editor::Cylindrical)
            }
            _ => FixtureEditor::edit(project, study, f).map(Editor::Fixture),
        }
    } else if let Some(l) = find_load(project, id) {
        match l.kind {
            LoadKind::Gravity { .. } => GravityEditor::edit(project, study, l).map(Editor::Gravity),
            LoadKind::Torque { .. } | LoadKind::Bearing { .. } => {
                LoadKindEditor::edit(project, l).map(Editor::LoadKind)
            }
            LoadKind::Remote { .. } => RemoteEditor::edit(project, l).map(Editor::Remote),
            LoadKind::Centrifugal { .. } => {
                CentrifugalEditor::edit(project, study, l).map(Editor::Centrifugal)
            }
            _ => LoadEditor::edit(project, study, l).map(Editor::Load),
        }
    } else {
        None
    };
    match editor {
        Some(editor) => {
            app.setup.editor = Some(editor);
        }
        None => app.status_note = "This item is changed in a later version".into(),
    }
}

/// The right-click menu of a fixture or load in the work tree: Edit, Suppress or
/// Restore, Delete.
pub fn tree_menu(app: &mut SimpleSimApp, ui: &mut Ui, id: u64) {
    if app
        .doc
        .project()
        .section(simplesim_core::SectionId(id))
        .is_some()
    {
        if ui.button("Change the 2D shape").clicked() {
            ui.close();
            edit_item(app, id);
        }
        return;
    }
    if let Some(name) = app
        .doc
        .project()
        .coordinate_system(simplesim_core::CsId(id))
        .map(|c| c.name.clone())
    {
        if ui.button("Edit").clicked() {
            ui.close();
            edit_item(app, id);
        } else if ui.button("Rename").clicked() {
            ui.close();
            app.setup.rename = Some(face_group::RenameDialog { id, name });
        } else if ui.button("Delete").clicked() {
            ui.close();
            apply_and_report(app, Command::Delete { id });
        }
        return;
    }
    if assembly_item_menu(app, ui, id) {
        return;
    }
    if splits::tree_menu(app, ui, id) {
        return;
    }
    if edges::tree_menu(app, ui, id) {
        return;
    }
    if let Some(name) = app
        .doc
        .project()
        .face_group(FaceGroupId(id))
        .map(|g| g.name.clone())
    {
        if ui.button("Edit").clicked() {
            ui.close();
            edit_item(app, id);
        } else if ui.button("Rename").clicked() {
            ui.close();
            app.setup.rename = Some(face_group::RenameDialog { id, name });
        } else if ui.button("Delete").clicked() {
            ui.close();
            apply_and_report(app, Command::Delete { id });
        }
        return;
    }
    let Some((_, suppressed)) = item_state(app.doc.project(), id) else {
        ui.close();
        return;
    };
    if ui.button("Edit").clicked() {
        ui.close();
        edit_item(app, id);
        return;
    }
    let (label, command) = if suppressed {
        (
            "Restore",
            Command::SetSuppressed {
                id,
                suppressed: false,
            },
        )
    } else {
        (
            "Suppress",
            Command::SetSuppressed {
                id,
                suppressed: true,
            },
        )
    };
    if ui.button(label).clicked() {
        ui.close();
        apply_and_report(app, command);
    }
    if ui.button("Delete").clicked() {
        ui.close();
        apply_and_report(app, Command::Delete { id });
    }
    if let Some(subject) = simplesim_core::assistant_ask::subject_of_item(app.doc.project(), id) {
        app.ask_ai_entry(ui, subject);
    }
}

/// The right-click menu of a joint or connector. False when `id` is neither.
fn assembly_item_menu(app: &mut SimpleSimApp, ui: &mut Ui, id: u64) -> bool {
    let project = app.doc.project();
    let joint = project.joint(JointId(id)).map(|(_, j)| j.clone());
    let connector = project.connector(ConnectorId(id)).map(|(_, c)| c.clone());
    let suppressed = match (&joint, &connector) {
        (Some(j), _) => j.suppressed,
        (_, Some(c)) => c.suppressed,
        _ => return false,
    };
    if ui.button("Edit").clicked() {
        ui.close();
        edit_item(app, id);
        return true;
    }
    if let Some(j) = &joint {
        let advanced = app.settings.mode == crate::settings::UiMode::Advanced;
        ui.separator();
        for kind in [JointKind::Bonded, JointKind::Sliding, JointKind::NotJoined] {
            // Sliding is set by hand in Advanced mode; one already set is shown.
            if kind == JointKind::Sliding && !advanced && j.kind != kind {
                continue;
            }
            if ui.radio(j.kind == kind, kind.label()).clicked() && j.kind != kind {
                ui.close();
                apply_and_report(
                    app,
                    Command::UpdateJoint {
                        id: j.id,
                        name: j.name.clone(),
                        a: j.a.clone(),
                        b: j.b.clone(),
                        kind,
                        gap_limit: j.gap_limit,
                    },
                );
            }
        }
        ui.separator();
    }
    let label = if suppressed {
        "Switch on"
    } else {
        "Switch off"
    };
    if ui.button(label).clicked() {
        ui.close();
        apply_and_report(
            app,
            Command::SetSuppressed {
                id,
                suppressed: !suppressed,
            },
        );
    }
    if ui.button("Delete").clicked() {
        ui.close();
        // The core says why an automatic joint cannot be deleted.
        apply_and_report(app, Command::Delete { id });
    }
    true
}

/// Applies a command from a menu, reporting the result in the status line or as a message.
pub(crate) fn apply_and_report(app: &mut SimpleSimApp, command: Command) {
    match app.doc.apply(command) {
        Ok(outcome) => app.status_note = outcome.text(),
        Err(e) => app.error = Some(e.to_string()),
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn a_click_in_an_editor_adds_a_face_and_a_second_click_removes_it() {
        let mut picks = BTreeSet::new();
        toggle_pick(&mut picks, FaceId(3));
        toggle_pick(&mut picks, FaceId(5));
        assert_eq!(picks, BTreeSet::from([FaceId(3), FaceId(5)]));
        // Clicking a picked face again removes it, as in SolidWorks.
        toggle_pick(&mut picks, FaceId(3));
        assert_eq!(picks, BTreeSet::from([FaceId(5)]));
        toggle_pick(&mut picks, FaceId(5));
        assert!(picks.is_empty());
    }

    #[test]
    fn outside_an_editor_a_plain_click_selects_just_that_face() {
        let mut selection = BTreeSet::from([FaceId(1), FaceId(2)]);
        apply_face_click(&mut selection, FaceId(3), false);
        assert_eq!(selection, BTreeSet::from([FaceId(3)]));
        // Ctrl-click adds, and a second Ctrl-click removes.
        apply_face_click(&mut selection, FaceId(4), true);
        assert_eq!(selection, BTreeSet::from([FaceId(3), FaceId(4)]));
        apply_face_click(&mut selection, FaceId(3), true);
        assert_eq!(selection, BTreeSet::from([FaceId(4)]));
    }

    #[test]
    fn face_labels_name_the_kind() {
        assert_eq!(
            face_label(FaceId(12), Some(FaceKind::Plane)),
            "Face 12 (plane)"
        );
        assert_eq!(
            face_label(FaceId(4), Some(FaceKind::Cylinder)),
            "Face 4 (cylinder)"
        );
        assert_eq!(face_label(FaceId(4), None), "Face 4 (curved or other)");
    }

    #[test]
    fn default_names_count_up_past_taken_names() {
        assert_eq!(next_name("Fixed", std::iter::empty()), "Fixed 1");
        assert_eq!(
            next_name("Fixed", ["Fixed 1", "Roof"].into_iter()),
            "Fixed 2"
        );
        assert_eq!(next_name("Force", ["Force 2"].into_iter()), "Force 1");
    }

    #[test]
    fn typed_numbers_are_read_and_written_exactly() {
        assert_eq!(value_of(" 1500 "), Some(1500.0));
        assert_eq!(value_of("2.5e3"), Some(2500.0));
        assert_eq!(value_of("abc"), None);
        assert_eq!(value_of(""), None);
        assert_eq!(value_of("inf"), None);
        assert_eq!(input_text(1500.0), "1500");
        assert_eq!(value_of(&input_text(0.1)), Some(0.1));
    }
}

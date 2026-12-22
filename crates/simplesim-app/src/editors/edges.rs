//! Edges in 2D studies (`docs/UI.md`, "2D studies"): the editors for fixtures, loads and
//! edge groups that pick **edges** of the 2D shape instead of faces of the part.
//!
//! The toolbar buttons (Fixed, Roller, Force, Pressure, Gravity, Edge group) open these
//! editors instead of the face editors while the active study is 2D ([`handle_action`]).
//! Each editor builds core commands when OK is clicked: `AddFixture` / `UpdateFixture` and
//! `AddLoad` / `UpdateLoad` with `Target::Edges` or `Target::EdgeGroup` (gravity acts on
//! `Target::Body`), `AddEdgeGroup` and `SetEdgeGroupEdges`. Each OK is one undo step.
//!
//! Edge clicks come from the face-on view ([`crate::view3d::section2d`]) as
//! [`ViewEvent::EdgeClick`](crate::view3d::ViewEvent); [`frame`] turns them into picks.
//! Forces are typed along the section's in-plane directions u and v (axisymmetric: radial
//! and axial) and stored as world vectors; core checks that they lie in the plane.

use std::collections::BTreeSet;

use egui::{RichText, TextEdit, Ui};
use simplesim_core::{
    AreaDirection, Command, CsId, Dimension, EdgeGroup, EdgeGroupId, EdgeId, EdgeKind, Fixture,
    FixtureId, FixtureKind, ForceDirection, ForceDistribution, Load, LoadId, LoadKind, Project,
    Quantity, Section, SectionId, Study, Target, Vec3,
};

use super::fixture::SupportType;
use super::fixture_kinds::{EdgeFixtureKindEditor, FixtureChoice};
use super::gravity::one_g;
use super::load::LoadChoice;
use super::magnitude::{self, RangeNote};
use super::plane_axes;
use super::{
    Click, Editor, HelpArea, Verdict, fixture_names, header, input_text, load_names, next_name,
    value_of,
};
use crate::actions::Action;
use crate::app::SimpleSimApp;
use crate::settings::UiMode;
use crate::summary::fmt_number;
use crate::view3d::ViewEvent;

/// The hover text of the 3D-only toolbar items while a 2D study is active.
pub const THREE_D_ONLY: &str = "3D studies only";

/// Plain-English name of an edge for lists: "Edge 3 (arc, 12.5 mm)".
pub fn edge_label(project: &Project, section: Option<SectionId>, id: EdgeId) -> String {
    let edge = section
        .and_then(|s| project.section(s))
        .and_then(|s| s.edge(id));
    match edge {
        Some(e) => {
            let word = match e.kind {
                EdgeKind::Line => "line",
                EdgeKind::Arc => "arc",
                EdgeKind::Other => "curve",
            };
            let units = project.display_units;
            format!(
                "Edge {} ({word}, {} {})",
                id.0,
                fmt_number(units.to_display(Quantity::Length, e.length)),
                units.unit_label(Quantity::Length)
            )
        }
        None => format!("Edge {}", id.0),
    }
}

/// The edges or edge group a fixture or load acts on. Picked edges must not be empty; a
/// group must exist on `section`.
pub fn edge_target_of(
    project: &Project,
    section: SectionId,
    edges: &BTreeSet<EdgeId>,
    group: Option<EdgeGroupId>,
) -> Result<Target, String> {
    match group {
        Some(group) => {
            project
                .edge_group(group)
                .filter(|g| g.section == section)
                .ok_or_else(|| "Pick an edge group on this 2D shape.".to_owned())?;
            Ok(Target::EdgeGroup { group })
        }
        None => {
            if edges.is_empty() {
                return Err("Pick at least one edge in the 2D view.".into());
            }
            Ok(Target::Edges {
                section,
                edges: edges.iter().copied().collect(),
            })
        }
    }
}

/// The picked edges: one line each with a × to remove it, and how to pick.
pub fn edge_box(
    project: &Project,
    section: Option<SectionId>,
    edges: &mut BTreeSet<EdgeId>,
    ui: &mut Ui,
) {
    ui.add_space(6.0);
    ui.label(RichText::new("Edges").strong());
    if section.is_none() {
        ui.label(RichText::new("This study has no 2D shape yet.").weak());
    }
    let mut remove = None;
    for id in edges.iter() {
        ui.horizontal(|ui| {
            ui.label(edge_label(project, section, *id));
            let cross = ui.small_button("×");
            if crate::ui_help::meta(ui, cross, crate::ui_help::more::ids::EDITOR_REMOVE_EDGE)
                .clicked()
            {
                remove = Some(*id);
            }
        });
    }
    if let Some(id) = remove {
        edges.remove(&id);
    }
    let summary = match edges.len() {
        0 => "No edges picked yet.".to_owned(),
        1 => "1 edge picked.".to_owned(),
        n => format!("{n} edges picked."),
    };
    ui.label(RichText::new(summary).weak());
    ui.label(
        RichText::new(
            "Click an edge to add it; click a picked edge again to remove it. Ctrl-click does \
             the same. Alt-click picks the edge behind when two edges lie on top of each other.",
        )
        .weak(),
    );
}

/// The "Apply to" choice of an edge fixture or load: the picked edges, or an edge group
/// of the section.
pub fn edge_target_choice(
    project: &Project,
    section: Option<SectionId>,
    edges: &mut BTreeSet<EdgeId>,
    group: &mut Option<EdgeGroupId>,
    ui: &mut Ui,
) {
    let groups: Vec<(EdgeGroupId, String)> = section
        .map(|s| {
            project
                .edge_groups
                .iter()
                .filter(|g| g.section == s)
                .map(|g| (g.id, g.name.clone()))
                .collect()
        })
        .unwrap_or_default();
    ui.add_space(6.0);
    ui.label(RichText::new("Apply to").strong());
    if ui
        .radio(group.is_none(), "Edges picked in the 2D view")
        .clicked()
    {
        *group = None;
    }
    ui.horizontal(|ui| {
        let chosen = group.is_some();
        let other = ui.add_enabled(
            !groups.is_empty(),
            egui::RadioButton::new(chosen, "An edge group"),
        );
        if other.clicked() && !chosen {
            *group = groups.first().map(|(id, _)| *id);
        }
        if let Some(current) = *group {
            let text = groups
                .iter()
                .find(|(id, _)| *id == current)
                .map_or_else(|| "Choose a group".to_owned(), |(_, n)| n.clone());
            egui::ComboBox::from_id_salt("edge_group_choice")
                .selected_text(text)
                .show_ui(ui, |ui| {
                    for (id, name) in &groups {
                        ui.selectable_value(group, Some(*id), name);
                    }
                });
        }
    });
    if groups.is_empty() {
        ui.label(
            RichText::new("No edge groups on this shape yet. Make one with Edge group.").weak(),
        );
    }
    if group.is_none() {
        edge_box(project, section, edges, ui);
        let one = (edges.len() == 1)
            .then(|| edges.iter().next().copied())
            .flatten();
        super::splits::button(ui, one.map(super::splits::Request::Edge));
    }
}

/// The in-plane directions of a section: (u, v). Axisymmetric: radial and axial.
pub fn plane_axes(section: &Section) -> (Vec3, Vec3) {
    (section.axes.u, section.axes.v)
}

/// A world direction in words: "+X", "−Z", or "tilted" when it is not along an axis.
pub fn world_words(v: Vec3) -> String {
    for (name, axis) in [
        ("X", Vec3::new(1.0, 0.0, 0.0)),
        ("Y", Vec3::new(0.0, 1.0, 0.0)),
        ("Z", Vec3::new(0.0, 0.0, 1.0)),
    ] {
        let d = v.normalized().map_or(0.0, |n| n.dot(axis));
        if d >= 1.0 - 1e-6 {
            return format!("+{name}");
        }
        if d <= -1.0 + 1e-6 {
            return format!("−{name}");
        }
    }
    "tilted".into()
}

/// The labels of the two in-plane directions of a 2D study.
pub fn direction_labels(dimension: &Dimension, section: &Section) -> [String; 2] {
    let (u, v) = plane_axes(section);
    if matches!(dimension, Dimension::Axisymmetric) {
        [
            "Radial (away from the axis)".to_owned(),
            format!("Axial (along the axis, {})", world_words(v)),
        ]
    } else {
        [
            format!("Right on screen (u, {})", world_words(u)),
            format!("Up on screen (v, {})", world_words(v)),
        ]
    }
}

/// What a force means for this kind of 2D study, shown under the force fields.
pub fn force_note(dimension: &Dimension) -> &'static str {
    match dimension {
        Dimension::Axisymmetric => "Total force around the full circle.",
        Dimension::PlaneStrain => "Forces are per 1 mm of thickness.",
        Dimension::PlaneStress { .. } => "Forces act on the whole thickness of the plate.",
        Dimension::Solid3d => "",
    }
}

/// The study's section, or the plain reason there is none.
fn section_of<'a>(project: &'a Project, study: &Study) -> Result<&'a Section, String> {
    study
        .section
        .and_then(|id| project.section(id))
        .ok_or_else(|| "Pick the 2D shape for this study first.".to_owned())
}

/// The state of the Fixed and Roller editor on edges.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EdgeFixtureEditor {
    /// The fixture being edited, or `None` for a new one.
    pub edit: Option<FixtureId>,
    /// The section whose edges are picked.
    pub section: Option<SectionId>,
    /// Fixed or roller.
    pub support: SupportType,
    /// The name, for example "Fixed 1".
    pub name: String,
    /// The picked edges.
    pub edges: BTreeSet<EdgeId>,
    /// An edge group to use instead of the picked edges, if chosen.
    pub group: Option<EdgeGroupId>,
}

impl EdgeFixtureEditor {
    /// A new support of the given type on the study's section.
    pub fn new(project: &Project, study: &Study, support: SupportType) -> Self {
        let taken = fixture_names(project);
        Self {
            edit: None,
            section: study.section,
            support,
            name: next_name(support.base_name(), taken.iter().map(String::as_str)),
            edges: BTreeSet::new(),
            group: None,
        }
    }

    /// The editor for an existing Fixed or Roller fixture on edges; `None` for other
    /// fixtures.
    pub fn edit(project: &Project, fixture: &Fixture) -> Option<Self> {
        let support = SupportType::from_kind(&fixture.kind)?;
        let (section, edges, group) = match &fixture.target {
            Target::Edges { section, edges } => (*section, edges.iter().copied().collect(), None),
            Target::EdgeGroup { group } => (
                project.edge_group(*group)?.section,
                BTreeSet::new(),
                Some(*group),
            ),
            _ => return None,
        };
        Some(Self {
            edit: Some(fixture.id),
            section: Some(section),
            support,
            name: fixture.name.clone(),
            edges,
            group,
        })
    }

    /// The command OK applies, or the plain-English reason it cannot be used yet.
    pub fn command(&self, project: &Project, study: &Study) -> Verdict {
        let section = self
            .section
            .ok_or_else(|| "Pick the 2D shape for this study first.".to_owned())?;
        let target = edge_target_of(project, section, &self.edges, self.group)?;
        let name = self.name.trim();
        if name.is_empty() {
            return Err("Give the fixture a name.".into());
        }
        let name = name.to_owned();
        let kind = self.support.kind();
        Ok(Some(match self.edit {
            Some(id) => Command::UpdateFixture {
                id,
                name,
                target,
                kind,
            },
            None => Command::AddFixture {
                study: study.id,
                name,
                target,
                kind,
            },
        }))
    }

    /// The type line shown in the editor.
    fn type_line(&self) -> &'static str {
        match self.support {
            SupportType::Fixed => "Type: Fixed (no movement at all)",
            SupportType::Roller => "Type: Roller (slides along the edge, held straight into it)",
        }
    }
}

fn draw_fixture(
    editor: &mut EdgeFixtureEditor,
    project: &Project,
    ui: &mut Ui,
    verdict: &Verdict,
) -> Click {
    let click = header(ui, editor.support.title(), verdict, HelpArea::Supports);
    ui.add_space(4.0);
    ui.label(editor.type_line());
    ui.horizontal(|ui| {
        ui.label("Name");
        ui.add(TextEdit::singleline(&mut editor.name).desired_width(160.0));
    });
    edge_target_choice(
        project,
        editor.section,
        &mut editor.edges,
        &mut editor.group,
        ui,
    );
    click
}

/// How a force on edges points.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EdgeDirection {
    /// Along the section's two in-plane directions, typed as two components.
    InPlane,
    /// Along the edge normal (one value; positive pushes into the edge).
    Normal,
}

/// The state of the Force and Pressure editor on edges.
#[derive(Debug, Clone, PartialEq)]
pub struct EdgeLoadEditor {
    /// The load being edited, or `None` for a new one.
    pub edit: Option<LoadId>,
    /// The section whose edges are picked.
    pub section: Option<SectionId>,
    /// The study's dimension, for the hints.
    pub dimension: Dimension,
    /// The name, for example "Force 1".
    pub name: String,
    /// The picked edges.
    pub edges: BTreeSet<EdgeId>,
    /// An edge group to use instead of the picked edges, if chosen.
    pub group: Option<EdgeGroupId>,
    /// Force or pressure.
    pub choice: LoadChoice,
    /// Direction of a force (ignored for pressure).
    pub direction: EdgeDirection,
    /// The magnitude typed by the user, in display units (N, or MPa for pressure).
    pub value: String,
    /// The components along u and v (radial and axial), in display force units.
    pub components: [String; 2],
    /// Whether the value is shared between the edges or applies to each edge. (Core calls
    /// the per-item choice `PerFace`; for edges it means "per edge".)
    pub distribution: ForceDistribution,
    /// The coordinate system the formula's x, y, z and r are measured in; `None` = global.
    pub system: Option<CsId>,
    /// The coordinate system a force's two components follow; `None` = global.
    pub force_system: Option<CsId>,
    /// The coordinate system a force per area's direction follows; `None` = global.
    pub direction_system: Option<CsId>,
    /// The smallest and largest value of the formula on the picked edges, or why there is
    /// none. Set each frame by [`super::preview`]; not saved.
    pub range: Option<RangeNote>,
}

impl EdgeLoadEditor {
    /// A new force, pressure or force per area on the study's section, with the next free
    /// default name.
    pub fn new(project: &Project, study: &Study, choice: LoadChoice) -> Self {
        let taken = load_names(project);
        Self {
            edit: None,
            section: study.section,
            dimension: study.dimension,
            name: next_name(choice.base_name(), taken.iter().map(String::as_str)),
            edges: BTreeSet::new(),
            group: None,
            choice,
            direction: EdgeDirection::InPlane,
            value: String::new(),
            components: [String::new(), String::new()],
            distribution: ForceDistribution::Total,
            system: None,
            force_system: None,
            direction_system: None,
            range: None,
        }
    }

    /// The editor for an existing force, pressure or force per area on edges; `None` for
    /// other loads.
    pub fn edit(project: &Project, study: &Study, load: &Load) -> Option<Self> {
        let (section, edges, group) = match &load.target {
            Target::Edges { section, edges } => (*section, edges.iter().copied().collect(), None),
            Target::EdgeGroup { group } => (
                project.edge_group(*group)?.section,
                BTreeSet::new(),
                Some(*group),
            ),
            _ => return None,
        };
        let sec = project.section(section)?;
        let (u, v) = plane_axes(sec);
        let units = project.display_units;
        let mut editor = Self {
            edit: Some(load.id),
            section: Some(section),
            dimension: study.dimension,
            name: load.name.clone(),
            edges,
            group,
            choice: LoadChoice::Force,
            direction: EdgeDirection::InPlane,
            value: String::new(),
            components: [String::new(), String::new()],
            distribution: ForceDistribution::Total,
            system: None,
            force_system: None,
            direction_system: None,
            range: None,
        };
        // Along a system, the boxes are the two of its axes in the plane. A tilted system
        // (made outside the window) opens too; OK then says why it cannot be used.
        let boxes =
            |system| plane_axes::boxes(project, sec, Some(system)).unwrap_or([(0, 1.0), (1, 1.0)]);
        match &load.kind {
            LoadKind::Force {
                direction,
                distribution,
            } => {
                editor.distribution = *distribution;
                match direction {
                    ForceDirection::Normal { magnitude } => {
                        editor.direction = EdgeDirection::Normal;
                        editor.value = input_text(units.to_display(Quantity::Force, *magnitude));
                    }
                    ForceDirection::Vector { force, system } => {
                        editor.force_system = *system;
                        let along = match system {
                            Some(id) => plane_axes::shown(boxes(*id), *force),
                            None => [force.dot(u), force.dot(v)],
                        };
                        editor.components =
                            along.map(|f| input_text(units.to_display(Quantity::Force, f)));
                    }
                }
            }
            LoadKind::Pressure { value } => {
                editor.choice = LoadChoice::Pressure;
                editor.value = magnitude::text_of(value, units, Quantity::Stress);
                editor.system = value.system();
            }
            LoadKind::ForcePerArea { value, direction } => {
                editor.choice = LoadChoice::ForcePerArea;
                editor.value = magnitude::text_of(value, units, Quantity::Stress);
                editor.system = value.system();
                match direction {
                    AreaDirection::Normal => editor.direction = EdgeDirection::Normal,
                    AreaDirection::Vector { direction, system } => {
                        editor.direction = EdgeDirection::InPlane;
                        editor.direction_system = *system;
                        let along = match system {
                            Some(id) => plane_axes::shown(boxes(*id), *direction),
                            None => [direction.dot(u), direction.dot(v)],
                        };
                        editor.components = along.map(input_text);
                    }
                }
            }
            _ => return None,
        }
        Some(editor)
    }

    /// The command OK applies, or the plain-English reason it cannot be used yet.
    pub fn command(&self, project: &Project, study: &Study) -> Verdict {
        let section = self
            .section
            .ok_or_else(|| "Pick the 2D shape for this study first.".to_owned())?;
        let target = edge_target_of(project, section, &self.edges, self.group)?;
        let name = self.name.trim();
        if name.is_empty() {
            return Err("Give the load a name.".into());
        }
        let sec = section_of(project, study)?;
        let (u, v) = plane_axes(sec);
        let units = project.display_units;
        let kind = match self.choice {
            LoadChoice::Pressure => LoadKind::Pressure {
                value: magnitude::magnitude(
                    &self.value,
                    self.system,
                    units,
                    Quantity::Stress,
                    "pressure",
                )?,
            },
            LoadChoice::ForcePerArea => {
                let value = magnitude::magnitude(
                    &self.value,
                    self.system,
                    units,
                    Quantity::Stress,
                    "force per area",
                )?;
                let direction = match self.direction {
                    EdgeDirection::Normal => AreaDirection::Normal,
                    EdgeDirection::InPlane => {
                        let mut shown = [0.0; 2];
                        for (slot, text) in shown.iter_mut().zip(&self.components) {
                            *slot = if text.trim().is_empty() {
                                0.0
                            } else {
                                value_of(text)
                                    .ok_or_else(|| format!("'{}' is not a number.", text.trim()))?
                            };
                        }
                        if shown.iter().all(|x| *x == 0.0) {
                            return Err(
                                "Enter a direction in at least one of the two boxes.".into()
                            );
                        }
                        let direction = match self.direction_system {
                            Some(id) => plane_axes::stored(
                                plane_axes::boxes(project, sec, Some(id))?,
                                shown,
                            ),
                            None => Vec3::new(
                                u.x * shown[0] + v.x * shown[1],
                                u.y * shown[0] + v.y * shown[1],
                                u.z * shown[0] + v.z * shown[1],
                            ),
                        };
                        AreaDirection::Vector {
                            direction,
                            system: self.direction_system,
                        }
                    }
                };
                LoadKind::ForcePerArea { value, direction }
            }
            LoadChoice::Force => {
                let direction = match self.direction {
                    EdgeDirection::Normal => {
                        let shown =
                            value_of(&self.value).filter(|x| *x != 0.0).ok_or_else(|| {
                                format!(
                                    "Enter a force in {} that is not zero.",
                                    units.unit_label(Quantity::Force)
                                )
                            })?;
                        ForceDirection::Normal {
                            magnitude: units.from_display(Quantity::Force, shown),
                        }
                    }
                    EdgeDirection::InPlane => {
                        let mut shown = [0.0; 2];
                        for (slot, text) in shown.iter_mut().zip(&self.components) {
                            *slot = if text.trim().is_empty() {
                                0.0
                            } else {
                                value_of(text)
                                    .ok_or_else(|| format!("'{}' is not a number.", text.trim()))?
                            };
                        }
                        if shown.iter().all(|x| *x == 0.0) {
                            return Err(format!(
                                "Enter a force in at least one direction that is not zero ({}).",
                                units.unit_label(Quantity::Force)
                            ));
                        }
                        let (fu, fv) = (
                            units.from_display(Quantity::Force, shown[0]),
                            units.from_display(Quantity::Force, shown[1]),
                        );
                        let force = match self.force_system {
                            Some(id) => plane_axes::stored(
                                plane_axes::boxes(project, sec, Some(id))?,
                                [fu, fv],
                            ),
                            None => Vec3::new(
                                u.x * fu + v.x * fv,
                                u.y * fu + v.y * fv,
                                u.z * fu + v.z * fv,
                            ),
                        };
                        ForceDirection::Vector {
                            force,
                            system: self.force_system,
                        }
                    }
                };
                LoadKind::Force {
                    direction,
                    distribution: self.distribution,
                }
            }
        };
        let name = name.to_owned();
        Ok(Some(match self.edit {
            Some(id) => Command::UpdateLoad {
                id,
                name,
                target,
                kind,
            },
            None => Command::AddLoad {
                study: study.id,
                name,
                target,
                kind,
            },
        }))
    }
}

fn draw_load(
    editor: &mut EdgeLoadEditor,
    project: &Project,
    ui: &mut Ui,
    mode: UiMode,
    verdict: &Verdict,
) -> Click {
    let click = header(ui, editor.choice.title(), verdict, HelpArea::Loads);
    let units = project.display_units;
    ui.add_space(4.0);
    ui.horizontal_wrapped(|ui| {
        ui.radio_value(&mut editor.choice, LoadChoice::Force, "Force");
        ui.radio_value(&mut editor.choice, LoadChoice::Pressure, "Pressure");
        let area = ui.radio_value(
            &mut editor.choice,
            LoadChoice::ForcePerArea,
            "Force per area",
        );
        crate::ui_help::meta(ui, area, crate::ui_help::more::ids::EDITOR_FORCE_PER_AREA);
    });
    ui.horizontal(|ui| {
        ui.label("Name");
        ui.add(TextEdit::singleline(&mut editor.name).desired_width(160.0));
    });
    match editor.choice {
        LoadChoice::Force => {
            ui.add_space(4.0);
            ui.label("Direction");
            ui.radio_value(
                &mut editor.direction,
                EdgeDirection::InPlane,
                "In the plane of the shape",
            );
            ui.radio_value(
                &mut editor.direction,
                EdgeDirection::Normal,
                "Along the edge normal",
            );
            match editor.direction {
                EdgeDirection::Normal => value_row(
                    ui,
                    &format!("Force ({})", units.unit_label(Quantity::Force)),
                    &mut editor.value,
                ),
                EdgeDirection::InPlane => {
                    super::coord_system::system_choice(
                        ui,
                        "edge_force_system",
                        mode,
                        project,
                        &mut editor.force_system,
                        "The two components",
                    );
                    let labels = editor
                        .section
                        .and_then(|s| project.section(s))
                        .map(|s| {
                            plane_axes::labels(project, &editor.dimension, s, editor.force_system)
                        })
                        .unwrap_or_else(|| ["u".to_owned(), "v".to_owned()]);
                    for (text, label) in editor.components.iter_mut().zip(&labels) {
                        value_row(
                            ui,
                            &format!("{label} ({})", units.unit_label(Quantity::Force)),
                            text,
                        );
                    }
                    if editor.force_system.is_some() {
                        ui.label(RichText::new(plane_axes::ANGLE_NOTE).weak());
                    }
                }
            }
            ui.label(RichText::new(force_note(&editor.dimension)).weak());
            ui.add_space(4.0);
            ui.label("How the value is spread");
            ui.radio_value(
                &mut editor.distribution,
                ForceDistribution::Total,
                "Total, shared by the edges",
            );
            ui.radio_value(
                &mut editor.distribution,
                ForceDistribution::PerFace,
                "Per edge, each edge gets this",
            );
        }
        LoadChoice::Pressure => {
            ui.add_space(4.0);
            let label = magnitude::box_label("Pressure", units, Quantity::Stress);
            magnitude::draw_box(ui, &label, &mut editor.value, editor.range.as_ref());
            magnitude::system_choice(
                ui,
                project,
                &mut editor.system,
                mode,
                "edge_pressure_system",
            );
            ui.label("Positive pushes into the edge.");
        }
        LoadChoice::ForcePerArea => {
            ui.add_space(4.0);
            let label = magnitude::box_label("Force per area", units, Quantity::Stress);
            magnitude::draw_box(ui, &label, &mut editor.value, editor.range.as_ref());
            magnitude::system_choice(ui, project, &mut editor.system, mode, "edge_area_system");
            ui.add_space(4.0);
            ui.label("Direction");
            ui.radio_value(
                &mut editor.direction,
                EdgeDirection::Normal,
                "Into the edge (like a pressure)",
            );
            ui.radio_value(
                &mut editor.direction,
                EdgeDirection::InPlane,
                "Along a direction in the plane of the shape",
            );
            if editor.direction == EdgeDirection::InPlane {
                super::coord_system::system_choice(
                    ui,
                    "edge_direction_system",
                    mode,
                    project,
                    &mut editor.direction_system,
                    "The direction",
                );
                let labels = editor
                    .section
                    .and_then(|s| project.section(s))
                    .map(|s| {
                        plane_axes::labels(project, &editor.dimension, s, editor.direction_system)
                    })
                    .unwrap_or_else(|| ["u".to_owned(), "v".to_owned()]);
                for (text, label) in editor.components.iter_mut().zip(&labels) {
                    value_row(ui, label, text);
                }
                ui.label(RichText::new("Only the way it points matters, not the size.").weak());
                if editor.direction_system.is_some() {
                    ui.label(RichText::new(plane_axes::ANGLE_NOTE).weak());
                }
            }
        }
    }
    edge_target_choice(
        project,
        editor.section,
        &mut editor.edges,
        &mut editor.group,
        ui,
    );
    click
}

/// One labelled number field.
fn value_row(ui: &mut Ui, label: &str, text: &mut String) {
    ui.horizontal(|ui| {
        ui.label(label);
        ui.add(TextEdit::singleline(text).desired_width(100.0));
    });
}

/// One of the four in-plane directions gravity can take.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InPlane {
    /// Along +u (right on screen; radial in axisymmetric studies).
    PlusU,
    /// Along −u.
    MinusU,
    /// Along +v (up on screen; along the axis in axisymmetric studies).
    PlusV,
    /// Along −v.
    MinusV,
}

impl InPlane {
    /// All four, in the order the editor lists them.
    pub const ALL: [InPlane; 4] = [Self::MinusV, Self::PlusV, Self::MinusU, Self::PlusU];

    /// True when the direction is along the section's second direction v.
    pub fn is_v(self) -> bool {
        matches!(self, Self::PlusV | Self::MinusV)
    }

    /// The world unit vector for a section.
    pub fn unit(self, section: &Section) -> Vec3 {
        let (u, v) = plane_axes(section);
        let (w, sign) = match self {
            Self::PlusU => (u, 1.0),
            Self::MinusU => (u, -1.0),
            Self::PlusV => (v, 1.0),
            Self::MinusV => (v, -1.0),
        };
        Vec3::new(w.x * sign, w.y * sign, w.z * sign)
    }

    /// Whether the choice can be used in this kind of study. Axisymmetric gravity acts
    /// along the axis only.
    pub fn allowed(self, dimension: &Dimension) -> bool {
        !matches!(dimension, Dimension::Axisymmetric) || self.is_v()
    }

    /// The label shown in the editor.
    pub fn label(self, dimension: &Dimension, section: &Section) -> String {
        let axisymmetric = matches!(dimension, Dimension::Axisymmetric);
        let (u, v) = plane_axes(section);
        match self {
            Self::MinusV | Self::PlusV => {
                let sign = if self == Self::PlusV { 1.0 } else { -1.0 };
                let w = Vec3::new(v.x * sign, v.y * sign, v.z * sign);
                if axisymmetric {
                    format!(
                        "{} the axis ({})",
                        if sign > 0.0 { "Along" } else { "Against" },
                        world_words(w)
                    )
                } else {
                    format!(
                        "{} on screen ({})",
                        if sign > 0.0 { "Up" } else { "Down" },
                        world_words(w)
                    )
                }
            }
            Self::MinusU | Self::PlusU => {
                let sign = if self == Self::PlusU { 1.0 } else { -1.0 };
                let w = Vec3::new(u.x * sign, u.y * sign, u.z * sign);
                if axisymmetric {
                    format!(
                        "{} ({})",
                        if sign > 0.0 { "Outward" } else { "Inward" },
                        world_words(w)
                    )
                } else {
                    format!(
                        "{} on screen ({})",
                        if sign > 0.0 { "Right" } else { "Left" },
                        world_words(w)
                    )
                }
            }
        }
    }
}

/// The state of the Gravity editor of a 2D study: one body load on the whole section.
#[derive(Debug, Clone, PartialEq)]
pub struct EdgeGravityEditor {
    /// The load being edited, or `None` for a new one.
    pub edit: Option<LoadId>,
    /// The study's dimension (axisymmetric limits the directions).
    pub dimension: Dimension,
    /// The name shown in the work tree.
    pub name: String,
    /// The direction.
    pub direction: InPlane,
    /// The size typed by the user, in multiples of g.
    pub multiple: String,
}

impl EdgeGravityEditor {
    /// A new gravity load: the allowed direction closest to straight down, 1 g.
    pub fn new(project: &Project, study: &Study) -> Self {
        let taken = load_names(project);
        let down = Vec3::new(0.0, 0.0, -1.0);
        let direction = section_of(project, study)
            .map(|s| {
                InPlane::ALL
                    .into_iter()
                    .filter(|d| d.allowed(&study.dimension))
                    .max_by(|a, b| a.unit(s).dot(down).total_cmp(&b.unit(s).dot(down)))
                    .unwrap_or(InPlane::MinusV)
            })
            .unwrap_or(InPlane::MinusV);
        Self {
            edit: None,
            dimension: study.dimension,
            name: next_name("Gravity", taken.iter().map(String::as_str)),
            direction,
            multiple: "1".into(),
        }
    }

    /// The editor for an existing gravity load of a 2D study; `None` when it is not
    /// gravity on the whole section or does not lie along u or v.
    pub fn edit(project: &Project, study: &Study, load: &Load) -> Option<Self> {
        let LoadKind::Gravity { acceleration } = &load.kind else {
            return None;
        };
        if !matches!(load.target, Target::Body) {
            return None;
        }
        let section = section_of(project, study).ok()?;
        let len = acceleration.length();
        let unit = acceleration.normalized()?;
        let direction = InPlane::ALL
            .into_iter()
            .find(|d| d.unit(section).dot(unit) >= 1.0 - 1e-9)?;
        Some(Self {
            edit: Some(load.id),
            dimension: study.dimension,
            name: load.name.clone(),
            direction,
            multiple: input_text(len / one_g()),
        })
    }

    /// The command OK applies, or the plain-English reason it cannot be used yet.
    pub fn command(&self, project: &Project, study: &Study) -> Verdict {
        let section = section_of(project, study)?;
        let name = self.name.trim();
        if name.is_empty() {
            return Err("Give the load a name.".into());
        }
        if !self.direction.allowed(&self.dimension) {
            return Err("In an axisymmetric study gravity can only act along the axis.".into());
        }
        let size = value_of(&self.multiple)
            .filter(|x| *x > 0.0)
            .ok_or_else(|| "Enter a size in multiples of g that is above zero.".to_owned())?;
        let unit = self.direction.unit(section);
        let acceleration = Vec3::new(
            unit.x * one_g() * size,
            unit.y * one_g() * size,
            unit.z * one_g() * size,
        );
        let kind = LoadKind::Gravity { acceleration };
        let (name, target) = (name.to_owned(), Target::Body);
        Ok(Some(match self.edit {
            Some(id) => Command::UpdateLoad {
                id,
                name,
                target,
                kind,
            },
            None => Command::AddLoad {
                study: study.id,
                name,
                target,
                kind,
            },
        }))
    }
}

fn draw_gravity(
    editor: &mut EdgeGravityEditor,
    project: &Project,
    study: Option<&Study>,
    ui: &mut Ui,
    verdict: &Verdict,
) -> Click {
    let click = header(ui, "Gravity", verdict, HelpArea::Loads);
    ui.add_space(4.0);
    ui.label("Gravity acts on the whole section.");
    ui.horizontal(|ui| {
        ui.label("Name");
        ui.add(TextEdit::singleline(&mut editor.name).desired_width(200.0));
    });
    ui.add_space(4.0);
    ui.label("Direction");
    let section = study.and_then(|s| section_of(project, s).ok());
    for direction in InPlane::ALL {
        let label = section.map_or_else(
            || format!("{direction:?}"),
            |s| direction.label(&editor.dimension, s),
        );
        let allowed = direction.allowed(&editor.dimension);
        let response = ui.add_enabled(
            allowed,
            egui::RadioButton::new(editor.direction == direction, label),
        );
        let response = if allowed {
            response
        } else {
            response.on_disabled_hover_text(
                "In an axisymmetric study gravity can only act along the axis.",
            )
        };
        if response.clicked() {
            editor.direction = direction;
        }
    }
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.label("Size (multiples of g)");
        ui.add(TextEdit::singleline(&mut editor.multiple).desired_width(80.0));
    });
    ui.label(RichText::new("1 g = 9.80665 m/s².").weak());
    click
}

/// The state of the edge group editor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EdgeGroupEditor {
    /// The group being changed, or `None` for a new one.
    pub edit: Option<EdgeGroupId>,
    /// The section the edges are on.
    pub section: Option<SectionId>,
    /// The group's name, for example "Edge group 1".
    pub name: String,
    /// The picked edges.
    pub edges: BTreeSet<EdgeId>,
}

impl EdgeGroupEditor {
    /// A new group on the study's section, with the next free default name and no edges.
    pub fn new(project: &Project, study: &Study) -> Self {
        let taken: Vec<String> = project.edge_groups.iter().map(|g| g.name.clone()).collect();
        Self {
            edit: None,
            section: study.section,
            name: next_name("Edge group", taken.iter().map(String::as_str)),
            edges: BTreeSet::new(),
        }
    }

    /// The editor for an existing group, with its current name and edges.
    pub fn edit(group: &EdgeGroup) -> Self {
        Self {
            edit: Some(group.id),
            section: Some(group.section),
            name: group.name.clone(),
            edges: group.edges.iter().copied().collect(),
        }
    }

    /// The commands OK applies, in order: nothing when nothing changed, otherwise the
    /// rename and/or the new edges (or the new group). Refused with a plain reason when
    /// the name is blank or no edge is picked.
    pub fn commands(&self, project: &Project) -> Result<Vec<Command>, String> {
        let section = self
            .section
            .ok_or_else(|| "Pick the 2D shape for this study first.".to_owned())?;
        if self.edges.is_empty() {
            return Err("Pick at least one edge in the 2D view.".into());
        }
        let name = self.name.trim();
        if name.is_empty() {
            return Err("Give the edge group a name.".into());
        }
        let edges: Vec<EdgeId> = self.edges.iter().copied().collect();
        let Some(id) = self.edit else {
            return Ok(vec![Command::AddEdgeGroup {
                name: name.to_owned(),
                section,
                edges,
            }]);
        };
        let group = project
            .edge_group(id)
            .ok_or_else(|| "That edge group no longer exists.".to_owned())?;
        let mut commands = Vec::new();
        if group.name != name {
            commands.push(Command::Rename {
                id: id.0,
                name: name.to_owned(),
            });
        }
        let before: BTreeSet<EdgeId> = group.edges.iter().copied().collect();
        if before != self.edges {
            commands.push(Command::SetEdgeGroupEdges { id, edges });
        }
        Ok(commands)
    }

    /// The step name shown in Undo when the change is more than one command.
    pub fn description(&self) -> String {
        let name = self.name.trim();
        match self.edit {
            Some(_) => format!("Change edge group '{name}'"),
            None => format!("Add edge group '{name}'"),
        }
    }
}

fn draw_group(
    editor: &mut EdgeGroupEditor,
    project: &Project,
    ui: &mut Ui,
    verdict: &Verdict,
) -> Click {
    let click = header(ui, "Edge group", verdict, HelpArea::FaceGroup);
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.label("Name");
        ui.add(TextEdit::singleline(&mut editor.name).desired_width(160.0));
    });
    edge_box(project, editor.section, &mut editor.edges, ui);
    click
}

/// One open edge editor.
#[derive(Debug, Clone, PartialEq)]
pub enum EdgeEditor {
    /// Fixed or roller on edges.
    Fixture(EdgeFixtureEditor),
    /// Force or pressure on edges.
    Load(EdgeLoadEditor),
    /// Prescribed displacement or elastic support on edges.
    FixtureKind(EdgeFixtureKindEditor),
    /// Gravity on the whole section.
    Gravity(EdgeGravityEditor),
    /// An edge group.
    Group(EdgeGroupEditor),
}

impl EdgeEditor {
    /// The editor's heading.
    pub fn title(&self) -> &'static str {
        match self {
            Self::Fixture(e) => e.support.title(),
            Self::Load(e) => e.choice.title(),
            Self::FixtureKind(e) => e.choice.title(),
            Self::Gravity(_) => "Gravity",
            Self::Group(_) => "Edge group",
        }
    }

    /// The edges picked in the view. `None` while the editor uses an edge group, or has
    /// no edges to pick (gravity).
    pub fn picks(&self) -> Option<&BTreeSet<EdgeId>> {
        match self {
            Self::Fixture(e) => e.group.is_none().then_some(&e.edges),
            Self::Load(e) => e.group.is_none().then_some(&e.edges),
            Self::FixtureKind(e) => e.group.is_none().then_some(&e.edges),
            Self::Group(e) => Some(&e.edges),
            Self::Gravity(_) => None,
        }
    }

    /// The picks, mutably (see [`Self::picks`]).
    pub fn picks_mut(&mut self) -> Option<&mut BTreeSet<EdgeId>> {
        match self {
            Self::Fixture(e) => e.group.is_none().then_some(&mut e.edges),
            Self::Load(e) => e.group.is_none().then_some(&mut e.edges),
            Self::FixtureKind(e) => e.group.is_none().then_some(&mut e.edges),
            Self::Group(e) => Some(&mut e.edges),
            Self::Gravity(_) => None,
        }
    }

    /// Every command OK applies, in order (none when nothing changed).
    pub fn commands(&self, project: &Project, study: &Study) -> Result<Vec<Command>, String> {
        let verdict = match self {
            Self::Group(e) => return e.commands(project),
            Self::Fixture(e) => e.command(project, study),
            Self::Load(e) => e.command(project, study),
            Self::FixtureKind(e) => e.command(project, study),
            Self::Gravity(e) => e.command(project, study),
        };
        verdict.map(|c| c.into_iter().collect())
    }

    /// The name of the undo step when OK makes more than one command.
    pub fn description(&self) -> String {
        match self {
            Self::Group(e) => e.description(),
            _ => self.title().to_owned(),
        }
    }

    /// What OK would do, as far as the header needs to know.
    pub fn verdict(&self, project: &Project, study: &Study) -> Verdict {
        self.commands(project, study).map(|c| c.into_iter().next())
    }

    /// Draws the editor.
    pub fn draw(
        &mut self,
        project: &Project,
        study: Option<&Study>,
        ui: &mut Ui,
        mode: UiMode,
        v: &Verdict,
    ) -> Click {
        match self {
            Self::Fixture(e) => draw_fixture(e, project, ui, v),
            Self::Load(e) => draw_load(e, project, ui, mode, v),
            Self::FixtureKind(e) => {
                super::fixture_kinds::draw_edges(e, project, study, ui, mode, v)
            }
            Self::Gravity(e) => draw_gravity(e, project, study, ui, v),
            Self::Group(e) => draw_group(e, project, ui, v),
        }
    }
}

/// True while the active study is 2D.
pub fn is_2d(app: &SimpleSimApp) -> bool {
    app.doc.active_study().is_some_and(|s| s.dimension.is_2d())
}

/// Opens the edge editor for a toolbar action while the active study is 2D. Returns false
/// for every other action and for 3D studies.
pub fn handle_action(app: &mut SimpleSimApp, action: Action) -> bool {
    if !is_2d(app) {
        return false;
    }
    let make: fn(&Project, &Study) -> Editor = match action {
        Action::AddFixed => |p, s| {
            Editor::Edge(EdgeEditor::Fixture(EdgeFixtureEditor::new(
                p,
                s,
                SupportType::Fixed,
            )))
        },
        Action::AddRoller => |p, s| {
            Editor::Edge(EdgeEditor::Fixture(EdgeFixtureEditor::new(
                p,
                s,
                SupportType::Roller,
            )))
        },
        Action::AddForce => |p, s| {
            Editor::Edge(EdgeEditor::Load(EdgeLoadEditor::new(
                p,
                s,
                LoadChoice::Force,
            )))
        },
        Action::AddPressure => |p, s| {
            Editor::Edge(EdgeEditor::Load(EdgeLoadEditor::new(
                p,
                s,
                LoadChoice::Pressure,
            )))
        },
        Action::AddForcePerArea => |p, s| {
            Editor::Edge(EdgeEditor::Load(EdgeLoadEditor::new(
                p,
                s,
                LoadChoice::ForcePerArea,
            )))
        },
        Action::AddDisplacement => |p, s| {
            Editor::Edge(EdgeEditor::FixtureKind(EdgeFixtureKindEditor::new(
                p,
                s,
                FixtureChoice::Displacement,
            )))
        },
        Action::AddElastic => |p, s| {
            Editor::Edge(EdgeEditor::FixtureKind(EdgeFixtureKindEditor::new(
                p,
                s,
                FixtureChoice::Elastic,
            )))
        },
        // Greyed in the toolbar; this only guards against a stray action.
        Action::AddHinge
        | Action::AddTorque
        | Action::AddBearing
        | Action::AddRemote
        | Action::AddCylindrical => {
            app.status_note = format!("{}: {}", action.label(), THREE_D_ONLY);
            return true;
        }
        Action::AddGravity => {
            |p, s| Editor::Edge(EdgeEditor::Gravity(EdgeGravityEditor::new(p, s)))
        }
        Action::FaceGroup => |p, s| Editor::Edge(EdgeEditor::Group(EdgeGroupEditor::new(p, s))),
        _ => return false,
    };
    // An edge editor needs the 2D shape.
    let has_shape = app.doc.active_study().is_some_and(|s| {
        s.section
            .and_then(|id| app.doc.project().section(id))
            .is_some()
    });
    if !has_shape {
        app.error = Some("Pick the 2D shape for this study first.".into());
        return true;
    }
    super::open(app, make);
    true
}

/// Opens the editor for an existing item of a 2D study (double-click in the work tree).
/// Returns true if the item was handled here.
pub fn edit_item(app: &mut SimpleSimApp, id: u64) -> bool {
    let project = app.doc.project();
    if let Some(group) = project.edge_group(EdgeGroupId(id)) {
        let editor = EdgeEditor::Group(EdgeGroupEditor::edit(group));
        app.setup.editor = Some(Editor::Edge(editor));
        return true;
    }
    let Some(study) = app.doc.active_study() else {
        return false;
    };
    if !study.dimension.is_2d() {
        return false;
    }
    let editor = if let Some(f) = super::find_fixture(project, id) {
        match f.kind {
            FixtureKind::Displacement { .. } | FixtureKind::Elastic { .. } => {
                EdgeFixtureKindEditor::edit(project, f).map(EdgeEditor::FixtureKind)
            }
            _ => EdgeFixtureEditor::edit(project, f).map(EdgeEditor::Fixture),
        }
    } else if let Some(l) = super::find_load(project, id) {
        match l.kind {
            LoadKind::Gravity { .. } => {
                EdgeGravityEditor::edit(project, study, l).map(EdgeEditor::Gravity)
            }
            // The centrifugal load has its own editor in 2D as well.
            LoadKind::Centrifugal { .. } => return false,
            _ => EdgeLoadEditor::edit(project, study, l).map(EdgeEditor::Load),
        }
    } else {
        return false;
    };
    match editor {
        Some(editor) => {
            app.setup.editor = Some(Editor::Edge(editor));
        }
        None => app.status_note = "This item is changed in a later version".into(),
    }
    true
}

/// The right-click menu of an edge group in the work tree. Returns true if `id` is one.
pub fn tree_menu(app: &mut SimpleSimApp, ui: &mut Ui, id: u64) -> bool {
    let Some(name) = app
        .doc
        .project()
        .edge_group(EdgeGroupId(id))
        .map(|g| g.name.clone())
    else {
        return false;
    };
    if ui.button("Edit").clicked() {
        ui.close();
        edit_item(app, id);
    } else if ui.button("Rename").clicked() {
        ui.close();
        app.setup.rename = Some(super::face_group::RenameDialog { id, name });
    } else if ui.button("Delete").clicked() {
        ui.close();
        super::apply_and_report(app, Command::Delete { id });
    }
    true
}

/// Selects with a click outside any editor: a plain click selects just that edge;
/// Ctrl-click adds it, or removes it if it is already selected.
pub fn apply_edge_click(selection: &mut BTreeSet<EdgeId>, edge: EdgeId, ctrl: bool) {
    if !ctrl {
        selection.clear();
        selection.insert(edge);
    } else {
        toggle_pick(selection, edge);
    }
}

/// A click on an edge while an editor is open: the edge is added to the picks, or removed
/// if it is already picked.
pub fn toggle_pick(picks: &mut BTreeSet<EdgeId>, edge: EdgeId) {
    if !picks.remove(&edge) {
        picks.insert(edge);
    }
}

/// The edge a click picks from the edges under the pointer (nearest first): the nearest,
/// or, with Alt, the one behind it when two lie on top of each other.
pub fn choose_candidate(candidates: &[EdgeId], behind: bool) -> Option<EdgeId> {
    if behind {
        candidates.get(1).or_else(|| candidates.first()).copied()
    } else {
        candidates.first().copied()
    }
}

/// Handles the edge clicks of the frame and sets the selection the view draws. Call every
/// frame, after [`super::section::frame`].
pub fn frame(app: &mut SimpleSimApp) {
    let section = app.doc.active_study().and_then(|s| s.section);
    if app.section.edges_for != section {
        app.section.edges_for = section;
        app.section.idle_edges.clear();
        app.section.hover_edge = None;
    }
    for event in app.view.take_events() {
        let ViewEvent::EdgeClick { edges, add, behind } = event else {
            app.view.push_event(event);
            continue;
        };
        let Some(edge) = choose_candidate(&edges, behind) else {
            continue;
        };
        match app.setup.editor.as_mut() {
            None => apply_edge_click(&mut app.section.idle_edges, edge, add),
            Some(Editor::Edge(editor)) => {
                if let Some(picks) = editor.picks_mut() {
                    toggle_pick(picks, edge);
                }
            }
            Some(Editor::Mesh(editor)) => {
                if let Some(picks) = editor.edges_mut() {
                    toggle_pick(picks, edge);
                }
            }
            Some(Editor::SplitPoint(editor)) => editor.edge_clicked(edge, app.doc.project()),
            Some(_) => {}
        }
    }
    app.section.edge_selection = match app.setup.editor.as_ref() {
        Some(Editor::Edge(editor)) => editor.picks().cloned().unwrap_or_default(),
        Some(Editor::Mesh(editor)) if app.settings.mode == crate::settings::UiMode::Advanced => {
            editor.all_edges()
        }
        Some(Editor::SplitPoint(editor)) => editor.shown_edges(app.doc.project()),
        Some(_) => BTreeSet::new(),
        None => app.section.idle_edges.clone(),
    };
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::document::Document;
    use simplesim_core::{
        Axis, DisplayUnits, FixtureKind, InPlaneAxes, PartId, SectionEdge, SectionSource, StepFile,
    };

    fn edge(id: u32) -> SectionEdge {
        SectionEdge {
            id: EdgeId(id),
            kind: EdgeKind::Line,
            length: 10.0,
            start: Vec3::new(id as f64, 0.0, 0.0),
            end: Vec3::new(id as f64 + 1.0, 0.0, 0.0),
            midpoint: Vec3::new(id as f64 + 0.5, 0.0, 0.0),
            fingerprint: format!("edge {id}"),
        }
    }

    /// A document with a part and a 2D study with the given dimension; the section has
    /// four edges. Plane studies: u = +X, v = +Z. Axisymmetric: u = +X (radial), v = +Z
    /// (the axis).
    fn doc_2d(dimension: Dimension) -> Document {
        let mut doc = Document::new();
        let part = {
            let created = doc
                .apply(Command::AddPart {
                    name: "Plate".into(),
                    step: StepFile::new("plate.step", b"x".to_vec()),
                    faces: Vec::new(),
                    edges: Vec::new(),
                })
                .unwrap();
            PartId(created.created[0])
        };
        let axis = matches!(dimension, Dimension::Axisymmetric).then(|| Axis {
            origin: Vec3::new(0.0, 0.0, 0.0),
            direction: Vec3::new(0.0, 0.0, 1.0),
        });
        let created = doc
            .apply(Command::NewStudy2d {
                name: "Study 2".into(),
                dimension,
                part,
                section_name: "2D shape 1".into(),
                source: SectionSource::Plane {
                    origin: Vec3::new(0.0, 0.0, 0.0),
                    normal: Vec3::new(0.0, -1.0, 0.0),
                },
                axes: InPlaneAxes {
                    u: Vec3::new(1.0, 0.0, 0.0),
                    v: Vec3::new(0.0, 0.0, 1.0),
                },
                axis,
                edges: (1..=4).map(edge).collect(),
            })
            .unwrap();
        doc.set_active_study(simplesim_core::StudyId(created.created[1]));
        doc
    }

    /// The fixtures of the active (2D) study.
    fn fixtures_of(doc: &Document) -> Vec<Fixture> {
        let study = doc.active_study().unwrap();
        doc.project()
            .fixture_cell(study.fixture_cell)
            .unwrap()
            .fixtures
            .clone()
    }

    /// The loads of the active (2D) study.
    fn loads_of(doc: &Document) -> Vec<Load> {
        let study = doc.active_study().unwrap();
        doc.project()
            .load_cell(study.load_cell)
            .unwrap()
            .loads
            .clone()
    }

    fn study(doc: &Document) -> Study {
        doc.active_study().unwrap().clone()
    }

    fn section_id(doc: &Document) -> SectionId {
        study(doc).section.unwrap()
    }

    #[test]
    fn a_fixed_edge_support_becomes_an_add_fixture_command_on_the_picked_edges() {
        let mut doc = doc_2d(Dimension::PlaneStrain);
        let study = study(&doc);
        let mut editor = EdgeFixtureEditor::new(doc.project(), &study, SupportType::Fixed);
        assert_eq!(editor.name, "Fixed 1");
        assert_eq!(
            editor.command(doc.project(), &study),
            Err("Pick at least one edge in the 2D view.".to_owned())
        );
        editor.edges.insert(EdgeId(3));
        editor.edges.insert(EdgeId(1));
        let command = editor.command(doc.project(), &study).unwrap().unwrap();
        doc.apply(command).unwrap();
        let fixture = &fixtures_of(&doc)[0];
        assert_eq!(fixture.kind, FixtureKind::Fixed);
        assert_eq!(
            fixture.target,
            Target::Edges {
                section: section_id(&doc),
                edges: vec![EdgeId(1), EdgeId(3)]
            }
        );
        // One undo takes it away.
        doc.undo().unwrap();
        assert!(fixtures_of(&doc).is_empty());
    }

    #[test]
    fn a_roller_on_an_edge_group_targets_the_group() {
        let mut doc = doc_2d(Dimension::PlaneStrain);
        let study = study(&doc);
        let mut group = EdgeGroupEditor::new(doc.project(), &study);
        assert_eq!(group.name, "Edge group 1");
        group.edges.insert(EdgeId(2));
        for c in group.commands(doc.project()).unwrap() {
            doc.apply(c).unwrap();
        }
        let id = doc.project().edge_groups[0].id;
        let mut editor = EdgeFixtureEditor::new(doc.project(), &study, SupportType::Roller);
        assert_eq!(editor.name, "Roller 1");
        editor.group = Some(id);
        let command = editor.command(doc.project(), &study).unwrap().unwrap();
        assert!(matches!(
            &command,
            Command::AddFixture {
                kind: FixtureKind::Roller,
                target: Target::EdgeGroup { group },
                ..
            } if *group == id
        ));
        // A group on another section is not accepted.
        editor.group = Some(EdgeGroupId(9999));
        assert_eq!(
            editor.command(doc.project(), &study),
            Err("Pick an edge group on this 2D shape.".to_owned())
        );
    }

    #[test]
    fn editing_a_fixture_on_edges_updates_the_same_fixture() {
        let mut doc = doc_2d(Dimension::PlaneStrain);
        let study = study(&doc);
        let mut editor = EdgeFixtureEditor::new(doc.project(), &study, SupportType::Fixed);
        editor.edges.insert(EdgeId(1));
        doc.apply(editor.command(doc.project(), &study).unwrap().unwrap())
            .unwrap();
        let fixture = fixtures_of(&doc)[0].clone();
        let mut edit = EdgeFixtureEditor::edit(doc.project(), &fixture).unwrap();
        edit.edges.insert(EdgeId(4));
        let command = edit.command(doc.project(), &study).unwrap().unwrap();
        assert!(matches!(command, Command::UpdateFixture { .. }));
        doc.apply(command).unwrap();
        assert_eq!(fixtures_of(&doc).len(), 1);
        assert_eq!(
            fixtures_of(&doc)[0].target,
            Target::Edges {
                section: section_id(&doc),
                edges: vec![EdgeId(1), EdgeId(4)]
            }
        );
    }

    #[test]
    fn a_force_is_typed_along_u_and_v_and_stored_as_a_world_vector() {
        let mut doc = doc_2d(Dimension::PlaneStress { thickness: 5.0 });
        let study = study(&doc);
        let mut editor = EdgeLoadEditor::new(doc.project(), &study, LoadChoice::Force);
        assert_eq!(editor.name, "Force 1");
        editor.edges.insert(EdgeId(2));
        assert!(editor.command(doc.project(), &study).is_err());
        editor.components = ["100".into(), "-250".into()];
        let command = editor.command(doc.project(), &study).unwrap().unwrap();
        doc.apply(command).unwrap();
        let load = &loads_of(&doc)[0];
        // u = +X, v = +Z in this section.
        assert_eq!(
            load.kind,
            LoadKind::Force {
                direction: ForceDirection::Vector {
                    force: Vec3::new(100.0, 0.0, -250.0),
                    system: None
                },
                distribution: ForceDistribution::Total
            }
        );
        // The editor reads it back.
        let again = EdgeLoadEditor::edit(doc.project(), &study, load).unwrap();
        assert_eq!(value_of(&again.components[0]), Some(100.0));
        assert_eq!(value_of(&again.components[1]), Some(-250.0));
    }

    #[test]
    fn force_per_edge_normal_and_units_follow_the_choices() {
        let mut doc = doc_2d(Dimension::PlaneStrain);
        doc.apply(Command::SetDisplayUnits {
            units: DisplayUnits::Ips,
        })
        .ok();
        let study = study(&doc);
        let mut editor = EdgeLoadEditor::new(doc.project(), &study, LoadChoice::Force);
        editor.edges.insert(EdgeId(1));
        editor.direction = EdgeDirection::Normal;
        editor.distribution = ForceDistribution::PerFace;
        editor.value = "10".into();
        let command = editor.command(doc.project(), &study).unwrap().unwrap();
        let Command::AddLoad { kind, .. } = command else {
            panic!("expected AddLoad");
        };
        let factor = doc
            .project()
            .display_units
            .from_display(Quantity::Force, 10.0);
        assert_eq!(
            kind,
            LoadKind::Force {
                direction: ForceDirection::Normal { magnitude: factor },
                distribution: ForceDistribution::PerFace
            }
        );
    }

    #[test]
    fn a_pressure_needs_a_value_and_targets_edges() {
        let doc = doc_2d(Dimension::PlaneStrain);
        let study = study(&doc);
        let mut editor = EdgeLoadEditor::new(doc.project(), &study, LoadChoice::Pressure);
        assert_eq!(editor.name, "Pressure 1");
        editor.edges.insert(EdgeId(3));
        assert!(
            editor
                .command(doc.project(), &study)
                .unwrap_err()
                .starts_with("Enter a pressure")
        );
        editor.value = "12.5".into();
        let command = editor.command(doc.project(), &study).unwrap().unwrap();
        assert!(matches!(
            command,
            Command::AddLoad {
                kind: LoadKind::Pressure {
                    value: simplesim_core::Magnitude::Value(value)
                },
                target: Target::Edges { .. },
                ..
            } if value == doc.project().display_units.from_display(Quantity::Stress, 12.5)
        ));
    }

    #[test]
    fn axisymmetric_gravity_is_limited_to_the_axis() {
        let doc = doc_2d(Dimension::Axisymmetric);
        let study = study(&doc);
        let mut editor = EdgeGravityEditor::new(doc.project(), &study);
        // The default is straight down along the axis (v = +Z, so −v).
        assert_eq!(editor.direction, InPlane::MinusV);
        assert!(InPlane::MinusV.allowed(&study.dimension));
        assert!(InPlane::PlusV.allowed(&study.dimension));
        assert!(!InPlane::PlusU.allowed(&study.dimension));
        assert!(!InPlane::MinusU.allowed(&study.dimension));
        editor.direction = InPlane::PlusU;
        assert_eq!(
            editor.command(doc.project(), &study),
            Err("In an axisymmetric study gravity can only act along the axis.".to_owned())
        );
        editor.direction = InPlane::PlusV;
        let Command::AddLoad { kind, target, .. } =
            editor.command(doc.project(), &study).unwrap().unwrap()
        else {
            panic!("expected AddLoad");
        };
        assert_eq!(target, Target::Body);
        let LoadKind::Gravity { acceleration } = kind else {
            panic!("expected gravity");
        };
        assert_eq!(acceleration, Vec3::new(0.0, 0.0, one_g()));
    }

    #[test]
    fn plane_gravity_can_go_any_in_plane_way_and_defaults_to_down() {
        let mut doc = doc_2d(Dimension::PlaneStrain);
        let study = study(&doc);
        for d in InPlane::ALL {
            assert!(d.allowed(&study.dimension));
        }
        let mut editor = EdgeGravityEditor::new(doc.project(), &study);
        assert_eq!(editor.direction, InPlane::MinusV);
        editor.direction = InPlane::PlusU;
        editor.multiple = "2".into();
        let command = editor.command(doc.project(), &study).unwrap().unwrap();
        doc.apply(command).unwrap();
        let load = loads_of(&doc)[0].clone();
        assert_eq!(
            load.kind,
            LoadKind::Gravity {
                acceleration: Vec3::new(2.0 * one_g(), 0.0, 0.0)
            }
        );
        // Reading it back gives the same direction and size.
        let again = EdgeGravityEditor::edit(doc.project(), &study, &load).unwrap();
        assert_eq!(again.direction, InPlane::PlusU);
        assert_eq!(value_of(&again.multiple), Some(2.0));
        // A zero size is refused.
        editor.multiple = "0".into();
        assert!(editor.command(doc.project(), &study).is_err());
    }

    #[test]
    fn an_edge_group_is_one_add_and_editing_is_one_undo_step() {
        let mut app = SimpleSimApp::with_settings(crate::settings::UiSettings::default());
        app.doc = doc_2d(Dimension::PlaneStrain);
        let study = study(&app.doc);
        let mut editor = EdgeGroupEditor::new(app.doc.project(), &study);
        assert!(editor.commands(app.doc.project()).is_err());
        editor.edges.insert(EdgeId(1));
        let commands = editor.commands(app.doc.project()).unwrap();
        assert!(matches!(
            commands.as_slice(),
            [Command::AddEdgeGroup { .. }]
        ));
        super::super::apply_commands(&mut app, commands, &editor.description()).unwrap();
        let before = app.doc.project().clone();

        let group = app.doc.project().edge_groups[0].clone();
        let mut edit = EdgeGroupEditor::edit(&group);
        assert_eq!(edit.commands(app.doc.project()), Ok(vec![]));
        edit.name = "Base".into();
        edit.edges.insert(EdgeId(2));
        let commands = edit.commands(app.doc.project()).unwrap();
        assert_eq!(commands.len(), 2, "a rename and an edge change");
        let description = edit.description();
        super::super::apply_commands(&mut app, commands, &description).unwrap();
        assert_eq!(app.doc.project().edge_groups[0].name, "Base");
        assert_eq!(
            app.doc.project().edge_groups[0].edges,
            vec![EdgeId(1), EdgeId(2)]
        );
        app.doc.undo().unwrap();
        assert_eq!(app.doc.project(), &before);
    }

    #[test]
    fn a_group_in_use_cannot_be_deleted_and_the_message_names_the_user() {
        let mut doc = doc_2d(Dimension::PlaneStrain);
        let study = study(&doc);
        let mut group = EdgeGroupEditor::new(doc.project(), &study);
        group.edges.insert(EdgeId(1));
        for c in group.commands(doc.project()).unwrap() {
            doc.apply(c).unwrap();
        }
        let id = doc.project().edge_groups[0].id;
        let mut fixture = EdgeFixtureEditor::new(doc.project(), &study, SupportType::Fixed);
        fixture.group = Some(id);
        doc.apply(fixture.command(doc.project(), &study).unwrap().unwrap())
            .unwrap();
        let message = doc
            .apply(Command::Delete { id: id.0 })
            .unwrap_err()
            .to_string();
        assert!(message.contains("is used by"), "{message}");
        assert!(message.contains("Fixed 1"), "{message}");
        assert_eq!(doc.project().edge_groups.len(), 1);
    }

    #[test]
    fn each_editor_ok_is_one_undo_step() {
        let mut doc = doc_2d(Dimension::PlaneStrain);
        let study = study(&doc);
        let before = doc.project().clone();
        let mut editor = EdgeLoadEditor::new(doc.project(), &study, LoadChoice::Pressure);
        editor.edges.insert(EdgeId(1));
        editor.value = "1".into();
        doc.apply(editor.command(doc.project(), &study).unwrap().unwrap())
            .unwrap();
        doc.undo().unwrap();
        assert_eq!(doc.project(), &before);
    }

    #[test]
    fn the_editors_say_where_to_pick_and_what_a_force_means() {
        assert_eq!(
            force_note(&Dimension::Axisymmetric),
            "Total force around the full circle."
        );
        assert_eq!(
            force_note(&Dimension::PlaneStrain),
            "Forces are per 1 mm of thickness."
        );
        let doc = doc_2d(Dimension::Axisymmetric);
        let section = doc.project().section(section_id(&doc)).unwrap();
        let labels = direction_labels(&Dimension::Axisymmetric, section);
        assert!(labels[0].starts_with("Radial"));
        assert!(labels[1].starts_with("Axial"));
        let labels = direction_labels(&Dimension::PlaneStrain, section);
        assert_eq!(labels[0], "Right on screen (u, +X)");
        assert_eq!(labels[1], "Up on screen (v, +Z)");
        assert_eq!(
            edge_label(doc.project(), Some(section.id), EdgeId(2)),
            "Edge 2 (line, 10 mm)"
        );
    }

    #[test]
    fn edge_clicks_pick_toggle_and_reach_the_edge_behind() {
        let mut sel = BTreeSet::new();
        apply_edge_click(&mut sel, EdgeId(1), false);
        apply_edge_click(&mut sel, EdgeId(2), true);
        assert_eq!(sel, BTreeSet::from([EdgeId(1), EdgeId(2)]));
        apply_edge_click(&mut sel, EdgeId(1), true);
        assert_eq!(sel, BTreeSet::from([EdgeId(2)]));
        apply_edge_click(&mut sel, EdgeId(3), false);
        assert_eq!(sel, BTreeSet::from([EdgeId(3)]));
        let mut picks = BTreeSet::new();
        toggle_pick(&mut picks, EdgeId(1));
        toggle_pick(&mut picks, EdgeId(1));
        assert!(picks.is_empty());
        // Two edges overlap: a click takes the nearest, Alt-click the one behind.
        let both = [EdgeId(4), EdgeId(5)];
        assert_eq!(choose_candidate(&both, false), Some(EdgeId(4)));
        assert_eq!(choose_candidate(&both, true), Some(EdgeId(5)));
        assert_eq!(choose_candidate(&[EdgeId(4)], true), Some(EdgeId(4)));
        assert_eq!(choose_candidate(&[], true), None);
    }

    #[test]
    fn the_toolbar_buttons_open_edge_editors_in_a_2d_study_only() {
        let mut app = SimpleSimApp::with_settings(crate::settings::UiSettings::default());
        // A 3D study: the face editors.
        assert!(!handle_action(&mut app, Action::AddFixed));
        app.doc = doc_2d(Dimension::PlaneStrain);
        for (action, title) in [
            (Action::AddFixed, "Fixed support"),
            (Action::AddRoller, "Roller support"),
            (Action::AddForce, "Force"),
            (Action::AddPressure, "Pressure"),
            (Action::AddGravity, "Gravity"),
            (Action::FaceGroup, "Edge group"),
        ] {
            app.setup.editor = None;
            assert!(handle_action(&mut app, action));
            let editor = app.setup.editor.as_ref().unwrap();
            assert!(matches!(editor, Editor::Edge(_)));
            assert_eq!(editor.title(), title);
        }
        assert!(!handle_action(&mut app, Action::Mesh));
    }

    #[test]
    fn frame_turns_edge_clicks_into_picks() {
        let mut app = SimpleSimApp::with_settings(crate::settings::UiSettings::default());
        app.doc = doc_2d(Dimension::PlaneStrain);
        // No editor: the click selects.
        app.view.push_event(ViewEvent::EdgeClick {
            edges: vec![EdgeId(2)],
            add: false,
            behind: false,
        });
        frame(&mut app);
        assert_eq!(app.section.edge_selection, BTreeSet::from([EdgeId(2)]));
        // An editor: the click picks, a second click removes; the selection follows.
        app.pending_action = Some(Action::AddFixed);
        app.handle_pending_action();
        for _ in 0..2 {
            app.view.push_event(ViewEvent::EdgeClick {
                edges: vec![EdgeId(3), EdgeId(4)],
                add: false,
                behind: true,
            });
            frame(&mut app);
            if app.section.edge_selection.is_empty() {
                break;
            }
            assert_eq!(app.section.edge_selection, BTreeSet::from([EdgeId(4)]));
        }
        assert!(app.section.edge_selection.is_empty());
        // Other events stay queued for the other handlers.
        app.view.push_event(ViewEvent::EdgeClick {
            edges: Vec::new(),
            add: false,
            behind: false,
        });
        frame(&mut app);
        assert!(app.view.take_events().is_empty());
    }

    #[test]
    fn a_pressure_formula_on_edges_is_stored_as_an_equation() {
        let mut doc = doc_2d(Dimension::PlaneStrain);
        let study = study(&doc);
        let mut editor = EdgeLoadEditor::new(doc.project(), &study, LoadChoice::Pressure);
        editor.edges.insert(EdgeId(2));
        editor.value = "0.5 - 0.01*x".into();
        doc.apply(editor.command(doc.project(), &study).unwrap().unwrap())
            .unwrap();
        let load = loads_of(&doc)[0].clone();
        assert_eq!(
            load.kind,
            LoadKind::Pressure {
                value: simplesim_core::Magnitude::Equation {
                    text: "0.5 - 0.01*x".into(),
                    system: None
                }
            }
        );
        let again = EdgeLoadEditor::edit(doc.project(), &study, &load).unwrap();
        assert_eq!(again.value, "0.5 - 0.01*x");
        editor.value = "0.5 - ".into();
        assert!(editor.command(doc.project(), &study).is_err());
    }

    #[test]
    fn force_per_area_on_edges_goes_along_the_edge_or_a_direction_in_the_plane() {
        let mut doc = doc_2d(Dimension::PlaneStress { thickness: 5.0 });
        let study = study(&doc);
        let mut editor = EdgeLoadEditor::new(doc.project(), &study, LoadChoice::ForcePerArea);
        assert_eq!(editor.name, "Force per area 1");
        editor.edges.insert(EdgeId(1));
        editor.value = "z".into();
        editor.direction = EdgeDirection::Normal;
        doc.apply(editor.command(doc.project(), &study).unwrap().unwrap())
            .unwrap();
        // A direction in the plane: u = +X, v = +Z.
        editor.direction = EdgeDirection::InPlane;
        assert!(editor.command(doc.project(), &study).is_err());
        editor.components = ["0".into(), "-2".into()];
        doc.apply(editor.command(doc.project(), &study).unwrap().unwrap())
            .unwrap();
        let loads = loads_of(&doc);
        assert_eq!(
            loads[1].kind,
            LoadKind::ForcePerArea {
                value: simplesim_core::Magnitude::Equation {
                    text: "z".into(),
                    system: None
                },
                direction: AreaDirection::Vector {
                    direction: Vec3::new(0.0, 0.0, -2.0),
                    system: None
                },
            }
        );
        let again = EdgeLoadEditor::edit(doc.project(), &study, &loads[1]).unwrap();
        assert_eq!(again.choice, LoadChoice::ForcePerArea);
        assert_eq!(value_of(&again.components[1]), Some(-2.0));
        let first = EdgeLoadEditor::edit(doc.project(), &study, &loads[0]).unwrap();
        assert_eq!(first.direction, EdgeDirection::Normal);
    }

    #[test]
    fn the_range_of_a_formula_on_edges_comes_from_the_ends_and_middles() {
        let doc = doc_2d(Dimension::PlaneStrain);
        let section = section_id(&doc);
        let points = crate::editors::preview::edge_points(
            doc.project(),
            section,
            &BTreeSet::from([EdgeId(1), EdgeId(2)]),
        );
        // Edge 1 runs x = 1 to 2, edge 2 from 2 to 3.
        let m = simplesim_core::Magnitude::Equation {
            text: "x".into(),
            system: None,
        };
        let field = m.compile(doc.project()).unwrap();
        let r = crate::editors::magnitude::range_of(&field, points).unwrap();
        assert_eq!((r.min, r.max), (1.0, 3.0));
    }
}

//! The editors for Hinge, Prescribed displacement and Elastic support (`docs/UI.md`,
//! "M6 — full static feature set"). They work like the Fixed / Roller editor: pick faces
//! (or edges in a 2D study), fill in the values, then OK adds the fixture
//! (`AddFixture`) or updates the one being edited (`UpdateFixture`). Each OK is one undo
//! step.
//!
//! Values are typed in the project's display units and stored in mm, N, MPa.
//! - **Hinge**: round faces only (holes and pins). A non-round face gives a plain note.
//! - **Prescribed displacement**: tick a direction to set it; an unticked direction is
//!   free. 2D studies use right / up on screen (axisymmetric: radial / axial).
//! - **Elastic support**: a normal stiffness, typed per area or as a total for all the
//!   faces. A total is stored per area, using the total area of the faces.

use std::collections::BTreeSet;

use egui::{RichText, TextEdit, Ui};
use simplesim_core::{
    Command, CsId, DisplayUnits, EdgeGroupId, EdgeId, Face, FaceGroupId, FaceId, FaceKind, Fixture,
    FixtureId, FixtureKind, PartEdgeId, PartId, Project, Quantity, SectionId, Study, Target,
};

use super::edges::{edge_target_choice, edge_target_of};
use super::frame_picks::{FramePicks, NOT_WITH_FACES, OnBeams, without_part};
use super::plane_axes;
use super::{Click, HelpArea, Verdict, fixture_names, header, input_text, next_name, value_of};
use super::{face_group, part_edges};
use crate::settings::UiMode;

/// Which fixture the editor makes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FixtureChoice {
    /// Turns about the axis of a round face.
    Hinge,
    /// A set movement in one or more directions.
    Displacement,
    /// A spring support.
    Elastic,
}

impl FixtureChoice {
    /// The fixture choice of a fixture kind, or `None` for Fixed and Roller.
    pub fn from_kind(kind: &FixtureKind) -> Option<Self> {
        match kind {
            FixtureKind::Hinge => Some(Self::Hinge),
            FixtureKind::Displacement { .. } => Some(Self::Displacement),
            FixtureKind::Elastic { .. } => Some(Self::Elastic),
            // The cylindrical fixture's editor comes with issue #304.
            FixtureKind::Fixed | FixtureKind::Roller | FixtureKind::Cylindrical { .. } => None,
        }
    }

    /// The heading of the editor.
    pub fn title(self) -> &'static str {
        match self {
            Self::Hinge => "Hinge",
            Self::Displacement => "Prescribed displacement",
            Self::Elastic => "Elastic support",
        }
    }

    /// The word used for default names, for example "Hinge" for "Hinge 1".
    pub fn base_name(self) -> &'static str {
        match self {
            Self::Hinge => "Hinge",
            Self::Displacement => "Movement",
            Self::Elastic => "Spring",
        }
    }
}

/// How the stiffness of an elastic support is typed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpringBasis {
    /// Stiffness per unit area (force per length, per area).
    PerArea,
    /// One stiffness for all the picked faces together (force per length).
    Total,
}

/// The note shown when a picked face is not round.
pub const HINGE_NEEDS_ROUND: &str =
    "A hinge needs round faces (a hole or a pin). Pick the round face instead.";

/// A number as the user would type it again, without the noise of unit conversion
/// (12 significant digits).
pub fn tidy(value: f64) -> String {
    let rounded = format!("{value:.11e}").parse::<f64>().unwrap_or(value);
    input_text(rounded)
}

/// Internal stiffness per area (N/mm³) for 1 displayed unit of force per length³.
pub fn per_area_factor(units: DisplayUnits) -> f64 {
    units.from_display(Quantity::Force, 1.0) / units.from_display(Quantity::Length, 1.0).powi(3)
}

/// Internal stiffness (N/mm) for 1 displayed unit of force per length.
pub fn total_factor(units: DisplayUnits) -> f64 {
    units.from_display(Quantity::Force, 1.0) / units.from_display(Quantity::Length, 1.0)
}

/// The unit of a stiffness per area, for example "N/mm³".
pub fn per_area_label(units: DisplayUnits) -> String {
    format!(
        "{}/{}³",
        units.unit_label(Quantity::Force),
        units.unit_label(Quantity::Length)
    )
}

/// The unit of a total stiffness, for example "N/mm".
pub fn total_label(units: DisplayUnits) -> String {
    format!(
        "{}/{}",
        units.unit_label(Quantity::Force),
        units.unit_label(Quantity::Length)
    )
}

/// The faces a face target covers on `part` (picked faces, or the faces of the group).
pub fn target_faces<'a>(
    project: &'a Project,
    part: PartId,
    faces: &BTreeSet<FaceId>,
    group: Option<FaceGroupId>,
) -> Vec<&'a Face> {
    let Some(p) = project.part(part) else {
        return Vec::new();
    };
    let ids: Vec<FaceId> = match group {
        Some(g) => project
            .face_group(g)
            .map(|g| g.faces.clone())
            .unwrap_or_default(),
        None => faces.iter().copied().collect(),
    };
    p.faces.iter().filter(|f| ids.contains(&f.id)).collect()
}

/// True for a round face: a cylinder with a known axis.
pub fn is_round(face: &Face) -> bool {
    face.kind == FaceKind::Cylinder && face.axis.is_some()
}

/// The plain-English reason a set of faces is not all round, or `None` when they are.
pub fn round_problem(faces: &[&Face]) -> Option<String> {
    let bad: Vec<String> = faces
        .iter()
        .filter(|f| !is_round(f))
        .map(|f| format!("Face {}", f.id.0))
        .collect();
    if bad.is_empty() {
        None
    } else {
        Some(format!(
            "{HINGE_NEEDS_ROUND} ({} is not round.)",
            bad.join(", ")
        ))
    }
}

/// The ticks and values of a prescribed displacement, as typed (display units).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DisplacementFields {
    /// The coordinate system the directions follow (`None` = the global axes).
    pub system: Option<CsId>,
    /// Whether each direction is set (X or right / radial, Y or up / axial, Z).
    pub on: [bool; 3],
    /// The typed displacement of each direction, in display length units.
    pub text: [String; 3],
}

impl DisplacementFields {
    /// The fixture kind for the ticked directions. `directions` is 3 for a 3D study and 2
    /// for a 2D study (the Z direction is then ignored).
    pub fn kind(&self, units: DisplayUnits, directions: usize) -> Result<FixtureKind, String> {
        let mut values = [None; 3];
        for i in 0..directions.min(3) {
            if !self.on[i] {
                continue;
            }
            let shown = value_of(&self.text[i]).ok_or_else(|| {
                format!(
                    "Type the displacement for {} (a number in {}).",
                    ["the first direction", "the second direction", "Z"][i],
                    units.unit_label(Quantity::Length)
                )
            })?;
            values[i] = Some(units.from_display(Quantity::Length, shown));
        }
        if values.iter().all(Option::is_none) {
            return Err("Tick at least one direction to set a movement.".into());
        }
        Ok(FixtureKind::Displacement {
            x: values[0],
            y: values[1],
            z: values[2],
            system: self.system,
        })
    }

    /// The fields for a stored displacement.
    pub fn from_values(
        units: DisplayUnits,
        x: Option<f64>,
        y: Option<f64>,
        z: Option<f64>,
        system: Option<CsId>,
    ) -> Self {
        let mut f = Self {
            system,
            ..Self::default()
        };
        for (i, v) in [x, y, z].into_iter().enumerate() {
            if let Some(v) = v {
                f.on[i] = true;
                f.text[i] = tidy(units.to_display(Quantity::Length, v));
            }
        }
        f
    }
}

/// The typed stiffness of an elastic support.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpringFields {
    /// Per area or total.
    pub basis: SpringBasis,
    /// The typed stiffness (display units).
    pub text: String,
}

impl Default for SpringFields {
    fn default() -> Self {
        Self {
            basis: SpringBasis::PerArea,
            text: String::new(),
        }
    }
}

impl SpringFields {
    /// The fixture kind. A total stiffness is divided by `area` (mm², the total area of the
    /// faces) so that the fixture always stores a stiffness per area.
    pub fn kind(&self, units: DisplayUnits, area: f64) -> Result<FixtureKind, String> {
        let shown = value_of(&self.text).filter(|v| *v > 0.0).ok_or_else(|| {
            let label = match self.basis {
                SpringBasis::PerArea => per_area_label(units),
                SpringBasis::Total => total_label(units),
            };
            format!("Type a stiffness above zero ({label}).")
        })?;
        let per_area = match self.basis {
            SpringBasis::PerArea => shown * per_area_factor(units),
            SpringBasis::Total => {
                if !(area.is_finite() && area > 0.0) {
                    return Err("The picked faces have no area to share the stiffness over.".into());
                }
                shown * total_factor(units) / area
            }
        };
        Ok(FixtureKind::Elastic {
            stiffness_per_area: per_area,
        })
    }

    /// The fields for a stored stiffness (always shown per area).
    pub fn from_value(units: DisplayUnits, stiffness_per_area: f64) -> Self {
        Self {
            basis: SpringBasis::PerArea,
            text: tidy(stiffness_per_area / per_area_factor(units)),
        }
    }
}

/// The state of the Hinge, Prescribed displacement and Elastic support editors on faces.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FixtureKindEditor {
    /// The fixture being edited, or `None` for a new one.
    pub edit: Option<FixtureId>,
    /// The part whose faces are picked.
    pub part: Option<PartId>,
    /// Which fixture this is.
    pub choice: FixtureChoice,
    /// The name, for example "Hinge 1".
    pub name: String,
    /// The picked faces.
    pub faces: BTreeSet<FaceId>,
    /// A face group to use instead of the picked faces, if chosen.
    pub group: Option<FaceGroupId>,
    /// The displacement entries.
    pub displacement: DisplacementFields,
    /// The stiffness entries.
    pub spring: SpringFields,
    /// The picked CAD edges of the part (a prescribed displacement along a line; a hinge
    /// and an elastic support need faces).
    pub edges: BTreeSet<PartEdgeId>,
    /// "Reading the part's edges…" or why they cannot be picked, set each frame.
    pub edges_note: Option<String>,
    /// The picked beams or points (a prescribed displacement).
    pub frame: FramePicks,
}

impl FixtureKindEditor {
    /// A new editor of the given kind on the study's part, with the next free default name.
    pub fn new(project: &Project, study: &Study, choice: FixtureChoice) -> Self {
        let taken = fixture_names(project);
        Self {
            edit: None,
            part: study.part,
            choice,
            name: next_name(choice.base_name(), taken.iter().map(String::as_str)),
            faces: BTreeSet::new(),
            group: None,
            displacement: DisplacementFields::default(),
            spring: SpringFields::default(),
            edges: BTreeSet::new(),
            edges_note: None,
            frame: FramePicks::default(),
        }
    }

    /// The editor for an existing Hinge, Displacement or Elastic fixture on faces or a face
    /// group, or a Displacement on edges of the part. `None` for other fixtures.
    pub fn edit(project: &Project, fixture: &Fixture) -> Option<Self> {
        let choice = FixtureChoice::from_kind(&fixture.kind)?;
        let (part, faces, group) = match &fixture.target {
            Target::Faces { part, faces } => (*part, faces.iter().copied().collect(), None),
            Target::FaceGroup { group } => {
                let g = project.face_group(*group)?;
                (g.part, BTreeSet::new(), Some(*group))
            }
            Target::PartEdges { part, .. } if choice == FixtureChoice::Displacement => {
                (*part, BTreeSet::new(), None)
            }
            Target::Beams { .. } | Target::BeamPoints { .. }
                if choice == FixtureChoice::Displacement =>
            {
                (PartId(0), BTreeSet::new(), None)
            }
            _ => return None,
        };
        let units = project.display_units;
        let mut editor = Self {
            edit: Some(fixture.id),
            part: project.part(part).map(|_| part),
            choice,
            name: fixture.name.clone(),
            faces,
            group,
            displacement: DisplacementFields::default(),
            spring: SpringFields::default(),
            edges: part_edges::edges_of(&fixture.target),
            edges_note: None,
            frame: FramePicks::of(&fixture.target),
        };
        match &fixture.kind {
            FixtureKind::Displacement { x, y, z, system } => {
                editor.displacement = DisplacementFields::from_values(units, *x, *y, *z, *system);
            }
            FixtureKind::Elastic { stiffness_per_area } => {
                editor.spring = SpringFields::from_value(units, *stiffness_per_area);
            }
            _ => {}
        }
        Some(editor)
    }

    /// The total area (mm²) of the picked faces.
    pub fn area(&self, project: &Project) -> f64 {
        self.part.map_or(0.0, |p| {
            target_faces(project, p, &self.faces, self.group)
                .iter()
                .map(|f| f.area)
                .sum()
        })
    }

    /// True when this editor may pick CAD edges (a prescribed displacement only).
    pub fn picks_edges(&self) -> bool {
        self.choice == FixtureChoice::Displacement
    }

    /// The command OK applies, or the plain-English reason it cannot be used yet.
    pub fn command(&self, project: &Project, study: &Study) -> Verdict {
        let on_beams = self.frame.target().filter(|_| self.picks_edges());
        let part = self.part;
        let target = if let Some(target) = on_beams {
            if !self.faces.is_empty() || self.group.is_some() || !self.edges.is_empty() {
                return Err(NOT_WITH_FACES.into());
            }
            target
        } else {
            let takes = if self.picks_edges() {
                OnBeams::BeamsOrPoints
            } else {
                OnBeams::Nothing
            };
            let part = part.ok_or_else(|| without_part(project, study, takes))?;
            if self.picks_edges() {
                part_edges::target_of(project, part, &self.faces, self.group, &self.edges)?
            } else {
                face_group::target_of(project, part, &self.faces, self.group)?
            }
        };
        let name = self.name.trim();
        if name.is_empty() {
            return Err("Give the fixture a name.".into());
        }
        let units = project.display_units;
        let kind = match self.choice {
            FixtureChoice::Hinge => {
                let faces = part.map_or_else(Vec::new, |p| {
                    target_faces(project, p, &self.faces, self.group)
                });
                if let Some(problem) = round_problem(&faces) {
                    return Err(problem);
                }
                FixtureKind::Hinge
            }
            FixtureChoice::Displacement => self.displacement.kind(units, 3)?,
            FixtureChoice::Elastic => self.spring.kind(units, self.area(project))?,
        };
        Ok(Some(fixture_command(
            self.edit,
            study,
            name.to_owned(),
            target,
            kind,
        )))
    }
}

/// `UpdateFixture` for an existing fixture, `AddFixture` for a new one.
pub fn fixture_command(
    edit: Option<FixtureId>,
    study: &Study,
    name: String,
    target: Target,
    kind: FixtureKind,
) -> Command {
    match edit {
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
    }
}

/// Draws the editor on faces: the OK / Cancel row, the name, the values, the faces.
pub fn draw(
    editor: &mut FixtureKindEditor,
    project: &Project,
    ui: &mut Ui,
    mode: UiMode,
    verdict: &Verdict,
) -> Click {
    let click = header(ui, editor.choice.title(), verdict, HelpArea::Supports);
    let units = project.display_units;
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.label("Name");
        ui.add(TextEdit::singleline(&mut editor.name).desired_width(160.0));
    });
    ui.add_space(4.0);
    match editor.choice {
        FixtureChoice::Hinge => {
            ui.label("Type: Hinge (the faces turn about their own axis)");
            if let Some(part) = editor.part {
                let faces = target_faces(project, part, &editor.faces, editor.group);
                if let Some(problem) = round_problem(&faces) {
                    ui.label(RichText::new(problem).color(ui.visuals().warn_fg_color));
                }
            }
        }
        FixtureChoice::Displacement => {
            let labels = [
                "Displacement in X (UX)".to_owned(),
                "Displacement in Y (UY)".to_owned(),
                "Displacement in Z (UZ)".to_owned(),
            ];
            super::coord_system::system_choice(
                ui,
                "movement_system",
                mode,
                project,
                &mut editor.displacement.system,
                "The three directions",
            );
            draw_displacement(ui, &mut editor.displacement, &labels, units);
        }
        FixtureChoice::Elastic => {
            let area = editor.area(project);
            draw_spring(ui, &mut editor.spring, units, Some(area), true);
        }
    }
    if editor.part.is_some() || project.frames.is_empty() {
        face_group::target_choice(
            project,
            editor.part,
            &mut editor.faces,
            &mut editor.group,
            ui,
        );
    }
    if editor.picks_edges() {
        part_edges::draw_picked(ui, &mut editor.edges, editor.edges_note.as_deref());
        super::frame_picks::hint(project, ui);
        editor.frame.draw(project, ui);
    }
    click
}

/// The tick boxes and value fields of a prescribed displacement.
pub fn draw_displacement(
    ui: &mut Ui,
    fields: &mut DisplacementFields,
    labels: &[String],
    units: DisplayUnits,
) {
    ui.label("Tick a direction to set it. An unticked direction stays free.");
    for (i, label) in labels.iter().enumerate().take(3) {
        ui.horizontal(|ui| {
            ui.checkbox(&mut fields.on[i], label.as_str());
            ui.add_enabled(
                fields.on[i],
                TextEdit::singleline(&mut fields.text[i]).desired_width(80.0),
            );
            ui.label(units.unit_label(Quantity::Length));
        });
    }
}

/// The stiffness entry of an elastic support. `area` is the total area of the target in mm²
/// when it is known; `allow_total` says whether a total stiffness can be typed.
pub fn draw_spring(
    ui: &mut Ui,
    fields: &mut SpringFields,
    units: DisplayUnits,
    area: Option<f64>,
    allow_total: bool,
) {
    ui.label("Type: Elastic support (a spring pushing back along the face normal)");
    if allow_total {
        ui.radio_value(
            &mut fields.basis,
            SpringBasis::PerArea,
            "Stiffness per area",
        );
        ui.radio_value(
            &mut fields.basis,
            SpringBasis::Total,
            "Total stiffness for all the faces",
        );
    } else {
        fields.basis = SpringBasis::PerArea;
    }
    let label = match fields.basis {
        SpringBasis::PerArea => per_area_label(units),
        SpringBasis::Total => total_label(units),
    };
    ui.horizontal(|ui| {
        ui.label(format!("Stiffness ({label})"));
        ui.add(TextEdit::singleline(&mut fields.text).desired_width(100.0));
    });
    if fields.basis == SpringBasis::Total
        && let Some(area) = area
    {
        let shown = area / units.from_display(Quantity::Length, 1.0).powi(2);
        ui.label(
            RichText::new(format!(
                "Shared over {} {}² of faces, then stored per area.",
                crate::summary::fmt_number(shown),
                units.unit_label(Quantity::Length)
            ))
            .weak(),
        );
    }
}

// ---------------------------------------------------------------------------------------
// 2D studies: the same two fixtures on the edges of the 2D shape.

/// The state of the Prescribed displacement and Elastic support editors on edges.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EdgeFixtureKindEditor {
    /// The fixture being edited, or `None` for a new one.
    pub edit: Option<FixtureId>,
    /// The section whose edges are picked.
    pub section: Option<SectionId>,
    /// Displacement or elastic (a hinge is 3D only).
    pub choice: FixtureChoice,
    /// The name.
    pub name: String,
    /// The picked edges.
    pub edges: BTreeSet<EdgeId>,
    /// An edge group to use instead of the picked edges, if chosen.
    pub group: Option<EdgeGroupId>,
    /// The displacement entries (right / up, or radial / axial).
    pub displacement: DisplacementFields,
    /// The stiffness entries (per area only).
    pub spring: SpringFields,
    /// The stored movement had a value out of the plane of the shape, which holds nothing
    /// (saved by an earlier version or typed outside the window). OK drops it.
    pub out_of_plane: bool,
}

impl EdgeFixtureKindEditor {
    /// A new editor on the study's section.
    pub fn new(project: &Project, study: &Study, choice: FixtureChoice) -> Self {
        let taken = fixture_names(project);
        Self {
            edit: None,
            section: study.section,
            choice,
            name: next_name(choice.base_name(), taken.iter().map(String::as_str)),
            edges: BTreeSet::new(),
            group: None,
            displacement: DisplacementFields::default(),
            spring: SpringFields::default(),
            out_of_plane: false,
        }
    }

    /// The editor for an existing Displacement or Elastic fixture on edges. `None` for
    /// other fixtures.
    pub fn edit(project: &Project, fixture: &Fixture) -> Option<Self> {
        let choice =
            FixtureChoice::from_kind(&fixture.kind).filter(|c| *c != FixtureChoice::Hinge)?;
        let (section, edges, group) = match &fixture.target {
            Target::Edges { section, edges } => (*section, edges.iter().copied().collect(), None),
            Target::EdgeGroup { group } => (
                project.edge_group(*group)?.section,
                BTreeSet::new(),
                Some(*group),
            ),
            _ => return None,
        };
        let units = project.display_units;
        let mut editor = Self {
            edit: Some(fixture.id),
            section: Some(section),
            choice,
            name: fixture.name.clone(),
            edges,
            group,
            displacement: DisplacementFields::default(),
            spring: SpringFields::default(),
            out_of_plane: false,
        };
        match &fixture.kind {
            FixtureKind::Displacement { x, y, z, system } => {
                // Box k shows the stored value of the direction it stands for. A system
                // that is tilted (made outside the window) opens too; OK says why not.
                let boxes = project
                    .section(section)
                    .and_then(|s| plane_axes::boxes(project, s, *system).ok())
                    .unwrap_or([(0, 1.0), (1, 1.0)]);
                let stored = [*x, *y, *z];
                let shown = boxes.map(|(k, sign)| stored[k].map(|v| sign * v + 0.0));
                editor.displacement =
                    DisplacementFields::from_values(units, shown[0], shown[1], None, *system);
                editor.out_of_plane =
                    (0..3).any(|k| stored[k].is_some() && !boxes.iter().any(|b| b.0 == k));
            }
            FixtureKind::Elastic { stiffness_per_area } => {
                editor.spring = SpringFields::from_value(units, *stiffness_per_area);
            }
            _ => {}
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
            return Err("Give the fixture a name.".into());
        }
        let units = project.display_units;
        let kind = match self.choice {
            FixtureChoice::Displacement => {
                let FixtureKind::Displacement { x, y, .. } = self.displacement.kind(units, 2)?
                else {
                    return Err("Tick at least one direction to set a movement.".into());
                };
                let shape = project
                    .section(section)
                    .ok_or_else(|| "Pick the 2D shape for this study first.".to_owned())?;
                let boxes = plane_axes::boxes(project, shape, self.displacement.system)?;
                let mut stored = [None; 3];
                for ((k, sign), value) in boxes.into_iter().zip([x, y]) {
                    stored[k] = value.map(|v| sign * v + 0.0);
                }
                FixtureKind::Displacement {
                    x: stored[0],
                    y: stored[1],
                    z: stored[2],
                    system: self.displacement.system,
                }
            }
            FixtureChoice::Elastic => {
                let mut spring = self.spring.clone();
                spring.basis = SpringBasis::PerArea;
                spring.kind(units, 0.0)?
            }
            FixtureChoice::Hinge => return Err("A hinge works in 3D studies only.".into()),
        };
        Ok(Some(fixture_command(
            self.edit,
            study,
            name.to_owned(),
            target,
            kind,
        )))
    }
}

/// Draws the editor on edges.
pub fn draw_edges(
    editor: &mut EdgeFixtureKindEditor,
    project: &Project,
    study: Option<&Study>,
    ui: &mut Ui,
    mode: UiMode,
    verdict: &Verdict,
) -> Click {
    let click = header(ui, editor.choice.title(), verdict, HelpArea::Supports);
    let units = project.display_units;
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.label("Name");
        ui.add(TextEdit::singleline(&mut editor.name).desired_width(160.0));
    });
    ui.add_space(4.0);
    match editor.choice {
        FixtureChoice::Displacement => {
            super::coord_system::system_choice(
                ui,
                "edge_displacement_system",
                mode,
                project,
                &mut editor.displacement.system,
                "The two movements",
            );
            let labels = match (study, editor.section.and_then(|id| project.section(id))) {
                (Some(study), Some(section)) => {
                    let system = editor.displacement.system;
                    let [a, b] = plane_axes::labels(project, &study.dimension, section, system);
                    if system.is_some() {
                        // The title says "displacement"; the shorter label keeps the
                        // number box wide enough.
                        vec![a, b]
                    } else {
                        vec![format!("Displacement {a}"), format!("Displacement {b}")]
                    }
                }
                _ => vec![
                    "Displacement right".to_owned(),
                    "Displacement up".to_owned(),
                ],
            };
            draw_displacement(ui, &mut editor.displacement, &labels, units);
            if editor.displacement.system.is_some() {
                ui.label(egui::RichText::new(plane_axes::ANGLE_NOTE).weak());
            }
            if editor.out_of_plane {
                ui.label(
                    egui::RichText::new(
                        "Check this support: it has a movement saved out of the plane of the \
                         shape, which holds nothing. Tick the directions it must hold and \
                         click OK.",
                    )
                    .color(ui.visuals().warn_fg_color),
                );
            }
        }
        FixtureChoice::Elastic => draw_spring(ui, &mut editor.spring, units, None, false),
        FixtureChoice::Hinge => {
            ui.label("A hinge works in 3D studies only.");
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

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::document::Document;
    use simplesim_core::Vec3;

    fn face(id: u32, kind: FaceKind, area: f64) -> Face {
        let round = kind == FaceKind::Cylinder;
        Face {
            id: FaceId(id),
            kind,
            area,
            centroid: Vec3::new(0.0, 0.0, 0.0),
            normal: (!round).then(|| Vec3::new(0.0, 0.0, 1.0)),
            axis: round.then(|| simplesim_core::Axis {
                origin: Vec3::new(0.0, 0.0, 0.0),
                direction: Vec3::new(0.0, 0.0, 1.0),
            }),
            radius: round.then_some(5.0),
            fingerprint: format!("face {id}"),
        }
    }

    /// Faces: 1 plane (100 mm²), 2 plane (300 mm²), 3 cylinder (50 mm²).
    fn doc_with_part() -> Document {
        let mut doc = Document::new();
        crate::import::add_part(
            &mut doc,
            "bracket.step",
            b"x".to_vec(),
            vec![
                face(1, FaceKind::Plane, 100.0),
                face(2, FaceKind::Plane, 300.0),
                face(3, FaceKind::Cylinder, 50.0),
            ],
        )
        .unwrap();
        doc
    }

    fn editor(doc: &Document, choice: FixtureChoice) -> FixtureKindEditor {
        FixtureKindEditor::new(doc.project(), doc.active_study().unwrap(), choice)
    }

    fn apply(doc: &mut Document, e: &FixtureKindEditor) {
        let study = doc.active_study().unwrap().clone();
        let command = e.command(doc.project(), &study).unwrap().unwrap();
        doc.apply(command).unwrap();
    }

    #[test]
    fn a_hinge_on_a_round_face_is_one_undoable_command() {
        let mut doc = doc_with_part();
        let before = doc.project().clone();
        let mut e = editor(&doc, FixtureChoice::Hinge);
        assert_eq!(e.name, "Hinge 1");
        e.faces.insert(FaceId(3));
        apply(&mut doc, &e);
        let fixtures = &doc.project().fixture_cells[0].fixtures;
        assert_eq!(fixtures.len(), 1);
        assert_eq!(fixtures[0].kind, FixtureKind::Hinge);
        doc.undo().unwrap();
        assert_eq!(doc.project(), &before);
    }

    #[test]
    fn a_hinge_on_a_flat_face_is_refused_with_a_plain_note() {
        let doc = doc_with_part();
        let study = doc.active_study().unwrap();
        let mut e = editor(&doc, FixtureChoice::Hinge);
        e.faces.insert(FaceId(1));
        let reason = e.command(doc.project(), study).unwrap_err();
        assert!(reason.contains("round"), "{reason}");
        assert!(reason.contains("Face 1"), "{reason}");
        // One round and one flat face is refused too.
        e.faces.insert(FaceId(3));
        assert!(e.command(doc.project(), study).is_err());
    }

    #[test]
    fn displacement_ticks_decide_which_directions_are_set() {
        let mut doc = doc_with_part();
        let mut e = editor(&doc, FixtureChoice::Displacement);
        e.faces.insert(FaceId(1));
        let study = doc.active_study().unwrap().clone();
        // Nothing ticked.
        assert_eq!(
            e.command(doc.project(), &study),
            Err("Tick at least one direction to set a movement.".to_owned())
        );
        // A tick with no number.
        e.displacement.on[2] = true;
        assert!(e.command(doc.project(), &study).is_err());
        e.displacement.text[2] = "-0.5".into();
        e.displacement.on[0] = true;
        e.displacement.text[0] = "0".into();
        apply(&mut doc, &e);
        assert_eq!(
            doc.project().fixture_cells[0].fixtures[0].kind,
            FixtureKind::Displacement {
                x: Some(0.0),
                y: None,
                z: Some(-0.5),
                system: None
            }
        );
    }

    #[test]
    fn displacement_in_ips_is_stored_in_mm() {
        let mut doc = doc_with_part();
        doc.apply(Command::SetDisplayUnits {
            units: DisplayUnits::Ips,
        })
        .unwrap();
        let mut e = editor(&doc, FixtureChoice::Displacement);
        e.faces.insert(FaceId(1));
        e.displacement.on[1] = true;
        e.displacement.text[1] = "0.1".into();
        apply(&mut doc, &e);
        let FixtureKind::Displacement { y: Some(y), .. } =
            doc.project().fixture_cells[0].fixtures[0].kind
        else {
            panic!("not a displacement");
        };
        assert!((y - 2.54).abs() < 1e-12, "{y}");
        // Reopening shows the typed value again.
        let fixture = doc.project().fixture_cells[0].fixtures[0].clone();
        let again = FixtureKindEditor::edit(doc.project(), &fixture).unwrap();
        assert!(again.displacement.on[1] && !again.displacement.on[0]);
        assert_eq!(value_of(&again.displacement.text[1]), Some(0.1));
    }

    #[test]
    fn a_total_spring_is_stored_per_area_over_all_faces() {
        let mut doc = doc_with_part();
        let mut e = editor(&doc, FixtureChoice::Elastic);
        e.faces.insert(FaceId(1));
        e.faces.insert(FaceId(2));
        e.spring.basis = SpringBasis::Total;
        e.spring.text = "800".into();
        apply(&mut doc, &e);
        // 800 N/mm over 400 mm² = 2 N/mm³.
        assert_eq!(
            doc.project().fixture_cells[0].fixtures[0].kind,
            FixtureKind::Elastic {
                stiffness_per_area: 2.0
            }
        );
    }

    #[test]
    fn a_per_area_spring_in_si_is_converted_and_round_trips() {
        let mut doc = doc_with_part();
        doc.apply(Command::SetDisplayUnits {
            units: DisplayUnits::Si,
        })
        .unwrap();
        let mut e = editor(&doc, FixtureChoice::Elastic);
        e.faces.insert(FaceId(1));
        e.spring.text = "5e9".into();
        apply(&mut doc, &e);
        let FixtureKind::Elastic { stiffness_per_area } =
            doc.project().fixture_cells[0].fixtures[0].kind
        else {
            panic!("not elastic");
        };
        // 5e9 N/m³ = 5e9 / 1e9 N/mm³ = 5 N/mm³.
        assert!(
            (stiffness_per_area - 5.0).abs() < 1e-9,
            "{stiffness_per_area}"
        );
        let fixture = doc.project().fixture_cells[0].fixtures[0].clone();
        let again = FixtureKindEditor::edit(doc.project(), &fixture).unwrap();
        assert_eq!(again.spring.basis, SpringBasis::PerArea);
        assert!((value_of(&again.spring.text).unwrap() - 5e9).abs() < 1.0);
        // A zero or blank stiffness is refused.
        let mut bad = again.clone();
        bad.spring.text = "0".into();
        let study = doc.active_study().unwrap();
        assert!(bad.command(doc.project(), study).is_err());
    }

    #[test]
    fn editing_updates_the_same_fixture_and_cancel_changes_nothing() {
        let mut doc = doc_with_part();
        let mut e = editor(&doc, FixtureChoice::Elastic);
        e.faces.insert(FaceId(1));
        e.spring.text = "1".into();
        apply(&mut doc, &e);
        let before = doc.project().clone();
        // Cancel = drop the editor: nothing is applied.
        let fixture = before.fixture_cells[0].fixtures[0].clone();
        let mut edit = FixtureKindEditor::edit(doc.project(), &fixture).unwrap();
        assert_eq!(edit.edit, Some(fixture.id));
        assert_eq!(doc.project(), &before);
        edit.spring.text = "3".into();
        apply(&mut doc, &edit);
        assert_eq!(doc.project().fixture_cells[0].fixtures.len(), 1);
        doc.undo().unwrap();
        assert_eq!(doc.project(), &before);
    }

    #[test]
    fn stiffness_units_follow_the_display_system() {
        assert_eq!(per_area_label(DisplayUnits::MmNMpa), "N/mm³");
        assert_eq!(total_label(DisplayUnits::Ips), "lbf/in");
        assert!((per_area_factor(DisplayUnits::Si) - 1e-9).abs() < 1e-21);
        assert!((total_factor(DisplayUnits::Si) - 1e-3).abs() < 1e-15);
    }

    /// A project with a coordinate system turned 90 degrees about Z.
    fn doc_with_system() -> (Document, simplesim_core::CsId) {
        let mut doc = doc_with_part();
        doc.apply(Command::AddCoordinateSystem {
            name: "Turned".into(),
            definition: simplesim_core::coords::CsDefinition::Typed {
                origin: simplesim_core::Vec3::new(0.0, 0.0, 0.0),
                angles_deg: [0.0, 0.0, 90.0],
            },
        })
        .unwrap();
        let id = doc.project().coordinate_systems[0].id;
        (doc, id)
    }

    #[test]
    fn a_movement_along_a_coordinate_system_is_saved_edited_and_kept() {
        let (mut doc, id) = doc_with_system();
        let mut e = editor(&doc, FixtureChoice::Displacement);
        e.faces.insert(FaceId(1));
        e.displacement.on[0] = true;
        e.displacement.text[0] = "0.25".into();
        e.displacement.system = Some(id);
        apply(&mut doc, &e);
        let fixture = doc.project().fixture_cells[0].fixtures[0].clone();
        assert_eq!(
            fixture.kind,
            FixtureKind::Displacement {
                x: Some(0.25),
                y: None,
                z: None,
                system: Some(id)
            }
        );
        // The editor opens on it (no refusal any more) and keeps the system.
        let mut again = FixtureKindEditor::edit(doc.project(), &fixture).unwrap();
        assert_eq!(again.displacement.system, Some(id));
        again.displacement.text[0] = "0.5".into();
        apply(&mut doc, &again);
        let FixtureKind::Displacement { x, system, .. } =
            doc.project().fixture_cells[0].fixtures[0].kind
        else {
            panic!("a displacement");
        };
        assert_eq!((x, system), (Some(0.5), Some(id)));
        // Back to the global axes.
        again.displacement.system = None;
        apply(&mut doc, &again);
        let FixtureKind::Displacement { system, .. } =
            doc.project().fixture_cells[0].fixtures[0].kind
        else {
            panic!("a displacement");
        };
        assert_eq!(system, None);
    }

    #[test]
    fn the_2d_edge_editor_opens_a_movement_along_a_system_and_keeps_the_system() {
        let (doc, id) = doc_with_system();
        let fixture = Fixture {
            id: FixtureId(9_999),
            name: "Along".into(),
            target: Target::Edges {
                section: SectionId(1),
                edges: Vec::new(),
            },
            kind: FixtureKind::Displacement {
                x: Some(1.0),
                y: None,
                z: None,
                system: Some(id),
            },
            suppressed: false,
        };
        let editor = EdgeFixtureKindEditor::edit(doc.project(), &fixture).unwrap();
        assert_eq!(editor.displacement.system, Some(id));
    }
}

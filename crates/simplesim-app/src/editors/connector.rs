//! The editors of the four connectors (0.9.4): rigid link, spring, pin and bolt. Faces are
//! picked on two or more parts, a bolt on the round edges of its holes. A bolt can be
//! copied to all equal holes, and a bonded joint that a pin or bolt goes through can be
//! made Sliding in the same undo step (`docs/UI.md`, 0.9.4, section 3).

use egui::{ComboBox, RichText, Ui};
use simplesim_core::assembly::{
    Bolt, BoltEnd, BoltSize, BoltStrength, ConnectorKind, JointKind, Pin, RigidLink, Spring,
    Tightening, bonded_joints_of,
};
use simplesim_core::bolt_holes::{circle_of, equal_bolts, round_edge, suggested_size};
use simplesim_core::fasteners::{self, MetricSize, StrengthClass};
use simplesim_core::materials::starter_materials;
use simplesim_core::{
    Command, CommandError, ConnectorId, FaceId, Material, PartEdgeId, PartId, Project, Quantity,
    Study, StudyId, Target, Vec3,
};

use super::fixture_kinds::total_factor;
use super::picks::{self, Picks};
use super::{Click, HelpArea, Verdict, header, input_text, next_name, value_of};
use crate::layout::materials_tab::project_material;
use crate::settings::UiMode;

/// Which connector.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Which {
    /// A rigid link.
    Link,
    /// A spring.
    Spring,
    /// A pin.
    Pin,
    /// A bolt.
    Bolt,
}

impl Which {
    /// "Bolt" and so on.
    pub fn title(self) -> &'static str {
        match self {
            Self::Link => "Rigid link",
            Self::Spring => "Spring",
            Self::Pin => "Pin",
            Self::Bolt => "Bolt",
        }
    }

    fn of(kind: &ConnectorKind) -> Self {
        match kind {
            ConnectorKind::RigidLink(_) => Self::Link,
            ConnectorKind::Spring(_) => Self::Spring,
            ConnectorKind::Pin(_) => Self::Pin,
            ConnectorKind::Bolt(_) => Self::Bolt,
        }
    }
}

/// How a bolt is tightened, as chosen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tighten {
    /// Not tightened.
    None,
    /// A known force.
    Force,
    /// A torque.
    Torque,
}

/// The round edge of one hole.
pub type Edges = (PartId, Vec<PartEdgeId>);

/// The editor of one connector. Typed values are in display units.
pub struct ConnectorEditor {
    /// The connector being changed; `None` for a new one.
    pub id: Option<ConnectorId>,
    /// The study.
    pub study: StudyId,
    /// Which connector.
    pub which: Which,
    /// Its name.
    pub name: String,
    old: Option<(String, ConnectorKind)>,
    /// Faces: the two sides of a link or spring, the holes of a pin.
    pub picks: Picks,
    /// A spring to the ground.
    pub ground: bool,
    /// Spring: along, sideways, turning, starting force.
    pub stiffness: String,
    /// See `stiffness`.
    pub sideways: String,
    /// See `stiffness`.
    pub turning: String,
    /// See `stiffness`.
    pub start_force: String,
    /// Spring: a typed direction instead of the line between the ends.
    pub typed_direction: bool,
    /// The typed direction.
    pub direction: [String; 3],
    /// Pin diameter; empty: the smallest hole.
    pub diameter: String,
    /// Pin and custom bolt material.
    pub material: Material,
    materials: Vec<Material>,
    /// Pin fully stiff.
    pub stiff: bool,
    /// Pin: no turning round it.
    pub hold_turning: bool,
    /// Pin: no sliding along it.
    pub hold_sliding: bool,
    /// Round edge under the bolt's head.
    pub head: Option<Edges>,
    /// Round edge under the nut.
    pub nut: Option<Edges>,
    /// The other end is a threaded hole.
    pub threaded: bool,
    /// Its faces.
    pub thread: Picks,
    /// Metric size; 0: custom.
    pub size: u32,
    size_chosen: bool,
    /// Custom bolt: diameter, head diameter, stress area (empty: the defaults).
    pub custom: [String; 3],
    /// Strength class; `None`: the material.
    pub class: Option<StrengthClass>,
    /// How it is tightened.
    pub tighten: Tighten,
    /// Tightening force.
    pub force: String,
    /// Tightening torque.
    pub torque: String,
    /// Friction factor.
    pub friction: String,
    /// "Same bolt in all equal holes".
    pub all_equal: bool,
    /// "Change the joint between these parts from Bonded to Sliding".
    pub slide: bool,
}

fn refuse(why: impl Into<String>) -> CommandError {
    CommandError::Rejected(why.into())
}

impl ConnectorEditor {
    /// A new connector of `which` in `study`. `materials` are the personal library's.
    pub fn new(project: &Project, study: &Study, which: Which, materials: &[Material]) -> Self {
        let mut choices = project.materials.clone();
        for m in starter_materials().into_iter().chain(materials.to_vec()) {
            if !choices.iter().any(|x| x.name == m.name) {
                choices.push(m);
            }
        }
        let steel = (choices.iter())
            .find(|m| m.name.to_lowercase().contains("steel"))
            .or(choices.first())
            .cloned()
            .unwrap_or_else(|| starter_materials().remove(0));
        let noun = which.title();
        let taken = study.assembly.connectors.iter().map(|c| c.name.as_str());
        Self {
            id: None,
            study: study.id,
            which,
            name: next_name(noun, taken),
            old: None,
            picks: Vec::new(),
            ground: false,
            stiffness: String::new(),
            sideways: "0".into(),
            turning: "0".into(),
            start_force: "0".into(),
            typed_direction: false,
            direction: ["0".into(), "0".into(), "-1".into()],
            diameter: String::new(),
            material: steel,
            materials: choices,
            stiff: false,
            hold_turning: false,
            hold_sliding: false,
            head: None,
            nut: None,
            threaded: false,
            thread: Vec::new(),
            size: 8,
            size_chosen: false,
            custom: Default::default(),
            class: Some(StrengthClass::C8_8),
            tighten: Tighten::Force,
            force: "0".into(),
            torque: "0".into(),
            friction: input_text(fasteners::FRICTION_FACTOR),
            all_equal: false,
            slide: true,
        }
    }

    /// An editor on an existing connector.
    pub fn edit(project: &Project, id: ConnectorId, materials: &[Material]) -> Option<Self> {
        let (study, c) = project.connector(id)?;
        let mut e = Self::new(project, study, Which::of(&c.kind), materials);
        e.id = Some(id);
        e.name = c.name.clone();
        e.old = Some((c.name.clone(), c.kind.clone()));
        // The user may have left the joint Bonded on purpose.
        e.slide = false;
        let units = project.display_units;
        let show = |q: Quantity, v: f64| super::fixture_kinds::tidy(units.to_display(q, v));
        let edges = |t: &Target| match t {
            Target::PartEdges { part, edges } => Some((*part, edges.clone())),
            _ => None,
        };
        match &c.kind {
            ConnectorKind::RigidLink(l) => {
                e.picks = [&l.a, &l.b]
                    .into_iter()
                    .filter_map(|t| picks::of_target(project, t))
                    .collect();
            }
            ConnectorKind::Spring(s) => {
                e.picks = (std::iter::once(&s.a).chain(&s.b))
                    .filter_map(|t| picks::of_target(project, t))
                    .collect();
                e.ground = s.b.is_none();
                let k = |v: f64| super::fixture_kinds::tidy(v / total_factor(units));
                e.stiffness = k(s.stiffness);
                e.sideways = k(s.sideways_stiffness);
                e.turning = show(Quantity::Moment, s.turning_stiffness);
                e.start_force = show(Quantity::Force, s.start_force);
                e.typed_direction = s.direction.is_some();
                if let Some(d) = s.direction {
                    e.direction = d.to_array().map(input_text);
                }
            }
            ConnectorKind::Pin(p) => {
                e.picks = (p.holes.iter())
                    .filter_map(|t| picks::of_target(project, t))
                    .collect();
                e.diameter = p
                    .diameter
                    .map_or_else(String::new, |d| show(Quantity::Length, d));
                if let Some(m) = p.material.and_then(|m| project.material(m)) {
                    e.material = m.clone();
                }
                (e.stiff, e.hold_turning, e.hold_sliding) =
                    (p.stiff, p.hold_turning, p.hold_sliding);
            }
            ConnectorKind::Bolt(b) => {
                e.head = edges(&b.head);
                match &b.end {
                    BoltEnd::Nut { edge } => e.nut = edges(edge),
                    BoltEnd::Thread { hole } => {
                        e.threaded = true;
                        e.thread = picks::of_target(project, hole).into_iter().collect();
                    }
                }
                e.size_chosen = true;
                match b.size {
                    BoltSize::Metric { m } => e.size = m,
                    BoltSize::Custom {
                        diameter,
                        head_diameter,
                        stress_area,
                    } => {
                        e.size = 0;
                        e.custom = [
                            show(Quantity::Length, diameter),
                            head_diameter.map_or_else(String::new, |v| show(Quantity::Length, v)),
                            stress_area.map_or_else(String::new, |v| show(Quantity::Area, v)),
                        ];
                    }
                }
                match b.strength {
                    BoltStrength::Class { class } => e.class = Some(class),
                    BoltStrength::Material { material } => {
                        e.class = None;
                        if let Some(m) = project.material(material) {
                            e.material = m.clone();
                        }
                    }
                }
                match b.tightening {
                    Tightening::None => e.tighten = Tighten::None,
                    Tightening::Force { force } => {
                        e.tighten = Tighten::Force;
                        e.force = show(Quantity::Force, force);
                    }
                    Tightening::Torque {
                        torque,
                        friction_factor,
                    } => {
                        e.tighten = Tighten::Torque;
                        e.torque = show(Quantity::Moment, torque);
                        e.friction = input_text(friction_factor);
                    }
                }
            }
        }
        Some(e)
    }

    /// A click on a face of a part of the study. A bolt takes faces for a threaded hole
    /// only.
    pub fn face_clicked(&mut self, part: PartId, face: FaceId) -> Result<(), String> {
        match self.which {
            Which::Bolt if self.threaded => picks::click(&mut self.thread, part, face, 1),
            Which::Bolt => Err("Click the round edge of a hole.".into()),
            Which::Pin => picks::click(&mut self.picks, part, face, usize::MAX),
            Which::Spring if self.ground => picks::click(&mut self.picks, part, face, 1),
            Which::Spring | Which::Link => picks::click(&mut self.picks, part, face, 2),
        }
    }

    /// A click on a round edge (bolts): the first is under the head, the next under the
    /// nut. A picked one is taken away again.
    pub fn edge_clicked(
        &mut self,
        project: &Project,
        part: PartId,
        edge: PartEdgeId,
    ) -> Result<(), String> {
        let Some(edges) = project.part(part).and_then(|p| round_edge(p, edge)) else {
            return Err("That edge is not round.".into());
        };
        let pick = Some((part, edges));
        if self.head == pick {
            self.head = None;
        } else if self.nut == pick {
            self.nut = None;
        } else if self.head.is_none() {
            self.head = pick;
            if !self.size_chosen
                && let Some(size) = suggested_size(project, &self.head_target())
            {
                self.size = size.m;
            }
        } else if self.threaded {
            return Err("Click the round faces of the threaded hole.".into());
        } else if self.head.as_ref().is_some_and(|h| h.0 == part) {
            return Err("The nut must be on another part than the head.".into());
        } else {
            self.nut = pick;
        }
        Ok(())
    }

    fn head_target(&self) -> Target {
        let (part, edges) = self.head.clone().unwrap_or((PartId(0), Vec::new()));
        Target::PartEdges { part, edges }
    }

    /// The faces marked in the view.
    pub fn marked_faces(&self) -> Vec<(PartId, FaceId)> {
        let sides = if self.which == Which::Bolt {
            &self.thread
        } else {
            &self.picks
        };
        (sides.iter())
            .flat_map(|(p, faces)| faces.iter().map(|f| (*p, *f)))
            .collect()
    }

    /// The bolt as typed, with its material `id` when it has one.
    fn bolt(
        &self,
        project: &Project,
        id: Option<simplesim_core::MaterialId>,
    ) -> Result<Bolt, String> {
        let units = project.display_units;
        let read = |text: &str, q: Quantity, what: &str| {
            value_of(text)
                .map(|v| units.from_display(q, v))
                .ok_or_else(|| format!("Type a number for {what}."))
        };
        let optional = |text: &str, q: Quantity, what: &str| {
            if text.trim().is_empty() {
                Ok(None)
            } else {
                read(text, q, what).map(Some)
            }
        };
        if self.head.is_none() {
            return Err("Click the round edge under the head.".into());
        }
        let end = if self.threaded {
            let side = self
                .thread
                .first()
                .ok_or("Click the round faces of the threaded hole.")?;
            BoltEnd::Thread {
                hole: picks::target_of(project, side, self.old_thread()),
            }
        } else {
            let (part, edges) = self
                .nut
                .clone()
                .ok_or("Click the round edge under the nut.")?;
            BoltEnd::Nut {
                edge: Target::PartEdges { part, edges },
            }
        };
        let size = if self.size == 0 {
            BoltSize::Custom {
                diameter: read(&self.custom[0], Quantity::Length, "the diameter")?,
                head_diameter: optional(&self.custom[1], Quantity::Length, "the head diameter")?,
                stress_area: optional(&self.custom[2], Quantity::Area, "the stress area")?,
            }
        } else {
            BoltSize::Metric { m: self.size }
        };
        let strength = match self.class {
            Some(class) => BoltStrength::Class { class },
            None => BoltStrength::Material {
                material: id.ok_or("Choose a material.")?,
            },
        };
        let tightening = match self.tighten {
            Tighten::None => Tightening::None,
            Tighten::Force => Tightening::Force {
                force: read(&self.force, Quantity::Force, "the force")?,
            },
            Tighten::Torque => Tightening::Torque {
                torque: read(&self.torque, Quantity::Moment, "the torque")?,
                friction_factor: value_of(&self.friction)
                    .ok_or("Type a number for the friction factor.")?,
            },
        };
        Ok(Bolt {
            head: self.head_target(),
            end,
            size,
            strength,
            tightening,
        })
    }

    fn old_thread(&self) -> Option<&Target> {
        match &self.old.as_ref()?.1 {
            ConnectorKind::Bolt(Bolt {
                end: BoltEnd::Thread { hole },
                ..
            }) => Some(hole),
            _ => None,
        }
    }

    /// The connector as typed.
    fn kind(
        &self,
        project: &Project,
        material: Option<simplesim_core::MaterialId>,
    ) -> Result<ConnectorKind, String> {
        let units = project.display_units;
        let read = |text: &str, factor: f64, what: &str| {
            value_of(text)
                .map(|v| v * factor)
                .ok_or_else(|| format!("Type a number for {what}."))
        };
        let olds: Vec<Target> = self
            .old
            .as_ref()
            .map(|(_, k)| k.targets().into_iter().cloned().collect())
            .unwrap_or_default();
        let target =
            |i: usize| (self.picks.get(i)).map(|s| picks::target_of(project, s, olds.get(i)));
        Ok(match self.which {
            Which::Link => {
                let (Some(a), Some(b)) = (target(0), target(1)) else {
                    return Err("Pick faces on two parts.".into());
                };
                ConnectorKind::RigidLink(RigidLink { a, b })
            }
            Which::Spring => {
                let a = target(0).ok_or("Pick faces of a part.")?;
                let b = if self.ground {
                    None
                } else {
                    Some(target(1).ok_or("Pick faces on a second part, or choose the ground.")?)
                };
                let k = total_factor(units);
                let direction = if self.typed_direction || self.ground {
                    let v = [0, 1, 2].map(|i| value_of(&self.direction[i]));
                    let [Some(x), Some(y), Some(z)] = v else {
                        return Err("Type a number in every box of the direction.".into());
                    };
                    Some(Vec3::new(x, y, z))
                } else {
                    None
                };
                ConnectorKind::Spring(Spring {
                    a,
                    b,
                    stiffness: read(&self.stiffness, k, "the stiffness")?,
                    sideways_stiffness: read(&self.sideways, k, "the sideways stiffness")?,
                    turning_stiffness: read(
                        &self.turning,
                        units.from_display(Quantity::Moment, 1.0),
                        "the turning stiffness",
                    )?,
                    start_force: read(
                        &self.start_force,
                        units.from_display(Quantity::Force, 1.0),
                        "the starting force",
                    )?,
                    direction,
                })
            }
            Which::Pin => {
                if self.picks.len() < 2 {
                    return Err("Pick the round hole faces of at least two parts.".into());
                }
                let holes = (0..self.picks.len()).filter_map(target).collect();
                let diameter = if self.diameter.trim().is_empty() {
                    None
                } else {
                    Some(read(
                        &self.diameter,
                        units.from_display(Quantity::Length, 1.0),
                        "the diameter",
                    )?)
                };
                ConnectorKind::Pin(Pin {
                    holes,
                    diameter,
                    material: if self.stiff { None } else { material },
                    stiff: self.stiff,
                    hold_turning: self.hold_turning,
                    hold_sliding: self.hold_sliding,
                })
            }
            Which::Bolt => ConnectorKind::Bolt(self.bolt(project, material)?),
        })
    }

    fn needs_material(&self) -> bool {
        match self.which {
            Which::Pin => !self.stiff,
            Which::Bolt => self.class.is_none(),
            _ => false,
        }
    }

    /// The commands OK applies (none when nothing changed), or why OK is off.
    pub fn commands(&self, project: &Project) -> Result<Vec<Command>, String> {
        picks::plan(project, |g| {
            let material = if self.needs_material() {
                Some(project_material(g, &self.material)?.0)
            } else {
                None
            };
            let kind = self.kind(g.project(), material).map_err(refuse)?;
            let name = self.name.trim().to_string();
            match self.id {
                None => {
                    g.apply(Command::AddConnector {
                        study: self.study,
                        name,
                        kind: kind.clone(),
                    })?;
                }
                Some(id) => {
                    if self.old.as_ref() != Some(&(name.clone(), kind.clone())) {
                        g.apply(Command::UpdateConnector {
                            id,
                            name,
                            kind: kind.clone(),
                        })?;
                    }
                }
            }
            let mut made = vec![kind.clone()];
            if let (true, ConnectorKind::Bolt(bolt)) = (self.all_equal, &kind) {
                for other in equal_bolts(g.project(), self.study, bolt) {
                    let taken: Vec<String> = (g.project().study(self.study).into_iter())
                        .flat_map(|s| s.assembly.connectors.iter().map(|c| c.name.clone()))
                        .collect();
                    let kind = ConnectorKind::Bolt(other);
                    g.apply(Command::AddConnector {
                        study: self.study,
                        name: next_name("Bolt", taken.iter().map(String::as_str)),
                        kind: kind.clone(),
                    })?;
                    made.push(kind);
                }
            }
            if self.slide && matches!(self.which, Which::Pin | Which::Bolt) {
                for kind in &made {
                    make_sliding(g, self.study, kind)?;
                }
            }
            Ok(())
        })
    }

    /// The name of the undo step.
    pub fn description(&self) -> String {
        let noun = self.which.title().to_lowercase();
        match self.id {
            None => format!("Add {noun} '{}'", self.name.trim()),
            Some(_) => format!("Change {noun} '{}'", self.name.trim()),
        }
    }

    /// OK's state.
    pub fn verdict(&self, project: &Project) -> Verdict {
        self.commands(project).map(|c| c.into_iter().next())
    }

    /// The bonded joints the tick would change, for the typed connector.
    fn bonded(&self, project: &Project) -> usize {
        let Ok(kind) = self.kind(project, Some(simplesim_core::MaterialId(0))) else {
            return 0;
        };
        bonded_joints_of(project, self.study, &kind).len()
    }

    /// How many other holes would get the same bolt.
    fn equal_holes(&self, project: &Project) -> usize {
        self.bolt(project, Some(simplesim_core::MaterialId(0)))
            .map_or(0, |b| equal_bolts(project, self.study, &b).len())
    }
}

/// Makes the bonded joints that `kind` goes through Sliding.
fn make_sliding(
    g: &mut simplesim_core::Group,
    study: StudyId,
    kind: &ConnectorKind,
) -> Result<(), CommandError> {
    for id in bonded_joints_of(g.project(), study, kind) {
        let Some((_, j)) = g.project().joint(id) else {
            continue;
        };
        let command = Command::UpdateJoint {
            id,
            name: j.name.clone(),
            a: j.a.clone(),
            b: j.b.clone(),
            kind: JointKind::Sliding,
            gap_limit: j.gap_limit,
        };
        g.apply(command)?;
    }
    Ok(())
}

fn number_box(ui: &mut Ui, label: &str, text: &mut String, hint: &str) {
    ui.horizontal(|ui| {
        ui.label(label);
        ui.add(
            egui::TextEdit::singleline(text)
                .hint_text(hint.to_owned())
                .desired_width(80.0),
        );
    });
}

fn material_box(editor: &mut ConnectorEditor, ui: &mut Ui) {
    ui.label("Material");
    ComboBox::from_id_salt("connector_material")
        .width(190.0)
        .selected_text(editor.material.name.clone())
        .show_ui(ui, |ui| {
            for m in &editor.materials {
                if ui
                    .selectable_label(m.name == editor.material.name, &m.name)
                    .clicked()
                {
                    editor.material = m.clone();
                }
            }
        });
}

/// The line under a bolt's picked edge: where it is, with a × to take it away.
fn edge_row(project: &Project, ui: &mut Ui, title: &str, pick: &mut Option<Edges>, next: bool) {
    ui.add_space(4.0);
    ui.label(RichText::new(title).strong());
    let Some((part, edges)) = pick else {
        let hint = if next {
            "Click a round edge in the view"
        } else {
            "After the head"
        };
        ui.label(RichText::new(hint).weak());
        return;
    };
    let target = Target::PartEdges {
        part: *part,
        edges: edges.clone(),
    };
    let size = circle_of(project, &target).map_or_else(String::new, |(_, c)| {
        let units = project.display_units;
        format!(
            ", hole {}",
            units.value_text(Quantity::Length, 2.0 * c.radius)
        )
    });
    let text = format!("On '{}'{size}", picks::part_name(project, *part));
    let mut remove = false;
    ui.horizontal(|ui| {
        ui.label(text);
        remove = ui.small_button("×").clicked();
    });
    if remove {
        *pick = None;
    }
}

fn draw_bolt(editor: &mut ConnectorEditor, project: &Project, ui: &mut Ui, mode: UiMode) {
    let units = project.display_units;
    let advanced = mode == UiMode::Advanced;
    let head_next = editor.head.is_none();
    edge_row(
        project,
        ui,
        "Round edge under the head",
        &mut editor.head,
        head_next,
    );
    ui.add_space(4.0);
    ui.checkbox(&mut editor.threaded, "The other end is a threaded hole");
    if editor.threaded {
        picks::side_box(
            project,
            ui,
            "Threaded hole",
            "Click the round faces of the hole",
            editor.thread.first_mut(),
        );
        editor.thread.retain(|(_, f)| !f.is_empty());
    } else {
        let next = !head_next;
        edge_row(
            project,
            ui,
            "Round edge under the nut",
            &mut editor.nut,
            next,
        );
    }

    ui.add_space(6.0);
    ui.label(RichText::new("Size").strong());
    let label = |m: u32| {
        if m == 0 {
            "Custom".to_string()
        } else {
            format!("M{m}")
        }
    };
    ComboBox::from_id_salt("bolt_size")
        .selected_text(label(editor.size))
        .show_ui(ui, |ui| {
            let custom = advanced.then_some(0);
            for m in fasteners::METRIC_SIZES.iter().map(|s| s.m).chain(custom) {
                if ui.selectable_label(editor.size == m, label(m)).clicked() {
                    editor.size = m;
                    editor.size_chosen = true;
                }
            }
        });
    if let Some(size) = suggested_size(project, &editor.head_target()) {
        ui.label(RichText::new(format!("{} fits this hole", size.name())).weak());
    }
    if editor.size == 0 {
        let length = units.unit_label(Quantity::Length);
        let area = units.unit_label(Quantity::Area);
        number_box(
            ui,
            &format!("Diameter ({length})"),
            &mut editor.custom[0],
            "",
        );
        number_box(
            ui,
            &format!("Head ({length})"),
            &mut editor.custom[1],
            "1.5 × d",
        );
        number_box(
            ui,
            &format!("Stress area ({area})"),
            &mut editor.custom[2],
            "full",
        );
    } else if let Some(size) = MetricSize::find(editor.size) {
        ui.label(
            RichText::new(format!(
                "Stress area {}",
                units.value_text(Quantity::Area, size.stress_area())
            ))
            .weak(),
        );
    }

    ui.add_space(6.0);
    ui.label(RichText::new("Strength class").strong());
    let class_text = editor.class.map_or("Own material", StrengthClass::label);
    ComboBox::from_id_salt("bolt_class")
        .selected_text(class_text)
        .show_ui(ui, |ui| {
            for c in StrengthClass::ALL {
                if ui
                    .selectable_label(editor.class == Some(c), c.label())
                    .clicked()
                {
                    editor.class = Some(c);
                }
            }
            if advanced
                && ui
                    .selectable_label(editor.class.is_none(), "Own material")
                    .clicked()
            {
                editor.class = None;
            }
        });
    if editor.class.is_none() {
        material_box(editor, ui);
    }

    ui.add_space(6.0);
    ui.label(RichText::new("Tightening").strong());
    let force = units.unit_label(Quantity::Force);
    let torque = units.unit_label(Quantity::Moment);
    if advanced {
        ui.radio_value(&mut editor.tighten, Tighten::None, "Not tightened");
        ui.radio_value(&mut editor.tighten, Tighten::Force, "A force");
        ui.radio_value(&mut editor.tighten, Tighten::Torque, "A torque");
    }
    match editor.tighten {
        Tighten::Force => number_box(ui, &format!("Force ({force})"), &mut editor.force, ""),
        Tighten::Torque if advanced => {
            number_box(ui, &format!("Torque ({torque})"), &mut editor.torque, "");
            number_box(ui, "Friction factor", &mut editor.friction, "");
            ui.label(
                RichText::new("A torque gives only an approximate force, about ±25 to 30 %.")
                    .weak(),
            );
        }
        Tighten::Torque => {
            ui.label(format!(
                "Tightened by a torque of {} {torque}. Change it in Advanced mode.",
                editor.torque
            ));
        }
        Tighten::None => {
            if !advanced {
                ui.label("Not tightened.");
                if ui.button("Tighten by a force").clicked() {
                    editor.tighten = Tighten::Force;
                }
            }
        }
    }

    let more = editor.equal_holes(project);
    if more > 0 || editor.all_equal {
        ui.add_space(6.0);
        let holes = if more == 1 { "hole" } else { "holes" };
        ui.checkbox(
            &mut editor.all_equal,
            format!("Same bolt in all equal holes ({more} more {holes})"),
        );
    }
}

fn draw_spring(editor: &mut ConnectorEditor, project: &Project, ui: &mut Ui) {
    let units = project.display_units;
    picks::side_box(
        project,
        ui,
        "Faces of one part",
        "Click a face of a part",
        editor.picks.get_mut(0),
    );
    ui.add_space(4.0);
    if ui
        .checkbox(&mut editor.ground, "The other end is the ground")
        .changed()
    {
        editor.picks.truncate(if editor.ground { 1 } else { 2 });
    }
    if !editor.ground {
        picks::side_box(
            project,
            ui,
            "Faces of the other part",
            "Click a face of another part",
            editor.picks.get_mut(1),
        );
    }
    editor.picks.retain(|(_, f)| !f.is_empty());
    let force = units.unit_label(Quantity::Force);
    let k = super::fixture_kinds::total_label(units);
    ui.add_space(6.0);
    number_box(ui, &format!("Stiffness ({k})"), &mut editor.stiffness, "");
    number_box(ui, &format!("Sideways ({k})"), &mut editor.sideways, "");
    let moment = units.unit_label(Quantity::Moment);
    number_box(
        ui,
        &format!("Turning ({moment}/rad)"),
        &mut editor.turning,
        "",
    );
    number_box(
        ui,
        &format!("Starting force ({force})"),
        &mut editor.start_force,
        "",
    );
    ui.label(RichText::new("A starting force above zero pulls the ends together.").weak());
    if !editor.ground {
        ui.checkbox(&mut editor.typed_direction, "Type its direction");
    }
    if editor.ground || editor.typed_direction {
        ui.label(if editor.ground {
            "Direction from the part to the ground"
        } else {
            "Direction"
        });
        for (i, axis) in ["X", "Y", "Z"].into_iter().enumerate() {
            number_box(ui, axis, &mut editor.direction[i], "");
        }
    }
}

fn draw_pin(editor: &mut ConnectorEditor, project: &Project, ui: &mut Ui) {
    let units = project.display_units;
    if editor.picks.is_empty() {
        picks::side_box(
            project,
            ui,
            "Holes",
            "Click the round face of each hole",
            None,
        );
    }
    for i in 0..editor.picks.len() {
        let title = format!("Hole {}", i + 1);
        picks::side_box(project, ui, &title, "", editor.picks.get_mut(i));
    }
    editor.picks.retain(|(_, f)| !f.is_empty());
    ui.add_space(6.0);
    let length = units.unit_label(Quantity::Length);
    number_box(
        ui,
        &format!("Diameter ({length})"),
        &mut editor.diameter,
        "The hole's",
    );
    ui.checkbox(&mut editor.stiff, "Fully stiff (does not bend or shear)");
    if !editor.stiff {
        material_box(editor, ui);
    }
    ui.checkbox(&mut editor.hold_turning, "The parts cannot turn round it");
    ui.checkbox(&mut editor.hold_sliding, "The parts cannot slide along it");
}

/// Draws the editor.
pub fn draw(
    editor: &mut ConnectorEditor,
    project: &Project,
    ui: &mut Ui,
    mode: UiMode,
    verdict: &Verdict,
) -> Click {
    // Simple mode edits bolts only; the other kinds are shown and can be removed.
    let locked = mode == UiMode::Simple && editor.which != Which::Bolt;
    let off: Verdict =
        Err("Switch to Advanced mode to change pins, springs and rigid links.".into());
    let click = header(
        ui,
        editor.which.title(),
        if locked { &off } else { verdict },
        HelpArea::FaceGroup,
    );
    ui.add_enabled_ui(!locked, |ui| {
        ui.add_space(4.0);
        ui.label(RichText::new("Name").strong());
        ui.add(egui::TextEdit::singleline(&mut editor.name).desired_width(200.0));
        match editor.which {
            Which::Link => {
                for (i, title) in ["Faces of one part", "Faces of the other part"]
                    .iter()
                    .enumerate()
                {
                    let side = editor.picks.get_mut(i);
                    picks::side_box(project, ui, title, "Click a face of a part", side);
                }
                editor.picks.retain(|(_, f)| !f.is_empty());
            }
            Which::Spring => draw_spring(editor, project, ui),
            Which::Pin => draw_pin(editor, project, ui),
            Which::Bolt => draw_bolt(editor, project, ui, mode),
        }
        if matches!(editor.which, Which::Pin | Which::Bolt) && editor.bonded(project) > 0 {
            ui.add_space(6.0);
            ui.checkbox(
                &mut editor.slide,
                "Change the joint between these parts from Bonded to Sliding",
            );
        }
    });
    click
}

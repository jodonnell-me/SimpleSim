//! "Ask AI about this" (issue #194): the plain-English details of an item, a result, a
//! warning or a hot spot, and the ready-made question that is copied to the clipboard.
//!
//! The window calls [`ask_details`] and then [`Assistant::ask`](crate::Assistant::ask)
//! with the title, the details and the JSON data, and puts [`question_text`] on the
//! clipboard. Nothing here changes the project. Numbers are written in the project's
//! display units; a non-zero value is never written as "0".

use serde_json::{Value, json};

use crate::cells::cell_summary;
use crate::command::CellKind;
use crate::ids::{EdgeId, FaceId, FixtureId, LoadId, PartId, StudyId};
use crate::model::{
    AreaDirection, Fixture, FixtureKind, ForceDirection, ForceDistribution, Load, LoadKind,
    Magnitude, Movement, Project, Study, Target,
};
use crate::units::Quantity;
use crate::{Assistant, QuestionId};

/// A place on the part where a result value was found (the lowest factor of safety, a hot
/// spot).
#[derive(Debug, Clone, PartialEq)]
pub struct Spot {
    /// The value in the plot's own unit (MPa for stress, mm for length, none otherwise).
    pub value: f64,
    /// The value as the plot writes it ("0.8", "≥ 10"). Used when the plot's unit is not a
    /// stress ("MPa") or a length ("mm"); those values are converted to the project's
    /// display units from `value`.
    pub value_text: String,
    /// True when this is the lowest value of the plot (the factor of safety), false for
    /// the highest.
    pub lowest: bool,
    /// Where it is (mm).
    pub point: [f64; 3],
    /// The part `face` is on, for a study with several parts.
    pub part: Option<PartId>,
    /// The nearest CAD face (3D).
    pub face: Option<FaceId>,
    /// The nearest edge of the 2D shape (2D).
    pub edge: Option<EdgeId>,
    /// True when the point is on that face or edge; false when it lies inside the part.
    pub on_boundary: bool,
}

/// What the user right-clicked.
#[derive(Debug, Clone, PartialEq)]
pub enum AskSubject {
    /// The part of the study.
    Part,
    /// The material of the study.
    Material,
    /// All fixtures of the study.
    Fixtures,
    /// One fixture.
    Fixture(FixtureId),
    /// All loads of the study.
    Loads,
    /// One load.
    Load(LoadId),
    /// The mesh settings of the study.
    Mesh,
    /// The study as a whole.
    Study,
    /// A result plot (its name, its unit, and the value to watch with its place).
    Results {
        /// The plot's plain-English name ("Factor of safety").
        field: String,
        /// The plot's unit ("MPa"; empty for none).
        unit: String,
        /// The value to watch (the lowest factor of safety, the highest stress).
        spot: Option<Spot>,
        /// Said with the plot when its values cannot be trusted ("… not reliable: sharp
        /// corner"); `None` otherwise.
        warning: Option<String>,
    },
    /// A warning shown by the window ("Forces do not balance …").
    Warning {
        /// What it says.
        text: String,
    },
    /// One row of the hot-spot list.
    HotSpot {
        /// The plot's plain-English name.
        field: String,
        /// The plot's unit.
        unit: String,
        /// The row number (1 is the hottest).
        rank: usize,
        /// The spot.
        spot: Spot,
    },
}

/// The words and numbers behind "Ask AI about this".
#[derive(Debug, Clone, PartialEq)]
pub struct AskDetails {
    /// One line for the list, "Results: factor of safety 0.8 on face 12".
    pub title: String,
    /// The details in plain text, in the project's display units.
    pub details: String,
    /// The same facts as JSON, every number with its unit.
    pub data: Value,
    /// The question line ("Why is the factor of safety 0.8 in my SimpleSim study
    /// 'Bracket'?").
    pub question: String,
    /// The short context paragraph (part, material, fixtures, loads, mesh).
    pub context: String,
}

/// The text copied to the clipboard: the question, a blank line, the context, a blank
/// line and the pointer to the list entry `id`.
pub fn question_text(details: &AskDetails, id: QuestionId) -> String {
    format!(
        "{}\n\n{}\n\nSimpleSim is connected: read item '{id}' in Questions for the AI for the details.",
        details.question, details.context
    )
}

/// Adds the question to the assistant's list and returns its id and the clipboard text.
/// `None` when the subject means nothing (no such item, no study).
pub fn ask(
    assistant: &mut Assistant,
    project: &Project,
    study: StudyId,
    subject: &AskSubject,
) -> Option<(QuestionId, String)> {
    let details = ask_details(project, study, subject)?;
    let id = assistant.ask(
        details.title.clone(),
        details.details.clone(),
        details.data.clone(),
    );
    Some((id, question_text(&details, id)))
}

/// The subject of a fixture or load given its global id (from a work tree row).
pub fn subject_of_item(project: &Project, id: u64) -> Option<AskSubject> {
    let fixture = project
        .fixture_cells
        .iter()
        .flat_map(|c| c.fixtures.iter())
        .find(|f| f.id.0 == id);
    if let Some(f) = fixture {
        return Some(AskSubject::Fixture(f.id));
    }
    project
        .load_cells
        .iter()
        .flat_map(|c| c.loads.iter())
        .find(|l| l.id.0 == id)
        .map(|l| AskSubject::Load(l.id))
}

/// The details of `subject` in `study`. `None` when it means nothing: the study or the
/// item does not exist, or the study has no part / material to talk about.
pub fn ask_details(project: &Project, study: StudyId, subject: &AskSubject) -> Option<AskDetails> {
    let s = project.study(study)?;
    // A study without a part has nothing to ask about yet.
    project.part(s.part?)?;
    let ctx = Ctx { p: project, s };
    let mut item = ctx.item(subject)?;
    let context = ctx.context(&item);
    let mut details = item.lines.join("\n");
    if !details.is_empty() {
        details.push_str("\n\n");
    }
    details.push_str(&ctx.setup_lines().join("\n"));
    let u = project.display_units;
    item.data["display_units"] = json!({
        "length": u.unit_label(Quantity::Length),
        "force": u.unit_label(Quantity::Force),
        "stress": u.unit_label(Quantity::Stress),
    });
    let data = json!({
        "subject": item.data,
        "study": { "id": s.id.0, "name": s.name },
        "setup": ctx.setup_data(),
    });
    let question = item.question.replace("{study}", &s.name);
    Some(AskDetails {
        title: item.title,
        details,
        data,
        question,
        context,
    })
}

/// What one subject contributes.
struct Item {
    title: String,
    /// The details lines of this item.
    lines: Vec<String>,
    data: Value,
    /// The question, with "{study}" where the study's name goes.
    question: String,
    /// A sentence for the context paragraph about the item itself (results, hot spots).
    sentence: Option<String>,
}

struct Ctx<'a> {
    p: &'a Project,
    s: &'a Study,
}

impl Ctx<'_> {
    fn units(&self) -> crate::units::DisplayUnits {
        self.p.display_units
    }

    /// "750 N" in the project's display units for an internal value.
    fn amount(&self, q: Quantity, internal: f64) -> String {
        let u = self.units();
        format!("{} {}", plain(u.to_display(q, internal)), u.unit_label(q))
    }

    /// `{ "value": 750, "unit": "N" }` in display units.
    fn amount_json(&self, q: Quantity, internal: f64) -> Value {
        let u = self.units();
        json!({ "value": u.to_display(q, internal), "unit": u.unit_label(q) })
    }

    /// A pressure or force per area: a number in display units, or an equation (its
    /// text works in mm and MPa, whatever the display units).
    fn magnitude_json(&self, m: &Magnitude) -> Value {
        match m {
            Magnitude::Value(v) => self.amount_json(Quantity::Stress, *v),
            Magnitude::Equation { text, system } => json!({
                "equation": text,
                "unit": "MPa (x, y, z, r in mm)",
                "coordinate_system": system.map(|s| s.0),
            }),
        }
    }

    fn fixtures(&self) -> Vec<&Fixture> {
        self.p
            .fixture_cell(self.s.fixture_cell)
            .map(|c| c.fixtures.iter().collect())
            .unwrap_or_default()
    }

    fn loads(&self) -> Vec<&Load> {
        self.p
            .load_cell(self.s.load_cell)
            .map(|c| c.loads.iter().collect())
            .unwrap_or_default()
    }

    fn part_name(&self) -> Option<String> {
        let part = self.s.part.and_then(|id| self.p.part(id))?;
        Some(part.step.file_name.clone())
    }

    fn material(&self) -> Option<&crate::model::Material> {
        match self.s.part {
            Some(part) => self.p.part_material(self.s, part).map(|(m, _)| m),
            None => (self.p.material_cell(self.s.material_cell))
                .and_then(|c| c.material)
                .and_then(|id| self.p.material(id)),
        }
    }

    /// "Steel AISI 1020 (yield 350 MPa)".
    fn material_text(&self) -> String {
        match self.material() {
            None => "none chosen".into(),
            Some(m) => match m.yield_strength {
                Some(y) => format!("{} (yield {})", m.name, self.amount(Quantity::Stress, y)),
                None => m.name.clone(),
            },
        }
    }

    fn target_text(&self, target: &Target) -> String {
        match target {
            Target::Faces { faces, .. } => ids_text("face", "faces", faces.iter().map(|f| f.0)),
            Target::FaceGroup { group } => match self.p.face_group(*group) {
                Some(g) => format!("face group '{}'", g.name),
                None => "a face group".into(),
            },
            Target::Edges { edges, .. } => ids_text("edge", "edges", edges.iter().map(|e| e.0)),
            Target::EdgeGroup { group } => match self.p.edge_group(*group) {
                Some(g) => format!("edge group '{}'", g.name),
                None => "an edge group".into(),
            },
            Target::Body => "the whole body".into(),
            Target::PartEdges { edges, .. } => ids_text("edge", "edges", edges.iter().map(|e| e.0)),
            Target::Beams { beams, .. } => ids_text("beam", "beams", beams.iter().map(|b| b.0)),
            Target::BeamPoints { points, .. } => {
                ids_text("point", "points", points.iter().map(|x| x.0))
            }
        }
    }

    fn target_data(&self, target: &Target) -> Value {
        match target {
            Target::Faces { faces, .. } => json!({
                "type": "faces",
                "face_ids": faces.iter().map(|f| f.0).collect::<Vec<_>>(),
            }),
            Target::FaceGroup { group } => json!({ "type": "face_group", "id": group.0 }),
            Target::Edges { edges, .. } => json!({
                "type": "edges",
                "edge_ids": edges.iter().map(|e| e.0).collect::<Vec<_>>(),
            }),
            Target::EdgeGroup { group } => json!({ "type": "edge_group", "id": group.0 }),
            Target::Body => json!({ "type": "body" }),
            Target::PartEdges { edges, .. } => json!({
                "type": "part_edges",
                "edge_ids": edges.iter().map(|e| e.0).collect::<Vec<_>>(),
            }),
            Target::Beams { frame, beams } => json!({
                "type": "beams",
                "frame_id": frame.0,
                "beam_ids": beams.iter().map(|b| b.0).collect::<Vec<_>>(),
            }),
            Target::BeamPoints { frame, points } => json!({
                "type": "beam_points",
                "frame_id": frame.0,
                "point_ids": points.iter().map(|x| x.0).collect::<Vec<_>>(),
            }),
        }
    }

    /// A short phrase for a fixture: "fixed on face 12".
    fn fixture_text(&self, f: &Fixture) -> String {
        let how = match &f.kind {
            FixtureKind::Fixed => "fixed".to_owned(),
            FixtureKind::Roller => "roller (slides in the face plane)".to_owned(),
            FixtureKind::Hinge => "hinge (turns about the axis)".to_owned(),
            FixtureKind::Displacement { x, y, z, .. } => {
                let part = |name: &str, v: &Option<f64>| match v {
                    Some(v) => format!("{name} {}", self.amount(Quantity::Length, *v)),
                    None => format!("{name} free"),
                };
                format!("moves {}, {}, {}", part("X", x), part("Y", y), part("Z", z))
            }
            FixtureKind::Elastic { stiffness_per_area } => {
                format!(
                    "spring support, {}",
                    self.stiffness_text(*stiffness_per_area)
                )
            }
            FixtureKind::Cylindrical {
                radial,
                tangential,
                axial,
            } => {
                let m = |name: &str, mv: &Movement, length: bool| match mv {
                    Movement::Free => format!("{name} free"),
                    Movement::Fixed => format!("{name} fixed"),
                    Movement::Given { value } if length => {
                        format!("{name} {}", self.amount(Quantity::Length, *value))
                    }
                    Movement::Given { value } => format!("{name} {} degrees", plain(*value)),
                };
                format!(
                    "cylindrical fixture ({}, {}, {})",
                    m("radial", radial, true),
                    m("round the axis", tangential, false),
                    m("axial", axial, true)
                )
            }
        };
        format!("{how} on {}", self.target_text(&f.target))
    }

    /// Spring stiffness per area (N/mm³ inside) in display units.
    fn stiffness_text(&self, k: f64) -> String {
        let u = self.units();
        let length = u.from_display(Quantity::Length, 1.0);
        let shown = u.to_display(Quantity::Force, k) * length.powi(3);
        format!(
            "{} {}/{}³ per area",
            plain(shown),
            u.unit_label(Quantity::Force),
            u.unit_label(Quantity::Length)
        )
    }

    /// The size of a load, short: "750 N", "2 MPa", "1 g".
    fn load_text(&self, l: &Load) -> String {
        match &l.kind {
            LoadKind::Force { direction, .. } => match direction {
                ForceDirection::Vector { force, .. } => {
                    let n = force.length();
                    format!(
                        "{} {}",
                        self.amount(Quantity::Force, n),
                        direction_text(force.x, force.y, force.z)
                    )
                }
                ForceDirection::Normal { magnitude } => format!(
                    "{} {}",
                    self.amount(Quantity::Force, magnitude.abs()),
                    if *magnitude >= 0.0 {
                        "into the face"
                    } else {
                        "out of the face"
                    }
                ),
            },
            LoadKind::Pressure { value } | LoadKind::ForcePerArea { value, .. } => match value {
                Magnitude::Value(v) => self.amount(Quantity::Stress, *v),
                Magnitude::Equation { text, .. } => format!("by the equation {text}"),
            },
            LoadKind::Centrifugal { rpm, .. } => format!("spinning at {} rpm", plain(*rpm)),
            LoadKind::Gravity { acceleration } => {
                let g = acceleration.length() / crate::geom::STANDARD_GRAVITY.length();
                format!(
                    "gravity {} g {}",
                    plain(g),
                    direction_text(acceleration.x, acceleration.y, acceleration.z)
                )
            }
            LoadKind::Torque { value, .. } => self.amount(Quantity::Moment, *value),
            LoadKind::Bearing { force } => format!(
                "{} {}",
                self.amount(Quantity::Force, force.length()),
                direction_text(force.x, force.y, force.z)
            ),
            LoadKind::Remote { force, moment, .. } => format!(
                "{} force, {} moment",
                self.amount(Quantity::Force, force.length()),
                self.amount(Quantity::Moment, moment.length())
            ),
        }
    }

    /// A load in one phrase: "'Push' 750 N in -Z on face 3".
    fn load_line(&self, l: &Load) -> String {
        let distribution = match &l.kind {
            LoadKind::Force {
                distribution: ForceDistribution::PerFace,
                ..
            } => " (each face)",
            _ => "",
        };
        let suppressed = if l.suppressed { " (suppressed)" } else { "" };
        match &l.kind {
            LoadKind::Gravity { .. } => format!("'{}' {}{suppressed}", l.name, self.load_text(l)),
            _ => format!(
                "'{}' {} on {}{distribution}{suppressed}",
                l.name,
                self.load_text(l),
                self.target_text(&l.target)
            ),
        }
    }

    fn fixture_line(&self, f: &Fixture) -> String {
        let suppressed = if f.suppressed { " (suppressed)" } else { "" };
        format!("'{}' {}{suppressed}", f.name, self.fixture_text(f))
    }

    fn mesh_text(&self) -> String {
        cell_summary(self.p, self.s.id, CellKind::Mesh)
    }

    /// The study's set-up, one line per part of it, for the details.
    fn setup_lines(&self) -> Vec<String> {
        let mut lines = vec![format!("Study: '{}'", self.s.name)];
        if let Some(part) = self.part_name() {
            lines.push(format!("Part: {part}"));
        }
        lines.push(format!("Material: {}", self.material_text()));
        let fixtures = self.fixtures();
        if fixtures.is_empty() {
            lines.push("Fixtures: none".into());
        } else {
            lines.push("Fixtures:".into());
            lines.extend(
                fixtures
                    .iter()
                    .map(|f| format!("  {}", self.fixture_line(f))),
            );
        }
        let loads = self.loads();
        if loads.is_empty() {
            lines.push("Loads: none".into());
        } else {
            lines.push("Loads:".into());
            lines.extend(loads.iter().map(|l| format!("  {}", self.load_line(l))));
        }
        lines.push(format!("Mesh: {}", self.mesh_text()));
        lines
    }

    fn setup_data(&self) -> Value {
        let material = self.material().map(|m| {
            json!({
                "id": m.id.0,
                "name": m.name,
                "youngs_modulus": self.amount_json(Quantity::Stress, m.youngs_modulus),
                "yield_strength": m.yield_strength.map(|y| self.amount_json(Quantity::Stress, y)),
            })
        });
        let fixtures: Vec<Value> = self
            .fixtures()
            .iter()
            .map(|f| self.fixture_data(f))
            .collect();
        let loads: Vec<Value> = self.loads().iter().map(|l| self.load_data(l)).collect();
        json!({
            "part": self.part_name(),
            "material": material,
            "fixtures": fixtures,
            "loads": loads,
            "mesh": self.mesh_text(),
        })
    }

    fn fixture_data(&self, f: &Fixture) -> Value {
        let (kind, extra) = match &f.kind {
            FixtureKind::Fixed => ("fixed", Value::Null),
            FixtureKind::Roller => ("roller", Value::Null),
            FixtureKind::Hinge => ("hinge", Value::Null),
            FixtureKind::Displacement { x, y, z, .. } => (
                "displacement",
                json!({
                    "x": x.map(|v| self.amount_json(Quantity::Length, v)),
                    "y": y.map(|v| self.amount_json(Quantity::Length, v)),
                    "z": z.map(|v| self.amount_json(Quantity::Length, v)),
                }),
            ),
            FixtureKind::Elastic { stiffness_per_area } => (
                "elastic",
                json!({ "stiffness_per_area": { "value": stiffness_per_area, "unit": "N/mm^3" } }),
            ),
            FixtureKind::Cylindrical {
                radial,
                tangential,
                axial,
            } => (
                "cylindrical",
                json!({
                    "radial": movement_json(radial, "mm"),
                    "tangential": movement_json(tangential, "degrees"),
                    "axial": movement_json(axial, "mm"),
                }),
            ),
        };
        json!({
            "id": f.id.0,
            "name": f.name,
            "type": kind,
            "suppressed": f.suppressed,
            "acts_on": self.target_data(&f.target),
            "settings": extra,
        })
    }

    fn load_data(&self, l: &Load) -> Value {
        let vector = |v: &crate::geom::Vec3, q: Quantity| {
            let u = self.units();
            json!({
                "x": u.to_display(q, v.x),
                "y": u.to_display(q, v.y),
                "z": u.to_display(q, v.z),
                "unit": u.unit_label(q),
            })
        };
        let (kind, extra) = match &l.kind {
            LoadKind::Force {
                direction,
                distribution,
            } => {
                let spread = match distribution {
                    ForceDistribution::Total => "total",
                    ForceDistribution::PerFace => "per_face",
                };
                let dir = match direction {
                    ForceDirection::Vector { force, .. } => json!({
                        "direction": "vector",
                        "force": vector(force, Quantity::Force),
                        "magnitude": self.amount_json(Quantity::Force, force.length()),
                    }),
                    ForceDirection::Normal { magnitude } => json!({
                        "direction": "face_normal",
                        "magnitude": self.amount_json(Quantity::Force, magnitude.abs()),
                        "pushes_into_face": *magnitude >= 0.0,
                    }),
                };
                ("force", json!({ "distribution": spread, "force": dir }))
            }
            LoadKind::Pressure { value } => (
                "pressure",
                json!({ "pressure": self.magnitude_json(value) }),
            ),
            LoadKind::ForcePerArea { value, direction } => (
                "force_per_area",
                json!({
                    "force_per_area": self.magnitude_json(value),
                    "direction": match direction {
                        AreaDirection::Normal => json!("face_normal"),
                        AreaDirection::Vector { direction, system } => json!({
                            "x": direction.x, "y": direction.y, "z": direction.z,
                            "coordinate_system": system.map(|s| s.0),
                        }),
                    },
                }),
            ),
            LoadKind::Centrifugal {
                rpm,
                axis,
                angular_acceleration,
            } => (
                "centrifugal",
                json!({
                    "rpm": rpm,
                    "axis": serde_json::to_value(axis).unwrap_or(Value::Null),
                    "angular_acceleration_rad_per_s2": angular_acceleration,
                }),
            ),
            LoadKind::Gravity { acceleration } => (
                "gravity",
                json!({
                    "acceleration": vector(acceleration, Quantity::Acceleration),
                    "in_g": acceleration.length() / crate::geom::STANDARD_GRAVITY.length(),
                }),
            ),
            LoadKind::Torque { value, .. } => (
                "torque",
                json!({ "torque": self.amount_json(Quantity::Moment, *value) }),
            ),
            LoadKind::Bearing { force } => (
                "bearing",
                json!({ "force": vector(force, Quantity::Force) }),
            ),
            LoadKind::Remote {
                point,
                force,
                moment,
                ..
            } => (
                "remote",
                json!({
                    "point": vector(point, Quantity::Length),
                    "force": vector(force, Quantity::Force),
                    "moment": vector(moment, Quantity::Moment),
                }),
            ),
        };
        json!({
            "id": l.id.0,
            "name": l.name,
            "type": kind,
            "suppressed": l.suppressed,
            "acts_on": self.target_data(&l.target),
            "settings": extra,
        })
    }

    /// The context paragraph: part and material, the item's own sentence, then the
    /// fixtures, loads and mesh.
    fn context(&self, item: &Item) -> String {
        let mut first = String::new();
        if let Some(part) = self.part_name() {
            first.push_str(&format!("Part: {part}. "));
        }
        first.push_str(&format!("Material: {}.", self.material_text()));
        if let Some(sentence) = &item.sentence {
            first.push(' ');
            first.push_str(sentence);
        }
        let fixtures = self.fixtures();
        let loads = self.loads();
        let fixtures_text = if fixtures.is_empty() {
            "no fixtures".to_owned()
        } else {
            let list: Vec<String> = fixtures
                .iter()
                .map(|f| format!("fixture {}", self.fixture_line(f)))
                .collect();
            list.join("; ")
        };
        let loads_text = if loads.is_empty() {
            "no loads".to_owned()
        } else {
            let list: Vec<String> = loads
                .iter()
                .map(|l| format!("load {}", self.load_line(l)))
                .collect();
            list.join("; ")
        };
        format!(
            "{first}\n{}; {}. Mesh: {}.",
            capitalise(&fixtures_text),
            loads_text,
            self.mesh_text()
        )
    }

    fn item(&self, subject: &AskSubject) -> Option<Item> {
        match subject {
            AskSubject::Part => {
                let name = self.part_name()?;
                let part = self.p.part(self.s.part?)?;
                Some(self.setup_item(
                    format!("Part: {name}"),
                    vec![
                        format!("Part: {name}"),
                        format!("Faces: {}", part.faces.len()),
                    ],
                    json!({ "kind": "part", "id": part.id.0, "file": name,
                        "faces": part.faces.len() }),
                    format!("the part '{name}'"),
                ))
            }
            AskSubject::Material => {
                let m = self.material()?;
                let text = self.material_text();
                let mut lines = vec![format!("Material: {text}")];
                lines.push(format!(
                    "Young's modulus: {}",
                    self.amount(Quantity::Stress, m.youngs_modulus)
                ));
                lines.push(format!("Poisson's ratio: {}", plain(m.poisson_ratio)));
                Some(self.setup_item(
                    format!("Material: {}", m.name),
                    lines,
                    json!({
                        "kind": "material", "id": m.id.0, "name": m.name,
                        "youngs_modulus": self.amount_json(Quantity::Stress, m.youngs_modulus),
                        "poissons_ratio": m.poisson_ratio,
                        "yield_strength": m.yield_strength
                            .map(|y| self.amount_json(Quantity::Stress, y)),
                    }),
                    match m.yield_strength {
                        Some(y) => format!(
                            "the material '{}' (yield {})",
                            m.name,
                            self.amount(Quantity::Stress, y)
                        ),
                        None => format!("the material '{}'", m.name),
                    },
                ))
            }
            AskSubject::Fixtures => {
                let list = self.fixtures();
                if list.is_empty() {
                    return None;
                }
                let lines: Vec<String> = list.iter().map(|f| self.fixture_line(f)).collect();
                let short = if list.len() == 1 {
                    "1 fixture".to_owned()
                } else {
                    format!("{} fixtures", list.len())
                };
                Some(self.setup_item(
                    format!("Fixtures: {short}"),
                    lines.iter().map(|l| format!("Fixture {l}")).collect(),
                    json!({ "kind": "fixtures",
                        "fixtures": list.iter().map(|f| self.fixture_data(f)).collect::<Vec<_>>() }),
                    format!("the fixtures ({short})"),
                ))
            }
            AskSubject::Fixture(id) => {
                let f = self
                    .fixtures()
                    .into_iter()
                    .find(|f| f.id == *id)
                    .or_else(|| {
                        self.p
                            .fixture_cells
                            .iter()
                            .flat_map(|c| c.fixtures.iter())
                            .find(|f| f.id == *id)
                    })?;
                let mut data = self.fixture_data(f);
                data["kind"] = json!("fixture");
                Some(self.setup_item(
                    format!("Fixture '{}' {}", f.name, self.fixture_text(f)),
                    vec![format!("Fixture {}", self.fixture_line(f))],
                    data,
                    format!("fixture '{}' ({})", f.name, self.fixture_text(f)),
                ))
            }
            AskSubject::Loads => {
                let list = self.loads();
                if list.is_empty() {
                    return None;
                }
                let short = if list.len() == 1 {
                    "1 load".to_owned()
                } else {
                    format!("{} loads", list.len())
                };
                Some(
                    self.setup_item(
                        format!("Loads: {short}"),
                        list.iter()
                            .map(|l| format!("Load {}", self.load_line(l)))
                            .collect(),
                        json!({ "kind": "loads",
                        "loads": list.iter().map(|l| self.load_data(l)).collect::<Vec<_>>() }),
                        format!("the loads ({short})"),
                    ),
                )
            }
            AskSubject::Load(id) => {
                let l = self.loads().into_iter().find(|l| l.id == *id).or_else(|| {
                    self.p
                        .load_cells
                        .iter()
                        .flat_map(|c| c.loads.iter())
                        .find(|l| l.id == *id)
                })?;
                let mut data = self.load_data(l);
                data["kind"] = json!("load");
                Some(self.setup_item(
                    format!("Load '{}' {}", l.name, self.load_text(l)),
                    vec![format!("Load {}", self.load_line(l))],
                    data,
                    format!("load '{}' ({})", l.name, self.load_text(l)),
                ))
            }
            AskSubject::Mesh => {
                let text = self.mesh_text();
                Some(self.setup_item(
                    format!("Mesh: {text}"),
                    vec![format!("Mesh: {text}")],
                    json!({ "kind": "mesh", "summary": text }),
                    format!("the mesh ({text})"),
                ))
            }
            AskSubject::Study => Some(Item {
                title: format!("Study: {}", self.s.name),
                lines: Vec::new(),
                data: json!({ "kind": "study" }),
                question: "Can you check my SimpleSim study '{study}'?".into(),
                sentence: None,
            }),
            AskSubject::Results {
                field,
                unit,
                spot,
                warning,
            } => {
                let name = lower_first(field);
                let (title, question, sentence) = match spot {
                    Some(sp) => {
                        let place = self.place_text(sp);
                        let word = extreme_word(field, sp);
                        let title = format!(
                            "Results: {name} {}{}",
                            self.spot_text(sp, unit),
                            place_suffix(&place)
                        );
                        let question = format!(
                            "Why is the {word}{name} {} in my SimpleSim study '{{study}}'?",
                            self.spot_text(sp, unit)
                        );
                        let sentence = format!(
                            "{} {name} {} at {}{}.",
                            capitalise(extreme_label(sp)),
                            self.spot_text(sp, unit),
                            point_text(self, sp),
                            place_suffix(&place)
                        );
                        (title, question, Some(sentence))
                    }
                    None => (
                        format!("Results: {name}"),
                        format!(
                            "Can you explain the {name} results in my SimpleSim study '{{study}}'?"
                        ),
                        None,
                    ),
                };
                let mut lines = vec![format!("Result plot: {field}")];
                if let Some(sentence) = &sentence {
                    lines.push(sentence.clone());
                }
                let mut data = json!({ "kind": "results", "plot": field, "unit": unit,
                    "value_to_watch": spot.as_ref().map(|s| self.spot_data(s, unit)) });
                if let Some(warning) = warning {
                    lines.push(format!("{warning}."));
                    data["reliability"] = json!(warning);
                }
                Some(Item {
                    title,
                    lines,
                    data,
                    question,
                    sentence,
                })
            }
            AskSubject::Warning { text } => {
                let text = text.trim();
                if text.is_empty() {
                    return None;
                }
                let bare = text.trim_end_matches('.');
                Some(Item {
                    title: format!("Warning: {bare}"),
                    lines: vec![format!("Warning shown by SimpleSim: {text}")],
                    data: json!({ "kind": "warning", "text": text }),
                    question: format!(
                        "SimpleSim shows this warning: {bare}. What does it mean and what should I change?"
                    ),
                    sentence: None,
                })
            }
            AskSubject::HotSpot {
                field,
                unit,
                rank,
                spot,
            } => {
                let name = lower_first(field);
                let place = self.place_text(spot);
                let title = format!(
                    "Hot spot {rank}: {name} {}{}",
                    self.spot_text(spot, unit),
                    place_suffix(&place)
                );
                let at = format!("at {}{}", point_text(self, spot), place_suffix(&place));
                let sentence = format!(
                    "Hot spot {rank} of the {name} plot: {} {at}.",
                    self.spot_text(spot, unit)
                );
                Some(Item {
                    title,
                    lines: vec![sentence.clone()],
                    data: json!({ "kind": "hot_spot", "plot": field, "unit": unit,
                        "rank": rank, "spot": self.spot_data(spot, unit) }),
                    question: format!(
                        "Why is the {name} {} at hot spot {rank} ({at}) in my SimpleSim study '{{study}}'?",
                        self.spot_text(spot, unit)
                    ),
                    sentence: Some(sentence),
                })
            }
        }
    }

    /// An item about the set-up: "Can you check {what} in my SimpleSim study …?".
    fn setup_item(&self, title: String, lines: Vec<String>, data: Value, what: String) -> Item {
        Item {
            title,
            lines,
            data,
            question: format!("Can you check {what} in my SimpleSim study '{{study}}'?"),
            sentence: None,
        }
    }

    /// The value of a spot as text in the project's display units ("250 MPa" becomes
    /// "36259 psi" in an inch project). A plot without a length or stress unit keeps the
    /// plot's own text ("1.66", "≥ 10").
    fn spot_text(&self, spot: &Spot, unit: &str) -> String {
        match plot_quantity(unit) {
            Some(q) => {
                let u = self.units();
                format!(
                    "{} {}",
                    plain_sig(u.to_display(q, spot.value), 4),
                    u.unit_label(q)
                )
            }
            None => spot.value_text.clone(),
        }
    }

    /// "on face 12", with "of 'Lid'" in a study with several parts.
    fn place_text(&self, spot: &Spot) -> String {
        let place = place_text(spot);
        match spot.part.and_then(|id| self.p.part(id)) {
            Some(part) if spot.face.is_some() => format!("{place} of '{}'", part.name),
            _ => place,
        }
    }

    fn spot_data(&self, spot: &Spot, unit: &str) -> Value {
        let u = self.units();
        let conv = |v: f64| u.to_display(Quantity::Length, v);
        let (value, shown_unit) = match plot_quantity(unit) {
            Some(q) => (u.to_display(q, spot.value), u.unit_label(q)),
            None => (spot.value, unit),
        };
        json!({
            "value": value,
            "unit": shown_unit,
            "text": self.spot_text(spot, unit),
            "is_lowest": spot.lowest,
            "point": {
                "x": conv(spot.point[0]), "y": conv(spot.point[1]), "z": conv(spot.point[2]),
                "unit": u.unit_label(Quantity::Length),
            },
            "part_id": spot.part.map(|p| p.0),
            "face_id": spot.face.map(|f| f.0),
            "edge_id": spot.edge.map(|e| e.0),
            "on_boundary": spot.on_boundary,
        })
    }
}

/// "the lowest " / "the highest " are left out for the factor of safety (its value to
/// watch is always the lowest): "Why is the factor of safety 0.8 …".
fn extreme_word(field: &str, spot: &Spot) -> String {
    if field.to_lowercase().starts_with("factor of safety") && spot.lowest {
        String::new()
    } else {
        format!("{} ", extreme_label(spot))
    }
}

fn extreme_label(spot: &Spot) -> &'static str {
    if spot.lowest { "lowest" } else { "highest" }
}

/// "on face 12", "inside, nearest face 12", "on edge 3", or empty.
fn place_text(spot: &Spot) -> String {
    match (spot.face, spot.edge, spot.on_boundary) {
        (Some(f), _, true) => format!("on face {}", f.0),
        (_, Some(e), true) => format!("on edge {}", e.0),
        (Some(f), _, false) => format!("inside, nearest face {}", f.0),
        (_, Some(e), false) => format!("inside, nearest edge {}", e.0),
        _ => String::new(),
    }
}

fn place_suffix(place: &str) -> String {
    if place.is_empty() {
        String::new()
    } else {
        format!(", {place}")
    }
}

/// "(40, 0, 10) mm" in display units.
fn point_text(ctx: &Ctx<'_>, spot: &Spot) -> String {
    let u = ctx.units();
    let c = |v: f64| plain(u.to_display(Quantity::Length, v));
    format!(
        "({}, {}, {}) {}",
        c(spot.point[0]),
        c(spot.point[1]),
        c(spot.point[2]),
        u.unit_label(Quantity::Length)
    )
}

/// "1 face (face 12)" / "3 faces (faces 1, 2, 3)"; long lists are cut after six.
fn ids_text(one: &str, many: &str, ids: impl Iterator<Item = impl Into<u64>>) -> String {
    let ids: Vec<u64> = ids.map(Into::into).collect();
    match ids.len() {
        0 => format!("no {many}"),
        1 => format!("1 {one} ({one} {})", ids[0]),
        n => {
            let shown: Vec<String> = ids.iter().take(6).map(u64::to_string).collect();
            let more = if n > 6 { ", …" } else { "" };
            format!("{n} {many} ({many} {}{more})", shown.join(", "))
        }
    }
}

/// "in -Z" for a vector along an axis, else "in direction (0.6, 0, -0.8)".
fn direction_text(x: f64, y: f64, z: f64) -> String {
    let len = (x * x + y * y + z * z).sqrt();
    if !(len.is_finite() && len > 0.0) {
        return "(no direction)".into();
    }
    let (ux, uy, uz) = (x / len, y / len, z / len);
    for (v, plus, minus) in [(ux, "+X", "-X"), (uy, "+Y", "-Y"), (uz, "+Z", "-Z")] {
        if v >= 1.0 - 1e-9 {
            return format!("in {plus}");
        }
        if v <= -1.0 + 1e-9 {
            return format!("in {minus}");
        }
    }
    format!(
        "in direction ({}, {}, {})",
        plain(round_to(ux, 3)),
        plain(round_to(uy, 3)),
        plain(round_to(uz, 3))
    )
}

fn round_to(v: f64, decimals: i32) -> f64 {
    let f = 10f64.powi(decimals);
    (v * f).round() / f
}

/// The kind of number behind a plot's unit: "MPa" is a stress, "mm" a length.
fn plot_quantity(unit: &str) -> Option<Quantity> {
    match unit {
        "MPa" => Some(Quantity::Stress),
        "mm" => Some(Quantity::Length),
        _ => None,
    }
}

/// A number with up to six significant figures and no trailing zeros. A non-zero value is
/// never written as 0: very small and very large ones use scientific notation.
pub fn plain(value: f64) -> String {
    plain_sig(value, 6)
}

/// Like [`plain`] with `sig` significant figures.
fn plain_sig(value: f64, sig: i32) -> String {
    if !value.is_finite() {
        return "-".into();
    }
    if value == 0.0 {
        return "0".into();
    }
    let a = value.abs();
    if !(1e-4..1e9).contains(&a) {
        let text = format!("{value:.prec$e}", prec = (sig - 1) as usize);
        return match text.split_once('e') {
            Some((m, e)) => format!("{}e{e}", trim_zeros(m)),
            None => text,
        };
    }
    let magnitude = a.log10().floor() as i32;
    let decimals = (sig - 1 - magnitude).clamp(0, 12) as usize;
    trim_zeros(&format!("{value:.decimals$}"))
}

fn trim_zeros(text: &str) -> String {
    if text.contains('.') {
        text.trim_end_matches('0').trim_end_matches('.').to_owned()
    } else {
        text.to_owned()
    }
}

fn capitalise(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(c) => c.to_uppercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    }
}

/// "Factor of safety" becomes "factor of safety"; "Von Mises stress" and names that start
/// with two capitals keep a readable form ("von Mises stress", "P1 …" unchanged).
fn lower_first(text: &str) -> String {
    let mut chars = text.chars();
    match (chars.next(), chars.next()) {
        (Some(a), Some(b)) if a.is_uppercase() && !b.is_uppercase() => {
            a.to_lowercase().collect::<String>() + &text[a.len_utf8()..]
        }
        _ => text.to_owned(),
    }
}

/// A cylindrical fixture's movement in one direction as JSON.
fn movement_json(m: &Movement, unit: &str) -> Value {
    match m {
        Movement::Free => json!("free"),
        Movement::Fixed => json!("fixed"),
        Movement::Given { value } => json!({ "value": value, "unit": unit }),
    }
}

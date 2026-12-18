//! 2D studies on the command line: the `new_study_2d` script step, the `section` command
//! and the section and edge-group lines of `info`.
//!
//! The mesh crate cuts the shape out of the part (that needs Gmsh); the project change
//! itself is the core `Command::NewStudy2d`, so one undo removes the section and the study.

use serde::Deserialize;
use simplesim_core::model::{
    Dimension, EdgeKind, InPlaneAxes, Part, Project, Section, SectionEdge, SectionSource,
};
use simplesim_core::{Axis, Command, DisplayUnits, FaceId, PartId, Quantity, Session, Vec3};

/// The `new_study_2d` script step.
///
/// ```json
/// { "step": "new_study_2d", "name": "Tube", "dimension": { "type": "axisymmetric" },
///   "part": 1, "section_name": "Wall", "axis": "z" }
/// ```
#[derive(Debug, Deserialize)]
pub struct NewStudy2dStep {
    /// Study name.
    pub name: String,
    /// Plane stress (with thickness), plane strain or axisymmetric.
    pub dimension: Dimension,
    /// The part (its id, as listed by `info`).
    pub part: u64,
    /// Name of the new section. Defaults to "Section 1".
    #[serde(default)]
    pub section_name: Option<String>,
    /// How the shape is cut: `{"type": "plane", "origin": .., "normal": ..}` or
    /// `{"type": "flat_face", "face": N}`. Axisymmetric studies may leave it out: the
    /// upright plane through the axis is used.
    #[serde(default)]
    pub source: Option<SectionSource>,
    /// In-plane axes. Left out: the same suggestion the app makes.
    #[serde(default)]
    pub axes: Option<InPlaneAxes>,
    /// The symmetry axis (axisymmetric only).
    #[serde(default)]
    pub axis: Option<AxisSpec>,
}

/// How a script names the symmetry axis.
#[derive(Debug, Deserialize)]
#[serde(untagged)]
pub enum AxisSpec {
    /// `"x"`, `"y"` or `"z"`: the world axis through the origin.
    World(String),
    /// `{"face": N}`: the axis of a round face of the part.
    Face {
        /// Face number.
        face: u32,
    },
    /// `{"edge": N}`: a straight CAD edge of the part (see `measure <file> list`).
    Edge {
        /// Edge number.
        edge: u32,
    },
}

/// Turns the script's axis words into a line in space, or says in plain English what is
/// wrong.
fn resolve_axis(spec: &AxisSpec, part: &Part) -> Result<Axis, String> {
    let line = |origin: Vec3, direction: Vec3| Axis { origin, direction };
    match spec {
        AxisSpec::World(name) => {
            let direction = match name.to_ascii_lowercase().as_str() {
                "x" => Vec3::new(1.0, 0.0, 0.0),
                "y" => Vec3::new(0.0, 1.0, 0.0),
                "z" => Vec3::new(0.0, 0.0, 1.0),
                _ => {
                    return Err(format!(
                        "'{name}' is not an axis. Use \"x\", \"y\" or \"z\", or {{\"face\": N}} for a round face, or {{\"edge\": N}} for a straight edge."
                    ));
                }
            };
            Ok(line(Vec3::new(0.0, 0.0, 0.0), direction))
        }
        AxisSpec::Face { face } => {
            let found = part.faces.iter().find(|f| f.id == FaceId(*face));
            let found = found.ok_or_else(|| format!("This part has no face number {face}."))?;
            found.axis.ok_or_else(|| {
                format!("Face {face} is not round, so it has no axis to spin around.")
            })
        }
        AxisSpec::Edge { edge } => {
            let topology = simplesim_mesh::topology(part).map_err(|e| e.to_string())?;
            let found = topology
                .edges
                .iter()
                .find(|e| e.id == *edge)
                .ok_or_else(|| format!("This part has no edge number {edge}."))?;
            let (first, last) = (found.points.first(), found.points.last());
            match (found.kind, first, last) {
                (simplesim_mesh::EdgeKind::Line, Some(a), Some(b)) => Ok(line(
                    Vec3::new(a[0], a[1], a[2]),
                    Vec3::new(b[0] - a[0], b[1] - a[1], b[2] - a[2]),
                )),
                _ => Err(format!(
                    "Edge {edge} is not straight, so it cannot be the axis."
                )),
            }
        }
    }
}

/// Cuts the shape, then adds the section and the study as one undo step. Returns the
/// description and the created ids (section, study, material cell, mesh cell, fixture
/// cell, load cell), plus the notes the mesher wants the user to read.
pub fn apply_new_study_2d(
    session: &mut Session,
    step: NewStudy2dStep,
) -> Result<(String, Vec<u64>, Vec<String>), String> {
    if !step.dimension.is_2d() {
        return Err(
            "A 2D study needs a 2D type: plane stress, plane strain or axisymmetric.".into(),
        );
    }
    let part = session
        .project()
        .part(PartId(step.part))
        .ok_or_else(|| format!("This project has no part number {}.", step.part))?
        .clone();
    let axisymmetric = matches!(step.dimension, Dimension::Axisymmetric);
    let axis = match (&step.axis, axisymmetric) {
        (Some(spec), true) => Some(resolve_axis(spec, &part)?),
        (None, true) => {
            return Err(
                "An axisymmetric study needs the axis it spins around: add \"axis\": \"x\", \"y\", \"z\", {\"face\": N} or {\"edge\": N}."
                    .into(),
            );
        }
        (Some(_), false) => {
            return Err("Only an axisymmetric study has an axis. Remove \"axis\".".into());
        }
        (None, false) => None,
    };
    let source = match (step.source, &axis) {
        (Some(source), _) => source,
        (None, Some(axis)) => simplesim_mesh::plane_from_axis(axis)
            .ok_or_else(|| "The axis has no direction.".to_string())?,
        (None, None) => {
            return Err(
                "Say where to cut: add \"source\": {\"type\": \"plane\", \"origin\": .., \"normal\": ..} or {\"type\": \"flat_face\", \"face\": N}."
                    .into(),
            );
        }
    };
    let axes = match step.axes {
        Some(axes) => axes,
        None => simplesim_mesh::suggest_axes(&part, &source, axis.as_ref())
            .map_err(|e| e.to_string())?,
    };
    let shape = simplesim_mesh::section_shape(&part, &source, &axes, axis.as_ref())
        .map_err(|e| e.to_string())?;
    let command = Command::NewStudy2d {
        name: step.name,
        dimension: step.dimension,
        part: part.id,
        section_name: step.section_name.unwrap_or_else(|| "Section 1".into()),
        source,
        axes,
        axis,
        edges: shape.edges,
    };
    let outcome = session.apply(command).map_err(|e| e.to_string())?;
    Ok((outcome.description, outcome.created, shape.notes))
}

/// Plain word for the shape of an edge.
fn kind_words(kind: EdgeKind) -> &'static str {
    match kind {
        EdgeKind::Line => "straight",
        EdgeKind::Arc => "arc",
        EdgeKind::Other => "curved",
    }
}

/// A length in display units. Rounding noise below a billionth of a millimetre (for
/// example -4.9e-15) is shown as 0.
fn length(units: DisplayUnits, v: f64) -> String {
    let v = if v.abs() < 1e-9 { 0.0 } else { v };
    simplesim_mesh::with_unit(units, Quantity::Length, v)
}

/// The lines that list the edges of a section: number, shape, length and midpoint, in
/// display units.
pub fn edge_lines(section: &Section, units: DisplayUnits, indent: &str) -> String {
    use std::fmt::Write as _;
    let mut text = String::new();
    if section.edges.is_empty() {
        let _ = writeln!(text, "{indent}(edges not known yet)");
    }
    for edge in section.edges.iter() {
        let _ = writeln!(text, "{indent}{}", edge_line(edge, units));
    }
    text
}

fn edge_line(edge: &SectionEdge, units: DisplayUnits) -> String {
    let m = edge.midpoint;
    format!(
        "edge {} ({}), length {}, middle at ({}, {}, {})",
        edge.id.0,
        kind_words(edge.kind),
        length(units, edge.length),
        length(units, m.x),
        length(units, m.y),
        length(units, m.z)
    )
}

/// The sections, their edges and the edge groups, for `info`. Empty when there are none.
pub fn info_lines(project: &Project) -> String {
    use std::fmt::Write as _;
    let mut text = String::new();
    if project.sections.is_empty() {
        return text;
    }
    let _ = writeln!(text, "Sections (2D shapes):");
    for section in &project.sections {
        let part = project
            .part(section.part)
            .map_or_else(|| "unknown part".to_string(), |p| format!("'{}'", p.name));
        let how = match &section.source {
            SectionSource::Plane { .. } => "cut by a plane".to_string(),
            SectionSource::FlatFace { face } => format!("flat face {}", face.0),
        };
        let spin = if section.axis.is_some() {
            ", spun around an axis"
        } else {
            ""
        };
        let _ = writeln!(
            text,
            "  {}: {} (of {part}, {how}{spin})",
            section.id, section.name
        );
        text.push_str(&edge_lines(section, project.display_units, "     "));
        for group in project
            .edge_groups
            .iter()
            .filter(|g| g.section == section.id)
        {
            let ids: Vec<String> = group.edges.iter().map(|e| e.0.to_string()).collect();
            let _ = writeln!(
                text,
                "     Edge group {}: '{}' = edges {}",
                group.id,
                group.name,
                ids.join(", ")
            );
        }
    }
    text
}

/// Finds a section by name, or by its id number.
pub fn find_section<'a>(project: &'a Project, word: &str) -> Result<&'a Section, String> {
    let by_id = word.parse::<u64>().ok();
    project
        .sections
        .iter()
        .find(|s| s.name == word || by_id == Some(s.id.0))
        .ok_or_else(|| {
            let names: Vec<String> = project
                .sections
                .iter()
                .map(|s| format!("'{}'", s.name))
                .collect();
            if names.is_empty() {
                format!("This project has no section called '{word}' (it has no 2D shapes yet).")
            } else {
                format!(
                    "This project has no section called '{word}'. It has: {}.",
                    names.join(", ")
                )
            }
        })
}

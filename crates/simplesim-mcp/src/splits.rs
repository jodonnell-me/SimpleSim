//! Split lines and split points for the command line and MCP (issues #327, #333). The
//! caller gives only the split; the pieces are worked out by the CAD library through
//! `simplesim_mesh::split`, the same code the window uses, and each change is one
//! [`Command`]. Lengths are in mm.

use std::fmt::Write as _;

use serde_json::{Value, json};
use simplesim_core::model::Project;
use simplesim_core::split::{SplitLineKind, SplitPointPlace};
use simplesim_core::{Command, DisplayUnits, PartId, Quantity, SectionId, SplitId, Vec3};
use simplesim_mesh::{split, with_unit};

/// The first free name "`stem` N".
fn free_name(project: &Project, stem: &str) -> String {
    let taken: Vec<&str> = project
        .parts
        .iter()
        .flat_map(|p| p.split_lines.iter().map(|l| l.name.as_str()))
        .chain(
            project
                .sections
                .iter()
                .flat_map(|s| s.split_points.iter().map(|x| x.name.as_str())),
        )
        .collect();
    let mut n = 1;
    loop {
        let name = format!("{stem} {n}");
        if !taken.contains(&name.as_str()) {
            return name;
        }
        n += 1;
    }
}

/// The command that adds a split line. `part` may be left out when the project has one
/// part; `name` gets "Split line N" when left out.
pub fn add_line_command(
    project: &Project,
    part: Option<u64>,
    name: Option<&str>,
    kind: SplitLineKind,
) -> Result<Command, String> {
    let part = match (part, project.parts.as_slice()) {
        (Some(id), _) => PartId(id),
        (None, [only]) => only.id,
        (None, _) => return Err("Say which part: \"part\" is its id.".into()),
    };
    let name = name.map_or_else(|| free_name(project, "Split line"), str::to_string);
    split::add_line(project, part, &name, kind).map_err(|e| e.to_string())
}

/// The command that adds a split point to an edge of a 2D shape. `section` may be left out
/// when the project has one section.
pub fn add_point_command(
    project: &Project,
    section: Option<u64>,
    name: Option<&str>,
    place: SplitPointPlace,
) -> Result<Command, String> {
    let section = match (section, project.sections.as_slice()) {
        (Some(id), _) => SectionId(id),
        (None, [only]) => only.id,
        (None, _) => return Err("Say which 2D shape: \"section\" is its id.".into()),
    };
    let name = name.map_or_else(|| free_name(project, "Split point"), str::to_string);
    split::add_point(project, section, &name, place).map_err(|e| e.to_string())
}

/// The command that changes how split line `id` divides.
pub fn update_line_command(
    project: &Project,
    id: u64,
    kind: SplitLineKind,
) -> Result<Command, String> {
    split::update_line(project, SplitId(id), kind).map_err(|e| e.to_string())
}

/// The command that moves split point `id`.
pub fn update_point_command(
    project: &Project,
    id: u64,
    place: SplitPointPlace,
) -> Result<Command, String> {
    split::update_point(project, SplitId(id), place).map_err(|e| e.to_string())
}

/// The command that deletes the split line or split point `id`.
pub fn delete_command(project: &Project, id: u64) -> Result<Command, String> {
    let id = SplitId(id);
    if project.split_line(id).is_some() {
        split::delete_line(project, id).map_err(|e| e.to_string())
    } else if project.split_point(id).is_some() {
        split::delete_point(project, id).map_err(|e| e.to_string())
    } else {
        Err(format!(
            "There is no split line or split point with id {}.",
            id.0
        ))
    }
}

/// Refuses a split command written out by hand: its pieces must come from the CAD library,
/// never from the caller. `instead` names what to use.
pub fn refuse_written_pieces(command: &Command, instead: &str) -> Result<(), String> {
    if matches!(
        command,
        Command::AddSplitLine { .. }
            | Command::UpdateSplitLine { .. }
            | Command::DeleteSplitLine { .. }
            | Command::AddSplitPoint { .. }
            | Command::UpdateSplitPoint { .. }
            | Command::DeleteSplitPoint { .. }
    ) {
        return Err(format!(
            "Split lines cannot be given as commands, because SimpleSim works out the pieces \
             itself. Use {instead}."
        ));
    }
    Ok(())
}

/// One sentence for each load, fixture or other item that will need faces or edges picked
/// again after `command` (empty for other commands and when nothing is lost).
pub fn needs_picking(project: &Project, command: &Command) -> Vec<String> {
    simplesim_core::split::plan(project, command).map_or_else(|_| Vec::new(), |c| c.lines)
}

fn kind_words(kind: &SplitLineKind) -> &'static str {
    match kind {
        SplitLineKind::Plane { .. } => "plane cut",
        SplitLineKind::Circle { .. } => "circle",
        SplitLineKind::Line { .. } => "line between two points",
        SplitLineKind::Offset { .. } => "offset from an edge",
    }
}

fn point_words(units: DisplayUnits, p: Vec3) -> String {
    let c = |v: f64| {
        with_unit(
            units,
            Quantity::Length,
            if v.abs() < 1e-9 { 0.0 } else { v },
        )
    };
    format!("X {}, Y {}, Z {}", c(p.x), c(p.y), c(p.z))
}

/// The split lines and points with their pieces, in the project's display units. Empty
/// when nothing is split.
pub fn text(project: &Project) -> String {
    let units = project.display_units;
    let mut out = String::new();
    for part in project.parts.iter().filter(|p| !p.split_lines.is_empty()) {
        let _ = writeln!(out, "Split lines of part {} ({}):", part.id, part.name);
        for line in &part.split_lines {
            let _ = writeln!(
                out,
                "  {}: {} ({})",
                line.id.0,
                line.name,
                kind_words(&line.kind)
            );
        }
        for whole in part.whole_faces() {
            for piece in part.pieces_of(whole.id).unwrap_or_default() {
                let Some(f) = part.faces.iter().find(|f| f.id == piece) else {
                    continue;
                };
                let _ = writeln!(
                    out,
                    "  Face {}: piece of face {}, area {}, centre {}",
                    f.id.0,
                    whole.id.0,
                    with_unit(units, Quantity::Area, f.area),
                    point_words(units, f.centroid)
                );
            }
        }
    }
    for section in project
        .sections
        .iter()
        .filter(|s| !s.split_points.is_empty())
    {
        let _ = writeln!(
            out,
            "Split points of 2D shape {} ({}):",
            section.id, section.name
        );
        for point in &section.split_points {
            let _ = writeln!(
                out,
                "  {}: {} (on edge {})",
                point.id.0, point.name, point.place.edge.0
            );
        }
        for whole in section.whole_edges() {
            for piece in section.pieces_of(whole.id).unwrap_or_default() {
                let Some(e) = section.edges.iter().find(|e| e.id == piece) else {
                    continue;
                };
                let _ = writeln!(
                    out,
                    "  Edge {}: piece of edge {}, length {}, middle {}",
                    e.id.0,
                    whole.id.0,
                    with_unit(units, Quantity::Length, e.length),
                    point_words(units, e.midpoint)
                );
            }
        }
    }
    out
}

/// The same as [`text`] for programs: lines, points and pieces with mm values.
pub(crate) fn json(project: &Project) -> Value {
    let point = |p: Vec3| json!({"x": p.x, "y": p.y, "z": p.z});
    let lines: Vec<Value> = project
        .parts
        .iter()
        .flat_map(|part| {
            part.split_lines.iter().map(
                move |l| json!({"id": l.id.0, "name": l.name, "part": part.id.0, "kind": l.kind}),
            )
        })
        .collect();
    let faces: Vec<Value> = project
        .parts
        .iter()
        .flat_map(|part| {
            part.whole_faces().iter().flat_map(move |whole| {
                part.pieces_of(whole.id)
                    .unwrap_or_default()
                    .into_iter()
                    .filter_map(move |id| part.faces.iter().find(|f| f.id == id))
                    .map(move |f| {
                        json!({"face": f.id.0, "parent_face": whole.id.0, "part": part.id.0,
                               "area_mm2": f.area, "centre_mm": point(f.centroid)})
                    })
            })
        })
        .collect();
    let points: Vec<Value> = project
        .sections
        .iter()
        .flat_map(|s| {
            s.split_points.iter().map(
                move |p| json!({"id": p.id.0, "name": p.name, "section": s.id.0, "place": p.place}),
            )
        })
        .collect();
    let edges: Vec<Value> = project
        .sections
        .iter()
        .flat_map(|s| {
            s.whole_edges().iter().flat_map(move |whole| {
                s.pieces_of(whole.id)
                    .unwrap_or_default()
                    .into_iter()
                    .filter_map(move |id| s.edges.iter().find(|e| e.id == id))
                    .map(move |e| {
                        json!({"edge": e.id.0, "parent_edge": whole.id.0, "section": s.id.0,
                               "length_mm": e.length, "middle_mm": point(e.midpoint)})
                    })
            })
        })
        .collect();
    json!({
        "split_lines": lines,
        "face_pieces": faces,
        "split_points": points,
        "edge_pieces": edges,
    })
}

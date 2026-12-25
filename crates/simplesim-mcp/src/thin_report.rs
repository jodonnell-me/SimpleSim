//! Shells and beams as data and text: what `project_info` and the command line's `info` list,
//! and the numbers of a run per sheet and per beam. Every warning and note is given whole.
//! Values are in the project's display units.

use std::fmt::Write as _;

use serde_json::{Value, json};
use simplesim_core::beams::{Beam, BeamFrame};
use simplesim_core::run::RunResults;
use simplesim_core::thin_results::{
    BeamForces, BeamResult, FrameResult, PlaceOn, SheetSide, ShellResult, StressPlace, ThinResults,
};
use simplesim_core::{BeamId, Project, Quantity, StudyId};

use crate::tools::{Reader, ToolResult, present, study_id, study_schema, tool};
use crate::units::{shown, shown_vec};

const SIDES: [SheetSide; 3] = [SheetSide::Top, SheetSide::Middle, SheetSide::Bottom];

const FORCES: [(&str, Quantity); 6] = [
    ("pull", Quantity::Force),
    ("shear_y", Quantity::Force),
    ("shear_z", Quantity::Force),
    ("torque", Quantity::Moment),
    ("bending_y", Quantity::Moment),
    ("bending_z", Quantity::Moment),
];

/// What the signs of the forces inside a beam mean (see `simplesim_core::thin_results`).
pub const BEAM_SIGNS: &str = "Beam forces are what the part of the beam beyond a cut (towards end \
    b) puts on the part before it (towards end a), at the middle of the section's area. The beam's \
    own axes: x runs from end a to end b, y is the section's first axis, z is at right angles to \
    both (z = x \u{00d7} y). A pull above zero stretches the beam; below zero it is pressed \
    together. Shear y and shear z are the forces along y and z. Torque, bending y and bending z are \
    moments about x, y and z by the right-hand rule. A bending y above zero pulls the side of the \
    section at z above zero and presses the other side. A bending z above zero presses the side \
    at y above zero and pulls the other side. Two places at the same distance along a beam are the \
    two sides of a step, where something acts on it: first before it, then after it.";

/// Numbers of a section's sizes (mm) as shown values; the type stays text.
fn shown_sizes(project: &Project, sizes: Value) -> Value {
    let Value::Object(map) = sizes else {
        return Value::Null;
    };
    (map.into_iter())
        .map(|(key, v)| {
            let v = v
                .as_f64()
                .map_or(v, |mm| shown(project.display_units, Quantity::Length, mm));
            (key, v)
        })
        .collect::<serde_json::Map<_, _>>()
        .into()
}

fn section_name(project: &Project, b: &Beam) -> Option<String> {
    (b.section.and_then(|s| project.cross_section(s))).map(|s| s.name.clone())
}

fn frame_data(project: &Project, f: &BeamFrame) -> Value {
    let u = project.display_units;
    json!({
        "id": f.id.0,
        "name": f.name,
        "from_file": f.source.as_ref().map(|s| s.step.file_name.clone()),
        "points": f.points.iter().map(|p| json!({"id": p.id.0,
            "position": shown_vec(u, Quantity::Length, p.position.to_array())}))
            .collect::<Vec<_>>(),
        "beams": f.beams.iter().map(|b| json!({"id": b.id.0, "a": b.a.0, "b": b.b.0,
            "length": f.length(b).map(|l| shown(u, Quantity::Length, l)),
            "section": b.section.map(|s| s.0),
            "section_name": section_name(project, b),
            "direction": b.direction.map(|d| json!({"x": d.x, "y": d.y, "z": d.z})),
            "hinge_a": b.hinge_a, "hinge_b": b.hinge_b}))
            .collect::<Vec<_>>(),
    })
}

/// Adds the shells, frames and cross-sections to the data of `project_info`. A project
/// without any of them stays as it was.
pub(crate) fn add_project_data(project: &Project, data: &mut Value) {
    let u = project.display_units;
    if let Some(parts) = data["parts"].as_array_mut() {
        for row in parts {
            let shell = (project.parts.iter())
                .find(|p| row["id"] == p.id.0)
                .and_then(|p| p.shell.as_ref());
            let Some(s) = shell else { continue };
            let faces: Vec<Value> = (s.faces.iter())
                .map(|f| {
                    json!({"face": f.face.0,
                        "thickness": f.thickness().map(|t| shown(u, Quantity::Length, t)),
                        "typed": f.typed.is_some(),
                        "position": format!("{:?}", s.position(f)).to_lowercase()})
                })
                .collect();
            row["shell"] =
                json!({"faces": faces, "edges": s.edges.iter().map(|e| e.0).collect::<Vec<_>>()});
        }
    }
    if let Some(studies) = data["studies"].as_array_mut() {
        for row in studies {
            let study = (project.studies.iter()).find(|s| row["id"] == s.id.0);
            if let Some(study) = study.filter(|s| !s.frames().is_empty()) {
                row["frames"] = json!(study.frames().iter().map(|f| f.0).collect::<Vec<_>>());
            }
        }
    }
    if !project.frames.is_empty() {
        data["frames"] = json!(
            project
                .frames
                .iter()
                .map(|f| frame_data(project, f))
                .collect::<Vec<_>>()
        );
    }
    if !project.cross_sections.is_empty() {
        data["cross_sections"] = json!(
            (project.cross_sections.iter())
                .map(|c| {
                    json!({"id": c.id.0, "name": c.name, "kind": c.shape.label(),
                        "sizes": shown_sizes(project,
                            serde_json::to_value(c.shape).unwrap_or(Value::Null))})
                })
                .collect::<Vec<_>>()
        );
    }
}

/// The lines `info` prints about shells, frames and cross-sections; empty without any.
pub fn info_lines(project: &Project) -> String {
    let u = project.display_units;
    let len = |v: f64| u.value_text(Quantity::Length, v);
    let mut text = String::new();
    let shells: Vec<_> = (project.parts.iter())
        .filter_map(|p| Some((p, p.shell.as_ref()?)))
        .collect();
    if !shells.is_empty() {
        let _ = writeln!(text, "Shells:");
        for (p, s) in shells {
            let faces: Vec<String> = (s.faces.iter())
                .map(|f| {
                    let thickness = match (f.typed, f.measured) {
                        (Some(t), Some(m)) => {
                            format!("{} typed (measured {})", len(t), len(m))
                        }
                        (Some(t), None) => format!("{} typed", len(t)),
                        (None, Some(m)) => format!("{} measured", len(m)),
                        (None, None) => "has no thickness".into(),
                    };
                    let position = format!("{:?}", s.position(f)).to_lowercase();
                    format!(
                        "face {} {thickness}, the surface is the {position} of the sheet",
                        f.face.0
                    )
                })
                .collect();
            let _ = writeln!(text, "  {}: {}", p.name, faces.join("; "));
        }
    }
    if !project.frames.is_empty() {
        let _ = writeln!(text, "Frames of beams:");
        for f in &project.frames {
            let _ = writeln!(text, "  {}: {}", f.id.0, f.name);
            for p in &f.points {
                let [x, y, z] = p
                    .position
                    .to_array()
                    .map(|v| u.to_display(Quantity::Length, v));
                let _ = writeln!(
                    text,
                    "    point {}: ({x}, {y}, {z}) {}",
                    p.id.0,
                    u.unit_label(Quantity::Length)
                );
            }
            for b in &f.beams {
                let _ = writeln!(
                    text,
                    "    beam {}: points {} to {}, {}{}{}",
                    b.id.0,
                    b.a.0,
                    b.b.0,
                    section_name(project, b).unwrap_or_else(|| "no cross-section".into()),
                    if b.hinge_a { ", hinge at a" } else { "" },
                    if b.hinge_b { ", hinge at b" } else { "" },
                );
            }
        }
    }
    if !project.cross_sections.is_empty() {
        let _ = writeln!(text, "Cross-sections:");
        for c in &project.cross_sections {
            let sizes = serde_json::to_value(c.shape).unwrap_or(Value::Null);
            let sizes: Vec<String> = (sizes.as_object().into_iter().flatten())
                .filter_map(|(key, v)| Some(format!("{key} {}", len(v.as_f64()?))))
                .collect();
            let _ = writeln!(
                text,
                "  {}: {} ({}): {}",
                c.id.0,
                c.name,
                c.shape.label(),
                sizes.join(", ")
            );
        }
    }
    text
}

fn place_data(project: &Project, p: &StressPlace) -> Value {
    let u = project.display_units;
    let on = match p.on {
        PlaceOn::Solid { part, .. } => json!({"part": part.0}),
        PlaceOn::Sheet {
            part, face, side, ..
        } => json!({"part": part.0, "face": face.0, "side": side.label()}),
        PlaceOn::Beam {
            frame,
            beam,
            at,
            section,
        } => json!({"frame": frame.0, "beam": beam.0,
            "from_end_a": shown(u, Quantity::Length, at),
            "section_y": shown(u, Quantity::Length, section[0]),
            "section_z": shown(u, Quantity::Length, section[1])}),
    };
    json!({"value": shown(u, Quantity::Stress, p.value),
        "position": shown_vec(u, Quantity::Length, p.position), "on": on})
}

/// The highest von Mises stress of a shell at one side, with its face.
fn highest_at(s: &ShellResult, side: SheetSide) -> Option<(f64, u32, usize)> {
    (s.values.iter())
        .map(|v| (v.von_mises(side), v.face.0, v.node))
        .max_by(|a, b| a.0.total_cmp(&b.0))
}

fn forces_data(project: &Project, f: &BeamForces) -> Value {
    let u = project.display_units;
    let mut out = json!({});
    for ((name, q), value) in FORCES.into_iter().zip(f.list()) {
        out[name] = shown(u, q, value);
    }
    out
}

fn beam_data(project: &Project, f: &FrameResult, b: &BeamResult) -> Value {
    let u = project.display_units;
    let s = &b.highest_stress;
    let mut ranges = json!({});
    for ((name, q), r) in FORCES.into_iter().zip(b.ranges) {
        ranges[name] = json!({
            "smallest": shown(u, q, r.smallest),
            "smallest_at": shown(u, Quantity::Length, r.smallest_at),
            "largest": shown(u, q, r.largest),
            "largest_at": shown(u, Quantity::Length, r.largest_at),
        });
    }
    let end = |x: Option<&simplesim_core::thin_results::BeamStation>| {
        x.map(|x| forces_data(project, &x.forces))
    };
    json!({
        "beam": b.beam.0,
        "section": f.sections.get(b.section).map(|s| s.name.clone()),
        "length": shown(u, Quantity::Length, b.length),
        "forces_at_end_a": end(b.stations.first()),
        "forces_at_end_b": end(b.stations.last()),
        "forces_along": ranges,
        "highest_stress": {
            "von_mises": shown(u, Quantity::Stress, s.von_mises),
            "from_end_a": shown(u, Quantity::Length, s.at),
            "section_y": shown(u, Quantity::Length, s.section[0]),
            "section_z": shown(u, Quantity::Length, s.section[1]),
            "along_beam": shown(u, Quantity::Stress, s.along),
            "shear_y": shown(u, Quantity::Stress, s.shear[0]),
            "shear_z": shown(u, Quantity::Stress, s.shear[1]),
            "in_inside_corner": s.in_corner,
        },
        "factor_of_safety": b.lowest_factor_of_safety,
    })
}

/// The numbers of a run per part, frame, sheet and beam, with every warning and note.
/// `"warnings"` are those that Simple mode shows too.
pub fn results_data(project: &Project, t: &ThinResults) -> Value {
    let u = project.display_units;
    let items: Vec<Value> = (t.items.iter())
        .map(|i| {
            json!({"name": i.name, "material": i.material,
            "mass": shown(u, Quantity::Mass, i.mass),
            "highest_stress": i.highest_stress.map(|p| place_data(project, &p)),
            "highest_stress_away_from_joints_and_connectors":
                i.highest_stress_elsewhere.map(|p| place_data(project, &p)),
            "lowest_factor_of_safety": i.lowest_factor_of_safety,
            "largest_displacement": i.largest_displacement.map(|d| {
                json!({"value": shown(u, Quantity::Length, d.value),
                    "position": shown_vec(u, Quantity::Length, d.position)})
            })})
        })
        .collect();
    let shells: Vec<Value> = (t.shells.iter())
        .map(|s| {
            let mut sides = json!({});
            for side in SIDES {
                if let Some((value, face, _)) = highest_at(s, side) {
                    sides[side.label()] =
                        json!({"von_mises": shown(u, Quantity::Stress, value), "face": face});
                }
            }
            let both = s.highest().map(|v| {
                let (side, value) = v.highest();
                json!({"von_mises": shown(u, Quantity::Stress, value),
                    "side": side.label(), "face": v.face.0,
                    "thickness": shown(u, Quantity::Length, v.thickness)})
            });
            json!({"part": s.part.0, "name": project.part_name(s.part),
                "area": shown(u, Quantity::Area, s.area),
                "highest_of_both_sides": both,
                "highest_von_mises_by_side": sides})
        })
        .collect();
    let frames: Vec<Value> = (t.frames.iter())
        .map(|f| {
            json!({"frame": f.frame.0,
                "name": project.frame(f.frame).map(|x| x.name.clone()),
                "beam_with_highest_stress": f.highest().map(|b| b.beam.0),
                "beams": f.beams.iter().map(|b| beam_data(project, f, b)).collect::<Vec<_>>()})
        })
        .collect();
    json!({
        "warnings": t.simple_mode_warnings(),
        "other_warnings": other_warnings(t),
        "items": items,
        "shells": shells,
        "frames": frames,
        "notes": t.notes,
        "signs": BEAM_SIGNS,
    })
}

/// Stress warnings and soft corners too small for Simple mode.
fn other_warnings(t: &ThinResults) -> Vec<&str> {
    let stress = t.warnings.iter().filter(|w| !w.in_simple_mode());
    let corners = t.soft_corners.iter().filter(|c| !c.in_simple_mode());
    stress
        .map(|w| w.text.as_str())
        .chain(corners.map(|c| c.text.as_str()))
        .collect()
}

/// [`results_data`] as lines of text. The notes are not repeated: they are in
/// `FeMesh::notes`, which every result text prints. The warnings are, so that they stand out.
pub fn results_lines(project: &Project, t: &ThinResults) -> String {
    let u = project.display_units;
    let val = |q: Quantity, v: f64| format!("{:.6} {}", u.to_display(q, v), u.unit_label(q));
    let fos = |v: Option<f64>| v.map_or("not available".into(), |f| format!("{f:.3}"));
    let mut text = String::new();
    for w in t.simple_mode_warnings() {
        let _ = writeln!(text, "WARNING: {w}");
    }
    let _ = writeln!(text, "Shells and beams (display units):");
    for i in &t.items {
        let _ = writeln!(
            text,
            "  {} ({}): mass {}; highest von Mises {}; lowest factor of safety {}; largest \
             displacement {}",
            i.name,
            i.material,
            val(Quantity::Mass, i.mass),
            i.highest_stress
                .map_or("none".into(), |p| val(Quantity::Stress, p.value)),
            fos(i.lowest_factor_of_safety),
            i.largest_displacement
                .map_or("none".into(), |d| val(Quantity::Length, d.value)),
        );
    }
    for s in &t.shells {
        let _ = writeln!(
            text,
            "Shell stress of {} (highest von Mises):",
            project.part_name(s.part)
        );
        for side in SIDES {
            if let Some((value, face, _)) = highest_at(s, side) {
                let _ = writeln!(
                    text,
                    "  {}: {} (face {face})",
                    side.label(),
                    val(Quantity::Stress, value)
                );
            }
        }
        if let Some(v) = s.highest() {
            let (side, value) = v.highest();
            let _ = writeln!(
                text,
                "  Higher of both sides: {} ({} of face {})",
                val(Quantity::Stress, value),
                side.label(),
                v.face.0
            );
        }
    }
    if !t.frames.is_empty() {
        let _ = writeln!(text, "{BEAM_SIGNS}");
    }
    for f in &t.frames {
        let name = project.frame(f.frame).map_or("?", |x| x.name.as_str());
        let _ = writeln!(text, "Beams of {name}:");
        for b in &f.beams {
            let _ = writeln!(
                text,
                "  Beam {}: length {}; highest von Mises {} at {} from end a; factor of safety {}",
                b.beam.0,
                val(Quantity::Length, b.length),
                val(Quantity::Stress, b.highest_stress.von_mises),
                val(Quantity::Length, b.highest_stress.at),
                fos(b.lowest_factor_of_safety)
            );
            for (end, station) in [("a", b.stations.first()), ("b", b.stations.last())] {
                if let Some(x) = station {
                    let _ = writeln!(
                        text,
                        "    At end {end}: {}",
                        forces_line(project, &x.forces)
                    );
                }
            }
        }
    }
    for w in other_warnings(t) {
        let _ = writeln!(text, "Warning: {w}");
    }
    text
}

fn forces_line(project: &Project, f: &BeamForces) -> String {
    let u = project.display_units;
    let parts: Vec<String> = (FORCES.into_iter().zip(f.list()))
        .map(|((name, q), v)| {
            format!(
                "{} {:.6} {}",
                name.replace('_', " "),
                u.to_display(q, v),
                u.unit_label(q)
            )
        })
        .collect();
    parts.join(", ")
}

/// The values along one beam of the last run of `study`.
fn beam_of(
    results: &RunResults,
    frame: simplesim_core::FrameId,
    beam: BeamId,
) -> Result<(&FrameResult, &BeamResult), String> {
    let f = (results.thin.as_ref().and_then(|t| t.frame(frame)))
        .ok_or("Those beams are not in this study's results.")?;
    let b = f
        .beam(beam)
        .ok_or_else(|| format!("There is no beam {} in those beams.", beam.0))?;
    Ok((f, b))
}

/// The stations of one beam as text (command line).
pub fn beam_lines(
    project: &Project,
    results: &RunResults,
    frame: &str,
    beam: u32,
) -> Result<String, String> {
    let named = frame
        .parse::<u64>()
        .map_or_else(|_| Value::from(frame), Value::from);
    let frame = crate::thin_tools::frame_of(project, &json!({"frame": named}))?;
    let (_, b) = beam_of(results, frame.id, BeamId(beam))?;
    let u = project.display_units;
    let mut text = format!(
        "{BEAM_SIGNS}\nBeam {beam} of {} (from end a):\n",
        frame.name
    );
    for s in &b.stations {
        let _ = writeln!(
            text,
            "  {:.6} {}: highest von Mises {:.6} {}; {}",
            u.to_display(Quantity::Length, s.at),
            u.unit_label(Quantity::Length),
            u.to_display(Quantity::Stress, s.von_mises),
            u.unit_label(Quantity::Stress),
            forces_line(project, &s.forces)
        );
    }
    Ok(text)
}

/// The `beam_results` tool.
pub(crate) fn beam_results(state: &dyn Reader, args: &Value) -> ToolResult {
    crate::thin_tools::check_call("beam_results", args)?;
    let project = state.project();
    let study: StudyId = study_id(project, args)?;
    let frame = crate::thin_tools::frame_of(project, args)?;
    let beam = present(args, "beam")
        .and_then(Value::as_u64)
        .and_then(|n| u32::try_from(n).ok())
        .ok_or("\"beam\" is missing: its number.")?;
    let results = state.fresh_results(study)?;
    let (f, b) = beam_of(results, frame.id, BeamId(beam))?;
    let u = project.display_units;
    let stations: Vec<Value> = (b.stations.iter())
        .map(|s| {
            json!({"from_end_a": shown(u, Quantity::Length, s.at),
                "forces": forces_data(project, &s.forces),
                "highest_von_mises": shown(u, Quantity::Stress, s.von_mises)})
        })
        .collect();
    let mut data = beam_data(project, f, b);
    data["stations"] = json!(stations);
    data["axes"] = json!({"x": b.axes[0], "y": b.axes[1], "z": b.axes[2]});
    data["signs"] = json!(BEAM_SIGNS);
    let mut message = format!(
        "Beam {beam} of '{}': {} places along it.",
        frame.name,
        // Two stations at one place (a step) are one place.
        1 + b.stations.windows(2).filter(|w| w[1].at > w[0].at).count()
    );
    for w in (results.thin.iter()).flat_map(|t| t.simple_mode_warnings()) {
        let _ = write!(message, " WARNING: {w}");
    }
    if let Some(note) = results.units_note(u) {
        let _ = write!(message, " {note}");
        data["units_note"] = json!(note);
    }
    Ok((message, data))
}

/// The definition of `beam_results` for `tools/list`.
pub(crate) fn definition() -> Value {
    tool(
        "beam_results",
        "The values along one beam of the last run: at places from end a to end b the forces (pull, shear, torque, bending) and the highest stress in the section. Changes nothing.",
        json!({"study": study_schema(),
            "frame": {"description": "The frame: id or name. May be left out when there is one."},
            "beam": {"type": "integer"}}),
        &["beam"],
    )
}

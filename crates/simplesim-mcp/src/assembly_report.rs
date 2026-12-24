//! Parts, joints and connectors as text and data: what `project_info` and the command
//! line's `info` list, and the numbers of a run per part, joint and connector. Every note
//! about an approximation is given whole.

use std::fmt::Write as _;

use serde_json::{Value, json};
use simplesim_core::StudyItem;
use simplesim_core::assembly::{ConnectorKind, Joint};
use simplesim_core::assembly_results::{
    AssemblyResults, AtNode, FASTENER_FORMULA, FASTENER_LIMITS, FASTENER_SOURCE, JointMethod,
};
use simplesim_core::model::Study;
use simplesim_core::{DisplayUnits, PartId, Project, Quantity, Target};

use crate::units::{shown, shown_vec};

/// The parts, materials, gap limit, joints and connectors of a study for `project_info`.
pub(crate) fn study_data(project: &Project, study: &Study) -> Value {
    let u = project.display_units;
    let materials: Vec<Value> = (study.parts().into_iter())
        .map(|id| {
            let m = project.part_material(study, id).map(|(m, _)| m);
            let own = project
                .material_cell(study.material_cell)
                .is_some_and(|c| c.own.iter().any(|o| o.part == id));
            json!({"part": id.0, "name": project.part_name(id),
                "material": m.map(|m| json!({"id": m.id.0, "name": m.name})),
                "own": own})
        })
        .collect();
    let joints: Vec<Value> = (study.assembly.joints.iter())
        .map(|j| {
            let mut row = json!({"id": j.id.0, "name": j.name, "type": j.kind.label(),
                "suppressed": j.suppressed, "by_hand": j.by_hand,
                "a": serde_json::to_value(&j.a).unwrap_or(Value::Null),
                "b": serde_json::to_value(&j.b).unwrap_or(Value::Null),
                "gap_limit": j.gap_limit.map(|g| shown(u, Quantity::Length, g)),
                "area": j.facts.map(|f| shown(u, Quantity::Area, f.area)),
                "gap": j.facts.map(|f| shown(u, Quantity::Length, f.gap))});
            // Edges and beams on something have a length, not an area.
            if let Some(f) = j.facts.filter(|f| f.area <= 0.0) {
                if let Some(o) = row.as_object_mut() {
                    o.remove("area");
                }
                if let Some(length) = f.length {
                    row["length"] = shown(u, Quantity::Length, length);
                }
            }
            row
        })
        .collect();
    let connectors: Vec<Value> = (study.assembly.connectors.iter())
        .map(|c| {
            json!({"id": c.id.0, "name": c.name, "kind": c.kind.noun(),
                "suppressed": c.suppressed,
                "settings": serde_json::to_value(&c.kind).unwrap_or(Value::Null)})
        })
        .collect();
    json!({
        "parts": study.parts().iter().map(|p| p.0).collect::<Vec<_>>(),
        "part_materials": materials,
        "gap_limit": study.assembly.gap_limit.map(|g| shown(u, Quantity::Length, g)),
        "joints": joints,
        "connectors": connectors,
    })
}

fn side(project: &Project, target: &Target) -> String {
    let list = |v: Vec<u32>| v.iter().map(u32::to_string).collect::<Vec<_>>().join(", ");
    let frame = |id| {
        project
            .frame(id)
            .map_or_else(String::new, |f| f.name.clone())
    };
    match target {
        Target::Beams { frame: f, beams } => {
            return format!(
                "{} beam {}",
                frame(*f),
                list(beams.iter().map(|x| x.0).collect())
            );
        }
        Target::BeamPoints { frame: f, points } => {
            return format!(
                "{} point {}",
                frame(*f),
                list(points.iter().map(|x| x.0).collect())
            );
        }
        Target::PartEdges { part, edges } => {
            return format!(
                "{} edge {}",
                project.part_name(*part),
                list(edges.iter().map(|x| x.0).collect())
            );
        }
        _ => {}
    }
    let part = project
        .target_part(target)
        .map_or_else(String::new, |id| project.part_name(id));
    let faces: Vec<String> = project
        .target_faces(target)
        .iter()
        .map(|f| f.id.0.to_string())
        .collect();
    if faces.is_empty() {
        return part;
    }
    format!("{part} face {}", faces.join(", "))
}

fn joint_line(project: &Project, j: &Joint) -> String {
    let off = if j.suppressed { ", switched off" } else { "" };
    format!(
        "{}: {} ({}{off}), {} to {}",
        j.id.0,
        j.name,
        j.kind.label(),
        side(project, &j.a),
        side(project, &j.b)
    )
}

/// The lines `info` prints under a study: its parts with their materials, the joints and
/// the connectors. Empty for a study of one part without connectors.
pub fn info_lines(project: &Project, study: &Study) -> String {
    let mut text = String::new();
    if !study.is_assembly() {
        // One shell or a part with beams can have joints of its own.
        joint_lines(project, study, &mut text);
        return text;
    }
    let _ = writeln!(text, "     Parts:");
    for id in study.parts() {
        let material = project
            .part_material(study, id)
            .map_or_else(|| "no material".to_string(), |(m, _)| m.name.clone());
        let _ = writeln!(
            text,
            "       {}: {} ({material})",
            id.0,
            project.part_name(id)
        );
    }
    joint_lines(project, study, &mut text);
    if !study.assembly.connectors.is_empty() {
        let _ = writeln!(text, "     Connectors:");
        for c in &study.assembly.connectors {
            let off = if c.suppressed { ", switched off" } else { "" };
            let extra = match &c.kind {
                ConnectorKind::Bolt(b) => format!(", {}", b.size.name()),
                _ => String::new(),
            };
            let _ = writeln!(
                text,
                "       {}: {} ({}{extra}{off})",
                c.id.0,
                c.name,
                c.kind.noun()
            );
        }
    }
    text
}

fn joint_lines(project: &Project, study: &Study, text: &mut String) {
    if !study.assembly.joints.is_empty() {
        let _ = writeln!(text, "     Joints:");
        for j in &study.assembly.joints {
            let _ = writeln!(text, "       {}", joint_line(project, j));
        }
    }
}

fn at(u: DisplayUnits, q: Quantity, v: &Option<AtNode>) -> Value {
    match v {
        Some(a) => json!({"value": shown(u, q, a.value),
            "position": shown_vec(u, Quantity::Length, a.position)}),
        None => Value::Null,
    }
}

fn part_name(project: &Project, id: Option<PartId>) -> String {
    id.map_or_else(|| "the ground".to_string(), |p| project.part_name(p))
}

/// The numbers of a run per part, joint and connector, with the areas where the stress is
/// not reliable and every note.
pub fn results_data(project: &Project, a: &AssemblyResults) -> Value {
    let u = project.display_units;
    let parts: Vec<Value> = (a.parts.iter())
        .map(|p| {
            json!({"part": p.part.0, "name": p.name, "material": p.material,
                "mass": shown(u, Quantity::Mass, p.mass),
                "highest_stress": at(u, Quantity::Stress, &p.highest_stress),
                "highest_stress_away_from_joints_and_connectors":
                    at(u, Quantity::Stress, &p.highest_stress_elsewhere),
                "lowest_factor_of_safety": p.lowest_factor_of_safety.map(|f| f.value),
                "lowest_factor_of_safety_away_from_joints_and_connectors":
                    p.lowest_factor_of_safety_elsewhere.map(|f| f.value),
                "largest_displacement": at(u, Quantity::Length, &p.largest_displacement),
                "estimated_error_percent": p.error_percent})
        })
        .collect();
    let joints: Vec<Value> = (a.joints.iter())
        .map(|j| {
            let mut row = json!({"joint": j.joint.0, "name": j.name, "type": j.kind.label(),
                "method": match j.method {
                    JointMethod::SharedMesh => "one mesh across the joint",
                    JointMethod::Tied => "two meshes tied by calculation",
                },
                "parts": j.items.map(|i| match i {
                    StudyItem::Part(id) => Some(id.0),
                    StudyItem::Frame(_) => None,
                }),
                "frames": j.items.map(|i| match i {
                    StudyItem::Part(_) => None,
                    StudyItem::Frame(id) => Some(id.0),
                }),
                "names": j.names,
                "force_on_first_part": shown_vec(u, Quantity::Force, j.force),
                "moment_on_first_part": shown_vec(u, Quantity::Moment, j.moment),
                "about": shown_vec(u, Quantity::Length, j.point),
                "area": shown(u, Quantity::Area, j.area),
                "length": j.length.map(|v| shown(u, Quantity::Length, v)),
                "distance_of_middles": j.distance.map(|v| shown(u, Quantity::Length, v)),
                "largest_gap": shown(u, Quantity::Length, j.gap),
                "pulls": j.pulls.map(|p| json!({
                    "area": shown(u, Quantity::Area, p.area),
                    "highest_pull": shown(u, Quantity::Stress, p.stress)}))});
            if let (true, Some(o)) = (j.area <= 0.0, row.as_object_mut()) {
                o.remove("area");
            }
            row
        })
        .collect();
    let connectors: Vec<Value> = (a.connectors.iter())
        .map(|c| {
            let ends: Vec<Value> = (c.ends.iter())
                .map(|e| {
                    json!({"part": e.part.map(|p| p.0), "name": part_name(project, e.part),
                        "force": shown_vec(u, Quantity::Force, e.force),
                        "moment": shown_vec(u, Quantity::Moment, e.moment),
                        "about": shown_vec(u, Quantity::Length, e.point)})
                })
                .collect();
            json!({"connector": c.connector.0, "name": c.name,
                "ends": ends,
                "pull": c.pull.map(|v| shown(u, Quantity::Force, v)),
                "shear": c.shear().map(|v| shown(u, Quantity::Force, v)),
                "bending": c.bending().map(|v| shown(u, Quantity::Moment, v)),
                "torque": c.torque().map(|v| shown(u, Quantity::Moment, v)),
                "length_change": c.length_change.map(|v| shown(u, Quantity::Length, v)),
                "tightening_force": c.tightening.map(|v| shown(u, Quantity::Force, v)),
                "check": c.check.map(|k| json!({
                    "combined_stress": shown(u, Quantity::Stress, k.stress),
                    "yield_strength": k.yield_strength.map(|v| shown(u, Quantity::Stress, v)),
                    "factor_of_safety": k.factor_of_safety}))})
        })
        .collect();
    let checked = a.connectors.iter().any(|c| c.check.is_some());
    json!({
        "parts": parts,
        "joints": joints,
        "connectors": connectors,
        "highest_stress_away_from_joints_and_connectors":
            at(u, Quantity::Stress, &a.highest_stress_elsewhere),
        "not_reliable": a.unreliable.iter().map(|x| x.text.clone()).collect::<Vec<_>>(),
        "bolt_and_pin_check": checked.then(|| json!({"formula": FASTENER_FORMULA,
            "source": FASTENER_SOURCE, "limits": FASTENER_LIMITS})),
        "notes": a.notes,
    })
}

/// [`results_data`] as lines of text, in the project's display units. The notes are not
/// repeated: they are in `FeMesh::notes`, which every result text prints.
pub fn results_lines(project: &Project, a: &AssemblyResults) -> String {
    let u = project.display_units;
    let val = |q: Quantity, v: f64| format!("{:.6} {}", u.to_display(q, v), u.unit_label(q));
    let vec = |q: Quantity, v: [f64; 3]| {
        let [x, y, z] = v.map(|v| u.to_display(q, v));
        format!("({x:.6}, {y:.6}, {z:.6}) {}", u.unit_label(q))
    };
    let at = |q: Quantity, v: &Option<AtNode>| v.map_or("none".into(), |a| val(q, a.value));
    let fos = |v: &Option<AtNode>| v.map_or("none".into(), |a| format!("{:.3}", a.value));
    let mut text = String::new();
    let _ = writeln!(text, "Parts:");
    for p in &a.parts {
        let _ = writeln!(
            text,
            "  {} ({}): mass {}; highest von Mises {} (away from joints and connectors {}); \
             lowest factor of safety {} (away from them {}); largest displacement {}",
            p.name,
            p.material,
            val(Quantity::Mass, p.mass),
            at(Quantity::Stress, &p.highest_stress),
            at(Quantity::Stress, &p.highest_stress_elsewhere),
            fos(&p.lowest_factor_of_safety),
            fos(&p.lowest_factor_of_safety_elsewhere),
            at(Quantity::Length, &p.largest_displacement),
        );
    }
    if !a.joints.is_empty() {
        let _ = writeln!(text, "Joints (force and moment on the first part):");
        for j in &a.joints {
            // Edges and beams on a sheet have a length (below), not an area.
            let area = match j.area > 0.0 {
                true => format!("; area {}", val(Quantity::Area, j.area)),
                false => String::new(),
            };
            let _ = writeln!(
                text,
                "  {} ({}): force {}; moment {}{area}",
                j.name,
                j.kind.label(),
                vec(Quantity::Force, j.force),
                vec(Quantity::Moment, j.moment),
            );
            if let Some(length) = j.length {
                let _ = writeln!(text, "    joined length {}", val(Quantity::Length, length));
            }
        }
    }
    if !a.connectors.is_empty() {
        let _ = writeln!(text, "Connectors (force on each part):");
        for c in &a.connectors {
            let _ = writeln!(text, "  {}:", c.name);
            for e in &c.ends {
                let _ = writeln!(
                    text,
                    "    on {}: force {}; moment {}",
                    part_name(project, e.part),
                    vec(Quantity::Force, e.force),
                    vec(Quantity::Moment, e.moment),
                );
            }
            let rows = [
                ("Pull", Quantity::Force, c.pull),
                ("Shear", Quantity::Force, c.shear()),
                ("Bending moment", Quantity::Moment, c.bending()),
                ("Torque", Quantity::Moment, c.torque()),
                ("Length change", Quantity::Length, c.length_change),
                ("Tightening force", Quantity::Force, c.tightening),
            ];
            for (label, q, v) in rows {
                if let Some(v) = v {
                    let _ = writeln!(text, "    {label}: {}", val(q, v));
                }
            }
            if let Some(k) = c.check {
                let safety = k
                    .factor_of_safety
                    .map_or("not available".into(), |f| format!("{f:.3}"));
                let _ = writeln!(
                    text,
                    "    Combined stress: {}; factor of safety {safety}",
                    val(Quantity::Stress, k.stress)
                );
            }
        }
        if a.connectors.iter().any(|c| c.check.is_some()) {
            for line in [FASTENER_FORMULA, FASTENER_SOURCE, FASTENER_LIMITS] {
                let _ = writeln!(text, "  {line}");
            }
        }
    }
    if let Some(v) = &a.highest_stress_elsewhere {
        let _ = writeln!(
            text,
            "Highest von Mises away from joints and connectors: {}",
            val(Quantity::Stress, v.value)
        );
    }
    for area in &a.unreliable {
        let _ = writeln!(text, "Stress not reliable: {}", area.text);
    }
    text
}

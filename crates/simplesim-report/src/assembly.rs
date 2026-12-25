//! The sections a report has when the study has several parts or a connector (0.9.4): the
//! parts with their materials and masses, the joints and connectors, and their results.
//! A report of one part without connectors does not use any of this.

use simplesim_core::assembly::{BoltSize, BoltStrength, Connector, ConnectorKind, Tightening};
use simplesim_core::assembly_results::{
    AssemblyResults, FASTENER_FORMULA, FASTENER_LIMITS, FASTENER_SOURCE, JointMethod,
};
use simplesim_core::noise::{self, NOISE};
use simplesim_core::run::{RunResults, bounds_of};
use simplesim_core::units::Quantity;
use simplesim_core::{Material, Project, Study, Target};

use crate::model::{Block, Column};
use crate::text::number;

/// Whether the report of `study` has these sections.
pub fn applies(study: &Study) -> bool {
    study.is_assembly() || !study.assembly.connectors.is_empty()
}

fn value(project: &Project, q: Quantity, v: f64) -> String {
    let units = project.display_units;
    format!("{} {}", number(units.to_display(q, v)), units.unit_label(q))
}

/// A force or moment; a component up to `limit` is only rounding and reads 0.
fn vector(project: &Project, q: Quantity, v: [f64; 3], limit: f64) -> String {
    let units = project.display_units;
    let [x, y, z] = v.map(|c| {
        let c = if c.abs() <= limit { 0.0 } else { c };
        number(units.to_display(q, c))
    });
    format!("{x}, {y}, {z}")
}

/// What is only rounding in the forces (N) and moments (N·mm) of the joints and connectors:
/// a share ([`NOISE`]) of the largest of the same kind in the run. A kind of which the run
/// has nothing of its own is measured against the other one over the size of the model.
fn limits(a: &AssemblyResults, results: &RunResults) -> (f64, f64) {
    let joints = a.joints.iter().map(|j| (j.force, j.moment));
    let ends = (a.connectors.iter()).flat_map(|c| c.ends.iter().map(|e| (e.force, e.moment)));
    let (force, moment) = joints
        .chain(ends)
        .fold((0.0, 0.0), |(f, m), (force, moment)| {
            (
                noise::largest(&force).max(f),
                noise::largest(&moment).max(m),
            )
        });
    let size = bounds_of(&results.mesh.nodes).map_or(0.0, |(lo, hi)| {
        (0..3).map(|k| (hi[k] - lo[k]).powi(2)).sum::<f64>().sqrt()
    });
    let over = if size > 0.0 { moment / size } else { 0.0 };
    (NOISE * force.max(over), NOISE * moment.max(force * size))
}

fn part_name(project: &Project, target: &Target) -> String {
    (project.target_part(target))
        .and_then(|id| project.part(id))
        .map_or_else(|| "?".to_string(), |p| p.name.clone())
}

/// The materials of the study's parts, each once, in the order the parts first use them.
pub fn materials<'a>(project: &'a Project, study: &Study) -> Vec<&'a Material> {
    let mut out: Vec<&Material> = Vec::new();
    for part in study.parts() {
        if let Some((m, _)) = project.part_material(study, part)
            && !out.iter().any(|x| x.id == m.id)
        {
            out.push(m);
        }
    }
    out
}

fn details(project: &Project, c: &Connector) -> String {
    match &c.kind {
        ConnectorKind::Bolt(b) => {
            let size = match b.size {
                BoltSize::Metric { m } => format!("M{m}"),
                BoltSize::Custom { diameter, .. } => {
                    format!("{} across", value(project, Quantity::Length, diameter))
                }
            };
            let strength = match b.strength {
                BoltStrength::Class { class } => format!("class {}", class.label()),
                BoltStrength::Material { material } => {
                    (project.material(material)).map_or_else(String::new, |m| m.name.clone())
                }
            };
            let tightening = match b.tightening {
                Tightening::None => "not tightened".to_string(),
                Tightening::Force { force } => format!(
                    "tightening force {}",
                    value(project, Quantity::Force, force)
                ),
                Tightening::Torque {
                    torque,
                    friction_factor,
                } => format!(
                    "torque {}, friction factor {} (approximate, about \u{b1}25 to 30 %)",
                    value(project, Quantity::Moment, torque),
                    number(friction_factor)
                ),
            };
            format!("{size}, {strength}, {tightening}")
        }
        ConnectorKind::Pin(p) => {
            let diameter = p.diameter.map_or_else(
                || "the hole's diameter".to_string(),
                |d| value(project, Quantity::Length, d),
            );
            let what = if p.stiff {
                "fully stiff".to_string()
            } else {
                p.material
                    .and_then(|m| project.material(m))
                    .map_or_else(String::new, |m| m.name.clone())
            };
            format!("{diameter}, {what}")
        }
        ConnectorKind::Spring(s) => {
            let units = project.display_units;
            let along = units.from_display(Quantity::Length, 1.0)
                / units.from_display(Quantity::Force, 1.0);
            format!(
                "stiffness {} {}/{}{}",
                number(s.stiffness * along),
                units.unit_label(Quantity::Force),
                units.unit_label(Quantity::Length),
                if s.b.is_none() { ", to the ground" } else { "" }
            )
        }
        ConnectorKind::RigidLink(_) => "the faces move as one rigid piece".to_string(),
    }
}

/// The blocks of the Set-up section: parts, joints and connectors.
pub fn set_up(project: &Project, study: &Study, results: Option<&RunResults>) -> Vec<Block> {
    let mut blocks = vec![Block::SubHeading("Parts".into())];
    let computed = results.and_then(|r| r.assembly.as_deref());
    let rows = (study.parts().into_iter())
        .filter_map(|id| {
            let part = project.part(id)?;
            let material = project
                .part_material(study, id)
                .map_or_else(|| "none chosen".to_string(), |(m, _)| m.name.clone());
            let mass = computed
                .and_then(|a| a.part(id))
                .filter(|p| p.mass > 0.0)
                .map_or_else(
                    || "-".to_string(),
                    |p| value(project, Quantity::Mass, p.mass),
                );
            Some(vec![
                part.name.clone(),
                part.step.file_name.clone(),
                material,
                mass,
            ])
        })
        .collect();
    blocks.push(Block::Table {
        columns: vec![
            Column::text("Part", 3.0),
            Column::text("CAD file", 3.0),
            Column::text("Material", 4.0),
            Column::number("Mass", 2.0),
        ],
        rows,
    });
    let joints: Vec<Vec<String>> = (study.active_joints())
        .map(|j| {
            let kind = if j.suppressed {
                format!("{} (switched off)", j.kind.label())
            } else {
                j.kind.label().to_string()
            };
            vec![
                j.name.clone(),
                kind,
                format!(
                    "{} and {}",
                    part_name(project, &j.a),
                    part_name(project, &j.b)
                ),
            ]
        })
        .collect();
    if study.is_assembly() {
        blocks.push(Block::SubHeading("Joints".into()));
        if joints.is_empty() {
            blocks.push(Block::Text("There are no joints.".into()));
        } else {
            blocks.push(Block::Table {
                columns: vec![
                    Column::text("Name", 4.0),
                    Column::text("Kind", 2.0),
                    Column::text("Between", 5.0),
                ],
                rows: joints,
            });
        }
    }
    if !study.assembly.connectors.is_empty() {
        blocks.push(Block::SubHeading("Connectors".into()));
        let rows = (study.assembly.connectors.iter())
            .map(|c| {
                let mut kind = c.kind.noun().to_string();
                if c.suppressed {
                    kind.push_str(" (switched off)");
                }
                vec![c.name.clone(), kind, details(project, c)]
            })
            .collect();
        blocks.push(Block::Table {
            columns: vec![
                Column::text("Name", 3.0),
                Column::text("Kind", 2.0),
                Column::text("Details", 7.0),
            ],
            rows,
        });
    }
    blocks
}

fn parts_table(project: &Project, a: &AssemblyResults) -> Block {
    let stress = |v: Option<simplesim_core::assembly_results::AtNode>| {
        v.map_or_else(
            || "-".to_string(),
            |s| value(project, Quantity::Stress, s.value),
        )
    };
    let fos = |v: Option<simplesim_core::assembly_results::AtNode>| {
        v.map_or_else(|| "-".to_string(), |s| format!("{:.2}", s.value))
    };
    Block::Table {
        columns: vec![
            Column::text("Part", 3.0),
            Column::number("Highest stress", 2.0),
            Column::number("Away from joints", 2.0),
            Column::number("Lowest safety", 2.0),
            Column::number("Away from joints", 2.0),
            Column::number("Largest movement", 2.0),
        ],
        rows: (a.parts.iter())
            .map(|p| {
                vec![
                    p.name.clone(),
                    stress(p.highest_stress),
                    stress(p.highest_stress_elsewhere),
                    fos(p.lowest_factor_of_safety),
                    fos(p.lowest_factor_of_safety_elsewhere),
                    p.largest_displacement.map_or_else(
                        || "-".to_string(),
                        |d| value(project, Quantity::Length, d.value),
                    ),
                ]
            })
            .collect(),
    }
}

/// The blocks of the Results section.
pub fn results(project: &Project, results: &RunResults) -> Vec<Block> {
    let Some(a) = results.assembly.as_deref() else {
        return Vec::new();
    };
    let units = project.display_units;
    let (force_limit, moment_limit) = limits(a, results);
    let force = units.unit_label(Quantity::Force);
    let moment = units.unit_label(Quantity::Moment);
    let mut blocks = vec![
        Block::SubHeading("Results per part".into()),
        parts_table(project, a),
    ];
    blocks.push(Block::Text(
        "Safety is the factor of safety against yield. \"Away from joints\" leaves out the \
         areas near joint edges and connectors."
            .into(),
    ));
    // With shells and beams the parts' own numbers know the peaks between the nodes of beams.
    let elsewhere = match &results.thin {
        Some(t) => t.highest_stress_away_from_joints().map(|p| p.value),
        None => a.highest_stress_elsewhere.map(|at| at.value),
    };
    if let Some(s) = elsewhere {
        blocks.push(Block::Text(format!(
            "Highest stress away from joints and connectors: {}.",
            value(project, Quantity::Stress, s)
        )));
    }
    if !a.joints.is_empty() {
        blocks.push(Block::SubHeading("Forces in the joints".into()));
        blocks.push(Block::Table {
            columns: vec![
                Column::text("Joint", 3.0),
                Column::text("On part", 2.0),
                Column::text(format!("Force X, Y, Z ({force})"), 3.0),
                Column::text(format!("Moment X, Y, Z ({moment})"), 3.0),
                Column::text("Joined as", 3.0),
            ],
            rows: (a.joints.iter())
                .map(|j| {
                    let how = match j.method {
                        JointMethod::SharedMesh => "one shared mesh",
                        JointMethod::Tied => "meshes tied by calculation",
                    };
                    // Edges and beams on a sheet have a length, not an area.
                    let how = match j.length {
                        Some(l) => format!(
                            "{how}, joined length {}",
                            value(project, Quantity::Length, l)
                        ),
                        None => how.to_string(),
                    };
                    vec![
                        j.name.clone(),
                        j.names[0].clone(),
                        vector(project, Quantity::Force, j.force, force_limit),
                        vector(project, Quantity::Moment, j.moment, moment_limit),
                        format!(
                            "{}, {how}, gap {}",
                            j.kind.label(),
                            value(project, Quantity::Length, j.gap)
                        ),
                    ]
                })
                .collect(),
        });
        for j in &a.joints {
            if let Some(p) = j.pulls {
                blocks.push(Block::Text(format!(
                    "Joint '{}' pulls apart over {}, up to {}. Real faces would open there.",
                    j.name,
                    value(project, Quantity::Area, p.area),
                    value(project, Quantity::Stress, p.stress)
                )));
            }
        }
    }
    if !a.connectors.is_empty() {
        blocks.push(Block::SubHeading("Forces in the connectors".into()));
        blocks.push(Block::Table {
            columns: vec![
                Column::text("Connector", 3.0),
                Column::text("On", 2.0),
                Column::text(format!("Force X, Y, Z ({force})"), 3.0),
                Column::text(format!("Moment X, Y, Z ({moment})"), 3.0),
            ],
            rows: (a.connectors.iter())
                .flat_map(|c| {
                    c.ends.iter().map(move |e| {
                        let on = e.part.and_then(|p| a.part(p));
                        vec![
                            c.name.clone(),
                            on.map_or_else(|| "the ground".to_string(), |p| p.name.clone()),
                            vector(project, Quantity::Force, e.force, force_limit),
                            vector(project, Quantity::Moment, e.moment, moment_limit),
                        ]
                    })
                })
                .collect(),
        });
        for c in &a.connectors {
            let mut pairs = Vec::new();
            let mut add = |label: &str, q: Quantity, v: Option<f64>| {
                if let Some(v) = v {
                    pairs.push((label.to_string(), value(project, q, v)));
                }
            };
            add("Tightening force", Quantity::Force, c.tightening);
            add("Pull (below 0: push)", Quantity::Force, c.pull);
            add("Length change", Quantity::Length, c.length_change);
            add("Shear", Quantity::Force, c.shear());
            add("Bending", Quantity::Moment, c.bending());
            add("Torque", Quantity::Moment, c.torque());
            if let Some(check) = c.check {
                add("Combined stress", Quantity::Stress, Some(check.stress));
                add("Yield strength", Quantity::Stress, check.yield_strength);
                pairs.push((
                    "Factor of safety".to_string(),
                    check.factor_of_safety.map_or_else(
                        || "none (no yield strength)".to_string(),
                        |f| format!("{f:.2}"),
                    ),
                ));
            }
            if !pairs.is_empty() {
                blocks.push(Block::Text(format!("{}:", c.name)));
                blocks.push(Block::Pairs(pairs));
            }
        }
        if a.connectors.iter().any(|c| c.check.is_some()) {
            blocks.push(Block::SubHeading("How pins and bolts are checked".into()));
            for text in [FASTENER_FORMULA, FASTENER_SOURCE, FASTENER_LIMITS] {
                blocks.push(Block::Text(text.into()));
            }
        }
    }
    if !a.unreliable.is_empty() {
        blocks.push(Block::SubHeading("Where the stress is not reliable".into()));
        blocks.push(Block::Bullets(
            a.unreliable.iter().map(|u| u.text.clone()).collect(),
        ));
    }
    // Notes the mesh section does not already list.
    let other: Vec<String> = (a.notes.iter())
        .filter(|n| !results.mesh.notes.contains(n))
        .cloned()
        .collect();
    if !other.is_empty() {
        blocks.push(Block::SubHeading("Notes on the method".into()));
        blocks.push(Block::Bullets(other));
    }
    blocks
}

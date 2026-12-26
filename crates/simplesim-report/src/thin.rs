//! The text the report has for shells and beams (0.9.6, issue #373): their set-up, the
//! warnings, and the stress and forces. A study of solids only does not use any of this. All
//! notes are in the Mesh section already (`FeMesh::notes`).

use simplesim_core::assembly::has_shells_or_beams;
use simplesim_core::beam_runs::ForceNoise;
use simplesim_core::noise::{self, NOISE};
use simplesim_core::run::RunResults;
use simplesim_core::thin_results::{BeamForces, SheetSide, ThinResults};
use simplesim_core::units::Quantity;
use simplesim_core::{Project, Study};

use crate::model::{Block, Column};
use crate::text::number;

fn value(project: &Project, q: Quantity, v: f64) -> String {
    let units = project.display_units;
    format!("{} {}", number(units.to_display(q, v)), units.unit_label(q))
}

fn shown(project: &Project, q: Quantity, v: f64) -> String {
    number(project.display_units.to_display(q, v))
}

/// `v` as it is shown: 0 when it is no larger than `limit` (see [`simplesim_core::noise`]).
fn above(v: f64, limit: f64) -> f64 {
    if v.abs() <= limit { 0.0 } else { v }
}

/// A place; a coordinate that is nothing beside `largest` (mm) reads 0.
fn point(project: &Project, p: [f64; 3], largest: f64) -> String {
    let [x, y, z] = p.map(|v| shown(project, Quantity::Length, above(v, NOISE * largest)));
    format!("{x}, {y}, {z}")
}

fn table(columns: Vec<Column>, rows: Vec<Vec<String>>) -> Block {
    Block::Table { columns, rows }
}

/// The blocks of the Set-up section; empty without shells and beams.
pub fn set_up(project: &Project, study: &Study) -> Vec<Block> {
    let mut blocks = Vec::new();
    if !has_shells_or_beams(project, study) {
        return blocks;
    }
    let length = project.display_units.unit_label(Quantity::Length);
    let shells: Vec<Vec<String>> = (study.parts().into_iter())
        .filter_map(|id| {
            let part = project.part(id)?;
            Some((part, part.shell.as_ref()?))
        })
        .flat_map(|(part, shell)| {
            shell.faces.iter().map(|f| {
                let how = if f.typed.is_some() {
                    "typed"
                } else {
                    "measured"
                };
                vec![
                    part.name.clone(),
                    f.face.0.to_string(),
                    f.thickness().map_or_else(
                        || "none".to_string(),
                        |t| format!("{} ({how})", value(project, Quantity::Length, t)),
                    ),
                    format!("{:?}", shell.position(f)).to_lowercase(),
                ]
            })
        })
        .collect();
    if !shells.is_empty() {
        blocks.push(Block::SubHeading("Shells".into()));
        blocks.push(table(
            vec![
                Column::text("Part", 3.0),
                Column::number("Face", 1.0),
                Column::text("Thickness", 3.0),
                Column::text("The CAD face is the", 3.0),
            ],
            shells,
        ));
    }
    let frames: Vec<_> = (study.frames().iter())
        .filter_map(|id| project.frame(*id))
        .collect();
    if !frames.is_empty() {
        let materials: Vec<String> = frames
            .iter()
            .map(|f| {
                let material = project
                    .frame_material(study, f.id)
                    .map_or("none chosen", |m| m.name.as_str());
                format!("{}: {material}", f.name)
            })
            .collect();
        blocks.push(Block::SubHeading("Beams".into()));
        blocks.push(Block::Text(format!(
            "Material of {}.",
            materials.join("; ")
        )));
        let coordinates: Vec<f64> = (frames.iter())
            .flat_map(|f| f.points.iter().flat_map(|p| p.position.to_array()))
            .collect();
        let size = noise::largest(&coordinates);
        let rows = frames
            .iter()
            .flat_map(|f| f.beams.iter().map(move |b| (f, b)))
            .map(|(f, b)| {
                let (a, z) = f.ends(b).map_or_else(
                    || ("?".to_string(), "?".to_string()),
                    |(a, z)| {
                        (
                            point(project, a.to_array(), size),
                            point(project, z.to_array(), size),
                        )
                    },
                );
                let hinge = match (b.hinge_a, b.hinge_b) {
                    (false, false) => "none",
                    (true, false) => "a",
                    (false, true) => "b",
                    (true, true) => "a and b",
                };
                vec![
                    format!("{} {}", f.name, b.id.0),
                    a,
                    z,
                    (b.section.and_then(|s| project.cross_section(s)))
                        .map_or_else(|| "none".to_string(), |s| s.name.clone()),
                    hinge.to_string(),
                ]
            })
            .collect();
        blocks.push(table(
            vec![
                Column::text("Beam", 2.0),
                Column::text(format!("End a, X, Y, Z ({length})"), 3.0),
                Column::text(format!("End b, X, Y, Z ({length})"), 3.0),
                Column::text("Cross-section", 3.0),
                Column::text("Hinges", 1.5),
            ],
            rows,
        ));
        let used: Vec<String> = (project.cross_sections.iter())
            .filter(|s| (frames.iter()).any(|f| f.beams.iter().any(|b| b.section == Some(s.id))))
            .map(|s| {
                let outline = s.shape.outline(48).outer;
                let span = |k: usize| {
                    let all = outline.iter().map(|p| p[k]);
                    all.clone().fold(f64::MIN, f64::max) - all.fold(f64::MAX, f64::min)
                };
                format!(
                    "{}: {}, {} high and {} wide",
                    s.name,
                    s.shape.label(),
                    value(project, Quantity::Length, span(0)),
                    value(project, Quantity::Length, span(1))
                )
            })
            .collect();
        if !used.is_empty() {
            blocks.push(Block::Bullets(used));
        }
    }
    // A study of several parts or with connectors lists its joints with the parts.
    if !crate::assembly::applies(study) && !study.assembly.joints.is_empty() {
        blocks.push(Block::SubHeading("Joints".into()));
        blocks.push(Block::Bullets(
            (study.assembly.joints.iter())
                .map(|j| {
                    let off = if j.suppressed { ", switched off" } else { "" };
                    format!("{}: {}{off}", j.name, j.kind.label())
                })
                .collect(),
        ));
    }
    blocks
}

fn forces_row(project: &Project, label: String, end: &str, f: &BeamForces) -> Vec<String> {
    let force = |v| shown(project, Quantity::Force, v);
    let moment = |v| shown(project, Quantity::Moment, v);
    vec![
        label,
        end.to_string(),
        force(f.pull),
        force(f.shear_y),
        force(f.shear_z),
        moment(f.torque),
        moment(f.moment_y),
        moment(f.moment_z),
    ]
}

/// The warnings and the stress and forces of a run; empty without shells and beams.
pub fn results(project: &Project, results: &RunResults) -> Vec<Block> {
    let Some(t) = results.thin.as_deref() else {
        return Vec::new();
    };
    let mut blocks = vec![Block::SubHeading("Shells and beams".into())];
    for w in t.simple_mode_warnings() {
        blocks.push(Block::Check {
            ok: false,
            text: w.to_string(),
        });
    }
    if !t.simple_mode_warnings().is_empty()
        && let Some(line) = results.units_note(project.display_units)
    {
        blocks.push(Block::Text(line));
    }
    let fos = results.lowest_factor_of_safety();
    blocks.push(Block::Pairs(vec![
        (
            "Highest von Mises stress".to_string(),
            value(project, Quantity::Stress, results.highest_von_mises()),
        ),
        (
            "Lowest factor of safety".to_string(),
            fos.filter(|f| f.is_finite())
                .map_or_else(|| "not available".to_string(), number),
        ),
    ]));
    // A stress that is nothing beside the highest of the run reads 0.
    let limit = NOISE * results.highest_von_mises();
    blocks.extend(shell_tables(project, t, limit));
    blocks.extend(beam_tables(project, t, limit));
    blocks
}

fn shell_tables(project: &Project, t: &ThinResults, limit: f64) -> Vec<Block> {
    if t.shells.is_empty() {
        return Vec::new();
    }
    let unit = project.display_units.unit_label(Quantity::Stress);
    let rows = (t.shells.iter())
        .map(|s| {
            let mut row = vec![project.part_name(s.part)];
            for side in [SheetSide::Top, SheetSide::Middle, SheetSide::Bottom] {
                let most = (s.values.iter())
                    .map(|v| v.von_mises(side))
                    .fold(0.0, f64::max);
                row.push(shown(project, Quantity::Stress, above(most, limit)));
            }
            let both = s.highest().map_or(0.0, |v| v.highest().1);
            row.push(shown(project, Quantity::Stress, above(both, limit)));
            row
        })
        .collect();
    vec![
        Block::Text(format!(
            "Highest von Mises stress of the sheets ({unit}). The top is the side the face's \
             normal points to."
        )),
        table(
            vec![
                Column::text("Part", 3.0),
                Column::number("Top", 2.0),
                Column::number("Middle", 2.0),
                Column::number("Bottom", 2.0),
                Column::number("Higher of both sides", 2.5),
            ],
            rows,
        ),
    ]
}

fn beam_tables(project: &Project, t: &ThinResults, limit: f64) -> Vec<Block> {
    if t.frames.is_empty() {
        return Vec::new();
    }
    let u = project.display_units;
    let name = |id| project.frame(id).map_or("?", |f| f.name.as_str());
    let mut ends = Vec::new();
    let mut stresses = Vec::new();
    for f in &t.frames {
        // The forces read as in the graphs: the same limit, from the same place.
        let noise = ForceNoise::of(f);
        for b in &f.beams {
            let label = format!("{} {}", name(f.frame), b.beam.0);
            for (end, station) in [("a", b.stations.first()), ("b", b.stations.last())] {
                if let Some(s) = station {
                    let forces = noise.tidy(s.forces);
                    ends.push(forces_row(project, label.clone(), end, &forces));
                }
            }
            stresses.push(vec![
                label,
                shown(
                    project,
                    Quantity::Stress,
                    above(b.highest_stress.von_mises, limit),
                ),
                shown(
                    project,
                    Quantity::Length,
                    above(b.highest_stress.at, NOISE * b.length),
                ),
                b.lowest_factor_of_safety
                    .map_or_else(|| "-".to_string(), number),
            ]);
        }
    }
    vec![
        Block::Text(format!(
            "Forces inside the beams at their two ends: pull (positive), shear along the \
             section's y and z ({}), torque and bending about y and z ({}).",
            u.unit_label(Quantity::Force),
            u.unit_label(Quantity::Moment)
        )),
        table(
            vec![
                Column::text("Beam", 2.0),
                Column::text("End", 1.0),
                Column::number("Pull", 1.5),
                Column::number("Shear y", 1.5),
                Column::number("Shear z", 1.5),
                Column::number("Torque", 1.5),
                Column::number("Bend. y", 1.5),
                Column::number("Bend. z", 1.5),
            ],
            ends,
        ),
        table(
            vec![
                Column::text("Beam", 2.0),
                Column::number(
                    format!("Highest stress ({})", u.unit_label(Quantity::Stress)),
                    2.0,
                ),
                Column::number(
                    format!("From end a ({})", u.unit_label(Quantity::Length)),
                    2.0,
                ),
                Column::number("Safety", 1.0),
            ],
            stresses,
        ),
    ]
}

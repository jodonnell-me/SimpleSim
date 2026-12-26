//! The one-line summaries of suggestions about shells and beams (issue #373), beside those of
//! [`crate::assistant_summary`].

use crate::command::Command;
use crate::model::Project;
use crate::units::Quantity;

use crate::assistant_summary::number;

fn length(p: &Project, mm: f64) -> String {
    let u = p.display_units;
    format!(
        "{} {}",
        number(u.to_display(Quantity::Length, mm)),
        u.unit_label(Quantity::Length)
    )
}

fn count(n: usize, one: &str) -> String {
    format!("{n} {one}{}", if n == 1 { "" } else { "s" })
}

fn frame_name(p: &Project, id: crate::FrameId) -> String {
    p.frame(id)
        .map_or_else(|| "?".to_string(), |f| format!("'{}'", f.name))
}

/// The thicknesses of the faces of a shell: "2 mm", "1 mm to 3 mm", or what is missing.
fn thickness(p: &Project, faces: &[crate::ShellFace]) -> String {
    let all: Vec<f64> = faces.iter().filter_map(|f| f.thickness()).collect();
    let missing = faces.len() - all.len();
    let mut out = match (
        all.iter().copied().reduce(f64::min),
        all.iter().copied().reduce(f64::max),
    ) {
        (Some(a), Some(b)) if a == b => length(p, a),
        (Some(a), Some(b)) => format!("{} to {}", length(p, a), length(p, b)),
        _ => "no thickness yet".to_string(),
    };
    if missing > 0 && !all.is_empty() {
        out.push_str(&format!(", {} without one", count(missing, "face")));
    }
    out
}

/// The summary of a command about shells and beams; `None` for the others.
pub(crate) fn describe(before: &Project, cmd: &Command, after: &Project) -> Option<String> {
    Some(match cmd {
        Command::SetPartShell { part, faces, .. } => {
            let name = before.part_name(*part);
            let was = before.part(*part).and_then(|x| x.shell.as_ref());
            let verb = if was.is_some() {
                "Change the shell of"
            } else {
                "Calculate as a shell:"
            };
            format!(
                "{verb} '{name}', {}, thickness {}",
                count(faces.len(), "face"),
                thickness(before, faces)
            )
        }
        Command::SetPartSolid { part } => {
            format!("Calculate '{}' as a solid again", before.part_name(*part))
        }
        Command::AddFrame {
            name,
            points,
            beams,
            ..
        } => format!(
            "Add beams '{name}': {}, {}",
            count(points.len(), "point"),
            count(beams.len(), "beam")
        ),
        Command::AddBeams {
            frame,
            points,
            beams,
        } => format!(
            "Add {} and {} to beams {}",
            count(points.len(), "point"),
            count(beams.len(), "beam"),
            frame_name(before, *frame)
        ),
        Command::MoveBeamPoints { frame, points } => format!(
            "Move {} of beams {}",
            count(points.len(), "point"),
            frame_name(before, *frame)
        ),
        Command::UpdateBeams { frame, beams } => {
            let old = before.frame(*frame);
            let mut what = Vec::new();
            for new in beams {
                let Some(old) = old.and_then(|f| f.beam(new.id)) else {
                    continue;
                };
                let section = new
                    .section
                    .and_then(|s| after.cross_section(s))
                    .map(|s| format!("cross-section '{}'", s.name));
                if old.section != new.section {
                    what.extend(section);
                }
                if old.direction != new.direction {
                    what.push("direction of the section".into());
                }
                for (end, was, now) in [
                    ("a", old.hinge_a, new.hinge_a),
                    ("b", old.hinge_b, new.hinge_b),
                ] {
                    if was != now {
                        let verb = if now { "add" } else { "remove" };
                        what.push(format!("{verb} the hinge at end {end}"));
                    }
                }
                if (old.a, old.b) != (new.a, new.b) {
                    what.push("other end points".into());
                }
            }
            what.dedup();
            format!(
                "Change {} of beams {}: {}",
                count(beams.len(), "beam"),
                frame_name(before, *frame),
                if what.is_empty() {
                    "nothing".to_string()
                } else {
                    what.join(", ")
                }
            )
        }
        Command::DeleteFrame { frame } => {
            format!("Delete the beams {}", frame_name(before, *frame))
        }
        Command::DeleteBeams {
            frame,
            beams,
            points,
        } => format!(
            "Delete {} and {} of beams {}",
            count(beams.len(), "beam"),
            count(points.len(), "point"),
            frame_name(before, *frame)
        ),
        Command::AddCrossSection { name, shape } => {
            format!("Add cross-section '{name}': {}", shape.label())
        }
        Command::UpdateCrossSection { id, shape } => {
            let name = before.cross_section(*id).map_or("?", |s| s.name.as_str());
            format!(
                "Change cross-section '{name}' to other sizes ({}), for every beam that has it",
                shape.label()
            )
        }
        Command::SetStudyFrames { study, frames } => {
            let name = before.study(*study).map_or("?", |s| s.name.as_str());
            let names: Vec<String> = frames.iter().map(|f| frame_name(before, *f)).collect();
            format!(
                "Beams of study '{name}': {}",
                if names.is_empty() {
                    "none".to_string()
                } else {
                    names.join(", ")
                }
            )
        }
        Command::SetFrameMaterial {
            frame, material, ..
        } => {
            let material = material
                .and_then(|m| after.material(m))
                .map_or("the study's material".to_string(), |m| m.name.clone());
            format!(
                "Material of beams {}: {material}",
                frame_name(before, *frame)
            )
        }
        _ => return None,
    })
}

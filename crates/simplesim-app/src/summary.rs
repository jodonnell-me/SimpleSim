//! One-line plain-English summaries of fixtures, loads and targets, shown as hover text
//! in the work tree (for example "Pressure 1 MPa on 2 faces").

use simplesim_core::{
    Fixture, FixtureKind, ForceDirection, ForceDistribution, Load, LoadKind, Project, Quantity,
    Target,
};

use crate::editors::fixture_kinds::{per_area_factor, per_area_label};
use crate::editors::gravity::gravity_text;

/// A number without needless decimals: `1` for 1.0, `2.5` for 2.5, `0.001` for 0.001.
pub fn fmt_number(value: f64) -> String {
    if !value.is_finite() {
        return "–".into();
    }
    if value.fract() == 0.0 && value.abs() < 1e12 {
        return format!("{value:.0}");
    }
    let text = format!("{value:.4}");
    text.trim_end_matches('0').trim_end_matches('.').to_owned()
}

/// "1 face", "2 faces".
fn count(n: usize, singular: &str, plural: &str) -> String {
    if n == 1 {
        format!("{n} {singular}")
    } else {
        format!("{n} {plural}")
    }
}

/// True when a target has no faces to act on (a face list or face group that is empty,
/// for example after a re-imported CAD file lost all its faces): it "needs faces".
pub fn needs_faces(project: &Project, target: &Target) -> bool {
    match target {
        Target::Faces { faces, .. } => faces.is_empty(),
        Target::FaceGroup { group } => project
            .face_group(*group)
            .is_some_and(|g| g.faces.is_empty()),
        Target::Beams { beams, .. } => beams.is_empty(),
        Target::BeamPoints { points, .. } => points.is_empty(),
        _ => false,
    }
}

/// Where something acts: "on 2 faces", "on the whole part", "on face group 'Ends'", or
/// "on no faces (needs faces)".
pub fn target_text(project: &Project, target: &Target) -> String {
    if needs_faces(project, target) {
        let what = match target {
            Target::Beams { .. } => "beams",
            Target::BeamPoints { .. } => "points",
            _ => "faces",
        };
        return format!("on no {what} (needs {what}: pick them again)");
    }
    match target {
        Target::Faces { faces, .. } => format!("on {}", count(faces.len(), "face", "faces")),
        Target::FaceGroup { group } => match project.face_group(*group) {
            Some(g) => format!("on face group '{}'", g.name),
            None => "on a face group".into(),
        },
        Target::Edges { edges, .. } => format!("on {}", count(edges.len(), "edge", "edges")),
        Target::EdgeGroup { group } => match project.edge_group(*group) {
            Some(g) => format!("on edge group '{}'", g.name),
            None => "on an edge group".into(),
        },
        Target::Body => "on the whole part".into(),
        Target::PartEdges { edges, .. } if edges.is_empty() => {
            "on no edges (needs edges: pick them again)".into()
        }
        Target::PartEdges { edges, .. } => format!("on {}", count(edges.len(), "edge", "edges")),
        Target::Beams { beams, .. } => format!("on {}", count(beams.len(), "beam", "beams")),
        Target::BeamPoints { points, .. } => {
            format!("on {}", count(points.len(), "point", "points"))
        }
    }
}

/// Summary of a fixture, for example "Fixed on 1 face".
pub fn fixture_summary(project: &Project, fixture: &Fixture) -> String {
    let units = project.display_units;
    let what = match &fixture.kind {
        FixtureKind::Fixed => "Fixed".to_owned(),
        FixtureKind::Roller => "Roller".to_owned(),
        FixtureKind::Hinge => "Hinge".to_owned(),
        FixtureKind::Displacement { x, y, z, .. } => {
            let length = |v: f64| {
                format!(
                    "{} {}",
                    fmt_number(units.to_display(Quantity::Length, v)),
                    units.unit_label(Quantity::Length)
                )
            };
            let parts: Vec<String> = [("X", x), ("Y", y), ("Z", z)]
                .into_iter()
                .filter_map(|(axis, v)| v.map(|v| format!("{axis} {}", length(v))))
                .collect();
            format!("Prescribed displacement ({})", parts.join(", "))
        }
        FixtureKind::Elastic { stiffness_per_area } => format!(
            "Elastic support {} {}",
            fmt_number(stiffness_per_area / per_area_factor(units)),
            per_area_label(units)
        ),
        FixtureKind::Cylindrical { .. } => "Cylindrical fixture".to_owned(),
    };
    format!("{what} {}", target_text(project, &fixture.target))
}

/// Summary of a load, for example "Pressure 1 MPa on 2 faces" or "Force 500 N on 2 faces".
pub fn load_summary(project: &Project, load: &Load) -> String {
    let target = target_text(project, &load.target);
    match &load.kind {
        LoadKind::Force {
            direction,
            distribution,
        } => {
            let newton = match direction {
                ForceDirection::Normal { magnitude } => magnitude.abs(),
                ForceDirection::Vector { force, .. } => {
                    (force.x * force.x + force.y * force.y + force.z * force.z).sqrt()
                }
            };
            match distribution {
                ForceDistribution::Total => format!("Force {} N {target}", fmt_number(newton)),
                ForceDistribution::PerFace => {
                    format!("Force {} N on each face {target}", fmt_number(newton))
                }
            }
        }
        LoadKind::Pressure { value } => match value {
            simplesim_core::Magnitude::Value(v) => {
                format!("Pressure {} MPa {target}", fmt_number(*v))
            }
            simplesim_core::Magnitude::Equation { text, .. } => {
                format!("Pressure {text} MPa {target}")
            }
        },
        LoadKind::ForcePerArea { value, .. } => match value {
            simplesim_core::Magnitude::Value(v) => {
                format!("Force per area {} MPa {target}", fmt_number(*v))
            }
            simplesim_core::Magnitude::Equation { text, .. } => {
                format!("Force per area {text} MPa {target}")
            }
        },
        LoadKind::Centrifugal { rpm, .. } => format!("Spinning at {} rpm", fmt_number(*rpm)),
        LoadKind::Gravity { acceleration } => gravity_text(*acceleration),
        LoadKind::Torque { value, .. } => {
            let units = project.display_units;
            format!(
                "Torque {} {} {target}",
                fmt_number(units.to_display(Quantity::Moment, value.abs())),
                units.unit_label(Quantity::Moment)
            )
        }
        LoadKind::Bearing { force } => {
            let units = project.display_units;
            let newton = (force.x * force.x + force.y * force.y + force.z * force.z).sqrt();
            format!(
                "Bearing load {} {} {target}",
                fmt_number(units.to_display(Quantity::Force, newton)),
                units.unit_label(Quantity::Force)
            )
        }
        LoadKind::Remote { .. } => format!("Remote load {target}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use simplesim_core::{FaceId, FixtureId, LoadId, PartId, Vec3};

    fn faces(n: u32) -> Target {
        Target::Faces {
            part: PartId(1),
            faces: (1..=n).map(FaceId).collect(),
        }
    }

    fn load(kind: LoadKind, target: Target) -> Load {
        Load {
            id: LoadId(9),
            name: "L".into(),
            suppressed: false,
            target,
            kind,
        }
    }

    #[test]
    fn numbers_drop_needless_decimals() {
        assert_eq!(fmt_number(1.0), "1");
        assert_eq!(fmt_number(500.0), "500");
        assert_eq!(fmt_number(2.5), "2.5");
        assert_eq!(fmt_number(0.25), "0.25");
        assert_eq!(fmt_number(f64::INFINITY), "–");
    }

    #[test]
    fn fixed_on_one_face() {
        let project = Project::new("p");
        let fixture = Fixture {
            id: FixtureId(3),
            name: "Base".into(),
            suppressed: false,
            target: faces(1),
            kind: FixtureKind::Fixed,
        };
        assert_eq!(fixture_summary(&project, &fixture), "Fixed on 1 face");
    }

    #[test]
    fn pressure_on_two_faces() {
        let project = Project::new("p");
        let l = load(
            LoadKind::Pressure {
                value: simplesim_core::Magnitude::Value(1.0),
            },
            faces(2),
        );
        assert_eq!(load_summary(&project, &l), "Pressure 1 MPa on 2 faces");
    }

    #[test]
    fn force_on_two_faces() {
        let project = Project::new("p");
        let l = load(
            LoadKind::Force {
                direction: ForceDirection::Normal { magnitude: 500.0 },
                distribution: ForceDistribution::Total,
            },
            faces(2),
        );
        assert_eq!(load_summary(&project, &l), "Force 500 N on 2 faces");
    }

    #[test]
    fn vector_force_uses_its_length() {
        let project = Project::new("p");
        let l = load(
            LoadKind::Force {
                direction: ForceDirection::Vector {
                    force: Vec3::new(3.0, 4.0, 0.0),
                    system: None,
                },
                distribution: ForceDistribution::Total,
            },
            faces(1),
        );
        assert_eq!(load_summary(&project, &l), "Force 5 N on 1 face");
    }

    #[test]
    fn gravity_is_on_the_whole_part() {
        let project = Project::new("p");
        let l = load(LoadKind::standard_gravity(), Target::Body);
        assert_eq!(load_summary(&project, &l), "Gravity 1 g, down");
    }
}

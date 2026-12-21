//! Checks and group look-up for local mesh controls (`MeshSettings::controls`).
//!
//! The mesher gets plain face and edge lists, so face and edge groups are replaced by
//! their members before meshing ([`Project::resolve_mesh_settings`]). The numbers a
//! control carries are checked here ([`mesh_control_problems`]); whether its faces are on
//! the study's part is checked by `cells::foreign_part_problems` and
//! `Project::validate`.

use crate::ids::{PartId, SectionId};
use crate::model::{MeshControl, MeshRegion, MeshSettings, Project, Target};

/// Plain-English problems with the numbers of the controls in `settings`; `who` names
/// where they are (for example "Mesh cell 'Fine'"). Empty means fine.
///
/// A control needs an element size above zero, a growth rate above 1, a sphere radius
/// above zero and a box whose minimum corner is below its maximum corner in X, Y and Z.
/// A control cannot be on edges of a 3D part (`Target::PartEdges`, a fixture target).
/// The limits of adaptive meshing are checked too ([`crate::AdaptiveSettings::problems`]).
pub fn mesh_control_problems(settings: &MeshSettings, who: &str) -> Vec<String> {
    let mut out = Vec::new();
    for (i, c) in settings.controls.iter().enumerate() {
        let name = format!("{who}: mesh control {}", i + 1);
        out.extend(control_problems(c, &name));
    }
    if let Some(a) = &settings.adaptive {
        out.extend(a.problems().iter().map(|why| format!("{who}: {why}.")));
    }
    out
}

fn control_problems(c: &MeshControl, name: &str) -> Vec<String> {
    let mut out = Vec::new();
    if !(c.size > 0.0 && c.size.is_finite()) {
        out.push(format!(
            "{name} needs an element size above zero, not {} mm.",
            c.size
        ));
    }
    if !(c.growth > 1.0 && c.growth.is_finite()) {
        out.push(format!(
            "{name} needs a growth rate above 1 (for example 1.3), not {}.",
            c.growth
        ));
    }
    match &c.region {
        MeshRegion::Sphere { centre, radius } => {
            if !(*radius > 0.0 && radius.is_finite()) {
                out.push(format!(
                    "{name} needs a sphere radius above zero, not {radius} mm."
                ));
            }
            if ![centre.x, centre.y, centre.z].iter().all(|v| v.is_finite()) {
                out.push(format!("{name} has a sphere centre that is not a number."));
            }
        }
        MeshRegion::Box { min, max } => {
            let ok = [(min.x, max.x), (min.y, max.y), (min.z, max.z)]
                .iter()
                .all(|(lo, hi)| lo.is_finite() && hi.is_finite() && lo < hi);
            if !ok {
                out.push(format!(
                    "{name} needs a box whose smallest corner is below its largest corner in X, Y and Z."
                ));
            }
        }
        MeshRegion::Target {
            target: Target::PartEdges { .. },
        } => {
            out.push(format!(
                "{name} is on edges of the part. A mesh control goes on faces, a sphere or a box."
            ));
        }
        MeshRegion::Target { .. } => {}
    }
    out
}

impl Project {
    /// A copy of `settings` in which every control on a face group or an edge group is
    /// replaced by a control on the group's current faces or edges. A group that no
    /// longer exists gives a control on no faces (the mesher then refuses it in plain
    /// words). Everything else is unchanged.
    pub fn resolve_mesh_settings(&self, settings: &MeshSettings) -> MeshSettings {
        let mut out = settings.clone();
        for c in &mut out.controls {
            if let MeshRegion::Target { target } = &mut c.region {
                match target {
                    Target::FaceGroup { group } => {
                        let (part, faces) = self
                            .face_group(*group)
                            .map_or((PartId(0), Vec::new()), |g| (g.part, g.faces.clone()));
                        *target = Target::Faces { part, faces };
                    }
                    Target::EdgeGroup { group } => {
                        let (section, edges) = self
                            .edge_group(*group)
                            .map_or((SectionId(0), Vec::new()), |g| (g.section, g.edges.clone()));
                        *target = Target::Edges { section, edges };
                    }
                    _ => {}
                }
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geom::Vec3;

    fn ctl(region: MeshRegion, size: f64, growth: f64) -> MeshSettings {
        MeshSettings {
            controls: vec![MeshControl {
                region,
                size,
                growth,
            }],
            ..Default::default()
        }
    }

    fn sphere(radius: f64) -> MeshRegion {
        MeshRegion::Sphere {
            centre: Vec3::new(0.0, 0.0, 0.0),
            radius,
        }
    }

    #[test]
    fn good_controls_have_no_problems() {
        let b = MeshRegion::Box {
            min: Vec3::new(0.0, 0.0, 0.0),
            max: Vec3::new(1.0, 2.0, 3.0),
        };
        assert!(mesh_control_problems(&ctl(sphere(5.0), 1.0, 1.3), "x").is_empty());
        assert!(mesh_control_problems(&ctl(b, 1.0, 1.3), "x").is_empty());
    }

    #[test]
    fn groups_are_replaced_by_their_members() {
        use crate::ids::{FaceGroupId, FaceId};
        let mut p = Project::new("t");
        p.face_groups.push(crate::model::FaceGroup {
            id: FaceGroupId(5),
            name: "holes".into(),
            part: PartId(2),
            faces: vec![FaceId(3), FaceId(4)],
        });
        let group = |id| {
            ctl(
                MeshRegion::Target {
                    target: Target::FaceGroup {
                        group: FaceGroupId(id),
                    },
                },
                1.0,
                1.3,
            )
        };
        let r = p.resolve_mesh_settings(&group(5));
        assert_eq!(
            r.controls[0].region,
            MeshRegion::Target {
                target: Target::Faces {
                    part: PartId(2),
                    faces: vec![FaceId(3), FaceId(4)]
                }
            }
        );
        // A group that is gone becomes a control on no faces.
        let r = p.resolve_mesh_settings(&group(9));
        assert!(matches!(
            &r.controls[0].region,
            MeshRegion::Target { target: Target::Faces { faces, .. } } if faces.is_empty()
        ));
    }

    #[test]
    fn bad_numbers_are_named() {
        let p = mesh_control_problems(&ctl(sphere(0.0), 0.0, 1.0), "Mesh cell 'A'");
        assert_eq!(p.len(), 3, "{p:?}");
        assert!(p[0].contains("element size above zero"));
        assert!(p[1].contains("growth rate above 1"));
        assert!(p[2].contains("sphere radius above zero"));
        let flat = MeshRegion::Box {
            min: Vec3::new(0.0, 0.0, 0.0),
            max: Vec3::new(1.0, 0.0, 3.0),
        };
        let p = mesh_control_problems(&ctl(flat, 1.0, 1.3), "x");
        assert_eq!(p.len(), 1);
        assert!(p[0].contains("smallest corner is below"));
        let p = mesh_control_problems(&ctl(sphere(1.0), f64::NAN, f64::NAN), "x");
        assert_eq!(p.len(), 2);
    }
}

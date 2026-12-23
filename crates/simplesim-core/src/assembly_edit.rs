//! Rules of the assembly tools that the window, the command line and the AI tools share:
//! what a typed place of a part means, how imported parts join a study, and when a material
//! is added to the project instead of using the one that is there.

use crate::command::Command;
use crate::ids::{FaceId, MaterialId, PartId, StudyId};
use crate::model::{Face, Material, Part, Project};
use crate::placement::Placement;
use crate::session::Group;
use crate::{CommandError, Vec3};

impl Part {
    /// The middle of the part as it is in its CAD file: the mean of its face centres,
    /// weighted by their areas. A typed turn is about this point.
    pub fn file_middle(&self) -> Vec3 {
        let faces = self.file_faces();
        let area: f64 = faces.iter().map(|f| f.area).sum();
        if area <= 0.0 {
            return Vec3::default();
        }
        let mean = |k: usize| {
            faces
                .iter()
                .map(|f| f.centroid.to_array()[k] * f.area)
                .sum::<f64>()
                / area
        };
        Vec3::new(mean(0), mean(1), mean(2))
    }

    /// The face with this number, at its place.
    pub fn face(&self, id: FaceId) -> Option<&Face> {
        self.faces.iter().find(|f| f.id == id)
    }

    /// The part's place as it is typed: how far its middle is moved from where the CAD
    /// file has it (mm), and how far it is turned about it (degrees about X, Y, Z).
    pub fn typed_place(&self) -> (Vec3, [f64; 3]) {
        let place = self.placement.unwrap_or_default();
        let middle = self.file_middle();
        (place.point(middle).minus(middle), place.angles_deg)
    }

    /// The placement for a typed place (see [`Part::typed_place`]); `None` for the CAD
    /// position.
    pub fn place_typed(&self, moved: Vec3, angles_deg: [f64; 3]) -> Option<Placement> {
        let place = Placement::about(self.file_middle(), angles_deg, moved);
        (!place.is_identity()).then_some(place)
    }
}

/// Which material of the project stands for a wanted material.
#[derive(Debug, Clone, PartialEq)]
pub struct MaterialPlan {
    /// The command that adds it; `None` when the project has it already. It must be the
    /// next command applied.
    pub add: Option<Command>,
    /// Its id, after `add`.
    pub id: MaterialId,
    /// Its name in the project.
    pub name: String,
}

/// The project's material with the name and values of `material`, else a copy to add (with
/// a number behind the name when another material has it).
pub fn material_plan(project: &Project, material: &Material) -> MaterialPlan {
    let same =
        (project.materials.iter()).find(|m| m.name == material.name && same_values(m, material));
    if let Some(m) = same {
        return MaterialPlan {
            add: None,
            id: m.id,
            name: m.name.clone(),
        };
    }
    let name = free_material_name(project, &material.name);
    let mut copy = material.clone();
    copy.name = name.clone();
    MaterialPlan {
        add: Some(Command::AddMaterial { material: copy }),
        id: MaterialId(project.next_id),
        name,
    }
}

/// [`material_plan`] carried out in a group of commands: the material's id and name.
pub fn project_material(
    g: &mut Group,
    material: &Material,
) -> Result<(MaterialId, String), CommandError> {
    let plan = material_plan(g.project(), material);
    let id = match plan.add {
        Some(command) => (g.apply(command)?.created.first()).map_or(plan.id, |i| MaterialId(*i)),
        None => plan.id,
    };
    Ok((id, plan.name))
}

/// True when two materials have the same values (names and ids are not compared).
pub fn same_values(a: &Material, b: &Material) -> bool {
    a.youngs_modulus == b.youngs_modulus
        && a.poisson_ratio == b.poisson_ratio
        && a.density == b.density
        && a.yield_strength == b.yield_strength
        && a.ultimate_strength == b.ultimate_strength
        && a.compressive_strength == b.compressive_strength
        && a.notes == b.notes
        && a.orthotropic == b.orthotropic
}

/// `name` if no material has it, else "name (2)", "name (3)" and so on.
fn free_material_name(project: &Project, name: &str) -> String {
    let taken = |candidate: &str| project.materials.iter().any(|m| m.name == candidate);
    if !taken(name) {
        return name.to_owned();
    }
    (2..)
        .map(|n| format!("{name} ({n})"))
        .find(|candidate| !taken(candidate))
        .unwrap_or_else(|| name.to_owned())
}

/// Gives new `parts` to `study`: beside its parts in a 3D study that has some, otherwise
/// as its part.
pub fn add_parts_to_study(
    g: &mut Group,
    study: StudyId,
    parts: &[PartId],
) -> Result<(), CommandError> {
    let Some(s) = g.project().study(study) else {
        return Ok(());
    };
    let beside = !s.dimension.is_2d() && s.part.is_some();
    if beside || parts.len() > 1 {
        let mut all = s.parts();
        all.extend_from_slice(parts);
        g.apply(Command::SetStudyParts { study, parts: all })?;
    } else {
        g.apply(Command::SetStudyPart {
            study,
            part: parts.first().copied(),
        })?;
    }
    Ok(())
}

//! The starter materials that ship with SimpleSim.
//!
//! Values are typical room-temperature handbook values in internal units (MPa, t/mm³).
//! Each one carries a [`MaterialSource::BuiltIn`] reference. Users copy one into a project
//! with `Command::AddMaterial` before it is used.

use crate::ids::MaterialId;
use crate::model::{Material, MaterialSource};

/// Reference text for the metals.
const METAL_REFERENCE: &str = "Typical room-temperature handbook values (ASM Handbook Vol. 1–2; MatWeb-independent). Check your supplier's certified data for design.";

/// Reference text for the plastics.
const PLASTIC_REFERENCE: &str =
    "Typical values; vary with grade and process. 3D-printed parts are weaker across layers.";

/// Converts a density in kg/m³ to the internal t/mm³ (1 kg/m³ = 1e-12 t/mm³).
fn density_from_kg_per_m3(kg_per_m3: f64) -> f64 {
    kg_per_m3 * 1e-12
}

/// Builds one starter material. The id is a placeholder: `Command::AddMaterial`
/// replaces it when the material is added to a project.
fn starter(
    name: &str,
    youngs_modulus: f64,
    poisson_ratio: f64,
    density_kg_per_m3: f64,
    yield_strength: f64,
    ultimate_strength: f64,
    reference: &str,
) -> Material {
    Material {
        id: MaterialId(0),
        name: name.to_owned(),
        youngs_modulus,
        poisson_ratio,
        density: density_from_kg_per_m3(density_kg_per_m3),
        yield_strength: Some(yield_strength),
        ultimate_strength: Some(ultimate_strength),
        notes: String::new(),
        source: MaterialSource::BuiltIn {
            reference: reference.to_owned(),
        },
    }
}

/// The six starter materials, in display order: three metals, then two plastics.
///
/// Values (E in MPa, density in kg/m³ converted to t/mm³, yield and ultimate in MPa):
/// steel AISI 1020 hot rolled, stainless AISI 304 annealed, aluminium 6061-T6,
/// titanium Ti-6Al-4V annealed, ABS (moulded) and PLA (3D printed).
pub fn starter_materials() -> Vec<Material> {
    vec![
        starter(
            "Steel, AISI 1020 hot rolled",
            200_000.0,
            0.29,
            7870.0,
            210.0,
            380.0,
            METAL_REFERENCE,
        ),
        starter(
            "Stainless steel, AISI 304 annealed",
            193_000.0,
            0.29,
            8000.0,
            215.0,
            505.0,
            METAL_REFERENCE,
        ),
        starter(
            "Aluminium 6061-T6",
            68_900.0,
            0.33,
            2700.0,
            276.0,
            310.0,
            METAL_REFERENCE,
        ),
        starter(
            "Titanium Ti-6Al-4V annealed",
            113_800.0,
            0.342,
            4430.0,
            880.0,
            950.0,
            METAL_REFERENCE,
        ),
        starter(
            "ABS (moulded)",
            2300.0,
            0.35,
            1050.0,
            40.0,
            44.0,
            PLASTIC_REFERENCE,
        ),
        starter(
            "PLA (3D printed)",
            3500.0,
            0.36,
            1240.0,
            50.0,
            60.0,
            PLASTIC_REFERENCE,
        ),
    ]
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::{Command, Project, Session};

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() <= 1e-15 + 1e-12 * b.abs()
    }

    #[test]
    fn there_are_six_starter_materials_with_their_names() {
        let names: Vec<String> = starter_materials().into_iter().map(|m| m.name).collect();
        assert_eq!(
            names,
            [
                "Steel, AISI 1020 hot rolled",
                "Stainless steel, AISI 304 annealed",
                "Aluminium 6061-T6",
                "Titanium Ti-6Al-4V annealed",
                "ABS (moulded)",
                "PLA (3D printed)",
            ]
        );
    }

    #[test]
    fn densities_are_converted_from_kg_per_m3_to_t_per_mm3() {
        let expected = [7870.0, 8000.0, 2700.0, 4430.0, 1050.0, 1240.0];
        for (material, kg) in starter_materials().iter().zip(expected) {
            assert!(
                close(material.density, kg * 1e-12),
                "{}: {} t/mm³",
                material.name,
                material.density
            );
        }
        // Steel: 7870 kg/m³ is 7.87e-9 t/mm³.
        assert!(close(starter_materials()[0].density, 7.87e-9));
    }

    #[test]
    fn stiffness_and_strength_match_the_table() {
        let m = starter_materials();
        assert_eq!(m[0].youngs_modulus, 200_000.0);
        assert_eq!(m[0].poisson_ratio, 0.29);
        assert_eq!(m[0].yield_strength, Some(210.0));
        assert_eq!(m[0].ultimate_strength, Some(380.0));
        assert_eq!(m[3].youngs_modulus, 113_800.0);
        assert_eq!(m[3].poisson_ratio, 0.342);
        assert_eq!(m[4].yield_strength, Some(40.0));
        assert_eq!(m[5].ultimate_strength, Some(60.0));
    }

    #[test]
    fn every_material_has_a_yield_strength_and_a_built_in_reference() {
        for m in starter_materials() {
            assert!(m.yield_strength.is_some(), "{}", m.name);
            assert!(m.notes.is_empty(), "{}", m.name);
            match &m.source {
                MaterialSource::BuiltIn { reference } => assert!(!reference.is_empty()),
                MaterialSource::User => panic!("{} should be built in", m.name),
            }
        }
        let plastic = starter_materials().remove(5);
        assert!(matches!(
            plastic.source,
            MaterialSource::BuiltIn { ref reference } if reference.contains("3D-printed parts are weaker")
        ));
    }

    #[test]
    fn every_starter_material_is_valid_once_added_to_a_project() {
        let mut session = Session::new(Project::new("materials"));
        for material in starter_materials() {
            let outcome = session.apply(Command::AddMaterial { material }).unwrap();
            assert_eq!(outcome.created.len(), 1);
        }
        assert_eq!(session.project().materials.len(), 6);
        assert!(session.project().validate().is_empty());
    }
}

//! The built-in material library that ships with SimpleSim: metals, plastics and
//! 3D-printing materials.
//!
//! Values are typical room-temperature values in internal units (MPa, t/mm³). Each one
//! carries a [`MaterialSource::BuiltIn`] reference naming its public source. Where a value
//! has not been checked against that source yet, the reference says "typical value, to be
//! checked". Users copy one into a project with `Command::AddMaterial` before it is used.
//! The group a material belongs to is not saved in project files.

use crate::ids::MaterialId;
use crate::model::{Material, MaterialSource};

/// The group a built-in material is listed under.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MaterialGroup {
    /// Steels, stainless steels, aluminium, titanium, copper alloys and cast iron.
    Metals,
    /// Moulded engineering plastics.
    Plastics,
    /// Materials for 3D printing (printed parts are weaker across layers).
    Printing3d,
}

impl MaterialGroup {
    /// Every group, in display order.
    pub const ALL: [MaterialGroup; 3] = [
        MaterialGroup::Metals,
        MaterialGroup::Plastics,
        MaterialGroup::Printing3d,
    ];

    /// The heading shown for the group.
    pub fn label(self) -> &'static str {
        match self {
            MaterialGroup::Metals => "Metals",
            MaterialGroup::Plastics => "Plastics",
            MaterialGroup::Printing3d => "3D printing",
        }
    }
}

/// Converts a density in kg/m³ to the internal t/mm³ (1 kg/m³ = 1e-12 t/mm³).
fn density_from_kg_per_m3(kg_per_m3: f64) -> f64 {
    kg_per_m3 * 1e-12
}

/// One row of the library table. Units: E and strengths in MPa, density in kg/m³.
struct Row {
    group: MaterialGroup,
    name: &'static str,
    e: f64,
    nu: f64,
    kg_m3: f64,
    /// `None` for brittle materials with no yield point.
    yield_mpa: Option<f64>,
    ultimate_mpa: f64,
    reference: &'static str,
    /// Ultimate compressive strength (positive), only where a source names one.
    compressive_mpa: Option<f64>,
    /// Where the compressive strength comes from (added to the reference).
    compressive_reference: &'static str,
}

impl Row {
    /// Adds a compressive strength (MPa, positive) with the source that names it.
    fn with_compressive(mut self, mpa: f64, reference: &'static str) -> Row {
        self.compressive_mpa = Some(mpa);
        self.compressive_reference = reference;
        self
    }
}

#[allow(clippy::too_many_arguments)]
const fn row(
    group: MaterialGroup,
    name: &'static str,
    e: f64,
    nu: f64,
    kg_m3: f64,
    yield_mpa: Option<f64>,
    ultimate_mpa: f64,
    reference: &'static str,
) -> Row {
    Row {
        group,
        name,
        e,
        nu,
        kg_m3,
        yield_mpa,
        ultimate_mpa,
        reference,
        compressive_mpa: None,
        compressive_reference: "",
    }
}

use MaterialGroup::{Metals as M, Plastics as P, Printing3d as D};

/// ASM Handbook Vol. 1 (irons, steels) reference, for the carbon and alloy steels.
const ASM1: &str = "ASM Handbook Vol. 1, Properties and Selection: Irons, Steels, and High-Performance Alloys (typical room-temperature values).";
/// Same, flagged as not yet checked against the book.
const ASM1_CHECK: &str = "ASM Handbook Vol. 1, Properties and Selection: Irons, Steels, and High-Performance Alloys. Typical value, to be checked.";
/// ASM Handbook Vol. 2 (nonferrous alloys) reference.
const ASM2: &str = "ASM Handbook Vol. 2, Properties and Selection: Nonferrous Alloys and Special-Purpose Materials (typical room-temperature values).";
/// Same, flagged as not yet checked against the book.
const ASM2_CHECK: &str = "ASM Handbook Vol. 2, Properties and Selection: Nonferrous Alloys and Special-Purpose Materials. Typical value, to be checked.";
/// Generic injection-moulding datasheet note for the plastics.
/// Note for the dry nylons: humid (conditioned) nylon is much softer.
const NYLON_CHECK: &str = "Typical published datasheet values for a general-purpose moulding grade, dry as moulded (makers' datasheets). Nylon absorbs water: humid (conditioned) nylon has a Young's modulus of only about 1000-1800 MPa and lower strength. Typical value, to be checked.";

const PLASTIC_CHECK: &str = "Typical published datasheet values for a general-purpose moulding grade (makers' datasheets); grades vary. Typical value, to be checked.";

/// The whole table, in display order.
fn rows() -> Vec<Row> {
    vec![
        // Metals.
        row(
            M,
            "Steel, AISI 1020 hot rolled",
            200_000.0,
            0.29,
            7870.0,
            Some(210.0),
            380.0,
            ASM1,
        ),
        row(
            M,
            "Stainless steel, AISI 304 annealed",
            193_000.0,
            0.29,
            8000.0,
            Some(215.0),
            505.0,
            ASM1,
        ),
        row(
            M,
            "Aluminium 6061-T6",
            68_900.0,
            0.33,
            2700.0,
            Some(276.0),
            310.0,
            ASM2,
        ),
        row(
            M,
            "Titanium Ti-6Al-4V annealed",
            113_800.0,
            0.342,
            4430.0,
            Some(880.0),
            950.0,
            "ASM Handbook Vol. 2, annealed Ti-6Al-4V (typical room-temperature values; MMPDS gives design minimums, which are lower). Typical value, to be checked.",
        ),
        row(
            M,
            "Steel, AISI 1018 cold drawn",
            205_000.0,
            0.29,
            7870.0,
            Some(370.0),
            440.0,
            ASM1_CHECK,
        ),
        row(
            M,
            "Steel, AISI 1045 hot rolled",
            205_000.0,
            0.29,
            7850.0,
            Some(310.0),
            565.0,
            ASM1_CHECK,
        ),
        row(
            M,
            "Steel, AISI 4140 annealed",
            205_000.0,
            0.29,
            7850.0,
            Some(417.0),
            655.0,
            ASM1_CHECK,
        ),
        row(
            M,
            "Stainless steel, AISI 316 annealed",
            193_000.0,
            0.29,
            8000.0,
            Some(205.0),
            515.0,
            ASM1_CHECK,
        ),
        row(
            M,
            "Aluminium 6082-T6",
            70_000.0,
            0.33,
            2700.0,
            Some(260.0),
            310.0,
            "Typical values for 6082-T6, close to the EN 485-2 minimums (about 250-255 MPa yield); E and density typical. Typical value, to be checked.",
        ),
        row(
            M,
            "Aluminium 7075-T6",
            71_700.0,
            0.33,
            2810.0,
            Some(503.0),
            572.0,
            "ASM Handbook Vol. 2 and MMPDS (typical values for 7075-T6). Typical value, to be checked.",
        ),
        row(
            M,
            "Brass C360 free-cutting, half hard",
            97_000.0,
            0.34,
            8500.0,
            Some(310.0),
            385.0,
            ASM2_CHECK,
        ),
        row(
            M,
            "Copper C110 annealed",
            117_000.0,
            0.34,
            8940.0,
            Some(69.0),
            220.0,
            ASM2_CHECK,
        ),
        row(
            M,
            "Grey cast iron, ASTM A48 class 30",
            100_000.0,
            0.26,
            7200.0,
            None,
            214.0,
            "ASTM A48 class 30 (minimum tensile 207 MPa; the 214 MPa used is the ASM typical value); ASM Handbook Vol. 1 for E and density. Brittle: no yield point, and much stronger in compression. Typical value, to be checked.",
        )
        .with_compressive(
            752.0,
            "Compressive strength 752 MPa (109 kpsi) for ASTM No. 30 grey cast iron: Budynas & Nisbett, Shigley's Mechanical Engineering Design, 10th ed., Table A-24. Typical value, to be checked.",
        ),
        // Plastics.
        row(
            P,
            "ABS (moulded)",
            2300.0,
            0.35,
            1050.0,
            Some(40.0),
            44.0,
            "Typical published datasheet values for general-purpose moulded ABS (makers' datasheets); grades vary. Typical value, to be checked.",
        ),
        row(
            P,
            "Polycarbonate (PC)",
            2400.0,
            0.37,
            1200.0,
            Some(62.0),
            65.0,
            PLASTIC_CHECK,
        ),
        row(
            P,
            "Nylon 6 (PA6), dry",
            2900.0,
            0.39,
            1140.0,
            Some(75.0),
            80.0,
            NYLON_CHECK,
        ),
        row(
            P,
            "Nylon 66 (PA66), dry",
            3000.0,
            0.39,
            1140.0,
            Some(80.0),
            85.0,
            NYLON_CHECK,
        ),
        row(
            P,
            "Acetal (POM) homopolymer",
            3100.0,
            0.35,
            1410.0,
            Some(66.0),
            70.0,
            PLASTIC_CHECK,
        ),
        row(
            P,
            "PEEK",
            3600.0,
            0.38,
            1300.0,
            Some(98.0),
            100.0,
            PLASTIC_CHECK,
        ),
        row(
            P,
            "Polypropylene (PP) homopolymer",
            1500.0,
            0.42,
            905.0,
            Some(35.0),
            36.0,
            PLASTIC_CHECK,
        ),
        row(
            P,
            "HDPE",
            1000.0,
            0.42,
            950.0,
            Some(26.0),
            30.0,
            PLASTIC_CHECK,
        ),
        row(
            P,
            "Acrylic (PMMA)",
            3100.0,
            0.37,
            1180.0,
            Some(65.0),
            72.0,
            PLASTIC_CHECK,
        ),
        row(
            P,
            "PET",
            2800.0,
            0.38,
            1370.0,
            Some(55.0),
            60.0,
            PLASTIC_CHECK,
        ),
        row(
            P,
            "PVC, rigid",
            3000.0,
            0.38,
            1400.0,
            Some(50.0),
            52.0,
            PLASTIC_CHECK,
        ),
        // 3D printing.
        row(
            D,
            "PLA (3D printed)",
            3500.0,
            0.36,
            1240.0,
            Some(50.0),
            60.0,
            "Typical values for printed PLA (e.g. Prusament PLA technical data sheet); printed parts are weaker across layers. Typical value, to be checked.",
        ),
        row(
            D,
            "PETG (3D printed)",
            2100.0,
            0.38,
            1270.0,
            Some(45.0),
            50.0,
            "Typical values for printed PETG (e.g. Prusament PETG technical data sheet); printed parts are weaker across layers. Typical value, to be checked.",
        ),
        row(
            D,
            "ABS (3D printed)",
            2200.0,
            0.35,
            1040.0,
            Some(32.0),
            36.0,
            "Typical values for printed ABS (e.g. Ultimaker ABS technical data sheet); printed parts are weaker across layers. Typical value, to be checked.",
        ),
        row(
            D,
            "ASA (3D printed)",
            2100.0,
            0.35,
            1070.0,
            Some(35.0),
            40.0,
            "Typical values for printed ASA (e.g. Prusament ASA technical data sheet); printed parts are weaker across layers. Typical value, to be checked.",
        ),
        row(
            D,
            "Nylon PA12 (3D printed, powder bed)",
            1700.0,
            0.39,
            1010.0,
            Some(45.0),
            48.0,
            "Typical values for powder-bed PA12 (e.g. HP Multi Jet Fusion PA12 datasheet), in the build plane; weaker across layers. Typical value, to be checked.",
        ),
        row(
            D,
            "TPU 95A (3D printed, rubbery)",
            40.0,
            0.48,
            1210.0,
            Some(8.0),
            35.0,
            "Typical values for printed TPU 95A (e.g. Ultimaker TPU 95A technical data sheet). Rubbery: results are only indicative because the material is not linear; weaker across layers. Typical value, to be checked.",
        ),
        row(
            D,
            "Carbon-filled nylon (3D printed)",
            2400.0,
            0.38,
            1200.0,
            Some(36.0),
            40.0,
            "Typical values for chopped-carbon-fibre nylon (e.g. Markforged Onyx datasheet); printed parts are weaker across layers. Typical value, to be checked.",
        ),
        row(
            D,
            "Resin, standard SLA",
            2800.0,
            0.38,
            1100.0,
            Some(60.0),
            65.0,
            "Typical values for a standard SLA resin after post-cure (e.g. Formlabs Standard Grey technical data sheet); weaker across layers. Typical value, to be checked.",
        ),
    ]
}

/// Builds a [`Material`] from a table row. The id is a placeholder: `Command::AddMaterial`
/// replaces it when the material is added to a project.
fn build(r: &Row) -> Material {
    Material {
        orthotropic: None,
        id: MaterialId(0),
        name: r.name.to_owned(),
        youngs_modulus: r.e,
        poisson_ratio: r.nu,
        density: density_from_kg_per_m3(r.kg_m3),
        yield_strength: r.yield_mpa,
        ultimate_strength: Some(r.ultimate_mpa),
        compressive_strength: r.compressive_mpa,
        notes: String::new(),
        source: MaterialSource::BuiltIn {
            reference: if r.compressive_reference.is_empty() {
                r.reference.to_owned()
            } else {
                format!("{} {}", r.reference, r.compressive_reference)
            },
        },
    }
}

/// The built-in material library with each material's group, in display order
/// (metals, then plastics, then 3D-printing materials).
pub fn builtin_materials() -> Vec<(MaterialGroup, Material)> {
    rows().iter().map(|r| (r.group, build(r))).collect()
}

/// The built-in materials without their groups, in the same order as
/// [`builtin_materials`]. Kept for callers that do not need the groups.
pub fn starter_materials() -> Vec<Material> {
    rows().iter().map(build).collect()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::{Command, Project, Session};
    use std::collections::HashSet;

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() <= 1e-15 + 1e-12 * b.abs()
    }

    fn reference(m: &Material) -> &str {
        match &m.source {
            MaterialSource::BuiltIn { reference } => reference,
            MaterialSource::User => "",
        }
    }

    #[test]
    fn the_library_has_about_thirty_materials_with_unique_names() {
        let all = builtin_materials();
        assert!((28..=34).contains(&all.len()), "{} materials", all.len());
        let names: HashSet<&str> = all.iter().map(|(_, m)| m.name.as_str()).collect();
        assert_eq!(names.len(), all.len());
        assert_eq!(starter_materials().len(), all.len());
    }

    #[test]
    fn every_value_is_physical() {
        for (_, m) in builtin_materials() {
            assert!(m.youngs_modulus > 0.0, "{}", m.name);
            assert!(m.poisson_ratio > 0.0 && m.poisson_ratio < 0.5, "{}", m.name);
            assert!(m.density > 0.0, "{}", m.name);
            let ultimate = m.ultimate_strength.unwrap();
            assert!(ultimate > 0.0, "{}", m.name);
            if let Some(y) = m.yield_strength {
                assert!(y > 0.0 && y <= ultimate, "{}", m.name);
            }
            // Densities are between 0.8 and 9 g/cm³ (8e-10 to 9e-9 t/mm³).
            assert!(m.density > 8e-10 && m.density < 9e-9, "{}", m.name);
        }
    }

    #[test]
    fn every_material_has_a_source_note_and_is_built_in() {
        for (_, m) in builtin_materials() {
            assert!(reference(&m).len() > 20, "{} has no source note", m.name);
            assert!(m.notes.is_empty(), "{}", m.name);
        }
    }

    #[test]
    fn every_group_is_used_and_printed_materials_warn_about_layers() {
        let all = builtin_materials();
        for group in MaterialGroup::ALL {
            assert!(
                all.iter().any(|(g, _)| *g == group),
                "{} is empty",
                group.label()
            );
        }
        for (_, m) in all.iter().filter(|(g, _)| *g == MaterialGroup::Printing3d) {
            assert!(reference(m).contains("weaker across layers"), "{}", m.name);
        }
    }

    #[test]
    fn groups_are_listed_in_order_and_the_first_materials_are_stable() {
        let all = builtin_materials();
        let order: Vec<MaterialGroup> = all.iter().map(|(g, _)| *g).collect();
        let mut sorted = order.clone();
        sorted.sort_by_key(|g| MaterialGroup::ALL.iter().position(|x| x == g));
        assert_eq!(order, sorted);
        // The app and its tests rely on steel first and aluminium 6061-T6 third.
        assert_eq!(all[0].1.name, "Steel, AISI 1020 hot rolled");
        assert_eq!(all[2].1.name, "Aluminium 6061-T6");
    }

    #[test]
    fn densities_are_converted_from_kg_per_m3_to_t_per_mm3() {
        // Steel: 7870 kg/m³ is 7.87e-9 t/mm³.
        assert!(close(starter_materials()[0].density, 7.87e-9));
        let aluminium = &starter_materials()[2];
        assert!(close(aluminium.density, 2.7e-9));
    }

    #[test]
    fn stiffness_and_strength_of_the_original_materials_are_unchanged() {
        let m = starter_materials();
        assert_eq!(m[0].youngs_modulus, 200_000.0);
        assert_eq!(m[0].poisson_ratio, 0.29);
        assert_eq!(m[0].yield_strength, Some(210.0));
        assert_eq!(m[0].ultimate_strength, Some(380.0));
        assert_eq!(m[3].youngs_modulus, 113_800.0);
        assert_eq!(m[3].poisson_ratio, 0.342);
    }

    #[test]
    fn every_material_is_valid_once_added_to_a_project() {
        let mut session = Session::new(Project::new("materials"));
        let count = builtin_materials().len();
        for material in starter_materials() {
            let outcome = session.apply(Command::AddMaterial { material }).unwrap();
            assert_eq!(outcome.created.len(), 1);
        }
        assert_eq!(session.project().materials.len(), count);
        assert!(session.project().validate().is_empty());
    }

    #[test]
    fn only_materials_with_a_named_source_have_a_compressive_strength() {
        let with: Vec<Material> = starter_materials()
            .into_iter()
            .filter(|m| m.compressive_strength.is_some())
            .collect();
        assert_eq!(with.len(), 1);
        let iron = &with[0];
        assert_eq!(iron.name, "Grey cast iron, ASTM A48 class 30");
        assert_eq!(iron.compressive_strength, Some(752.0));
        let r = reference(iron);
        assert!(
            r.contains("Table A-24") && r.contains("to be checked"),
            "{r}"
        );
        assert!(iron.compressive_strength > iron.ultimate_strength);
    }
}

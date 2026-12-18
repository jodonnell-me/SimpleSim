//! The Materials tab of the right panel: a searchable list of the starter materials and
//! the project's materials, with their main values. "Assign" puts the material in the
//! active study (adding it to the project first if it is not there yet).

use egui::{RichText, ScrollArea, TextEdit, Ui};
use simplesim_core::materials::{MaterialGroup, builtin_materials};
use simplesim_core::{
    Command, CommandError, DisplayUnits, Material, MaterialId, Project, Quantity, StudyId,
};

use crate::app::SimpleSimApp;
use crate::document::Document;
use crate::summary::fmt_number;

/// Draws the search box and the two lists.
pub fn show(app: &mut SimpleSimApp, ui: &mut Ui) {
    ui.horizontal(|ui| {
        ui.label("Search");
        ui.add(
            TextEdit::singleline(&mut app.setup.material_filter)
                .hint_text("Type part of a name")
                .desired_width(200.0),
        );
    });
    ui.add_space(4.0);

    let study = app.doc.active_study().map(|s| s.id);
    let units = app.doc.project().display_units;
    let current = study.and_then(|id| current_material_name(app.doc.project(), id));
    let filter = app.setup.material_filter.clone();

    let in_project: Vec<Material> = app
        .doc
        .project()
        .materials
        .iter()
        .filter(|m| matches_filter(&m.name, &filter))
        .cloned()
        .collect();
    let starters: Vec<(MaterialGroup, Material)> = builtin_materials()
        .into_iter()
        .filter(|(_, m)| matches_filter(&m.name, &filter))
        .collect();

    let mut assign = None;
    ScrollArea::vertical()
        .id_salt("materials_list")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            if !in_project.is_empty() {
                ui.label(RichText::new("In this project").strong());
                for material in &in_project {
                    if material_row(ui, material, units, current.as_deref(), study.is_some()) {
                        assign = Some(material.clone());
                    }
                }
                ui.add_space(8.0);
            }
            ui.label(RichText::new("Starter materials").strong());
            if starters.is_empty() && in_project.is_empty() {
                ui.label(RichText::new("No material matches the search.").weak());
            }
            for group in MaterialGroup::ALL {
                let in_group: Vec<&Material> = starters
                    .iter()
                    .filter(|(g, _)| *g == group)
                    .map(|(_, m)| m)
                    .collect();
                if in_group.is_empty() {
                    continue;
                }
                ui.add_space(4.0);
                ui.label(RichText::new(group.label()).italics());
                for material in in_group {
                    if material_row(ui, material, units, current.as_deref(), study.is_some()) {
                        assign = Some(material.clone());
                    }
                }
            }
        });

    if let (Some(material), Some(study)) = (assign, study) {
        match assign_material(&mut app.doc, study, &material) {
            Ok(_) => app.status_note = format!("Assigned {}", material.name),
            Err(e) => app.error = Some(e.to_string()),
        }
    }
}

/// One material: name, main values, and the Assign button. True when Assign was clicked.
fn material_row(
    ui: &mut Ui,
    material: &Material,
    units: DisplayUnits,
    current: Option<&str>,
    has_study: bool,
) -> bool {
    let mut clicked = false;
    ui.horizontal(|ui| {
        ui.label(RichText::new(&material.name).strong());
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let assigned = current == Some(material.name.as_str());
            if assigned {
                ui.label(RichText::new("Assigned").weak());
            } else if ui
                .add_enabled(has_study, egui::Button::new("Assign"))
                .on_disabled_hover_text("Add a study first")
                .clicked()
            {
                clicked = true;
            }
        });
    });
    let values = ui.label(RichText::new(property_line(units, material)).weak());
    if let simplesim_core::MaterialSource::BuiltIn { reference } = &material.source {
        values.on_hover_text(format!("Source: {reference}"));
    }
    ui.add_space(4.0);
    clicked
}

/// The main values in display units, with unit labels, for example
/// "E 200000 MPa · ν 0.29 · density 7.870e-9 t/mm³ · yield 210 MPa".
pub fn property_line(units: DisplayUnits, material: &Material) -> String {
    let e = units.to_display(Quantity::Stress, material.youngs_modulus);
    let density = units.to_display(Quantity::Density, material.density);
    let yield_text = match material.yield_strength {
        Some(y) => format!(
            "yield {} {}",
            fmt_value(units.to_display(Quantity::Stress, y)),
            units.unit_label(Quantity::Stress)
        ),
        None => "yield not set".to_owned(),
    };
    format!(
        "E {} {} · ν {} · density {} {} · {}",
        fmt_value(e),
        units.unit_label(Quantity::Stress),
        fmt_number(material.poisson_ratio),
        fmt_value(density),
        units.unit_label(Quantity::Density),
        yield_text
    )
}

/// A value for display. Very small numbers (such as densities in t/mm³) use scientific
/// notation so they do not show as zero.
fn fmt_value(value: f64) -> String {
    if value != 0.0 && value.abs() < 1e-3 {
        format!("{value:.3e}")
    } else {
        fmt_number(value)
    }
}

/// True when `query` is empty or part of `name`, ignoring case.
pub fn matches_filter(name: &str, query: &str) -> bool {
    let query = query.trim().to_lowercase();
    query.is_empty() || name.to_lowercase().contains(&query)
}

/// The name of the material the study uses, if any.
fn current_material_name(project: &Project, study: StudyId) -> Option<String> {
    let study = project.study(study)?;
    project
        .material_cell(study.material_cell)?
        .material
        .and_then(|m| project.material(m))
        .map(|m| m.name.clone())
}

/// Assigns a material to a study, as one undo step ("Assign material 'x'"). The material is
/// added to the project first, unless a material of the same name is already there (then
/// that one is used). The commands are `AddMaterial` (only when needed) and
/// `SetStudyMaterial` (only when the study uses another material).
pub fn assign_material(
    doc: &mut Document,
    study: StudyId,
    material: &Material,
) -> Result<MaterialId, CommandError> {
    doc.apply_group(format!("Assign material '{}'", material.name), |g| {
        let existing = g
            .project()
            .materials
            .iter()
            .find(|m| m.name == material.name)
            .map(|m| m.id);
        let id = match existing {
            Some(id) => id,
            None => {
                let outcome = g.apply(Command::AddMaterial {
                    material: material.clone(),
                })?;
                MaterialId(outcome.created[0])
            }
        };
        if current_material_name(g.project(), study).as_deref() != Some(material.name.as_str()) {
            g.apply(Command::SetStudyMaterial {
                study,
                material: Some(id),
            })?;
        }
        Ok(id)
    })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use simplesim_core::materials::starter_materials;

    #[test]
    fn assign_adds_the_material_once_and_sets_the_study_cell() {
        let mut doc = Document::new();
        let study = doc.active_study().unwrap().id;
        let steel = starter_materials().remove(0);

        let id = assign_material(&mut doc, study, &steel).unwrap();
        assert_eq!(doc.project().materials.len(), 1);
        assert_eq!(doc.project().materials[0].id, id);
        let cell = doc.active_study().unwrap().material_cell;
        assert_eq!(
            doc.project().material_cell(cell).unwrap().material,
            Some(id)
        );

        // Assigning the same material again adds nothing new.
        let again = assign_material(&mut doc, study, &steel).unwrap();
        assert_eq!(again, id);
        assert_eq!(doc.project().materials.len(), 1);
        assert!(doc.project().validate().is_empty());
    }

    #[test]
    fn a_second_study_reuses_a_material_already_in_the_project() {
        let mut doc = Document::new();
        let first = doc.active_study().unwrap().id;
        let steel = starter_materials().remove(0);
        let id = assign_material(&mut doc, first, &steel).unwrap();

        let created = doc
            .apply(Command::NewStudy {
                name: "Study 2".into(),
                dimension: simplesim_core::Dimension::Solid3d,
                part: None,
                section: None,
            })
            .unwrap();
        let second = StudyId(created.created[0]);
        assert_ne!(first, second);
        assert_eq!(assign_material(&mut doc, second, &steel).unwrap(), id);
        assert_eq!(doc.project().materials.len(), 1);
    }

    #[test]
    fn assign_is_undone_with_its_commands() {
        let mut doc = Document::new();
        let study = doc.active_study().unwrap().id;
        let before = doc.project().clone();
        assign_material(&mut doc, study, &starter_materials().remove(2)).unwrap();
        // AddMaterial and SetStudyMaterial are one step.
        assert_eq!(
            doc.undo_description(),
            Some("Assign material 'Aluminium 6061-T6'")
        );
        doc.undo().unwrap();
        assert_eq!(doc.project(), &before);
        assert!(!doc.can_undo());
    }

    #[test]
    fn values_show_in_display_units_with_labels() {
        let steel = starter_materials().remove(0);
        let line = property_line(DisplayUnits::MmNMpa, &steel);
        assert_eq!(
            line,
            "E 200000 MPa · ν 0.29 · density 7.870e-9 t/mm³ · yield 210 MPa"
        );
        let si = property_line(DisplayUnits::Si, &steel);
        assert!(si.contains("Pa") && si.contains("kg/m³"), "{si}");
        assert!(si.contains("7870 kg/m³"), "{si}");
    }

    #[test]
    fn search_ignores_case_and_blank_queries_show_all() {
        assert!(matches_filter("Aluminium 6061-T6", ""));
        assert!(matches_filter("Aluminium 6061-T6", "  "));
        assert!(matches_filter("Aluminium 6061-T6", "ALU"));
        assert!(!matches_filter("Aluminium 6061-T6", "steel"));
    }
}

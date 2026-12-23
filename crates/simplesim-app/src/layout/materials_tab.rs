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
use crate::user_materials::{EditorKind, MaterialEditor};

/// What the user picked in the list this frame.
enum Pick {
    /// Put the material in the active study.
    Assign(Material),
    /// Open a copy of a built-in material in the editor.
    Copy(Material),
    /// Open one of My materials in the editor.
    Edit(Material),
}

/// Draws the search box and the lists, or the material editor while it is open.
pub fn show(app: &mut SimpleSimApp, ui: &mut Ui) {
    // The editor's values are in the units it was opened with; close it if they changed.
    let units = app.doc.project().display_units;
    if app
        .setup
        .material_editor
        .as_ref()
        .is_some_and(|editor| editor.units != units)
    {
        app.setup.material_editor = None;
        app.status_note = "The units changed, so the material editor was closed".into();
    }
    if app.setup.material_editor.is_some() {
        draw_editor(app, ui);
        return;
    }
    if let Some(error) = app.setup.user_library.load_error() {
        ui.label(RichText::new(error).color(ui.visuals().error_fg_color));
        ui.label(
            RichText::new("New and changed materials are not saved until the file is moved away.")
                .weak(),
        );
    }
    ui.horizontal(|ui| {
        ui.label("Search");
        ui.add(
            TextEdit::singleline(&mut app.setup.material_filter)
                .hint_text("Type part of a name")
                .desired_width(200.0),
        );
        ui.menu_button("New material", |ui| {
            let units = app.doc.project().display_units;
            let isotropic = ui.button("Isotropic");
            if crate::ui_help::meta(
                ui,
                isotropic,
                crate::ui_help::more::ids::MATERIALS_ISOTROPIC,
            )
            .clicked()
            {
                app.setup.material_editor = Some(MaterialEditor::new_material(units));
                ui.close();
            }
            let orthotropic = ui.button("Orthotropic");
            if crate::ui_help::meta(
                ui,
                orthotropic,
                crate::ui_help::more::ids::MATERIALS_ORTHOTROPIC,
            )
            .clicked()
            {
                app.setup.material_editor = Some(MaterialEditor::new_orthotropic(units));
                ui.close();
            }
        });
    });
    ui.add_space(4.0);
    direction_row(app, ui);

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
    let mine: Vec<Material> = app
        .setup
        .user_library
        .materials()
        .iter()
        .filter(|m| matches_filter(&m.name, &filter))
        .cloned()
        .collect();
    let library_is_empty = app.setup.user_library.materials().is_empty();

    let mut pick = None;
    let focus = app.setup.material_focus.clone();
    let mut scroll = app.setup.material_scroll;
    ScrollArea::vertical()
        .id_salt("materials_list")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            if !in_project.is_empty() {
                ui.label(RichText::new("In this project").strong());
                for material in &in_project {
                    let row = material_row(
                        ui,
                        material,
                        units,
                        current.as_deref(),
                        study.is_some(),
                        None,
                        Focus {
                            name: focus.as_deref(),
                            scroll: Some(&mut scroll),
                        },
                    );
                    if row.is_some() {
                        pick = row;
                    }
                }
                ui.add_space(8.0);
            }
            ui.label(RichText::new("Starter materials").strong());
            if starters.is_empty() && in_project.is_empty() && mine.is_empty() {
                ui.label(RichText::new("No material matches the search.").weak());
            }
            let mut band = 0usize;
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
                crate::layout::material_bands::banded(ui, band, |ui| {
                    ui.label(RichText::new(group.label()).italics());
                    for material in in_group {
                        let row = material_row(
                            ui,
                            material,
                            units,
                            current.as_deref(),
                            study.is_some(),
                            Some(Extra::CopyAndEdit),
                            Focus::none(),
                        );
                        if row.is_some() {
                            pick = row;
                        }
                    }
                });
                band += 1;
            }

            ui.add_space(8.0);
            ui.label(RichText::new("My materials").strong());
            if mine.is_empty() {
                let text = if library_is_empty {
                    "None yet. Use New material, or Copy and edit on a built-in material."
                } else {
                    "No material matches the search."
                };
                ui.label(RichText::new(text).weak());
            }
            for material in &mine {
                let row = material_row(
                    ui,
                    material,
                    units,
                    current.as_deref(),
                    study.is_some(),
                    Some(Extra::Edit),
                    Focus::none(),
                );
                if row.is_some() {
                    pick = row;
                }
            }
        });
    app.setup.material_scroll = scroll;

    match pick {
        Some(Pick::Assign(material)) => {
            app.setup.material_focus = None;
            if let Some(study) = study {
                match assign_material(&mut app.doc, study, &material) {
                    Ok(assigned) if assigned.renamed => {
                        app.status_note = format!(
                            "Assigned {} as '{}', because the project already has a different material with that name",
                            material.name, assigned.name
                        );
                    }
                    Ok(_) => app.status_note = format!("Assigned {}", material.name),
                    Err(e) => app.error = Some(e.to_string()),
                }
            }
        }
        Some(Pick::Copy(material)) => {
            app.setup.material_editor = Some(MaterialEditor::copy_of(&material, units));
        }
        Some(Pick::Edit(material)) => {
            app.setup.material_editor = Some(MaterialEditor::edit(&material, units));
        }
        None => {}
    }
}

/// Which row the tree's double-click asked the list to show.
struct Focus<'a> {
    /// Name of the material to highlight.
    name: Option<&'a str>,
    /// Scroll to it once (cleared when done).
    scroll: Option<&'a mut bool>,
}

impl Focus<'_> {
    /// No row is asked for.
    fn none() -> Self {
        Focus {
            name: None,
            scroll: None,
        }
    }
}

/// The extra button on a row, besides Assign.
#[derive(Clone, Copy)]
enum Extra {
    /// Built-in materials: copy into My materials and edit the copy.
    CopyAndEdit,
    /// My materials: edit this one.
    Edit,
}

/// For a study whose material is orthotropic: how its directions are set now, and the
/// button that opens the material direction editor.
fn direction_row(app: &mut SimpleSimApp, ui: &mut Ui) {
    let project = app.doc.project();
    let Some(study) = app.doc.active_study() else {
        return;
    };
    let Some(cell) = project.material_cell(study.material_cell) else {
        return;
    };
    let is_ortho = cell
        .material
        .and_then(|id| project.materials.iter().find(|m| m.id == id))
        .is_some_and(|m| m.orthotropic.is_some());
    if !is_ortho {
        return;
    }
    let text = format!(
        "Material direction: {}",
        simplesim_core::orthotropic::describe_orientation_on(
            &cell.orientation,
            study.part.and_then(|id| project.part(id))
        )
    );
    ui.horizontal_wrapped(|ui| {
        ui.label(text);
        let direction = ui.button("Set direction…");
        if crate::ui_help::meta(
            ui,
            direction,
            crate::ui_help::more::ids::MATERIALS_DIRECTION,
        )
        .clicked()
        {
            crate::editors::open_direction(app);
        }
    });
    ui.add_space(4.0);
}

/// One material: name, main values, and the buttons. Returns what was clicked.
fn material_row(
    ui: &mut Ui,
    material: &Material,
    units: DisplayUnits,
    current: Option<&str>,
    has_study: bool,
    extra: Option<Extra>,
    focus: Focus<'_>,
) -> Option<Pick> {
    let mut pick = None;
    let highlighted = focus.name == Some(material.name.as_str());
    let background = ui.painter().add(egui::Shape::Noop);
    let top = ui.cursor().min;
    ui.horizontal(|ui| {
        // The name can be dragged onto a part (work tree or 3D view).
        let name = ui
            .label(RichText::new(&material.name).strong())
            .interact(egui::Sense::drag());
        name.dnd_set_drag_payload(material.clone());
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let assigned = current == Some(material.name.as_str());
            if assigned {
                ui.label(RichText::new("Assigned").weak());
            } else if ui
                .add_enabled(has_study, egui::Button::new("Assign"))
                .on_disabled_hover_text("Add a study first")
                .clicked()
            {
                pick = Some(Pick::Assign(material.clone()));
            }
            let extra_clicked = match extra {
                Some(Extra::CopyAndEdit) => ui.small_button("Copy and edit").clicked(),
                Some(Extra::Edit) => ui.small_button("Edit").clicked(),
                None => false,
            };
            if extra_clicked {
                pick = Some(match extra {
                    Some(Extra::Edit) => Pick::Edit(material.clone()),
                    _ => Pick::Copy(material.clone()),
                });
            }
        });
    });
    let values = ui.label(RichText::new(property_line(units, material)).weak());
    let source = match &material.source {
        simplesim_core::MaterialSource::BuiltIn { reference } => format!("Source: {reference}"),
        simplesim_core::MaterialSource::User => {
            "Your own material, saved in My materials".to_owned()
        }
    };
    if highlighted {
        // Details open: the source is written out instead of waiting in the tooltip.
        ui.label(RichText::new(source).weak());
    } else {
        values.on_hover_text(source);
    }
    ui.add_space(4.0);
    if highlighted {
        let rect = egui::Rect::from_min_max(
            egui::pos2(ui.max_rect().left(), top.y),
            egui::pos2(ui.max_rect().right(), ui.cursor().min.y),
        );
        let fill = ui.visuals().selection.bg_fill.gamma_multiply(0.5);
        ui.painter()
            .set(background, egui::Shape::rect_filled(rect, 0.0, fill));
        if let Some(scroll) = focus.scroll
            && *scroll
        {
            ui.scroll_to_rect(rect, Some(egui::Align::Center));
            *scroll = false;
        }
    }
    pick
}

/// The material editor (New material, Copy and edit, Edit material), drawn in place of the
/// list. OK saves to My materials; Cancel or a delete closes it.
fn draw_editor(app: &mut SimpleSimApp, ui: &mut Ui) {
    let units = app.doc.project().display_units;
    let Some(mut editor) = app.setup.material_editor.take() else {
        return;
    };
    let stress = units.unit_label(Quantity::Stress);
    let density = units.unit_label(Quantity::Density);
    let mut ok = false;
    let mut cancel = false;
    let mut delete_now = false;
    let mut delete_ask = false;
    let mut keep = false;

    ScrollArea::vertical()
        .id_salt("material_editor")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.label(RichText::new(editor.title()).strong());
            ui.horizontal(|ui| {
                if ui
                    .button(format!("{} OK", egui_phosphor::regular::CHECK))
                    .clicked()
                {
                    ok = true;
                }
                if ui
                    .button(format!("{} Cancel", egui_phosphor::regular::X))
                    .clicked()
                {
                    cancel = true;
                }
            });
            for error in &editor.errors {
                ui.label(RichText::new(error).color(ui.visuals().error_fg_color));
            }
            ui.add_space(4.0);

            let draft = &mut editor.draft;
            let is_ortho = draft.orthotropic.is_some();
            egui::Grid::new("material_name")
                .num_columns(2)
                .spacing([8.0, 6.0])
                .show(ui, |ui| {
                    ui.label("Name");
                    ui.add(TextEdit::singleline(&mut draft.name).desired_width(200.0));
                    ui.end_row();
                    if !is_ortho {
                        ui.label(format!("Young's modulus E ({stress})"));
                        ui.add(
                            TextEdit::singleline(&mut draft.youngs_modulus).desired_width(200.0),
                        );
                        ui.end_row();
                        ui.label("Poisson's ratio ν");
                        ui.add(TextEdit::singleline(&mut draft.poisson_ratio).desired_width(200.0));
                        ui.end_row();
                    }
                });
            if let Some(ortho) = draft.orthotropic.as_mut() {
                crate::editors::orthotropic::draw(ui, ortho, units);
            }
            egui::Grid::new("material_fields")
                .num_columns(2)
                .spacing([8.0, 6.0])
                .show(ui, |ui| {
                    ui.label(format!("Density ρ ({density})"));
                    ui.add(TextEdit::singleline(&mut draft.density).desired_width(200.0));
                    ui.end_row();
                    ui.label(format!("Yield strength ({stress}), optional"));
                    ui.add(TextEdit::singleline(&mut draft.yield_strength).desired_width(200.0));
                    ui.end_row();
                    ui.label(format!("Ultimate strength ({stress}), optional"));
                    ui.add(TextEdit::singleline(&mut draft.ultimate_strength).desired_width(200.0));
                    ui.end_row();
                    let compressive =
                        ui.label(format!("Compressive strength ({stress}), optional"));
                    crate::ui_help::meta(
                        ui,
                        compressive,
                        crate::ui_help::more::ids::MATERIALS_COMPRESSIVE,
                    );
                    ui.add(
                        TextEdit::singleline(&mut draft.compressive_strength).desired_width(200.0),
                    );
                    ui.end_row();
                });
            ui.label("Notes");
            ui.add(
                TextEdit::multiline(&mut draft.notes)
                    .desired_width(260.0)
                    .desired_rows(3),
            );
            ui.add_space(4.0);
            ui.label(
                RichText::new(
                    "Projects that already use this material keep the values they copied.",
                )
                .weak(),
            );

            if let EditorKind::Edit(_) = editor.kind {
                ui.add_space(6.0);
                if editor.confirm_delete {
                    ui.label(format!(
                        "Delete '{}' from My materials? Projects keep their own copy.",
                        editor.draft.name.trim()
                    ));
                    ui.horizontal(|ui| {
                        if ui.button("Yes, delete").clicked() {
                            delete_now = true;
                        }
                        if ui.button("Keep it").clicked() {
                            keep = true;
                        }
                    });
                } else if ui.button("Delete material").clicked() {
                    delete_ask = true;
                }
            }
        });

    if keep {
        editor.confirm_delete = false;
    }
    if delete_ask {
        editor.confirm_delete = true;
    }
    if cancel {
        return;
    }
    if delete_now {
        if let EditorKind::Edit(id) = editor.kind {
            let name = editor.draft.name.trim().to_owned();
            match app.setup.user_library.delete(id) {
                Ok(()) => app.status_note = format!("Deleted {name} from My materials"),
                Err(message) => app.error = Some(message),
            }
        }
        return;
    }
    if ok {
        match app.setup.user_library.save_material(&editor, units) {
            Ok(_) => {
                app.status_note = format!("Saved {} to My materials", editor.draft.name.trim());
                return;
            }
            Err(errors) => editor.errors = errors,
        }
    }
    app.setup.material_editor = Some(editor);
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
    let stiffness = match &material.orthotropic {
        Some(o) => format!(
            "orthotropic · E1 {} · E2 {} · E3 {} {}",
            fmt_value(units.to_display(Quantity::Stress, o.e1)),
            fmt_value(units.to_display(Quantity::Stress, o.e2)),
            fmt_value(units.to_display(Quantity::Stress, o.e3)),
            units.unit_label(Quantity::Stress)
        ),
        None => format!(
            "E {} {} · ν {}",
            fmt_value(e),
            units.unit_label(Quantity::Stress),
            fmt_number(material.poisson_ratio)
        ),
    };
    format!(
        "{stiffness} · density {} {} · {}",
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

/// The result of [`assign_material`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Assigned {
    /// The project material the study now uses.
    pub id: MaterialId,
    /// Its name in the project.
    pub name: String,
    /// True when the project already had a different material with the same name, so the
    /// new copy was added under another name ("My alloy (2)").
    pub renamed: bool,
}

/// Assigns a material to a study, as one undo step ("Assign material 'x'"). A project copy
/// is reused only when it has the same name and the same values. Otherwise a new copy is
/// added: under its own name, or under a free name such as "My alloy (2)" when an older,
/// different copy already has that name. The older copy is never changed.
/// The commands are `AddMaterial` (only when needed) and `SetStudyMaterial` (only when the
/// study uses another material).
pub fn assign_material(
    doc: &mut Document,
    study: StudyId,
    material: &Material,
) -> Result<Assigned, CommandError> {
    doc.apply_group(format!("Assign material '{}'", material.name), |g| {
        let (id, name) = project_material(g, material)?;
        if current_material_id(g.project(), study) != Some(id) {
            g.apply(Command::SetStudyMaterial {
                study,
                material: Some(id),
            })?;
        }
        let renamed = name != material.name;
        Ok(Assigned { id, name, renamed })
    })
}

/// The project's copy of `material`, added when there is none with its name and values:
/// its id and its name in the project.
pub fn project_material(
    g: &mut simplesim_core::Group,
    material: &Material,
) -> Result<(MaterialId, String), CommandError> {
    let same = g
        .project()
        .materials
        .iter()
        .find(|m| m.name == material.name && same_values(m, material))
        .map(|m| m.id);
    Ok(match same {
        Some(id) => (id, material.name.clone()),
        None => {
            let name = free_name(g.project(), &material.name);
            let mut copy = material.clone();
            copy.name = name.clone();
            let outcome = g.apply(Command::AddMaterial { material: copy })?;
            (MaterialId(outcome.created[0]), name)
        }
    })
}

/// True when two materials have the same values (names and ids are not compared).
fn same_values(a: &Material, b: &Material) -> bool {
    a.youngs_modulus == b.youngs_modulus
        && a.poisson_ratio == b.poisson_ratio
        && a.density == b.density
        && a.yield_strength == b.yield_strength
        && a.ultimate_strength == b.ultimate_strength
        && a.compressive_strength == b.compressive_strength
        && a.notes == b.notes
        && a.orthotropic == b.orthotropic
}

/// `name` if the project has no material with it, else "name (2)", "name (3)" and so on.
fn free_name(project: &Project, name: &str) -> String {
    let taken = |candidate: &str| project.materials.iter().any(|m| m.name == candidate);
    if !taken(name) {
        return name.to_owned();
    }
    (2..)
        .map(|n| format!("{name} ({n})"))
        .find(|candidate| !taken(candidate))
        .unwrap_or_else(|| name.to_owned())
}

/// The id of the material the study uses, if any.
fn current_material_id(project: &Project, study: StudyId) -> Option<MaterialId> {
    let study = project.study(study)?;
    project.material_cell(study.material_cell)?.material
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

        let id = assign_material(&mut doc, study, &steel).unwrap().id;
        assert_eq!(doc.project().materials.len(), 1);
        assert_eq!(doc.project().materials[0].id, id);
        let cell = doc.active_study().unwrap().material_cell;
        assert_eq!(
            doc.project().material_cell(cell).unwrap().material,
            Some(id)
        );

        // Assigning the same material again adds nothing new.
        let again = assign_material(&mut doc, study, &steel).unwrap().id;
        assert_eq!(again, id);
        assert_eq!(doc.project().materials.len(), 1);
        assert!(doc.project().validate().is_empty());
    }

    #[test]
    fn an_orthotropic_material_is_not_mistaken_for_an_isotropic_one_with_the_same_e1() {
        let mut doc = Document::new();
        let study = doc.active_study().unwrap().id;
        let steel = starter_materials().remove(0);
        let first = assign_material(&mut doc, study, &steel).unwrap().id;
        let mut wood = steel.clone();
        wood.orthotropic = Some(simplesim_core::Orthotropic {
            e1: steel.youngs_modulus,
            e2: steel.youngs_modulus / 10.0,
            e3: steel.youngs_modulus / 10.0,
            g12: 1000.0,
            g13: 1000.0,
            g23: 500.0,
            nu12: steel.poisson_ratio,
            nu13: 0.3,
            nu23: 0.3,
        });
        let second = assign_material(&mut doc, study, &wood).unwrap().id;
        assert_ne!(first, second);
        assert_eq!(doc.project().materials.len(), 2);
        assert!(doc.project().materials[1].orthotropic.is_some());
        assert!(property_line(DisplayUnits::MmNMpa, &doc.project().materials[1]).contains("E2"));
    }

    #[test]
    fn a_second_study_reuses_a_material_already_in_the_project() {
        let mut doc = Document::new();
        let first = doc.active_study().unwrap().id;
        let steel = starter_materials().remove(0);
        let id = assign_material(&mut doc, first, &steel).unwrap().id;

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
        assert_eq!(assign_material(&mut doc, second, &steel).unwrap().id, id);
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
    fn assigning_a_user_material_is_one_undo_step() {
        let mut doc = Document::new();
        let study = doc.active_study().unwrap().id;
        let draft = crate::user_materials::MaterialDraft {
            name: "Test rubber".into(),
            youngs_modulus: "5".into(),
            poisson_ratio: "0.45".into(),
            density: "1100".into(),
            ..Default::default()
        };
        let material = draft
            .to_material(
                DisplayUnits::MmNMpa,
                MaterialId(1),
                simplesim_core::MaterialSource::User,
            )
            .unwrap();
        assign_material(&mut doc, study, &material).unwrap();
        assert_eq!(
            doc.undo_description(),
            Some("Assign material 'Test rubber'")
        );
        assert_eq!(
            doc.project().materials[0].source,
            simplesim_core::MaterialSource::User
        );
        doc.undo().unwrap();
        assert!(doc.project().materials.is_empty());
    }

    #[test]
    fn copy_and_edit_opens_the_built_in_values_in_the_editor() {
        let steel = starter_materials().remove(0);
        let editor = MaterialEditor::copy_of(&steel, DisplayUnits::MmNMpa);
        assert_eq!(editor.draft.name, "Steel, AISI 1020 hot rolled (copy)");
        assert_eq!(editor.draft.youngs_modulus, "200000");
        assert_eq!(editor.draft.poisson_ratio, "0.29");
        assert_eq!(editor.draft.density, "7.87e-9");
    }

    #[test]
    fn a_changed_personal_copy_is_added_as_a_second_project_material() {
        let mut library = crate::user_materials::temp_library_for_tests("reassign");
        let mut doc = Document::new();
        let study = doc.active_study().unwrap().id;
        let draft = crate::user_materials::MaterialDraft {
            name: "My alloy".into(),
            youngs_modulus: "70000".into(),
            poisson_ratio: "0.33".into(),
            density: "2.7e-9".into(),
            ..Default::default()
        };
        let editor = MaterialEditor {
            draft,
            ..MaterialEditor::new_material(DisplayUnits::MmNMpa)
        };
        let lib_id = library
            .save_material(&editor, DisplayUnits::MmNMpa)
            .unwrap();
        let first = library.get(lib_id).unwrap().clone();
        let first_assigned = assign_material(&mut doc, study, &first).unwrap();
        assert!(!first_assigned.renamed);

        // Assigning the same values again reuses the project copy.
        let again = assign_material(&mut doc, study, &first).unwrap();
        assert_eq!(again.id, first_assigned.id);
        assert_eq!(doc.project().materials.len(), 1);

        // Edit the personal material, then assign it again: the old copy is kept as it is.
        let mut edit = MaterialEditor::edit(library.get(lib_id).unwrap(), DisplayUnits::MmNMpa);
        edit.draft.youngs_modulus = "71000".into();
        library.save_material(&edit, DisplayUnits::MmNMpa).unwrap();
        let changed = library.get(lib_id).unwrap().clone();
        let second = assign_material(&mut doc, study, &changed).unwrap();
        assert!(second.renamed);
        assert_eq!(second.name, "My alloy (2)");
        let project = doc.project();
        assert_eq!(project.materials.len(), 2);
        assert_eq!(
            project.material(first_assigned.id).unwrap().youngs_modulus,
            70_000.0
        );
        assert_eq!(
            project.material(second.id).unwrap().youngs_modulus,
            71_000.0
        );
        assert_eq!(current_material_id(project, study), Some(second.id));
    }

    #[test]
    fn editing_or_deleting_a_personal_material_leaves_the_project_copy_alone() {
        let mut library = crate::user_materials::temp_library_for_tests("project-copy");
        let mut doc = Document::new();
        let study = doc.active_study().unwrap().id;
        let steel = starter_materials().remove(0);
        let editor = MaterialEditor::copy_of(&steel, DisplayUnits::MmNMpa);
        let lib_id = library
            .save_material(&editor, DisplayUnits::MmNMpa)
            .unwrap();
        let copy = library.get(lib_id).unwrap().clone();
        let assigned = assign_material(&mut doc, study, &copy).unwrap();
        let before = doc.project().material(assigned.id).unwrap().clone();

        let mut edit = MaterialEditor::edit(&copy, DisplayUnits::MmNMpa);
        edit.draft.youngs_modulus = "1000".into();
        library.save_material(&edit, DisplayUnits::MmNMpa).unwrap();
        assert_eq!(doc.project().material(assigned.id), Some(&before));

        library.delete(lib_id).unwrap();
        assert!(library.materials().is_empty());
        assert_eq!(doc.project().material(assigned.id), Some(&before));
        assert!(doc.project().validate().is_empty());
    }

    #[test]
    fn the_app_starts_without_reading_the_real_library_file() {
        let app = SimpleSimApp::with_settings(crate::settings::UiSettings::default());
        assert!(app.setup.user_library.path().is_none());
        assert!(app.setup.user_library.materials().is_empty());
    }

    #[test]
    fn search_ignores_case_and_blank_queries_show_all() {
        assert!(matches_filter("Aluminium 6061-T6", ""));
        assert!(matches_filter("Aluminium 6061-T6", "  "));
        assert!(matches_filter("Aluminium 6061-T6", "ALU"));
        assert!(!matches_filter("Aluminium 6061-T6", "steel"));
    }
}

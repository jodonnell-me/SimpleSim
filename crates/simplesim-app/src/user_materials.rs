//! "My materials": the user's personal library of materials.
//!
//! The library is one JSON file in the SimpleSim settings folder, shared by every project.
//! It is not part of a project: when a material is assigned, a copy goes into the project
//! (through `AddMaterial`), so each project stays self-contained. Values are typed in the
//! project's display units and converted to internal units (MPa, t/mm³) before they are
//! saved or validated.

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use simplesim_core::{DisplayUnits, Material, MaterialId, MaterialSource, Quantity};

/// File name of the personal library inside the settings folder.
const FILE_NAME: &str = "user_materials.json";
/// Test-only override of the settings folder (see [`default_path`]).
pub const SETTINGS_DIR_ENV: &str = "SIMPLESIM_SETTINGS_DIR";
/// Version of the personal library file (not of project files).
const FORMAT_VERSION: u32 = 1;

/// The personal library. Load it with [`UserLibrary::load_default`]; every change that
/// should last is saved at once by [`UserLibrary::save_material`] or
/// [`UserLibrary::delete`].
#[derive(Debug, Default, Clone, PartialEq)]
pub struct UserLibrary {
    materials: Vec<Material>,
    /// Where the file lives. `None` when the computer has no settings folder.
    path: Option<PathBuf>,
    /// The plain-English message, with the file's path, when the file could not be loaded.
    /// While set, nothing is saved, so the file is never overwritten by accident.
    load_error: Option<String>,
}

/// The file as it is written to disk.
#[derive(Serialize, Deserialize)]
struct LibraryFile {
    format_version: u32,
    materials: Vec<Material>,
}

/// The settings folder for SimpleSim: `%APPDATA%\SimpleSim` on Windows,
/// `$XDG_CONFIG_HOME/SimpleSim` (or `~/.config/SimpleSim`) elsewhere.
///
/// For tests only: when the environment variable `SIMPLESIM_SETTINGS_DIR` is set and not
/// empty, that folder is used instead (the settings folder, the recovery copies and the
/// personal materials all move with it). Normal use does not set it.
pub fn default_path() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os(SETTINGS_DIR_ENV).filter(|d| !d.is_empty()) {
        return Some(PathBuf::from(dir).join(FILE_NAME));
    }
    let base = if cfg!(windows) {
        std::env::var_os("APPDATA").map(PathBuf::from)
    } else {
        std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))
    };
    base.map(|dir| dir.join("SimpleSim").join(FILE_NAME))
}

impl UserLibrary {
    /// Loads the library from the settings folder. A missing file is an empty library.
    pub fn load_default() -> Self {
        match default_path() {
            Some(path) => Self::load(path),
            None => Self::default(),
        }
    }

    /// Loads the library from `path`. A file that cannot be read is kept as it is and
    /// reported by [`UserLibrary::load_error`].
    pub fn load(path: PathBuf) -> Self {
        let mut library = Self {
            path: Some(path.clone()),
            ..Self::default()
        };
        let shown = path.display();
        match fs::read_to_string(&path) {
            Ok(text) => match serde_json::from_str::<LibraryFile>(&text) {
                Ok(file) if file.format_version == FORMAT_VERSION => {
                    library.materials = file.materials;
                }
                Ok(_) => {
                    library.load_error = Some(format!(
                        "Your material library file is from another version of SimpleSim, so it was not loaded: {shown}"
                    ));
                }
                Err(_) => {
                    library.load_error = Some(format!(
                        "Your material library file is damaged, so it was not loaded: {shown}"
                    ));
                }
            },
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(_) => {
                library.load_error = Some(format!(
                    "Your material library file could not be read, so it was not loaded: {shown}"
                ));
            }
        }
        library
    }

    /// The plain-English reason the file was not loaded, with its path, if it was not.
    pub fn load_error(&self) -> Option<&str> {
        self.load_error.as_deref()
    }

    /// Where the library is saved, if the computer has a settings folder.
    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    /// The user's materials, in the order they were added.
    pub fn materials(&self) -> &[Material] {
        &self.materials
    }

    /// The material with this id, if it is in the library.
    pub fn get(&self, id: MaterialId) -> Option<&Material> {
        self.materials.iter().find(|m| m.id == id)
    }

    /// True when another material (not `except`) already has this name, ignoring case.
    pub fn name_taken(&self, name: &str, except: Option<MaterialId>) -> bool {
        let wanted = name.trim().to_lowercase();
        self.materials
            .iter()
            .any(|m| Some(m.id) != except && m.name.trim().to_lowercase() == wanted)
    }

    /// Validates the editor's values, then adds the material (or replaces the one being
    /// edited) and saves the file. On a validation or save error nothing changes and the
    /// messages are returned, in plain English.
    pub fn save_material(
        &mut self,
        editor: &MaterialEditor,
        units: DisplayUnits,
    ) -> Result<MaterialId, Vec<String>> {
        let editing = match editor.kind {
            EditorKind::Edit(id) => Some(id),
            EditorKind::New | EditorKind::CopyOf(_) => None,
        };
        let id = editing.unwrap_or_else(|| self.next_id());
        let material = editor.draft.to_material(units, id, MaterialSource::User)?;
        if self.name_taken(&material.name, editing) {
            return Err(vec![format!(
                "My materials already has a material called '{}'. Choose another name.",
                material.name
            )]);
        }

        let before = self.materials.clone();
        match self.materials.iter_mut().find(|m| m.id == id) {
            Some(slot) => *slot = material,
            None => self.materials.push(material),
        }
        if let Err(message) = self.save() {
            self.materials = before;
            return Err(vec![message]);
        }
        Ok(id)
    }

    /// Removes a material from the library and saves the file. Projects that copied it keep
    /// their own copy.
    pub fn delete(&mut self, id: MaterialId) -> Result<(), String> {
        let before = self.materials.clone();
        self.materials.retain(|m| m.id != id);
        if let Err(message) = self.save() {
            self.materials = before;
            return Err(message);
        }
        Ok(())
    }

    /// Writes the library file. Refused while the file could not be read, and when the
    /// computer has no settings folder.
    pub fn save(&self) -> Result<(), String> {
        if self.load_error.is_some() {
            return Err(
                "Nothing was saved: your material library file is damaged or from another version, so it is left untouched. Move it away and restart SimpleSim to start a new one."
                    .into(),
            );
        }
        let Some(path) = &self.path else {
            return Err(
                "SimpleSim cannot find a settings folder on this computer, so My materials cannot be saved."
                    .into(),
            );
        };
        let file = LibraryFile {
            format_version: FORMAT_VERSION,
            materials: self.materials.clone(),
        };
        let text = serde_json::to_string_pretty(&file)
            .map_err(|e| format!("My materials could not be saved ({e})."))?;
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)
                .map_err(|e| format!("My materials could not be saved ({e})."))?;
        }
        // Write a new file first, then swap it in, so a crash never leaves half a file.
        let temp = path.with_extension("json.tmp");
        if let Err(e) = write_synced(&temp, &text) {
            let _ = fs::remove_file(&temp);
            return Err(format!("My materials could not be saved ({e})."));
        }
        if let Err(e) = fs::rename(&temp, path) {
            let _ = fs::remove_file(&temp);
            return Err(format!("My materials could not be saved ({e})."));
        }
        Ok(())
    }

    /// A new id, one more than the largest in the library.
    fn next_id(&self) -> MaterialId {
        let next = self.materials.iter().map(|m| m.id.0).max().unwrap_or(0) + 1;
        MaterialId(next)
    }
}

/// Writes `text` to `path` and flushes it to disk before returning.
fn write_synced(path: &Path, text: &str) -> io::Result<()> {
    let mut file = fs::File::create(path)?;
    file.write_all(text.as_bytes())?;
    file.sync_all()
}

/// The values of a material as typed in the editor: text in display units.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct MaterialDraft {
    /// Name.
    pub name: String,
    /// Young's modulus in display stress units.
    pub youngs_modulus: String,
    /// Poisson's ratio (no units).
    pub poisson_ratio: String,
    /// Density in display density units.
    pub density: String,
    /// Yield strength in display stress units. Empty when not known.
    pub yield_strength: String,
    /// Ultimate strength in display stress units. Empty when not known.
    pub ultimate_strength: String,
    /// Compressive strength in display stress units, positive. Empty when not known.
    pub compressive_strength: String,
    /// Free-form notes.
    pub notes: String,
    /// The nine orthotropic values as typed, when the material is different in each
    /// direction. Then E1 and ν12 are the material's Young's modulus and Poisson's ratio,
    /// and the two plain fields are not used.
    pub orthotropic: Option<crate::editors::orthotropic::OrthoDraft>,
}

impl MaterialDraft {
    /// The draft that shows `material`'s values in `units`.
    pub fn from_material(material: &Material, units: DisplayUnits) -> Self {
        let stress = |value: f64| input_text(units.to_display(Quantity::Stress, value));
        Self {
            name: material.name.clone(),
            youngs_modulus: stress(material.youngs_modulus),
            poisson_ratio: input_text(material.poisson_ratio),
            density: input_text(units.to_display(Quantity::Density, material.density)),
            yield_strength: material.yield_strength.map_or_else(String::new, stress),
            ultimate_strength: material.ultimate_strength.map_or_else(String::new, stress),
            compressive_strength: material
                .compressive_strength
                .map_or_else(String::new, stress),
            notes: material.notes.clone(),
            orthotropic: material
                .orthotropic
                .as_ref()
                .map(|o| crate::editors::orthotropic::OrthoDraft::from_orthotropic(o, units)),
        }
    }

    /// Checks every value. Returns the material in internal units, or every problem as a
    /// plain-English message.
    pub fn to_material(
        &self,
        units: DisplayUnits,
        id: MaterialId,
        source: MaterialSource,
    ) -> Result<Material, Vec<String>> {
        let mut errors = Vec::new();
        let name = self.name.trim();
        if name.is_empty() {
            errors.push("Give the material a name.".to_owned());
        }

        let stress_unit = units.unit_label(Quantity::Stress);
        let density_unit = units.unit_label(Quantity::Density);
        let ortho = self
            .orthotropic
            .as_ref()
            .and_then(|d| match d.to_orthotropic(units, name) {
                Ok(o) => Some(o),
                Err(problems) => {
                    errors.extend(problems);
                    None
                }
            });
        // An orthotropic material takes E1 and ν12 as its Young's modulus and Poisson's
        // ratio (shown values, so the checks below do not run on them again).
        let youngs = match &ortho {
            Some(o) => Some(units.to_display(Quantity::Stress, o.e1)),
            None if self.orthotropic.is_some() => None,
            None => number(&self.youngs_modulus, "Young's modulus", &mut errors),
        };
        let poisson = match &ortho {
            Some(o) => Some(o.nu12),
            None if self.orthotropic.is_some() => None,
            None => number(&self.poisson_ratio, "Poisson's ratio", &mut errors),
        };
        let density = number(&self.density, "Density", &mut errors);
        let yield_shown = optional(
            &self.yield_strength,
            "Yield strength",
            stress_unit,
            &mut errors,
        );
        let ultimate_shown = optional(
            &self.ultimate_strength,
            "Ultimate strength",
            stress_unit,
            &mut errors,
        );
        let compressive_shown = optional(
            &self.compressive_strength,
            "Compressive strength",
            stress_unit,
            &mut errors,
        );

        if youngs.is_some_and(|v| v <= 0.0) {
            errors.push(format!(
                "Young's modulus must be more than 0 {stress_unit}."
            ));
        }
        if ortho.is_none() && poisson.is_some_and(|v| !(v > 0.0 && v < 0.5)) {
            errors.push("Poisson's ratio must be between 0 and 0.5.".to_owned());
        }
        if density.is_some_and(|v| v <= 0.0) {
            errors.push(format!("Density must be more than 0 {density_unit}."));
        }
        if let (Some(yield_value), Some(ultimate_value)) = (yield_shown, ultimate_shown)
            && ultimate_value < yield_value
        {
            errors.push("Ultimate strength must be at least the yield strength.".to_owned());
        }

        let (Some(youngs), Some(poisson), Some(density)) = (youngs, poisson, density) else {
            return Err(errors);
        };
        if !errors.is_empty() {
            return Err(errors);
        }
        let mut material = Material {
            orthotropic: ortho,
            id,
            name: name.to_owned(),
            youngs_modulus: units.from_display(Quantity::Stress, youngs),
            poisson_ratio: poisson,
            density: units.from_display(Quantity::Density, density),
            yield_strength: yield_shown.map(|v| units.from_display(Quantity::Stress, v)),
            ultimate_strength: ultimate_shown.map(|v| units.from_display(Quantity::Stress, v)),
            compressive_strength: compressive_shown
                .map(|v| units.from_display(Quantity::Stress, v)),
            notes: self.notes.trim().to_owned(),
            source,
        };
        // E1 and ν12 are copied exactly (no unit round trip).
        material.keep_in_step();
        Ok(material)
    }
}

/// Reads a required number. Records a plain-English message when it is not one.
fn number(text: &str, label: &str, errors: &mut Vec<String>) -> Option<f64> {
    match text.trim().parse::<f64>() {
        Ok(value) if value.is_finite() => Some(value),
        _ => {
            errors.push(format!("{label} must be a number."));
            None
        }
    }
}

/// Reads an optional strength. Empty means not known. Must be more than 0 when given.
fn optional(text: &str, label: &str, unit: &str, errors: &mut Vec<String>) -> Option<f64> {
    if text.trim().is_empty() {
        return None;
    }
    let value = number(text, label, errors)?;
    if value <= 0.0 {
        errors.push(format!(
            "{label} must be more than 0 {unit}, or left empty."
        ));
        return None;
    }
    Some(value)
}

/// A number as it is shown in an editor box: up to six decimals, no trailing zeros, and
/// scientific notation for very small or very large values.
fn input_text(value: f64) -> String {
    if value == 0.0 {
        return "0".to_owned();
    }
    if (1e-3..1e9).contains(&value.abs()) {
        let text = format!("{value:.6}");
        return text.trim_end_matches('0').trim_end_matches('.').to_owned();
    }
    let text = format!("{value:.6e}");
    match text.split_once('e') {
        Some((mantissa, exponent)) => format!(
            "{}e{exponent}",
            mantissa.trim_end_matches('0').trim_end_matches('.')
        ),
        None => text,
    }
}

/// What the editor is doing.
#[derive(Debug, Clone, PartialEq)]
pub enum EditorKind {
    /// A blank new material.
    New,
    /// A copy of a built-in (or other) material, named after its source.
    CopyOf(String),
    /// Changing a material already in My materials.
    Edit(MaterialId),
}

/// The open material editor in the Materials tab, with its values and any messages.
#[derive(Debug, Clone, PartialEq)]
pub struct MaterialEditor {
    /// What is being made or changed.
    pub kind: EditorKind,
    /// The values as typed.
    pub draft: MaterialDraft,
    /// Problems from the last OK press, in plain English.
    pub errors: Vec<String>,
    /// True after "Delete material" is pressed, until the user confirms or keeps it.
    pub confirm_delete: bool,
    /// The display units the values are typed in. The editor closes if they change.
    pub units: DisplayUnits,
}

impl MaterialEditor {
    /// An editor for a blank new material.
    pub fn new_material(units: DisplayUnits) -> Self {
        Self {
            kind: EditorKind::New,
            draft: MaterialDraft::default(),
            errors: Vec::new(),
            confirm_delete: false,
            units,
        }
    }

    /// An editor for a blank new orthotropic material (a different stiffness in each of
    /// three directions). All nine boxes start empty; the user types every value.
    pub fn new_orthotropic(units: DisplayUnits) -> Self {
        let mut editor = Self::new_material(units);
        editor.draft.orthotropic = Some(crate::editors::orthotropic::OrthoDraft::default());
        editor
    }

    /// An editor for a copy of `material`. The copy gets a new name and is saved as the
    /// user's own material.
    pub fn copy_of(material: &Material, units: DisplayUnits) -> Self {
        let mut draft = MaterialDraft::from_material(material, units);
        draft.name = format!("{} (copy)", material.name);
        Self {
            kind: EditorKind::CopyOf(material.name.clone()),
            draft,
            errors: Vec::new(),
            confirm_delete: false,
            units,
        }
    }

    /// An editor for changing a material in My materials.
    pub fn edit(material: &Material, units: DisplayUnits) -> Self {
        Self {
            kind: EditorKind::Edit(material.id),
            draft: MaterialDraft::from_material(material, units),
            errors: Vec::new(),
            confirm_delete: false,
            units,
        }
    }

    /// The heading of the editor.
    pub fn title(&self) -> &'static str {
        match self.kind {
            EditorKind::New if self.draft.orthotropic.is_some() => "New orthotropic material",
            EditorKind::New => "New material",
            EditorKind::CopyOf(_) => "Copy and edit",
            EditorKind::Edit(_) => "Edit material",
        }
    }
}

/// An empty library saved in a unique folder under the system temp folder. For tests in
/// other modules, so they never touch the real library file.
#[cfg(test)]
pub(crate) fn temp_library_for_tests(tag: &str) -> UserLibrary {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let dir = std::env::temp_dir().join(format!(
        "simplesim-tests-{tag}-{}-{nanos}",
        std::process::id()
    ));
    UserLibrary::load(dir.join(FILE_NAME))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use simplesim_core::materials::starter_materials;

    /// A unique folder under the system temp folder, for tests that write files.
    fn temp_dir(tag: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::temp_dir().join(format!(
            "simplesim-user-materials-{tag}-{}-{nanos}",
            std::process::id()
        ))
    }

    /// An empty library saved in a unique temp folder.
    fn temp_library(tag: &str) -> UserLibrary {
        UserLibrary::load(temp_dir(tag).join(FILE_NAME))
    }

    fn valid_draft() -> MaterialDraft {
        MaterialDraft {
            orthotropic: None,
            name: "Test rubber".into(),
            youngs_modulus: "5".into(),
            poisson_ratio: "0.45".into(),
            density: "1100".into(),
            yield_strength: "".into(),
            ultimate_strength: "12".into(),
            compressive_strength: "".into(),
            notes: " made in house ".into(),
        }
    }

    fn new_editor(draft: MaterialDraft) -> MaterialEditor {
        MaterialEditor {
            draft,
            ..MaterialEditor::new_material(DisplayUnits::MmNMpa)
        }
    }

    fn ortho_draft() -> MaterialDraft {
        use crate::editors::orthotropic::OrthoDraft;
        let mut draft = valid_draft();
        draft.name = "Test pine".into();
        draft.youngs_modulus = String::new();
        draft.poisson_ratio = String::new();
        draft.density = "500".into();
        draft.orthotropic = Some(OrthoDraft {
            values: [
                "12000", "800", "600", "700", "650", "80", "0.37", "0.4", "0.45",
            ]
            .map(String::from),
        });
        draft
    }

    #[test]
    fn an_orthotropic_material_takes_e1_and_nu12_as_its_plain_values() {
        let m = ortho_draft()
            .to_material(DisplayUnits::MmNMpa, MaterialId(1), MaterialSource::User)
            .unwrap();
        let o = m.orthotropic.unwrap();
        assert_eq!((o.e1, o.e2, o.e3), (12000.0, 800.0, 600.0));
        assert_eq!((o.g12, o.g13, o.g23), (700.0, 650.0, 80.0));
        assert_eq!(m.youngs_modulus, 12000.0);
        assert_eq!(m.poisson_ratio, 0.37);
        assert!(simplesim_core::orthotropic::material_problems(&m).is_empty());
        // Opening it again shows the same nine values.
        let again = MaterialDraft::from_material(&m, DisplayUnits::MmNMpa);
        assert_eq!(again.orthotropic, ortho_draft().orthotropic);
    }

    #[test]
    fn an_orthotropic_material_in_inch_units_keeps_e1_exactly_in_step() {
        let units = DisplayUnits::Ips;
        let mut draft = ortho_draft();
        draft.density = "0.02".into();
        if let Some(o) = draft.orthotropic.as_mut() {
            o.values[0] = "1740000".into(); // psi
        }
        let m = draft
            .to_material(units, MaterialId(1), MaterialSource::User)
            .unwrap();
        assert_eq!(m.youngs_modulus, m.orthotropic.unwrap().e1);
        assert!(simplesim_core::orthotropic::material_problems(&m).is_empty());
    }

    #[test]
    fn impossible_orthotropic_values_are_refused_in_plain_english() {
        let mut draft = ortho_draft();
        if let Some(o) = draft.orthotropic.as_mut() {
            o.values[2] = "0".into();
        }
        let errors = draft
            .to_material(DisplayUnits::MmNMpa, MaterialId(1), MaterialSource::User)
            .unwrap_err();
        assert!(errors[0].contains("E3"), "{errors:?}");
    }

    #[test]
    fn library_round_trips_through_a_file() {
        let dir = temp_dir("round-trip");
        let path = dir.join(FILE_NAME);
        let mut library = UserLibrary::load(path.clone());
        assert!(library.materials().is_empty());
        assert!(library.load_error().is_none());

        let steel = starter_materials().remove(0);
        let editor = MaterialEditor::copy_of(&steel, DisplayUnits::MmNMpa);
        let id = library
            .save_material(&editor, DisplayUnits::MmNMpa)
            .unwrap();
        let saved = library.get(id).unwrap().clone();
        assert_eq!(saved.name, "Steel, AISI 1020 hot rolled (copy)");
        assert_eq!(saved.youngs_modulus, steel.youngs_modulus);

        let reopened = UserLibrary::load(path);
        assert_eq!(reopened.materials(), library.materials());
        assert_eq!(reopened.materials()[0].source, MaterialSource::User);
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn copy_and_edit_is_saved_as_the_users_own_material() {
        let steel = starter_materials().remove(0);
        assert!(matches!(steel.source, MaterialSource::BuiltIn { .. }));
        let mut library = temp_library("tests");
        let editor = MaterialEditor::copy_of(&steel, DisplayUnits::MmNMpa);
        assert_eq!(editor.title(), "Copy and edit");
        let id = library
            .save_material(&editor, DisplayUnits::MmNMpa)
            .expect("the copied values are valid");
        assert_eq!(library.get(id).unwrap().source, MaterialSource::User);
    }

    #[test]
    fn editing_a_material_replaces_it_and_keeps_its_id() {
        let mut library = temp_library("tests");
        let id = library
            .save_material(&new_editor(valid_draft()), DisplayUnits::MmNMpa)
            .unwrap();
        let mut editor = MaterialEditor::edit(library.get(id).unwrap(), DisplayUnits::MmNMpa);
        editor.draft.density = "1.2e-9".into();
        assert_eq!(
            library
                .save_material(&editor, DisplayUnits::MmNMpa)
                .unwrap(),
            id
        );
        assert_eq!(library.materials().len(), 1);
        assert!((library.get(id).unwrap().density - 1.2e-9).abs() < 1e-21);
    }

    #[test]
    fn names_must_be_unique_ignoring_case() {
        let mut library = temp_library("tests");
        library
            .save_material(&new_editor(valid_draft()), DisplayUnits::MmNMpa)
            .unwrap();
        let mut again = valid_draft();
        again.name = "test RUBBER".into();
        let errors = library
            .save_material(&new_editor(again), DisplayUnits::MmNMpa)
            .unwrap_err();
        assert_eq!(
            errors,
            vec!["My materials already has a material called 'test RUBBER'. Choose another name."]
        );
        assert_eq!(library.materials().len(), 1);
    }

    #[test]
    fn validation_gives_plain_english_messages() {
        let units = DisplayUnits::MmNMpa;
        let check = |edit: fn(&mut MaterialDraft)| {
            let mut draft = valid_draft();
            edit(&mut draft);
            draft.to_material(units, MaterialId(1), MaterialSource::User)
        };
        assert_eq!(
            check(|d| d.poisson_ratio = "0.6".into()).unwrap_err(),
            vec!["Poisson's ratio must be between 0 and 0.5."]
        );
        assert_eq!(
            check(|d| d.poisson_ratio = "0.5".into()).unwrap_err(),
            vec!["Poisson's ratio must be between 0 and 0.5."]
        );
        assert_eq!(
            check(|d| d.youngs_modulus = "0".into()).unwrap_err(),
            vec!["Young's modulus must be more than 0 MPa."]
        );
        assert_eq!(
            check(|d| d.density = "-1".into()).unwrap_err(),
            vec!["Density must be more than 0 t/mm³."]
        );
        assert_eq!(
            check(|d| d.name = "  ".into()).unwrap_err(),
            vec!["Give the material a name."]
        );
        assert_eq!(
            check(|d| d.youngs_modulus = "stiff".into()).unwrap_err(),
            vec!["Young's modulus must be a number."]
        );
        assert_eq!(
            check(|d| d.yield_strength = "300".into()).unwrap_err(),
            vec!["Ultimate strength must be at least the yield strength."]
        );
        assert_eq!(
            check(|d| d.compressive_strength = "-700".into()).unwrap_err(),
            vec!["Compressive strength must be more than 0 MPa, or left empty."]
        );
        assert!(check(|_| {}).is_ok());
    }

    #[test]
    fn compressive_strength_is_typed_and_shown_in_display_units() {
        let mut draft = valid_draft();
        draft.compressive_strength = "7.52e8".into();
        let si = DisplayUnits::Si;
        let material = draft
            .to_material(si, MaterialId(1), MaterialSource::User)
            .unwrap();
        assert!((material.compressive_strength.unwrap() - 752.0).abs() < 1e-9);
        assert_eq!(
            MaterialDraft::from_material(&material, si).compressive_strength,
            "752000000"
        );
        let empty = valid_draft()
            .to_material(si, MaterialId(1), MaterialSource::User)
            .unwrap();
        assert_eq!(empty.compressive_strength, None);
    }

    #[test]
    fn a_library_file_from_before_the_compressive_strength_still_loads() {
        // Written by SimpleSim before compressive strength existed: no such key.
        let dir = temp_dir("old-library");
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join(FILE_NAME);
        fs::write(
            &path,
            r#"{"format_version": 1, "materials": [{"id": 7, "name": "Old",
              "youngs_modulus": 1000.0, "poisson_ratio": 0.3, "density": 1e-9,
              "yield_strength": null, "ultimate_strength": 20.0, "notes": "",
              "source": {"type": "user"}}]}"#,
        )
        .unwrap();
        let library = UserLibrary::load(path);
        assert!(library.load_error().is_none(), "{:?}", library.load_error());
        assert_eq!(library.materials().len(), 1);
        assert_eq!(library.materials()[0].compressive_strength, None);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn values_are_typed_in_display_units_and_stored_internally() {
        // In SI the editor shows pascal and kg/m³.
        let mut draft = valid_draft();
        let si = DisplayUnits::Si;
        draft.youngs_modulus = "2e11".into();
        draft.density = "1100".into();
        let material = draft
            .to_material(si, MaterialId(1), MaterialSource::User)
            .unwrap();
        assert!((material.youngs_modulus - 200_000.0).abs() < 1e-6);
        assert!((material.density - 1.1e-9).abs() < 1e-21);
        let shown = MaterialDraft::from_material(&material, si);
        assert_eq!(shown.youngs_modulus, "2e11");
        assert_eq!(shown.density, "1100");
    }

    #[test]
    fn a_file_that_cannot_be_read_is_never_overwritten() {
        let dir = temp_dir("broken");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(FILE_NAME);
        std::fs::write(&path, "{ not json").unwrap();
        let mut library = UserLibrary::load(path.clone());
        assert!(library.load_error().unwrap().contains("damaged"));
        let errors = library
            .save_material(&new_editor(valid_draft()), DisplayUnits::MmNMpa)
            .unwrap_err();
        assert!(errors[0].contains("Nothing was saved"), "{errors:?}");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "{ not json");
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn delete_removes_the_material_and_saves() {
        let dir = temp_dir("delete");
        let path = dir.join(FILE_NAME);
        let mut library = UserLibrary::load(path.clone());
        let id = library
            .save_material(&new_editor(valid_draft()), DisplayUnits::MmNMpa)
            .unwrap();
        library.delete(id).unwrap();
        assert!(library.materials().is_empty());
        assert!(UserLibrary::load(path).materials().is_empty());
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn poisson_ratio_must_be_above_zero_and_below_half() {
        let units = DisplayUnits::MmNMpa;
        for bad in ["0", "-0.1", "0.5", "0.6"] {
            let mut draft = valid_draft();
            draft.poisson_ratio = bad.into();
            assert_eq!(
                draft
                    .to_material(units, MaterialId(1), MaterialSource::User)
                    .unwrap_err(),
                vec!["Poisson's ratio must be between 0 and 0.5."],
                "ν = {bad}"
            );
        }
        let mut draft = valid_draft();
        draft.poisson_ratio = "0.0001".into();
        assert!(
            draft
                .to_material(units, MaterialId(1), MaterialSource::User)
                .is_ok()
        );
    }

    #[test]
    fn every_problem_is_reported_together() {
        let draft = MaterialDraft {
            name: "".into(),
            youngs_modulus: "x".into(),
            poisson_ratio: "0.7".into(),
            density: "0".into(),
            ..Default::default()
        };
        let errors = draft
            .to_material(DisplayUnits::MmNMpa, MaterialId(1), MaterialSource::User)
            .unwrap_err();
        assert_eq!(
            errors,
            vec![
                "Give the material a name.",
                "Young's modulus must be a number.",
                "Poisson's ratio must be between 0 and 0.5.",
                "Density must be more than 0 t/mm³.",
            ]
        );
    }

    #[test]
    fn a_library_file_from_another_version_gives_a_plain_message() {
        let dir = temp_dir("version");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(FILE_NAME);
        std::fs::write(&path, r#"{"format_version": 99, "materials": []}"#).unwrap();
        let library = UserLibrary::load(path.clone());
        let message = library.load_error().unwrap();
        assert_eq!(
            message,
            format!(
                "Your material library file is from another version of SimpleSim, so it was not loaded: {}",
                path.display()
            )
        );
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn a_damaged_library_file_gives_a_plain_message_with_its_path() {
        let dir = temp_dir("damaged");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(FILE_NAME);
        std::fs::write(&path, "{ not json").unwrap();
        let library = UserLibrary::load(path.clone());
        let message = library.load_error().unwrap();
        assert!(
            message.starts_with("Your material library file is damaged, so it was not loaded:")
        );
        assert!(message.ends_with(&path.display().to_string()));
        assert!(!message.contains("expected"), "{message}");
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn small_numbers_are_shown_without_trailing_zeros() {
        assert_eq!(input_text(0.29), "0.29");
        assert_eq!(input_text(200_000.0), "200000");
        assert_eq!(input_text(7.87e-9), "7.87e-9");
        assert_eq!(input_text(0.0), "0");
    }
}

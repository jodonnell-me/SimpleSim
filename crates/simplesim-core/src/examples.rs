//! The example projects that ship with SimpleSim (milestone 8).
//!
//! The `examples` folder holds one `.ssim` file and one picture per example and a list,
//! `examples.json`, that the Start page reads. This module reads that list. The files
//! are made by `simplesim-cli examples build`, never by hand.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// The name of the list file inside the examples folder.
pub const MANIFEST_FILE: &str = "examples.json";

/// What kind of study an example holds (shown on its card).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ExampleKind {
    /// A solid 3D study.
    #[serde(rename = "3D")]
    Solid3d,
    /// A flat 2D study, plane stress.
    #[serde(rename = "2D plane stress")]
    PlaneStress,
    /// A spun 2D study, axisymmetric.
    #[serde(rename = "2D axisymmetric")]
    Axisymmetric,
    /// Two studies that differ in one thing, ready for Compare.
    #[serde(rename = "Compare")]
    Compare,
}

/// One row of `examples.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Example {
    /// Short name used in file names and by tours, such as `bracket`.
    pub id: String,
    /// The name shown on the card, and the name of the project.
    pub title: String,
    /// One line in plain English.
    pub summary: String,
    /// The project file, relative to the examples folder.
    pub file: String,
    /// The picture file, relative to the examples folder.
    pub picture: String,
    /// What kind of example it is.
    pub kind: ExampleKind,
}

impl Example {
    /// The full path of the project file inside `dir`.
    pub fn file_path(&self, dir: &Path) -> PathBuf {
        dir.join(&self.file)
    }

    /// The full path of the picture inside `dir`.
    pub fn picture_path(&self, dir: &Path) -> PathBuf {
        dir.join(&self.picture)
    }
}

/// Reads `examples.json` from the examples folder `dir`.
///
/// Every row's project file must exist; a picture that is missing is not an error here
/// (the Start page shows a plain card instead). Errors are in plain English.
pub fn load_manifest(dir: &Path) -> Result<Vec<Example>, String> {
    let path = dir.join(MANIFEST_FILE);
    let text = std::fs::read_to_string(&path).map_err(|error| {
        if error.kind() == std::io::ErrorKind::NotFound {
            format!(
                "The examples list ({MANIFEST_FILE}) is missing from '{}'.",
                dir.display()
            )
        } else {
            format!(
                "Could not read the examples list '{}': {error}",
                path.display()
            )
        }
    })?;
    let examples: Vec<Example> = serde_json::from_str(&text).map_err(|error| {
        format!(
            "The examples list '{}' is not valid: {error}",
            path.display()
        )
    })?;
    for example in &examples {
        if example.id.is_empty() || example.title.is_empty() {
            return Err(format!(
                "The examples list '{}' has a row with no id or no title.",
                path.display()
            ));
        }
        if !example.file_path(dir).is_file() {
            return Err(format!(
                "The example '{}' is listed, but its file '{}' is missing from '{}'.",
                example.title,
                example.file,
                dir.display()
            ));
        }
    }
    Ok(examples)
}

/// Finds the examples folder of the running program.
///
/// The rule: the folder `examples` next to the program (`<exe dir>/examples`) when it
/// holds `examples.json`; otherwise, when the program runs from a Cargo `target` folder
/// (development), the repository's `examples` folder above `target`. `None` when neither
/// exists.
pub fn examples_dir() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    examples_dir_for(&exe)
}

/// [`examples_dir`] for a given program path (so the rule can be tested).
pub fn examples_dir_for(exe: &Path) -> Option<PathBuf> {
    let exe_dir = exe.parent()?;
    let beside = exe_dir.join("examples");
    if beside.join(MANIFEST_FILE).is_file() {
        return Some(beside);
    }
    // Development: <repo>/target/<profile>[/deps]/program. Look up to three levels up
    // for a folder named `target`, then use the `examples` folder next to it.
    exe_dir
        .ancestors()
        .take(4)
        .find(|dir| dir.file_name().is_some_and(|name| name == "target"))
        .and_then(Path::parent)
        .map(|repo| repo.join("examples"))
        .filter(|dir| dir.join(MANIFEST_FILE).is_file())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    const GOOD: &str = r#"[
      { "id": "bracket", "title": "Bracket", "summary": "A bracket.",
        "file": "bracket.ssim", "picture": "bracket.png", "kind": "3D" },
      { "id": "plate", "title": "Plate", "summary": "A plate.",
        "file": "plate.ssim", "picture": "plate.png", "kind": "2D plane stress" }
    ]"#;

    fn folder(manifest: Option<&str>, files: &[&str]) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        if let Some(text) = manifest {
            std::fs::write(dir.path().join(MANIFEST_FILE), text).unwrap();
        }
        for file in files {
            std::fs::write(dir.path().join(file), b"x").unwrap();
        }
        dir
    }

    #[test]
    fn a_good_list_loads_in_order() {
        let dir = folder(Some(GOOD), &["bracket.ssim", "plate.ssim"]);
        let list = load_manifest(dir.path()).unwrap();
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].id, "bracket");
        assert_eq!(list[0].kind, ExampleKind::Solid3d);
        assert_eq!(list[1].kind, ExampleKind::PlaneStress);
        assert_eq!(list[1].file_path(dir.path()), dir.path().join("plate.ssim"));
    }

    #[test]
    fn a_missing_list_says_so() {
        let dir = folder(None, &[]);
        let error = load_manifest(dir.path()).unwrap_err();
        assert!(error.contains("examples.json"), "{error}");
        assert!(error.contains("missing"), "{error}");
    }

    #[test]
    fn bad_json_says_the_list_is_not_valid() {
        let dir = folder(Some("[ not json"), &[]);
        let error = load_manifest(dir.path()).unwrap_err();
        assert!(error.contains("not valid"), "{error}");
    }

    #[test]
    fn a_row_with_a_missing_file_names_the_example() {
        let dir = folder(Some(GOOD), &["bracket.ssim"]);
        let error = load_manifest(dir.path()).unwrap_err();
        assert!(error.contains("Plate"), "{error}");
        assert!(error.contains("plate.ssim"), "{error}");
        assert!(error.contains("missing"), "{error}");
    }

    #[test]
    fn an_unknown_kind_is_refused() {
        let text = GOOD.replace("\"3D\"", "\"4D\"");
        let dir = folder(Some(&text), &["bracket.ssim", "plate.ssim"]);
        assert!(load_manifest(dir.path()).unwrap_err().contains("not valid"));
    }

    #[test]
    fn the_folder_beside_the_program_wins() {
        let dir = folder(None, &[]);
        let beside = dir.path().join("examples");
        std::fs::create_dir(&beside).unwrap();
        std::fs::write(beside.join(MANIFEST_FILE), "[]").unwrap();
        let exe = dir.path().join("simplesim.exe");
        assert_eq!(examples_dir_for(&exe), Some(beside));
    }

    #[test]
    fn from_target_the_repository_folder_is_used() {
        let dir = folder(None, &[]);
        let repo_examples = dir.path().join("examples");
        std::fs::create_dir(&repo_examples).unwrap();
        std::fs::write(repo_examples.join(MANIFEST_FILE), "[]").unwrap();
        let deps = dir.path().join("target/debug/deps");
        std::fs::create_dir_all(&deps).unwrap();
        assert_eq!(
            examples_dir_for(&deps.join("test-1234")),
            Some(repo_examples.clone())
        );
        assert_eq!(
            examples_dir_for(&dir.path().join("target/release/simplesim")),
            Some(repo_examples)
        );
    }

    #[test]
    fn no_folder_gives_none() {
        let dir = folder(None, &[]);
        assert_eq!(examples_dir_for(&dir.path().join("simplesim")), None);
    }

    #[test]
    fn the_shipped_list_loads() {
        // The repository's own examples folder (made by `simplesim-cli examples build`).
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples");
        let list = load_manifest(&dir).unwrap();
        let ids: Vec<&str> = list.iter().map(|e| e.id.as_str()).collect();
        assert_eq!(
            ids,
            [
                "bracket",
                "plate-with-hole",
                "shaft-torsion",
                "pressure-tube",
                "two-study-compare",
                "nafems-le10",
                "plate-2d",
                "vessel-axisymmetric",
                "bolted-bracket",
                "plate-fine-model",
                "sheet-bracket",
                "tube-frame"
            ]
        );
    }
}

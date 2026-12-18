//! Cell steps for scripts (`link_cell`, `copy_cell`, `unlink_cell`, `duplicate_study`)
//! and the cell lines of `info`.
//!
//! Studies are given by name or id. Each step is one core command, so one undo step.

use serde::Deserialize;
use simplesim_core::cells::{cell_summary, shared_with};
use simplesim_core::{CellKind, Command, Project, Session, StudyId};

/// A study named by its id or its name.
#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub enum StudyRef {
    /// The study id, as listed by `info`.
    Id(u64),
    /// The study name.
    Name(String),
}

impl StudyRef {
    /// Finds the study, or says in plain English why not.
    pub fn resolve(&self, project: &Project) -> Result<StudyId, String> {
        match self {
            Self::Id(id) => project
                .study(StudyId(*id))
                .map(|s| s.id)
                .ok_or_else(|| format!("There is no study with id {id}.")),
            Self::Name(name) => {
                let found: Vec<_> = project.studies.iter().filter(|s| &s.name == name).collect();
                match found.as_slice() {
                    [one] => Ok(one.id),
                    [] => Err(format!("This project has no study called '{name}'.")),
                    _ => Err(format!(
                        "More than one study is called '{name}'. Use the study id instead."
                    )),
                }
            }
        }
    }
}

/// The cell steps of a script.
#[derive(Debug, Deserialize)]
#[serde(tag = "step", rename_all = "snake_case")]
pub enum CellStep {
    /// `{"step": "link_cell", "from": .., "to": .., "cell": "material"}`.
    LinkCell {
        /// The study that owns the cell.
        from: StudyRef,
        /// The study that will share it.
        to: StudyRef,
        /// geometry, material, mesh, fixtures or loads.
        cell: CellKind,
    },
    /// Like `link_cell`, but the target gets its own copy.
    CopyCell {
        /// The study to copy from.
        from: StudyRef,
        /// The study that gets the copy.
        to: StudyRef,
        /// geometry, material, mesh, fixtures or loads.
        cell: CellKind,
    },
    /// Gives a study its own copy of a cell it shares.
    UnlinkCell {
        /// The study.
        study: StudyRef,
        /// geometry, material, mesh, fixtures or loads.
        cell: CellKind,
    },
    /// A new study like another one, with copies of its cells.
    DuplicateStudy {
        /// The study to copy.
        study: StudyRef,
        /// Name of the new study.
        name: String,
    },
}

/// Runs one cell step. Returns the description and the created ids.
pub fn apply(session: &mut Session, step: CellStep) -> Result<(String, Vec<u64>), String> {
    let p = session.project();
    let command = match step {
        CellStep::LinkCell { from, to, cell } => Command::LinkCell {
            from_study: from.resolve(p)?,
            to_study: to.resolve(p)?,
            cell,
        },
        CellStep::CopyCell { from, to, cell } => Command::CopyCell {
            from_study: from.resolve(p)?,
            to_study: to.resolve(p)?,
            cell,
        },
        CellStep::UnlinkCell { study, cell } => Command::UnlinkCell {
            study: study.resolve(p)?,
            cell,
        },
        CellStep::DuplicateStudy { study, name } => Command::DuplicateStudy {
            study: study.resolve(p)?,
            name,
        },
    };
    let outcome = session.apply(command).map_err(|e| e.to_string())?;
    Ok((outcome.description, outcome.created))
}

/// The cell lines `info` prints under a study: each cell's summary, and which studies
/// share it.
pub fn info_lines(project: &Project, study: StudyId) -> String {
    use std::fmt::Write as _;
    let mut text = String::new();
    let cells = [
        (CellKind::Geometry, "Geometry"),
        (CellKind::Material, "Material"),
        (CellKind::Mesh, "Mesh"),
        (CellKind::Fixtures, "Fixtures"),
        (CellKind::Loads, "Loads"),
    ];
    for (kind, label) in cells {
        let shared: Vec<String> = shared_with(project, study, kind)
            .into_iter()
            .filter_map(|id| project.study(id).map(|s| s.name.clone()))
            .collect();
        let note = if shared.is_empty() {
            String::new()
        } else {
            format!(" (shared with {})", shared.join(", "))
        };
        let _ = writeln!(
            text,
            "     {label}: {}{note}",
            cell_summary(project, study, kind)
        );
    }
    text
}

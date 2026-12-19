//! The tour files: one JSON file per example in `crates/simplesim-app/tours/`.
//!
//! ```json
//! { "id": "bracket", "title": "Bracket", "summary": "…",
//!   "steps": [ { "target": "action.run", "text": "Run. …" }, … ] }
//! ```
//!
//! `target` is the id of a button (see `crate::ui_help`), `"viewport"` or `"right-panel"`,
//! or `null` for a box in the middle of the window.

use std::sync::OnceLock;

use serde::Deserialize;

use crate::ui_help::{self, UiId};

mod files {
    include!(concat!(env!("OUT_DIR"), "/tour_files.rs"));
}

/// One step of a tour.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Step {
    /// What the box points at. `None`: a box in the middle of the window.
    pub target: Option<UiId>,
    /// The text, in plain English.
    pub text: String,
}

/// A guided tour of one example.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tour {
    /// The example id (the manifest's `id`).
    pub id: String,
    /// The name shown in the Help list.
    pub title: String,
    /// One line for the Help list.
    pub summary: String,
    /// The steps, in order.
    pub steps: Vec<Step>,
}

impl Tour {
    /// The id with a static life, for the state of a running tour.
    pub(super) fn id_static(&'static self) -> &'static str {
        &self.id
    }
}

#[derive(Deserialize)]
struct RawStep {
    target: Option<String>,
    text: String,
}

#[derive(Deserialize)]
struct RawTour {
    id: String,
    title: String,
    summary: String,
    steps: Vec<RawStep>,
}

/// The id a step's `target` text names, or `None` when it is not a known id.
fn resolve(target: &str) -> Option<UiId> {
    match target {
        "viewport" => Some(super::VIEWPORT),
        "right-panel" => Some(super::RIGHT_PANEL),
        other => ui_help::info(other).map(|info| info.id),
    }
}

/// Reads one tour file. The error says what is wrong, in plain English.
pub fn parse(json: &str) -> Result<Tour, String> {
    let raw: RawTour = serde_json::from_str(json)
        .map_err(|error| format!("The tour file is not valid: {error}"))?;
    if raw.steps.is_empty() {
        return Err(format!("The tour \"{}\" has no steps.", raw.id));
    }
    let mut steps = Vec::with_capacity(raw.steps.len());
    for (index, step) in raw.steps.into_iter().enumerate() {
        let target = match step.target {
            None => None,
            Some(name) => Some(resolve(&name).ok_or_else(|| {
                format!(
                    "Step {} of the tour \"{}\" points at \"{name}\", which is not a known button.",
                    index + 1,
                    raw.id
                )
            })?),
        };
        steps.push(Step {
            target,
            text: step.text,
        });
    }
    Ok(Tour {
        id: raw.id,
        title: raw.title,
        summary: raw.summary,
        steps,
    })
}

/// The text of every tour file, as (file stem, text).
pub fn sources() -> &'static [(&'static str, &'static str)] {
    files::FILES
}

/// Every tour, in the order of the file names. A file that cannot be read is left out (a
/// test makes sure there is none).
pub fn all() -> &'static [Tour] {
    static TOURS: OnceLock<Vec<Tour>> = OnceLock::new();
    TOURS.get_or_init(|| {
        sources()
            .iter()
            .filter_map(|(_, text)| parse(text).ok())
            .collect()
    })
}

/// The tour of the example `id`.
pub fn find(id: &str) -> Option<&'static Tour> {
    all().iter().find(|tour| tour.id == id)
}

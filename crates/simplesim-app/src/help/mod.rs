//! The help window inside SimpleSim, with offline help pages and a search box
//! (`docs/UI.md`, "M8 — Examples and help").
//!
//! The pages are Markdown files in `crates/simplesim-app/help/`. They are compiled into the
//! program, so help works without a network. [`PAGES`] lists them; [`render`] reads and draws
//! them. [`HelpState`] is the window; `SimpleSimApp::open_help` opens it on a page (the
//! tooltips use it for "F1: learn more").

pub mod render;
mod window;

pub use window::{HelpState, show};
pub mod screenshot;

use crate::app::SimpleSimApp;

/// The page that opens first, and when a page id is not known.
pub const FIRST_PAGE: &str = "getting-started";

/// Every help page: its id (the file name without `.md`) and its title. The title is the
/// page's first heading.
pub const PAGES: &[(&str, &str)] = &[
    ("getting-started", "Getting started"),
    ("import-part", "Import part"),
    ("parts", "Parts"),
    ("joints", "Joints"),
    ("shells-and-beams", "Shells and beams"),
    ("shells", "Shells"),
    ("beams", "Beams"),
    ("beam-graphs", "Forces along a beam"),
    ("thin-limits", "Limits of shells and beams"),
    ("connectors", "Connectors"),
    ("new-study", "New study"),
    ("material", "Material"),
    ("face-groups", "Face groups"),
    ("supports", "Supports"),
    ("loads", "Loads"),
    ("formulas", "Formulas"),
    ("mesh", "Mesh"),
    ("adaptive", "Adaptive meshing"),
    ("convergence", "Convergence graph"),
    ("split-lines", "Split lines"),
    ("run", "Run"),
    ("fine-models", "Fine models"),
    ("results", "Results"),
    ("plots", "Plots"),
    ("report", "PDF report"),
    ("diagrams", "Diagrams"),
    ("measure", "Measure"),
    ("section-view", "Section view"),
    ("iso-clip", "Iso and clip"),
    ("studies", "Studies"),
    ("compare", "Compare"),
    ("two-d", "2D studies"),
    ("ai-assistant", "The AI assistant"),
    ("units", "Units"),
    ("accuracy", "How accurate SimpleSim is"),
    ("keys-and-mouse", "Keys and mouse"),
];

/// The text of every page, in the same order as [`PAGES`].
const SOURCES: &[(&str, &str)] = &[
    (
        "getting-started",
        include_str!("../../help/getting-started.md"),
    ),
    ("import-part", include_str!("../../help/import-part.md")),
    ("parts", include_str!("../../help/parts.md")),
    ("joints", include_str!("../../help/joints.md")),
    (
        "shells-and-beams",
        include_str!("../../help/shells-and-beams.md"),
    ),
    ("shells", include_str!("../../help/shells.md")),
    ("beams", include_str!("../../help/beams.md")),
    ("beam-graphs", include_str!("../../help/beam-graphs.md")),
    ("thin-limits", include_str!("../../help/thin-limits.md")),
    ("connectors", include_str!("../../help/connectors.md")),
    ("new-study", include_str!("../../help/new-study.md")),
    ("material", include_str!("../../help/material.md")),
    ("face-groups", include_str!("../../help/face-groups.md")),
    ("supports", include_str!("../../help/supports.md")),
    ("loads", include_str!("../../help/loads.md")),
    ("formulas", include_str!("../../help/formulas.md")),
    ("mesh", include_str!("../../help/mesh.md")),
    ("adaptive", include_str!("../../help/adaptive.md")),
    ("convergence", include_str!("../../help/convergence.md")),
    ("split-lines", include_str!("../../help/split-lines.md")),
    ("run", include_str!("../../help/run.md")),
    ("fine-models", include_str!("../../help/fine-models.md")),
    ("results", include_str!("../../help/results.md")),
    ("plots", include_str!("../../help/plots.md")),
    ("report", include_str!("../../help/report.md")),
    ("diagrams", include_str!("../../help/diagrams.md")),
    ("measure", include_str!("../../help/measure.md")),
    ("section-view", include_str!("../../help/section-view.md")),
    ("iso-clip", include_str!("../../help/iso-clip.md")),
    ("studies", include_str!("../../help/studies.md")),
    ("compare", include_str!("../../help/compare.md")),
    ("two-d", include_str!("../../help/two-d.md")),
    ("ai-assistant", include_str!("../../help/ai-assistant.md")),
    ("units", include_str!("../../help/units.md")),
    ("accuracy", include_str!("../../help/accuracy.md")),
    (
        "keys-and-mouse",
        include_str!("../../help/keys-and-mouse.md"),
    ),
];

/// True when `id` is a help page.
pub fn page_exists(id: &str) -> bool {
    PAGES.iter().any(|(page, _)| *page == id)
}

/// The Markdown text of a page, or `None` for an unknown id.
pub fn page_source(id: &str) -> Option<&'static str> {
    SOURCES
        .iter()
        .find(|(page, _)| *page == id)
        .map(|(_, s)| *s)
}

/// The title of a page, or `None` for an unknown id.
pub fn page_title(id: &str) -> Option<&'static str> {
    PAGES.iter().find(|(page, _)| *page == id).map(|(_, t)| *t)
}

/// A page that fits a search.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hit {
    /// The page id.
    pub id: &'static str,
    /// The page title.
    pub title: &'static str,
    /// The first line of the page that holds the search words (none for an empty search).
    pub line: Option<String>,
}

/// The pages that fit `query`, in the order of [`PAGES`]. A page fits when its title or its
/// text holds the query, ignoring upper and lower case. An empty query lists every page.
pub fn search(query: &str) -> Vec<Hit> {
    let needle = query.trim().to_lowercase();
    PAGES
        .iter()
        .filter_map(|&(id, title)| {
            if needle.is_empty() {
                return Some(Hit {
                    id,
                    title,
                    line: None,
                });
            }
            let source = page_source(id).unwrap_or_default();
            let line = source
                .lines()
                .map(clean_line)
                .find(|l| l.to_lowercase().contains(&needle))
                .map(|l| snippet(&l, &needle));
            if line.is_some() || title.to_lowercase().contains(&needle) {
                let line = line.or_else(|| first_text_line(source));
                Some(Hit { id, title, line })
            } else {
                None
            }
        })
        .collect()
}

/// A long line cut so that the first match stays in view.
fn snippet(line: &str, needle: &str) -> String {
    const BEFORE: usize = 25;
    let lower = line.to_lowercase();
    let Some(byte) = lower.find(needle) else {
        return line.to_owned();
    };
    // Lower-casing can change byte positions for rare letters, so count in characters.
    let at = lower[..byte].chars().count();
    if at <= BEFORE {
        return line.to_owned();
    }
    let rest: String = line.chars().skip(at - BEFORE).collect();
    format!("\u{2026}{}", rest.trim_start())
}

/// A page line without its Markdown marks, for the search results.
fn clean_line(line: &str) -> String {
    let blocks = render::parse(line);
    let text = match blocks.first() {
        Some(render::Block::Heading { spans, .. }) | Some(render::Block::Paragraph(spans)) => {
            render::plain(spans)
        }
        Some(render::Block::List(items) | render::Block::Numbered(items)) => {
            items.first().map(|i| render::plain(i)).unwrap_or_default()
        }
        None => String::new(),
    };
    text.trim().to_owned()
}

/// The first line of a page that is neither empty nor a heading.
fn first_text_line(source: &str) -> Option<String> {
    source
        .lines()
        .filter(|l| !l.trim().is_empty() && !l.starts_with('#'))
        .map(clean_line)
        .find(|l| !l.is_empty())
}

impl SimpleSimApp {
    /// Opens the help window on the page `page_id`. An unknown id opens "Getting started"
    /// and says so in the status line.
    pub fn open_help(&mut self, page_id: &str) {
        let id = if page_exists(page_id) {
            page_id
        } else {
            self.status_note =
                format!("There is no help page \"{page_id}\". Showing Getting started.");
            FIRST_PAGE
        };
        self.help.open_on(id);
    }
}

#[cfg(test)]
mod tests;

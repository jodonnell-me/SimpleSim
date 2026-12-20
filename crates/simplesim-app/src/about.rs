//! The "About SimpleSim" page of the Help window: version, build date, licence, Gmsh, where
//! the source code is, and the list of third-party licences.
//!
//! The list is the file `THIRD-PARTY-LICENSES.txt` at the root of the repository. A test
//! (`tests/licences.rs`) makes it from `cargo metadata` and fails when it is out of date.

use egui::{RichText, ScrollArea, TextEdit, Ui};

/// The version of the program, from the package (`Cargo.toml`).
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// The day this program was built (year-month-day, UTC). `build.rs` sets it. When the build
/// sets `SOURCE_DATE_EPOCH`, the date comes from it, so the same source gives the same date.
pub const BUILD_DATE: &str = env!("SIMPLESIM_BUILD_DATE");

/// Where the source code is. Shown as text only: the program never goes online.
pub const SOURCE_URL: &str = "https://github.com/jodonnell-me/SimpleSim";

/// The text of the SimpleSim licence (GPL-2.0-or-later).
pub const LICENSE_TEXT: &str = include_str!("../../../LICENSE");

/// The third-party licence list, as shipped in `THIRD-PARTY-LICENSES.txt`.
pub const THIRD_PARTY_LICENSES: &str = include_str!("../../../THIRD-PARTY-LICENSES.txt");

/// What the About page remembers.
#[derive(Debug, Clone, Default)]
pub struct AboutState {
    /// The words typed in the search box of the licence list.
    filter: String,
    /// Gmsh's version, asked once when the page is first drawn. `None` before that.
    gmsh: Option<String>,
    /// True when the SimpleSim licence text is unfolded.
    show_licence: bool,
}

impl AboutState {
    /// Sets the search words of the licence list.
    pub fn set_filter(&mut self, filter: &str) {
        self.filter = filter.to_owned();
    }

    /// Unfolds or folds the SimpleSim licence text.
    pub fn set_show_licence(&mut self, show: bool) {
        self.show_licence = show;
    }

    /// The Gmsh line: its version when the library loads, else "not found".
    fn gmsh_text(&mut self) -> &str {
        self.gmsh
            .get_or_insert_with(|| match simplesim_mesh::version() {
                Ok(v) => format!("Gmsh {v} (licence: GPL-2.0-or-later, with an extra permission)"),
                Err(_) => "Gmsh: not found. Meshing does not work without it.".to_owned(),
            })
    }
}

/// The entries of the licence list that hold `filter` (ignoring case), as one text. The
/// header of the file stays when the filter is empty. Entries are separated by empty lines.
pub fn filter_list(list: &str, filter: &str) -> String {
    let needle = filter.trim().to_lowercase();
    if needle.is_empty() {
        return list.to_owned();
    }
    list.split("\n\n")
        .filter(|entry| entry.to_lowercase().contains(&needle))
        .collect::<Vec<_>>()
        .join("\n\n")
}

/// Draws the About page.
pub fn draw(state: &mut AboutState, ui: &mut Ui) {
    ScrollArea::vertical()
        .id_salt("about_page")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.heading("About SimpleSim");
            ui.add_space(4.0);
            ui.label(format!("Version {VERSION}"));
            ui.label(format!("Built on {BUILD_DATE}"));
            ui.add_space(6.0);
            ui.label(
                "SimpleSim is free software. You may use, share and change it under the \
                 GNU General Public License, version 2 or (at your choice) any later version.",
            );
            let label = if state.show_licence {
                "Hide the licence text"
            } else {
                "Show the licence text (GPL-2.0-or-later)"
            };
            if ui.button(label).clicked() {
                state.show_licence = !state.show_licence;
            }
            if state.show_licence {
                ScrollArea::vertical()
                    .id_salt("about_licence")
                    .max_height(220.0)
                    .show(ui, |ui| {
                        ui.label(RichText::new(LICENSE_TEXT).monospace().small());
                    });
            }
            ui.add_space(6.0);
            ui.label(state.gmsh_text().to_owned());
            ui.add_space(6.0);
            ui.label("The source code is at:");
            ui.label(RichText::new(SOURCE_URL).monospace());
            ui.label(
                RichText::new("SimpleSim never goes online. Copy the address to a browser.").weak(),
            );
            ui.add_space(10.0);
            ui.strong("Third-party licences");
            ui.label("Parts of other people that SimpleSim uses, with their licences.");
            ui.add(
                TextEdit::singleline(&mut state.filter)
                    .hint_text("Search the list")
                    .desired_width(260.0),
            );
            let text = filter_list(THIRD_PARTY_LICENSES, &state.filter);
            if text.is_empty() {
                ui.label(RichText::new("No part has these words.").weak());
            } else {
                ui.label(RichText::new(text).monospace().small());
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_filter_keeps_only_the_matching_entries() {
        let list = "head\n\nserde 1.0\n  Licence: MIT\n\nfaer 0.24\n  Licence: MIT";
        assert_eq!(filter_list(list, ""), list);
        assert_eq!(filter_list(list, "SERDE"), "serde 1.0\n  Licence: MIT");
        assert_eq!(filter_list(list, "nothing"), "");
    }

    #[test]
    fn the_shipped_list_names_the_gui_library_and_gmsh() {
        assert!(THIRD_PARTY_LICENSES.contains("\negui 0."));
        assert!(THIRD_PARTY_LICENSES.contains("Gmsh 4.13.1"));
    }
}

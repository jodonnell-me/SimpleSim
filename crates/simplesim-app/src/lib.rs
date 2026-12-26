//! SimpleSim desktop app: the window shell with the M1 layout (see `docs/UI.md`).
//!
//! Everything the user does to the project goes through [`simplesim_core`] commands
//! held by a [`document::Document`]. The window code lives in [`app`] and [`layout`];
//! the parts that do not need a window (titles, statuses, summaries, file handling,
//! the toolbar contents) are plain functions and are unit-tested.

pub mod about;
pub mod actions;
pub mod agent;
pub mod app;
pub mod args;
pub mod auto_rerun;
pub mod beam_graphs;
pub mod compare;
pub mod convergence;
pub mod design;
pub mod diagram;
pub mod document;
pub mod editors;
pub mod export;
pub mod fine;
pub mod fonts;
pub mod glyphs;
pub mod help;
pub mod import;
pub mod import_window;
pub mod joint_search;
pub mod keys;
pub mod layout;
pub mod measure;
pub mod part_edits;
pub mod part_material;
pub mod parts_scene;
pub mod png_picture;
pub mod recovery;
pub mod reimport;
pub mod reimport_frame;
pub mod replace_window;
pub mod report_pictures;
mod report_thin;
pub mod results;
pub mod run;
pub mod screenshot;
pub mod screenshot2d;
pub mod screenshot_agent;
pub mod screenshot_connectors;
pub mod screenshot_cube;
pub mod screenshot_diagram;
pub mod screenshot_editor;
pub mod screenshot_fine;
pub mod screenshot_keys;
pub mod screenshot_materials;
pub mod screenshot_mesh;
mod screenshot_parts;
pub mod screenshot_profile;
pub mod screenshot_report;
pub mod screenshot_results;
pub mod screenshot_split;
pub mod screenshot_start;
pub mod screenshot_studies;
mod screenshot_thin;
mod screenshot_thin_results;
pub mod screenshot_tree;
pub mod settings;
pub mod shell_measure;
pub mod shortcut_box;
pub mod simple_mode;
pub mod start;
pub mod status;
pub mod status_assembly;
pub mod summary;
pub mod thin_scene;
pub mod tour;
pub mod ui_help;
pub mod user_materials;
pub mod view3d;
pub mod view_cube;
pub mod view_cube_sticker;

#[cfg(test)]
mod assembly_window_tests;
#[cfg(test)]
mod parts_window_tests;
#[cfg(test)]
mod testing;
#[cfg(test)]
mod thin_fix_tests;
#[cfg(test)]
mod thin_window_tests;

//! The PDF report of SimpleSim (0.9.2, issue #307).
//!
//! No window or graphics card is needed here, so the app, the command line and the AI
//! server can all write a report:
//!
//! * [`model`]: the page model (title page, headings, tables, pictures);
//! * [`layout`]: puts it on A4 pages, with text wrapping and page breaks;
//! * [`pdf`]: writes the pages with the krilla library (Roboto, embedded as a subset);
//! * [`content`]: builds the model from a project and its results;
//! * [`headless`]: writes a report from the command line or the AI connection.
//!
//! The 3D pictures come from the app's off-screen renderer and are handed in as
//! [`Pictures`]; without them the report has the same text and tables and no pictures.

mod assembly;
pub mod content;
pub mod convergence;
pub mod font;
pub mod headless;
pub mod layout;
pub mod model;
pub mod pdf;
pub mod text;
mod thin;
mod thin_graphs;

pub use content::{Pictures, ReportInput, build, plot_name, plot_stats, plot_title};
pub use model::{Document, Logo, Picture};
pub use pdf::write_pdf;

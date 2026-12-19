//! Guided tours, show and tell (`docs/UI.md`, "M8 — Examples and help").
//!
//! A tour is a short list of steps. Each step points at one button or area with a small
//! box ("Step 2 of 7", a short text, **Back**, **Next**, **Close**). A tour never waits for
//! the user to do something, never changes the project and never moves the camera.
//!
//! * The tours are data: one JSON file per example in `crates/simplesim-app/tours/`, named
//!   after the example id. `build.rs` lists the folder, so a new example's tour is one new
//!   file. [`data`] reads them.
//! * [`TourState`] is the engine: which tour, which step, Next / Back / Close.
//! * [`view`] draws the box beside the target's anchor (`crate::ui_help::anchor`).
//! * [`start_for_example`] starts the tour of an example; the Start page calls it. The Help
//!   window's "Tours" entry lists them ([`start_from_help`]).

pub mod data;
pub mod view;

pub use data::{Step, Tour, all, find, parse, sources};
pub use view::frame;

use crate::app::SimpleSimApp;
use crate::ui_help::UiId;

/// The id of the 3D view area. A tour may point at it.
pub const VIEWPORT: UiId = "tour.viewport";
/// The id of the right panel. A tour may point at it.
pub const RIGHT_PANEL: UiId = "tour.right-panel";

/// The text added to a step whose target is not on screen.
pub const NOT_SHOWN: &str = "(this button is not shown now)";

/// The tour that runs now and the step it shows.
#[derive(Debug, Clone, Default)]
pub struct TourState {
    /// The id of the running tour and the index of its step.
    running: Option<(&'static str, usize)>,
    /// True while the pointer is over the box or a button in it has the keyboard focus.
    /// Only then do the keys work, so the arrow keys keep their other uses.
    keys_live: bool,
    /// True when the step just changed, so the Next button takes the keyboard focus.
    focus_next: bool,
}

impl TourState {
    /// Starts the tour `id` at step 1. Returns false when there is no such tour.
    pub fn start(&mut self, id: &str) -> bool {
        match find(id) {
            Some(tour) => {
                self.running = Some((tour.id_static(), 0));
                self.keys_live = false;
                self.focus_next = true;
                true
            }
            None => false,
        }
    }

    /// True while a tour is shown.
    pub fn is_running(&self) -> bool {
        self.running.is_some()
    }

    /// The running tour and the index of its step (counted from 0).
    pub fn current(&self) -> Option<(&'static Tour, usize)> {
        let (id, step) = self.running?;
        find(id).map(|tour| (tour, step))
    }

    /// Goes to the next step. On the last step it ends the tour. Returns true while the
    /// tour is still running.
    pub fn go_next(&mut self) -> bool {
        let Some((tour, step)) = self.current() else {
            return false;
        };
        if step + 1 < tour.steps.len() {
            self.running = Some((tour.id_static(), step + 1));
            self.focus_next = true;
            true
        } else {
            self.close();
            false
        }
    }

    /// Goes to the step before. On the first step nothing changes. Returns true when the
    /// step changed.
    pub fn go_back(&mut self) -> bool {
        match self.current() {
            Some((tour, step)) if step > 0 => {
                self.running = Some((tour.id_static(), step - 1));
                self.focus_next = true;
                true
            }
            _ => false,
        }
    }

    /// Ends the tour.
    pub fn close(&mut self) {
        self.running = None;
        self.keys_live = false;
    }
}

/// Starts the tour of the example `id` (the Start page calls this when an example opens).
/// Returns false, and shows nothing, when the example has no tour.
pub fn start_for_example(app: &mut SimpleSimApp, id: &str) -> bool {
    app.tour.start(id)
}

/// Test hook for pictures: `SIMPLESIM_TOUR=<example id>[:<step number>]` starts that tour
/// when the program starts (step numbers count from 1).
pub fn start_from_env(app: &mut SimpleSimApp) {
    let Ok(value) = std::env::var("SIMPLESIM_TOUR") else {
        return;
    };
    let (id, step) = value.split_once(':').unwrap_or((value.as_str(), "1"));
    if app.tour.start(id) {
        for _ in 1..step.parse::<usize>().unwrap_or(1) {
            app.tour.go_next();
        }
    }
}

/// The Help window's "Tours" entry asks for the tour `id`.
///
/// A tour points at the buttons of its own example, so it only makes sense on that
/// example. The example is opened from the Start page, which starts the tour by itself.
pub fn start_from_help(app: &mut SimpleSimApp, id: &str) {
    let Some(tour) = find(id) else {
        return;
    };
    app.error = Some(format!(
        "To see the tour \"{}\", open the example \"{}\" from the Start page (the Home button). Its tour starts by itself.",
        tour.title, tour.title
    ));
}

#[cfg(test)]
mod tests;

//! The warnings and notes of a run are sentences, written in the display units of the project
//! as it was run. When the units are changed afterwards, one line says so (issue #373). Results
//! are in memory only, so this is not in any file.

use crate::Quantity;
use crate::run::RunResults;
use crate::units::DisplayUnits;

impl RunResults {
    /// The line that goes with the warnings and notes when they are in other units than `now`;
    /// `None` when they are in these, or there is nothing they could be about.
    pub fn units_note(&self, now: DisplayUnits) -> Option<String> {
        let thin = self.thin.as_deref();
        let assembly = self.assembly.as_deref();
        let run = (thin.and_then(|t| t.units)).or_else(|| assembly.and_then(|a| a.units))?;
        let said = !self.mesh.notes.is_empty()
            || thin.is_some_and(|t| !t.notes.is_empty() || !t.simple_mode_warnings().is_empty())
            || assembly.is_some_and(|a| !a.notes.is_empty() || !a.unreliable.is_empty());
        if run == now || !said {
            return None;
        }
        let words = |u: DisplayUnits, between: &str| {
            format!(
                "{}{between}{}",
                u.unit_label(Quantity::Stress),
                u.unit_label(Quantity::Length)
            )
        };
        Some(format!(
            "Warnings and notes are in the units of the run ({}). Run again to see them in {}.",
            words(run, ", "),
            words(now, ", ")
        ))
    }
}

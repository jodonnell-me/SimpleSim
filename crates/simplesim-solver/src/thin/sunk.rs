//! How much too far a sheet moves that goes only a little way into a solid (0.9.6, issue #366). Only a note comes from it; no
//! result depends on it.
//!
//! A sheet whose edge is inside a solid comes out of it at the surface, and only from there on it can bend. In the calculation
//! it is held at its own edge if that is up to half a thickness deep, and at the surface from 1.5 thicknesses on; see "Edge on a
//! solid" in [`super::joints`]. In between it is held somewhere below the surface. So a strip of the length a bends that does not in
//! the real part. With the moment M per length and the shear force Q that the joint passes on, the work that is too much is per length
//!
//! ```text
//!   ½/D ∫ (M − s Q)² ds        s: from the place where the sheet is held, 0 to a
//! ```
//!
//! and its share in the work of all that is joined is how much the movement at the loads is too large.
//!
//! With draft elements the bending of the one that lies across the place where the sheet is held is far too small, which can
//! be more than this. So there the note only comes if the sheet is held at its edge, up to half a thickness deep, and does not
//! advise to draw it deeper.

use super::joints::SheetTie;
use super::limits::in_fives;
use super::linked::Linked;
use simplesim_core::Project;
use simplesim_core::thin_results::{SunkSheet, ThinResults, WORTH_TELLING};

/// Adds the notes to `out`. `ties`: the joints, with the work that is too much at each of them.
pub(crate) fn add_sunk_sheets(
    project: &Project,
    ties: &[(&SheetTie, f64)],
    linked: &Linked,
    draft: bool,
    out: &mut ThinResults,
) {
    let mut more = vec![0.0; out.shells.len()];
    for (tie, work) in ties.iter().filter(|t| t.1 > 0.0) {
        let on = |s: &simplesim_core::thin_results::ShellResult| {
            tie.edges.iter().any(|(e, _)| s.elements.contains(e))
                || tie.shells.range(s.elements.clone()).next().is_some()
        };
        if let Some(i) = out.shells.iter().position(on) {
            more[linked.root(i)] += work;
        }
    }
    for i in linked.groups() {
        let (more, work) = (more[i], 0.5 * linked.energy(i));
        // Of the movement without it.
        let share = more / (work - more).max(f64::MIN_POSITIVE);
        if !(share > WORTH_TELLING && work > 0.0) {
            continue;
        }
        let (parts, who) = linked.who(project, i);
        let how = if linked.moved(i) {
            "A fixture gives a movement here, so SimpleSim has no number for this. The forces that the fixture needs are \
             usually too small, and what the loads move is too large. This is not in the results."
                .to_owned()
        } else {
            format!(
                "For these loads the calculated movement is probably about {:.0} % too large. This is a rough estimate, and \
                 not in the results.",
                in_fives(100.0 * share.min(1.0))
            )
        };
        let text = format!(
            "{who}: a sheet goes only a little way into a solid. The calculation lets it bend from below the surface on, but \
             the real one is held where it comes out. {how} Draw the sheet only to the surface of the solid{}.",
            if draft {
                ""
            } else {
                ", or at least 1.5 times its thickness into it"
            }
        );
        out.notes.push(text.clone());
        out.sunk_sheets.push(SunkSheet { parts, share, text });
    }
}

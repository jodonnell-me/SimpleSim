//! Edits that change which parts a study has, where they are, or what joins them. They are
//! applied at once as one undo step; the automatic joints are then found again in the
//! background and added to that step (see [`crate::joint_search`]).

use simplesim_core::{Command, CommandError, Outcome};

use crate::document::Document;

/// Applies `commands` as one undo step, named after the first command. Gives their
/// outcomes.
pub fn apply(doc: &mut Document, commands: Vec<Command>) -> Result<Vec<Outcome>, CommandError> {
    let name = (commands.first())
        .map(|c| c.describe_in(doc.project()))
        .unwrap_or_default();
    doc.apply_group(name, |g| commands.into_iter().map(|c| g.apply(c)).collect())
}

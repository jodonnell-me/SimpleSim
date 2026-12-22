//! Edits that change which parts a study has or where they are. The automatic joints are
//! found again in the same undo step (`simplesim_mesh::with_joints`), so that a run, the
//! loose-part message and the CLI see joints that match the parts.
//!
//! The search runs on the window's thread.

use simplesim_core::{Command, CommandError, Group, Outcome};

use crate::document::Document;

/// What was done, and why the joints of a study could not be found (normally empty).
#[derive(Debug)]
pub struct Edited {
    /// The outcomes of the commands given.
    pub outcomes: Vec<Outcome>,
    /// Plain-English problems of the joint search.
    pub problems: Vec<String>,
}

/// Applies `commands` and the joints they change as one undo step, named after the first
/// command.
pub fn apply(doc: &mut Document, commands: Vec<Command>) -> Result<Edited, CommandError> {
    let own = commands.len();
    let update = simplesim_mesh::with_joints(doc.project(), commands)?;
    let name = (update.commands.first())
        .map(|c| c.describe_in(doc.project()))
        .unwrap_or_default();
    let mut outcomes = doc.apply_group(name, |g| {
        (update.commands.into_iter())
            .map(|c| g.apply(c))
            .collect::<Result<Vec<Outcome>, CommandError>>()
    })?;
    outcomes.truncate(own);
    Ok(Edited {
        outcomes,
        problems: update.problems,
    })
}

/// Finds the joints that the commands of an open group made out of date; the problems.
pub fn find_joints_in(g: &mut Group) -> Result<Vec<String>, CommandError> {
    let update = simplesim_mesh::with_joints(g.project(), Vec::new())?;
    for command in update.commands {
        g.apply(command)?;
    }
    Ok(update.problems)
}

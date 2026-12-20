//! Recorded links between the cells of studies: which study a shared cell was linked
//! *from* and which study it was linked *to*, and the colour the study manager draws the
//! link in (issue #275, file format version 6).
//!
//! Whether two studies share a cell is still decided by the cells themselves (two studies
//! pointing at the same material cell share it, see [`crate::cells::shared_with`]). The
//! list [`Project::links`] only adds the direction and a colour that stays the same while
//! the link exists. It is kept in step with the sharing after every command and when a
//! file older than version 6 is opened ([`reconcile`]); opening a version 6 file only
//! drops links that do not match ([`drop_stale`]):
//!
//! 1. A recorded link is dropped when its two studies no longer share that cell (unlink,
//!    copy over it, link to another study, a study deleted). Within one group of studies
//!    sharing a cell, links that would join studies that are already joined are dropped
//!    too, so each group is a tree of arrows.
//! 2. Sharing that no recorded link explains (old files, a duplicated study sharing its
//!    part, a new study on the same part) gets links by the **stable rule**: the studies
//!    of the group are taken in study order (study 1, 2, 3, … as shown in the manager) and
//!    each study that is not yet joined to the one before it gets a link *from* that
//!    previous study *to* it. Cells are handled in the order Geometry, Material, Mesh,
//!    Fixtures, Loads.
//!
//! A new link takes the lowest colour number that no other link uses; when all
//! [`COLOUR_COUNT`] are in use it takes the least-used one (lowest number on a tie).

use crate::command::CellKind;
use crate::ids::StudyId;
use crate::model::Project;
use serde::{Deserialize, Serialize};

/// How many link colours there are. The study manager owns the actual colours.
pub const COLOUR_COUNT: u8 = 8;

/// One recorded link: `to` shares `from`'s cell of kind `cell`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct CellLink {
    /// Which cell is shared.
    pub cell: CellKind,
    /// The study the cell was linked from (the one it was dragged from).
    pub from: StudyId,
    /// The study the cell was linked to (the one it was dropped on).
    pub to: StudyId,
    /// Colour number, `0..COLOUR_COUNT`. Kept while the link exists.
    pub colour: u8,
}

/// The cells, in the order the stable rule handles them.
const KINDS: [CellKind; 5] = [
    CellKind::Geometry,
    CellKind::Material,
    CellKind::Mesh,
    CellKind::Fixtures,
    CellKind::Loads,
];

/// True when studies `a` and `b` both exist, differ and share their `cell`.
fn share(p: &Project, a: StudyId, b: StudyId, cell: CellKind) -> bool {
    a != b && crate::cells::shared_with(p, a, cell).contains(&b)
}

/// A small union-find over study ids (few studies, so a plain list is enough).
struct Groups(Vec<(StudyId, StudyId)>);

impl Groups {
    fn root(&self, mut s: StudyId) -> StudyId {
        while let Some((_, parent)) = self.0.iter().find(|(c, p)| *c == s && *p != s) {
            s = *parent;
        }
        s
    }
    fn joined(&self, a: StudyId, b: StudyId) -> bool {
        self.root(a) == self.root(b)
    }
    fn join(&mut self, a: StudyId, b: StudyId) {
        let (ra, rb) = (self.root(a), self.root(b));
        if ra != rb {
            self.0.push((rb, ra));
        }
    }
}

/// The colour for a new link, given the links that stay.
fn next_colour(links: &[CellLink]) -> u8 {
    let mut used = [0usize; COLOUR_COUNT as usize];
    for l in links {
        if let Some(n) = used.get_mut(usize::from(l.colour)) {
            *n += 1;
        }
    }
    let mut best = 0u8;
    for (i, n) in used.iter().enumerate() {
        if *n < used[usize::from(best)] {
            best = u8::try_from(i).unwrap_or(0);
        }
    }
    best
}

/// Drops recorded links that no longer match the sharing (rule 1 of the module text),
/// without adding any. Used when a version 6 file is opened.
pub fn drop_stale(p: &mut Project) {
    keep_valid(p);
}

/// Drops recorded links that no longer match the sharing (rule 1 of the module text).
fn keep_valid(p: &mut Project) {
    let mut kept: Vec<CellLink> = Vec::with_capacity(p.links.len());
    let mut groups: Vec<(CellKind, Groups)> =
        KINDS.iter().map(|k| (*k, Groups(Vec::new()))).collect();
    for link in &p.links {
        if !share(p, link.from, link.to, link.cell) || link.colour >= COLOUR_COUNT {
            continue;
        }
        let Some((_, g)) = groups.iter_mut().find(|(k, _)| *k == link.cell) else {
            continue;
        };
        if g.joined(link.from, link.to) {
            continue;
        }
        g.join(link.from, link.to);
        kept.push(*link);
    }
    p.links = kept;
}

/// Adds links by the stable rule for sharing no recorded link explains (rule 2).
fn add_missing(p: &mut Project) {
    let order: Vec<StudyId> = p.studies.iter().map(|s| s.id).collect();
    for kind in KINDS {
        let mut groups = Groups(Vec::new());
        for l in p.links.iter().filter(|l| l.cell == kind) {
            groups.join(l.from, l.to);
        }
        let mut done: Vec<StudyId> = Vec::new();
        for &first in &order {
            if done.contains(&first) {
                continue;
            }
            let shared = crate::cells::shared_with(p, first, kind);
            if shared.is_empty() {
                continue;
            }
            // The group in study order (`shared_with` already follows project order).
            let mut members = vec![first];
            members.extend(order.iter().copied().filter(|s| shared.contains(s)));
            for pair in members.windows(2) {
                let (prev, next) = (pair[0], pair[1]);
                if !groups.joined(prev, next) {
                    groups.join(prev, next);
                    let colour = next_colour(&p.links);
                    p.links.push(CellLink {
                        cell: kind,
                        from: prev,
                        to: next,
                        colour,
                    });
                }
            }
            done.extend(members);
        }
    }
}

/// Brings [`Project::links`] in step with the sharing of cells, as described in the
/// module text. Running it twice changes nothing the second time.
pub fn reconcile(p: &mut Project) {
    keep_valid(p);
    add_missing(p);
}

/// Records that `to` was just linked to `from`'s `cell` (the direction the user gave),
/// then reconciles. Nothing is recorded if the two do not share the cell, or if they were
/// already joined by other links (the older link keeps its colour).
pub fn record(p: &mut Project, from: StudyId, to: StudyId, cell: CellKind) {
    keep_valid(p);
    if share(p, from, to, cell) {
        let mut groups = Groups(Vec::new());
        for l in p.links.iter().filter(|l| l.cell == cell) {
            groups.join(l.from, l.to);
        }
        if !groups.joined(from, to) {
            let colour = next_colour(&p.links);
            p.links.push(CellLink {
                cell,
                from,
                to,
                colour,
            });
        }
    }
    add_missing(p);
}

/// The recorded link that touches `study`'s `cell`, preferring the one that points at
/// it (the study manager colours the cell's edge with it). `None` if not linked.
pub fn link_of(p: &Project, study: StudyId, cell: CellKind) -> Option<CellLink> {
    let mine = |l: &&CellLink| l.cell == cell;
    p.links
        .iter()
        .filter(mine)
        .find(|l| l.to == study)
        .or_else(|| p.links.iter().filter(mine).find(|l| l.from == study))
        .copied()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn link(colour: u8) -> CellLink {
        CellLink {
            cell: CellKind::Material,
            from: StudyId(1),
            to: StudyId(2),
            colour,
        }
    }

    #[test]
    fn next_colour_takes_the_lowest_free_then_the_least_used() {
        assert_eq!(next_colour(&[]), 0);
        assert_eq!(next_colour(&[link(0), link(2)]), 1);
        let all: Vec<CellLink> = (0..COLOUR_COUNT).map(link).collect();
        assert_eq!(next_colour(&all), 0);
        let mut more = all.clone();
        more.push(link(0));
        assert_eq!(next_colour(&more), 1);
    }
}

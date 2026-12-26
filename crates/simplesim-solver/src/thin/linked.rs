//! What is connected in a study, and what a fixture moves by a given amount that is not zero.
//!
//! The notes that estimate how much too large or too small a movement is go by the work of the loads. That counts together for all
//! parts and frames that joints or connectors hold to each other, and for nothing else.
//!
//! It is also true for loads only. Where the movement itself is given it does not change, and the forces that it needs are wrong instead.
//! A run always has a load too, and both together have no simple number: the weight of a T of which one end was moved down made
//! the force there change by 22 % with smaller elements, and without it by 12 %. So the notes give no number then.

use super::Groups;
use simplesim_core::error_estimate::ErrorEstimate;
use simplesim_core::run::FeMesh;
use simplesim_core::thin_results::ThinResults;
use simplesim_core::{Fixture, FixtureKind, Movement, PartId, Project, Study, StudyItem};
use std::ops::Range;

/// See the text of this file.
pub(crate) struct Linked {
    items: Vec<StudyItem>,
    /// For every one the first one that it is connected with.
    root: Vec<usize>,
    /// By the first one: whether a fixture gives a movement there.
    moved: Vec<bool>,
}

/// Whether a fixture gives a movement that is not zero.
fn gives(f: &Fixture) -> bool {
    let not_zero = |v: &Option<f64>| v.is_some_and(|v| v != 0.0);
    let given = |m: &Movement| matches!(m, Movement::Given { value } if *value != 0.0);
    !f.suppressed
        && match &f.kind {
            FixtureKind::Displacement { x, y, z, .. } => [x, y, z].into_iter().any(not_zero),
            FixtureKind::Cylindrical {
                radial,
                tangential,
                axial,
            } => [radial, tangential, axial].into_iter().any(given),
            _ => false,
        }
}

impl Linked {
    pub fn of(project: &Project, study: &Study) -> Self {
        let items = study.items();
        let place = |item: StudyItem| items.iter().position(|i| *i == item);
        let mut group = Groups::new(items.len());
        let mut join = |all: Vec<StudyItem>| {
            let all: Vec<usize> = all.into_iter().filter_map(place).collect();
            all.windows(2).for_each(|w| group.join(w[0], w[1]));
        };
        for (a, b) in study
            .active_joints()
            .filter(|j| j.holds())
            .filter_map(|j| j.items())
        {
            join(vec![a, b]);
        }
        for c in study.assembly.connectors.iter().filter(|c| !c.suppressed) {
            let on = c.kind.targets();
            join(on.iter().filter_map(|t| project.target_item(t)).collect());
        }
        let root: Vec<usize> = (0..items.len()).map(|i| group.root(i)).collect();
        let mut moved = vec![false; items.len()];
        let cell = project.fixture_cell(study.fixture_cell);
        for f in (cell.iter().flat_map(|c| &c.fixtures)).filter(|f| gives(f)) {
            match project.target_item(&f.target) {
                Some(item) => place(item).into_iter().for_each(|i| moved[root[i]] = true),
                None => moved.fill(true),
            }
        }
        Self { items, root, moved }
    }

    fn root_of(&self, item: StudyItem) -> Option<usize> {
        let i = self.items.iter().position(|i| *i == item)?;
        Some(self.root[i])
    }

    /// Whether two parts or frames are connected.
    pub fn joined(&self, a: StudyItem, b: StudyItem) -> bool {
        self.root_of(a).is_some_and(|r| self.root_of(b) == Some(r))
    }

    /// Whether a fixture gives a movement to this part or frame, or to something that it is connected with.
    pub fn moved(&self, item: StudyItem) -> bool {
        self.root_of(item).is_some_and(|r| self.moved[r])
    }

    /// The first of the shells that this one is connected with, by their places in `out`.
    pub fn first(&self, out: &ThinResults, shell: usize) -> usize {
        let root = |i: usize| self.root_of(StudyItem::Part(out.shells[i].part));
        (0..shell)
            .find(|i| root(*i) == root(shell))
            .unwrap_or(shell)
    }

    /// The parts that are shells and connected with this one, and how a note names them.
    pub fn who(&self, project: &Project, out: &ThinResults, first: usize) -> (Vec<PartId>, String) {
        let parts: Vec<PartId> = (0..out.shells.len())
            .filter(|i| self.first(out, *i) == first)
            .map(|i| out.shells[i].part)
            .collect();
        let names: Vec<String> = (parts.iter())
            .map(|p| format!("'{}'", project.part_name(*p)))
            .collect();
        let who = match names.as_slice() {
            [one] => format!("Part {one}"),
            all => format!("Parts {}", simplesim_core::command::join_and(all)),
        };
        (parts, who)
    }

    /// For every shell the energy σ·ε of all that is connected with it, twice the work. `frames`: the beam elements of every frame
    /// and the work that they do.
    pub fn energies(
        &self,
        mesh: &FeMesh,
        frames: &[(Range<usize>, f64)],
        estimate: &ErrorEstimate,
        out: &ThinResults,
    ) -> Vec<f64> {
        // Those of solids are first.
        let first = estimate.element_energy.len();
        let first = first.saturating_sub(mesh.shells.tris.len());
        let (solids, sheets) = estimate.element_energy.split_at(first);
        let sum = |of: &[f64], r: &Range<usize>| -> f64 {
            of.get(r.clone()).unwrap_or_default().iter().sum()
        };
        let mut energy = vec![0.0; self.items.len()];
        let mut add = |item: StudyItem, e: f64| {
            if let Some(root) = self.root_of(item) {
                energy[root] += e;
            }
        };
        for p in &mesh.parts {
            add(StudyItem::Part(p.keys.part), sum(solids, &p.elements));
        }
        for s in &out.shells {
            add(StudyItem::Part(s.part), sum(sheets, &s.elements));
        }
        for (f, (_, work)) in out.frames.iter().zip(frames) {
            add(StudyItem::Frame(f.frame), 2.0 * work);
        }
        (out.shells.iter())
            .map(|s| self.root_of(StudyItem::Part(s.part)))
            .map(|r| r.map_or(0.0, |r| energy[r]))
            .collect()
    }
}

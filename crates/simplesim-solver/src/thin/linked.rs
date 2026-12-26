//! What joints connect counts together in the notes that go by the work of the loads: shells, then frames, then all solids.

use super::Groups;
use super::given::Given;
use super::joints::SheetTie;
use simplesim_core::error_estimate::ErrorEstimate;
use simplesim_core::run::FeMesh;
use simplesim_core::thin_results::ThinResults;
use simplesim_core::{PartId, Project, Study, StudyItem};
use std::ops::Range;

/// See the text of this file.
pub(crate) struct Linked {
    /// For every shell, frame and the solids the first one that it is connected with.
    root: Vec<usize>,
    /// By that one the energy σ·ε of all of them, twice their work.
    energy: Vec<f64>,
    items: Vec<StudyItem>,
    shells: usize,
    given: Given,
}

impl Linked {
    /// `frames`: the beam elements of every frame and the work that they do.
    pub fn of(
        (project, study): (&Project, &Study),
        mesh: &FeMesh,
        ties: &[&SheetTie],
        frames: &[(Range<usize>, f64)],
        estimate: &ErrorEstimate,
        out: &ThinResults,
    ) -> Self {
        let count = out.shells.len();
        let solids = count + frames.len();
        let mut group = Groups::new(solids + 1);
        for tie in ties {
            let shells = (0..count).filter(|i| {
                let own = &out.shells[*i].elements;
                tie.shells.range(own.clone()).next().is_some()
                    || tie.edges.iter().any(|(e, _)| own.contains(e))
            });
            let beams = (0..frames.len())
                .filter(|i| tie.rods.range(frames[*i].0.clone()).next().is_some())
                .map(|i| count + i);
            let solid = (!tie.solids.is_empty()).then_some(solids);
            let all: Vec<usize> = shells.chain(beams).chain(solid).collect();
            all.windows(2).for_each(|w| group.join(w[0], w[1]));
        }
        let root: Vec<usize> = (0..=solids).map(|i| group.root(i)).collect();
        // Those of solids are first.
        let first = estimate.element_energy.len();
        let first = first.saturating_sub(mesh.shells.tris.len());
        let (solid, sheets) = estimate.element_energy.split_at(first);
        let mut energy = vec![0.0; solids + 1];
        for (i, s) in out.shells.iter().enumerate() {
            let own = sheets.get(s.elements.clone()).unwrap_or_default();
            energy[root[i]] += own.iter().sum::<f64>();
        }
        for (i, (_, w)) in frames.iter().enumerate() {
            energy[root[count + i]] += 2.0 * w;
        }
        energy[root[solids]] += solid.iter().sum::<f64>();
        let shells = out.shells.iter().map(|s| StudyItem::Part(s.part));
        let frames = out.frames.iter().map(|f| StudyItem::Frame(f.frame));
        Self {
            root,
            energy,
            items: shells.chain(frames).collect(),
            shells: count,
            given: Given::of(project, study),
        }
    }

    /// The first shell of every group with shells.
    pub fn groups(&self) -> impl Iterator<Item = usize> + '_ {
        (0..self.shells).filter(|i| self.root[*i] == *i)
    }

    /// The group of a shell.
    pub fn root(&self, shell: usize) -> usize {
        self.root[shell]
    }

    /// σ·ε over all of a group, twice its work.
    pub fn energy(&self, group: usize) -> f64 {
        self.energy[group]
    }

    /// Whether a fixture gives a movement to something in a group.
    pub fn moved(&self, group: usize) -> bool {
        let own = (0..self.items.len()).filter(|k| self.root[*k] == group);
        self.given.moves(own.map(|k| self.items[k]))
    }

    /// The parts of a group that are shells, and how a note names them.
    pub fn who(&self, project: &Project, group: usize) -> (Vec<PartId>, String) {
        let parts: Vec<PartId> = (0..self.shells)
            .filter(|k| self.root[*k] == group)
            .filter_map(|k| match self.items[k] {
                StudyItem::Part(p) => Some(p),
                StudyItem::Frame(_) => None,
            })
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
}

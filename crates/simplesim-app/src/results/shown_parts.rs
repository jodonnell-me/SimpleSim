//! Results of a study with several parts (0.9.4): hidden parts are not drawn, the exploded
//! view moves the results with their parts, and "Show results for" limits the plot, the
//! colour scale and the highest and lowest values to one part. For the screen only: the
//! results themselves are not changed.

use std::collections::BTreeSet;
use std::ops::Range;
use std::sync::Arc;

use glam::Vec3;
use simplesim_core::PartId;
use simplesim_core::run::FeMesh;

use super::Plot;
use super::plots::{FOS_CAP, PlotData, QUALITY_CAP};
use crate::view3d::assembly::explode_offsets;
use crate::view3d::{PartsView, ResultsView};

/// What is asked to be seen.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Choice {
    /// "Show results for": one part, or all.
    pub only: Option<PartId>,
    /// Parts hidden by the user.
    pub hidden: BTreeSet<PartId>,
    /// The exploded view slider.
    pub explode: f32,
}

impl Choice {
    /// The choice for `mesh`. A part that is not in it is forgotten.
    pub fn new(mesh: &FeMesh, only: Option<PartId>, view: &PartsView) -> Self {
        if mesh.parts.len() < 2 {
            return Self::default();
        }
        Self {
            only: only.filter(|id| mesh.parts.iter().any(|p| p.keys.part == *id)),
            hidden: view.hidden.clone(),
            explode: view.explode,
        }
    }

    fn draws(&self, part: PartId) -> bool {
        match self.only {
            Some(only) => only == part,
            None => !self.hidden.contains(&part),
        }
    }
}

/// Where the parts are drawn.
#[derive(Debug, Clone, Default)]
pub struct Placing {
    parts: Vec<(Range<usize>, bool, [f64; 3])>,
}

impl Placing {
    /// The placing of `choice` on `mesh`.
    pub fn new(mesh: &FeMesh, choice: &Choice) -> Self {
        if mesh.parts.len() < 2 {
            return Self::default();
        }
        let boxes: Vec<(Vec3, Vec3)> = (mesh.parts.iter())
            .map(|p| {
                let nodes = mesh.nodes.get(p.nodes.clone()).unwrap_or(&[]);
                let (lo, hi) = simplesim_core::run::bounds_of(nodes).unwrap_or_default();
                let v = |p: [f64; 3]| Vec3::new(p[0] as f32, p[1] as f32, p[2] as f32);
                (v(lo), v(hi))
            })
            .collect();
        let offsets = explode_offsets(&boxes, choice.explode);
        let parts = (mesh.parts.iter().zip(offsets))
            .map(|(p, o)| {
                let offset = [o.x, o.y, o.z].map(f64::from);
                (p.nodes.clone(), choice.draws(p.keys.part), offset)
            })
            .collect();
        Self { parts }
    }

    fn of(&self, node: usize) -> Option<&(Range<usize>, bool, [f64; 3])> {
        self.parts.iter().find(|p| p.0.contains(&node))
    }

    /// Whether the node's part is drawn.
    pub fn draws(&self, node: usize) -> bool {
        self.of(node).is_none_or(|p| p.1)
    }

    /// How far the node is drawn from its place (mm).
    pub fn offset(&self, node: usize) -> [f64; 3] {
        self.of(node).map_or([0.0; 3], |p| p.2)
    }

    /// The view with the parts moved and the hidden ones taken out. Node numbers do not
    /// change.
    pub fn arrange(&self, mut view: ResultsView) -> ResultsView {
        let changed = self.parts.iter().any(|p| !p.1 || p.2 != [0.0; 3]);
        if !changed {
            return view;
        }
        let mut mesh = (*view.mesh).clone();
        for (i, node) in mesh.nodes.iter_mut().enumerate() {
            let offset = self.offset(i);
            for k in 0..3 {
                node[k] += offset[k];
            }
        }
        let keep: Vec<bool> = (mesh.tets.iter()).map(|t| self.draws(t[0])).collect();
        let pick = |i: usize| keep.get(i).copied().unwrap_or(false);
        let mut i = 0;
        mesh.tets.retain(|_| (pick(i), i += 1).0);
        let mut i = 0;
        mesh.mid.retain(|_| (pick(i), i += 1).0);
        if let Some(values) = &mut view.element_values {
            let mut i = 0;
            values.retain(|_| (pick(i), i += 1).0);
        }
        for tris in mesh.face_tris.values_mut() {
            tris.retain(|t| self.draws(t[0]));
        }
        for lines in mesh.edge_lines.values_mut() {
            lines.retain(|l| self.draws(l[0]));
        }
        // The element ranges of the parts no longer hold in this drawing.
        mesh.parts.clear();
        mesh.matched.clear();
        view.mesh = Arc::new(mesh);
        view
    }
}

/// The plot's data limited to the chosen part: other parts have no value, and the range and
/// the highest and lowest values are those of the part. All parts: unchanged.
pub fn limit(mesh: &FeMesh, choice: &Choice, plot: Plot, mut data: PlotData) -> PlotData {
    let Some(part) = (choice.only).and_then(|id| mesh.parts.iter().find(|p| p.keys.part == id))
    else {
        return data;
    };
    for (i, v) in data.values.iter_mut().enumerate() {
        if !part.nodes.contains(&i) {
            *v = f64::NAN;
        }
    }
    // A plot per element takes its ends from the part's elements.
    let ends = |values: &mut dyn Iterator<Item = f64>| {
        let finite = values.filter(|v| v.is_finite());
        let (lo, hi) = finite.fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), v| {
            (lo.min(v), hi.max(v))
        });
        if lo <= hi { (lo, hi) } else { (0.0, 0.0) }
    };
    let (min, max) = match &data.element_values {
        Some(e) => ends(&mut e.get(part.elements.clone()).unwrap_or(&[]).iter().copied()),
        None => ends(&mut data.values.iter().copied()),
    };
    (data.min, data.max) = (min, max);
    data.range = match plot {
        Plot::FactorOfSafety => [0.0, FOS_CAP],
        Plot::MeshQuality => [1.0, max.clamp(2.0, QUALITY_CAP)],
        Plot::ErrorEstimate => [0.0, max],
        _ => [min, max],
    };
    data
}

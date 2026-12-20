//! How the Results tab lists the plots: four fixed plots at the top, then folding groups
//! (Stress, Displacement, Strain). Also the order of the plot cycle.

use simplesim_core::Dimension;

use super::plots::Plot;
use super::strain;
use crate::settings::UiMode;

/// The four plots that are always listed first, in both modes, ticked at first. Von Mises
/// is locked on. This is also the start of the plot cycle.
pub const TOP_FOUR: [Plot; 4] = [
    Plot::VonMises,
    Plot::Displacement,
    Plot::FactorOfSafety,
    Plot::MeshQuality,
];

/// Plots listed on their own under the top four, in Advanced mode only (not in a folding
/// group): the error estimate and the component in a coordinate system.
pub const EXTRA: [Plot; 2] = [Plot::ErrorEstimate, Plot::Component];

/// A folding group of plots under the top four.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlotGroup {
    /// Principal stresses, Tresca and the stress components (also hoop, radial, axial, u, v).
    Stress,
    /// Displacement in X, Y and Z.
    Displacement,
    /// Every strain plot.
    Strain,
}

impl PlotGroup {
    /// All groups, in the order the tab draws them.
    pub const ALL: [PlotGroup; 3] = [
        PlotGroup::Stress,
        PlotGroup::Displacement,
        PlotGroup::Strain,
    ];

    /// The heading of the group.
    pub fn title(self) -> &'static str {
        match self {
            PlotGroup::Stress => "Stress",
            PlotGroup::Displacement => "Displacement",
            PlotGroup::Strain => "Strain plots (no unit)",
        }
    }

    /// Stress and Strain are Advanced mode only; Displacement shows in both.
    pub fn shown_in(self, mode: UiMode) -> bool {
        mode == UiMode::Advanced || self == PlotGroup::Displacement
    }

    /// The plots of the group that fit this kind of study (2D-only plots sit in the group
    /// they belong to). Empty if none fit.
    pub fn plots(self, dimension: Dimension) -> Vec<Plot> {
        Plot::ALL
            .into_iter()
            .filter(|p| {
                !TOP_FOUR.contains(p)
                    && !EXTRA.contains(p)
                    && p.applies_to(dimension)
                    && group_of(*p) == self
            })
            .collect()
    }
}

/// The group a plot belongs to, for plots that are not in the top four.
fn group_of(plot: Plot) -> PlotGroup {
    if strain::is_strain(plot) {
        PlotGroup::Strain
    } else if matches!(
        plot,
        Plot::DisplacementX | Plot::DisplacementY | Plot::DisplacementZ
    ) {
        PlotGroup::Displacement
    } else {
        PlotGroup::Stress
    }
}

/// The order of the plot cycle: the top four first, then every other plot in [`Plot::ALL`]
/// order.
pub fn cycle_order() -> Vec<Plot> {
    TOP_FOUR
        .into_iter()
        .chain(Plot::ALL.into_iter().filter(|p| !TOP_FOUR.contains(p)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL_DIMENSIONS: [Dimension; 4] = [
        Dimension::Solid3d,
        Dimension::PlaneStress { thickness: 1.0 },
        Dimension::PlaneStrain,
        Dimension::Axisymmetric,
    ];

    #[test]
    fn the_cycle_starts_with_the_top_four_and_holds_every_plot_once() {
        let order = cycle_order();
        assert_eq!(order[..4], TOP_FOUR);
        assert_eq!(order.len(), Plot::ALL.len());
        for p in Plot::ALL {
            assert_eq!(order.iter().filter(|q| **q == p).count(), 1, "{p:?}");
        }
    }

    #[test]
    fn every_plot_is_in_the_top_four_or_exactly_one_group_that_fits_the_study() {
        for dimension in ALL_DIMENSIONS {
            for p in Plot::ALL.into_iter().filter(|p| p.applies_to(dimension)) {
                let n = PlotGroup::ALL
                    .iter()
                    .filter(|g| g.plots(dimension).contains(&p))
                    .count();
                assert_eq!(
                    n,
                    usize::from(!TOP_FOUR.contains(&p) && !EXTRA.contains(&p)),
                    "{p:?} {dimension:?}"
                );
            }
        }
    }

    #[test]
    fn group_members() {
        let solid = Dimension::Solid3d;
        assert_eq!(
            PlotGroup::Displacement.plots(solid),
            vec![
                Plot::DisplacementX,
                Plot::DisplacementY,
                Plot::DisplacementZ
            ]
        );
        let stress = PlotGroup::Stress.plots(solid);
        for p in [
            Plot::PrincipalP1,
            Plot::PrincipalP2,
            Plot::PrincipalP3,
            Plot::Tresca,
            Plot::StressX,
            Plot::StressZX,
        ] {
            assert!(stress.contains(&p), "{p:?}");
        }
        assert!(!stress.contains(&Plot::HoopStress));
        // 2D-only plots go to the group they fit.
        assert!(
            PlotGroup::Stress
                .plots(Dimension::Axisymmetric)
                .contains(&Plot::HoopStress)
        );
        assert!(
            PlotGroup::Stress
                .plots(Dimension::PlaneStrain)
                .contains(&Plot::StressU)
        );
        assert!(
            PlotGroup::Strain
                .plots(Dimension::PlaneStrain)
                .contains(&Plot::StrainU)
        );
        assert!(
            PlotGroup::Displacement
                .plots(Dimension::Axisymmetric)
                .is_empty()
        );
    }

    #[test]
    fn simple_mode_shows_only_the_displacement_group() {
        assert!(PlotGroup::Displacement.shown_in(UiMode::Simple));
        assert!(!PlotGroup::Stress.shown_in(UiMode::Simple));
        assert!(!PlotGroup::Strain.shown_in(UiMode::Simple));
        for g in PlotGroup::ALL {
            assert!(g.shown_in(UiMode::Advanced));
        }
    }
}

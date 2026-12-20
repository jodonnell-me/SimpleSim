//! Settings of the PDF report stored in the project (file format 7): the title page
//! texts, the notes and the plots to include. The company logo is an app setting, not
//! stored here (it is the same for every project). The report itself is written by the
//! app and the command line (issue #307).

use crate::ids::CsId;
use serde::{Deserialize, Serialize};

/// What a result component plot shows: the displacement or the stress.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ComponentQuantity {
    /// Displacement (mm).
    Displacement,
    /// Stress (MPa).
    Stress,
}

/// A component of a displacement or stress, along the axes of a coordinate system (the
/// global axes or a local one), or in cylindrical form about its Z axis (see
/// [`crate::coords`] for the directions).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Component {
    /// Along X.
    X,
    /// Along Y.
    Y,
    /// Along Z.
    Z,
    /// Shear in the XY plane (stress only).
    Xy,
    /// Shear in the YZ plane (stress only).
    Yz,
    /// Shear in the ZX plane (stress only).
    Zx,
    /// Radial: away from the Z axis.
    Radial,
    /// Hoop: round the Z axis.
    Hoop,
    /// Axial: along the Z axis.
    Axial,
}

impl Component {
    /// True for the shear components, which only a stress has.
    pub fn is_shear(self) -> bool {
        matches!(self, Self::Xy | Self::Yz | Self::Zx)
    }

    /// Plain-English name, e.g. "radial".
    pub fn label(self) -> &'static str {
        match self {
            Self::X => "X",
            Self::Y => "Y",
            Self::Z => "Z",
            Self::Xy => "XY shear",
            Self::Yz => "YZ shear",
            Self::Zx => "ZX shear",
            Self::Radial => "radial",
            Self::Hoop => "hoop",
            Self::Axial => "axial",
        }
    }
}

/// One component of a result in a coordinate system. `system: None` means the global
/// axes (cylindrical components then turn about global Z through the origin).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResultComponent {
    /// Displacement or stress.
    pub quantity: ComponentQuantity,
    /// Which component.
    pub component: Component,
    /// The coordinate system; `None` = global.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub system: Option<CsId>,
}

impl ResultComponent {
    /// Why this component cannot be shown, or `None` when it can (a displacement has no
    /// shear component).
    pub fn problem(&self) -> Option<&'static str> {
        (self.quantity == ComponentQuantity::Displacement && self.component.is_shear())
            .then_some("a displacement has no shear component")
    }
}

/// A results plot to put in the report.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ReportPlot {
    /// Von Mises stress.
    VonMises,
    /// Displacement (size).
    Displacement,
    /// Factor of safety.
    FactorOfSafety,
    /// Tresca stress.
    Tresca,
    /// First principal stress P1.
    Principal1,
    /// Second principal stress P2.
    Principal2,
    /// Third principal stress P3.
    Principal3,
    /// Equivalent strain.
    EquivalentStrain,
    /// Error estimate (%), issue #302.
    ErrorEstimate,
    /// A displacement or stress component in a coordinate system.
    Component {
        /// Which component.
        component: ResultComponent,
    },
}

impl ReportPlot {
    /// The coordinate system the plot uses, if it names one.
    pub fn system(&self) -> Option<CsId> {
        match self {
            Self::Component { component } => component.system,
            _ => None,
        }
    }
}

/// The report's texts and plots, saved with the project.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReportSettings {
    /// Report title (title page).
    #[serde(default)]
    pub title: String,
    /// Author (title page).
    #[serde(default)]
    pub author: String,
    /// Company (title page).
    #[serde(default)]
    pub company: String,
    /// Notes the user types, printed in their own section.
    #[serde(default)]
    pub notes: String,
    /// The plots to include, each drawn from the current camera view.
    #[serde(default = "default_plots")]
    pub plots: Vec<ReportPlot>,
}

fn default_plots() -> Vec<ReportPlot> {
    vec![
        ReportPlot::VonMises,
        ReportPlot::Displacement,
        ReportPlot::FactorOfSafety,
    ]
}

impl Default for ReportSettings {
    /// Empty texts; von Mises, displacement and factor of safety ticked.
    fn default() -> Self {
        Self {
            title: String::new(),
            author: String::new(),
            company: String::new(),
            notes: String::new(),
            plots: default_plots(),
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn default_plots_and_old_json() {
        let d = ReportSettings::default();
        assert_eq!(d.plots.len(), 3);
        // A missing plots list means the defaults.
        let r: ReportSettings = serde_json::from_str(r#"{"title": "T"}"#).unwrap();
        assert_eq!(r.title, "T");
        assert_eq!(r.plots, d.plots);
        let c = ReportPlot::Component {
            component: ResultComponent {
                quantity: ComponentQuantity::Stress,
                component: Component::Hoop,
                system: Some(CsId(4)),
            },
        };
        let json = serde_json::to_string(&c).unwrap();
        assert_eq!(
            json,
            r#"{"type":"component","component":{"quantity":"stress","component":"hoop","system":4}}"#
        );
        assert_eq!(serde_json::from_str::<ReportPlot>(&json).unwrap(), c);
        assert_eq!(c.system(), Some(CsId(4)));
        let bad = ResultComponent {
            quantity: ComponentQuantity::Displacement,
            component: Component::Xy,
            system: None,
        };
        assert!(bad.problem().is_some());
    }
}

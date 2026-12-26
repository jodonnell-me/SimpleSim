//! "Components in a coordinate system" (docs/UI.md 0.9.2, part 3): a displacement or stress
//! along one axis of a coordinate system, or in cylindrical form (radial, hoop, axial) about
//! its Z axis, shown with the ordinary plot machinery as the plot [`Plot::Component`].
//!
//! The numbers come from [`simplesim_core::result_components::component_in`]; nothing here
//! changes a result. The choice (which quantity, which component, which system) is a view
//! setting for this session and is kept in the [`ResultsPanel`](super::ResultsPanel); the
//! frame of the system is looked up again every frame, so changing the system updates the
//! plot after a re-run.

use simplesim_core::coords::{self, Frame};
use simplesim_core::report::{Component, ComponentQuantity, ResultComponent};
use simplesim_core::result_components::{component_in, component_label, component_quantity};
use simplesim_core::run::RunResults;
use simplesim_core::{CsId, Dimension, Project, Quantity};

use super::plots::PlotData;

/// The components the Results tab offers, in the order it lists them.
pub const COMPONENTS: [Component; 9] = [
    Component::X,
    Component::Y,
    Component::Z,
    Component::Xy,
    Component::Yz,
    Component::Zx,
    Component::Radial,
    Component::Hoop,
    Component::Axial,
];

/// Why the component plot is off for axisymmetric results.
pub const NOT_AXISYMMETRIC: &str =
    "Not for axisymmetric 2D studies (they have radial, hoop and axial plots).";

/// What the Results tab has chosen for the plot [`Plot::Component`]: the component and the
/// frame of its system as of the last frame.
#[derive(Debug, Clone, PartialEq)]
pub struct ComponentPlot {
    /// Which component of which quantity in which system.
    pub rc: ResultComponent,
    /// The frame of `rc.system` (the global axes for `None`).
    pub frame: Frame,
    /// The system's name, for the labels.
    pub system_name: Option<String>,
}

impl ComponentPlot {
    /// The plot for `rc`, looking up its system in `project`. Refused in plain English when
    /// the combination cannot be shown (a displacement has no shear component) or the
    /// system does not exist.
    pub fn new(project: &Project, rc: ResultComponent) -> Result<Self, String> {
        if let Some(why) = rc.problem() {
            return Err(format!("This component cannot be shown: {why}."));
        }
        let frame = coords::frame_of(project, rc.system).ok_or_else(|| {
            "The coordinate system of this component no longer exists. Pick another one.".to_owned()
        })?;
        let system_name = rc
            .system
            .and_then(|id| project.coordinate_system(id))
            .map(|c| c.name.clone());
        Ok(Self {
            rc,
            frame,
            system_name,
        })
    }

    /// The plain-English name, for example "Hoop stress (in 'Bore')".
    pub fn label(&self) -> String {
        component_label(&self.rc, self.system_name.as_deref())
    }

    /// The unit of the values: mm for a displacement, MPa for a stress.
    pub fn unit(&self) -> &'static str {
        match component_quantity(&self.rc) {
            Quantity::Length => "mm",
            _ => "MPa",
        }
    }

    /// The colour bar's title: the label and the unit.
    pub fn legend_title(&self) -> String {
        format!("{} ({})", self.label(), self.unit())
    }

    /// The same component in another system (or the global axes), looked up in `project`.
    pub fn with_system(&self, project: &Project, system: Option<CsId>) -> Result<Self, String> {
        Self::new(project, ResultComponent { system, ..self.rc })
    }
}

/// True when the component plot can be shown for results of this kind of study: not for
/// axisymmetric results, which have their own radial, hoop and axial plots.
pub fn applies_to(dimension: Dimension) -> bool {
    !matches!(dimension, Dimension::Axisymmetric)
}

/// The values of the plot per node, with the colour range and the smallest and largest
/// value, or the plain reason there are none.
pub fn plot_data(results: &RunResults, plot: &ComponentPlot) -> Result<PlotData, String> {
    let values = component_in(results, &plot.rc, &plot.frame)?;
    let finite = values.iter().copied().filter(|v| v.is_finite());
    let min = finite.clone().fold(f64::INFINITY, f64::min);
    let max = finite.fold(f64::NEG_INFINITY, f64::max);
    let (min, max) = if min.is_finite() && max.is_finite() {
        (min, max)
    } else {
        (0.0, 0.0)
    };
    Ok(PlotData {
        values,
        range: [min, max],
        min,
        max,
        element_values: None,
    })
}

/// A value with its unit, for the probe and the Results tab: "-12.4 MPa".
pub fn value_text(plot: &ComponentPlot, value: f64) -> String {
    format!("{} {}", super::plots::format_value(value), plot.unit())
}

/// "Max 250 MPa · Min -12 MPa", like the other plots.
pub fn summary(plot: &ComponentPlot, data: &PlotData) -> String {
    format!(
        "Max {} · Min {}",
        value_text(plot, data.max),
        value_text(plot, data.min)
    )
}

/// The component a screenshot hook names: `stress:hoop`, `displacement:radial` or
/// `stress:xy:global` (the coordinate system is the project's first one, unless the text ends
/// with `:global`). Case is ignored.
pub fn from_text(project: &Project, text: &str) -> Result<ComponentPlot, String> {
    let lower = text.trim().to_ascii_lowercase();
    let mut parts = lower.split(':');
    let quantity = match parts.next() {
        Some("stress") => ComponentQuantity::Stress,
        Some("displacement") => ComponentQuantity::Displacement,
        _ => {
            return Err(format!(
                "'{text}' is not understood. Use stress or displacement first."
            ));
        }
    };
    let component = match parts.next() {
        Some("x") => Component::X,
        Some("y") => Component::Y,
        Some("z") => Component::Z,
        Some("xy") => Component::Xy,
        Some("yz") => Component::Yz,
        Some("zx") => Component::Zx,
        Some("radial") => Component::Radial,
        Some("hoop") => Component::Hoop,
        Some("axial") => Component::Axial,
        _ => {
            return Err(format!(
                "'{text}' is not understood. Name x, y, z, xy, yz, zx, radial, hoop or axial."
            ));
        }
    };
    let system = match parts.next() {
        Some("global") => None,
        _ => project.coordinate_systems.first().map(|c| c.id),
    };
    ComponentPlot::new(
        project,
        ResultComponent {
            quantity,
            component,
            system,
        },
    )
}

/// The component the Results tab starts from: hoop stress about the Z axis of the first
/// coordinate system, or stress in X of the global axes when there is none.
pub fn default_choice(project: &Project) -> ResultComponent {
    match project.coordinate_systems.first() {
        Some(system) => ResultComponent {
            quantity: ComponentQuantity::Stress,
            component: Component::Hoop,
            system: Some(system.id),
        },
        None => ResultComponent {
            quantity: ComponentQuantity::Stress,
            component: Component::X,
            system: None,
        },
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use simplesim_core::StudyId;
    use simplesim_core::coords::CsDefinition;
    use simplesim_core::run::FeMesh;
    use simplesim_core::{Command, Vec3};
    use std::sync::Arc;

    use crate::document::Document;

    /// Results of three nodes with a displacement and a stress state that make the
    /// expected components easy to say.
    fn results() -> RunResults {
        RunResults {
            error_estimate: None,
            adaptive: None,
            assembly: None,
            thin: None,
            strain: Vec::new(),
            reactions: Vec::new(),
            dimension: Dimension::Solid3d,
            study: StudyId(1),
            inputs_hash: "h".into(),
            mesh: Arc::new(FeMesh {
                nodes: vec![[2.0, 0.0, 0.0], [0.0, 3.0, 0.0], [0.0, 0.0, 4.0]],
                ..FeMesh::default()
            }),
            // u = (1, 2, 3) at every node.
            displacement: vec![[1.0, 2.0, 3.0]; 3],
            // sigma_xx = 10, sigma_yy = 20, sigma_zz = 30, tau_xy = 5, others 0.
            stress: vec![[10.0, 20.0, 30.0, 5.0, 0.0, 0.0]; 3],
            von_mises: vec![1.0; 3],
            yield_strength: Some(250.0),
            ultimate_strength: None,
            compressive_strength: None,
            reaction_total: [0.0; 3],
            applied_total: [0.0; 3],
            checks: Default::default(),
            mesh_seconds: 0.0,
            solve_seconds: 0.0,
        }
    }

    fn doc_with_system(angles: [f64; 3]) -> (Document, CsId) {
        let mut d = Document::new();
        d.apply(Command::AddCoordinateSystem {
            name: "Bore".into(),
            definition: CsDefinition::Typed {
                origin: Vec3::new(0.0, 0.0, 0.0),
                angles_deg: angles,
            },
        })
        .unwrap();
        let id = d.project().coordinate_systems[0].id;
        (d, id)
    }

    fn choice(
        quantity: ComponentQuantity,
        component: Component,
        system: Option<CsId>,
    ) -> ResultComponent {
        ResultComponent {
            quantity,
            component,
            system,
        }
    }

    #[test]
    fn global_components_are_the_stored_numbers() {
        let d = Document::new();
        let sx = ComponentPlot::new(
            d.project(),
            choice(ComponentQuantity::Stress, Component::X, None),
        )
        .unwrap();
        let data = plot_data(&results(), &sx).unwrap();
        assert_eq!(data.values, vec![10.0; 3]);
        assert_eq!((data.min, data.max), (10.0, 10.0));
        let uz = ComponentPlot::new(
            d.project(),
            choice(ComponentQuantity::Displacement, Component::Z, None),
        )
        .unwrap();
        assert_eq!(plot_data(&results(), &uz).unwrap().values, vec![3.0; 3]);
        assert_eq!(uz.unit(), "mm");
        assert_eq!(sx.unit(), "MPa");
    }

    #[test]
    fn a_system_turned_90_degrees_about_z_swaps_x_and_y() {
        let (d, id) = doc_with_system([0.0, 0.0, 90.0]);
        let sx = ComponentPlot::new(
            d.project(),
            choice(ComponentQuantity::Stress, Component::X, Some(id)),
        )
        .unwrap();
        // Local X is global Y, so the local normal stress in X is sigma_yy = 20.
        let v = plot_data(&results(), &sx).unwrap().values;
        assert!(v.iter().all(|x| (x - 20.0).abs() < 1e-9), "{v:?}");
        // Local XY shear: x' = +Y, y' = -X, so tau = -tau_xy.
        let sxy = sx.with_system(d.project(), Some(id)).unwrap();
        let sxy = ComponentPlot::new(
            d.project(),
            ResultComponent {
                component: Component::Xy,
                ..sxy.rc
            },
        )
        .unwrap();
        let v = plot_data(&results(), &sxy).unwrap().values;
        assert!(v.iter().all(|x| (x + 5.0).abs() < 1e-9), "{v:?}");
    }

    #[test]
    fn radial_and_hoop_follow_the_node_position() {
        let d = Document::new();
        let u_r = ComponentPlot::new(
            d.project(),
            choice(ComponentQuantity::Displacement, Component::Radial, None),
        )
        .unwrap();
        let v = plot_data(&results(), &u_r).unwrap().values;
        // Node on the global X axis: radial is X (u = 1). On the Y axis: radial is Y
        // (u = 2). On the Z axis itself X stands in (u = 1).
        assert!(
            (v[0] - 1.0).abs() < 1e-9 && (v[1] - 2.0).abs() < 1e-9,
            "{v:?}"
        );
        assert!((v[2] - 1.0).abs() < 1e-9, "{v:?}");
        let hoop = ComponentPlot::new(
            d.project(),
            choice(ComponentQuantity::Stress, Component::Hoop, None),
        )
        .unwrap();
        let v = plot_data(&results(), &hoop).unwrap().values;
        // Hoop at the node on X is Y: sigma_yy = 20; on Y it is -X: sigma_xx = 10.
        assert!(
            (v[0] - 20.0).abs() < 1e-9 && (v[1] - 10.0).abs() < 1e-9,
            "{v:?}"
        );
    }

    #[test]
    fn a_displacement_has_no_shear_and_a_missing_system_is_refused() {
        let d = Document::new();
        let bad = ComponentPlot::new(
            d.project(),
            choice(ComponentQuantity::Displacement, Component::Xy, None),
        );
        assert_eq!(
            bad.unwrap_err(),
            "This component cannot be shown: a displacement has no shear component."
        );
        let gone = ComponentPlot::new(
            d.project(),
            choice(ComponentQuantity::Stress, Component::Hoop, Some(CsId(77))),
        );
        assert!(gone.unwrap_err().contains("no longer exists"));
    }

    #[test]
    fn labels_come_from_the_core_and_name_the_system() {
        let (d, id) = doc_with_system([0.0; 3]);
        let hoop = ComponentPlot::new(
            d.project(),
            choice(ComponentQuantity::Stress, Component::Hoop, Some(id)),
        )
        .unwrap();
        assert_eq!(hoop.label(), "Hoop stress (in 'Bore')");
        assert_eq!(hoop.legend_title(), "Hoop stress (in 'Bore') (MPa)");
        assert_eq!(value_text(&hoop, 12.5), "12.5 MPa");
        let data = plot_data(&results(), &hoop).unwrap();
        assert!(summary(&hoop, &data).starts_with("Max "));
    }

    #[test]
    fn the_hook_text_names_a_component_and_the_first_system() {
        let (d, id) = doc_with_system([0.0; 3]);
        let hoop = from_text(d.project(), "Stress:Hoop").unwrap();
        assert_eq!(
            (hoop.rc.component, hoop.rc.system),
            (Component::Hoop, Some(id))
        );
        let global = from_text(d.project(), "displacement:x:global").unwrap();
        assert_eq!(global.rc.system, None);
        assert!(from_text(d.project(), "strain:x").is_err());
        assert!(from_text(d.project(), "stress:w").is_err());
        assert!(from_text(d.project(), "displacement:xy").is_err());
    }

    #[test]
    fn the_default_choice_is_hoop_stress_in_the_first_system() {
        let (d, id) = doc_with_system([0.0; 3]);
        let rc = default_choice(d.project());
        assert_eq!(
            (rc.quantity, rc.component, rc.system),
            (ComponentQuantity::Stress, Component::Hoop, Some(id))
        );
        assert_eq!(default_choice(Document::new().project()).system, None);
        assert!(applies_to(Dimension::Solid3d));
        assert!(applies_to(Dimension::PlaneStrain));
        assert!(!applies_to(Dimension::Axisymmetric));
    }
}

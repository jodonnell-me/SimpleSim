//! "Components in a coordinate system" in the Results tab (Advanced mode only): pick a
//! displacement or a stress, the component (X, Y, Z, the three shears, or radial, hoop and
//! axial about the system's Z axis) and the coordinate system, then show it as a plot.
//! The numbers and labels come from [`crate::results::component`]; this module only lays
//! the choice out and keeps it consistent (a displacement has no shear component).

use egui::{RichText, Ui};
use simplesim_core::report::{Component, ComponentQuantity, ResultComponent};
use simplesim_core::{CsId, Project};

use crate::app::SimpleSimApp;
use crate::results::component::COMPONENTS;
use crate::results::plots::Plot;
use crate::settings::UiMode;

/// The components that fit `quantity`: a displacement has no shear component.
pub fn components_for(quantity: ComponentQuantity) -> Vec<Component> {
    COMPONENTS
        .into_iter()
        .filter(|c| quantity == ComponentQuantity::Stress || !c.is_shear())
        .collect()
}

/// `rc` with the quantity changed, and the component changed to X when the new quantity
/// has no such component.
pub fn with_quantity(rc: ResultComponent, quantity: ComponentQuantity) -> ResultComponent {
    let component = if quantity == ComponentQuantity::Displacement && rc.component.is_shear() {
        Component::X
    } else {
        rc.component
    };
    ResultComponent {
        quantity,
        component,
        system: rc.system,
    }
}

/// The name of a system in a drop-down, or "Global axes".
fn system_name(project: &Project, system: Option<CsId>) -> String {
    crate::editors::coord_system::choice_name(project, system)
}

/// Draws the section. Nothing in Simple mode, without results, or for axisymmetric
/// results (which have their own radial, hoop and axial plots).
pub fn show(app: &mut SimpleSimApp, ui: &mut Ui) {
    if app.settings.mode != UiMode::Advanced {
        return;
    }
    if !app
        .results
        .dimension()
        .is_some_and(crate::results::component::applies_to)
    {
        return;
    }
    let mut rc = app.results.component_draft(app.doc.project());
    let before = rc;
    let mut show_now = false;
    super::results_extra::folded(
        ui,
        "Components in a coordinate system",
        "results_components",
    )
    .show(ui, |ui| {
        ui.label(
            RichText::new(
                "Show a displacement or stress along the axes of a coordinate system. Radial, \
                 hoop and axial are about the Z axis of the system.",
            )
            .weak(),
        );
        ui.horizontal(|ui| {
            for (quantity, label) in [
                (ComponentQuantity::Displacement, "Displacement"),
                (ComponentQuantity::Stress, "Stress"),
            ] {
                if ui
                    .selectable_label(rc.quantity == quantity, label)
                    .clicked()
                {
                    rc = with_quantity(rc, quantity);
                }
            }
        });
        ui.horizontal_wrapped(|ui| {
            for component in components_for(rc.quantity) {
                let name = component_button(component);
                if ui
                    .selectable_label(rc.component == component, name)
                    .clicked()
                {
                    rc.component = component;
                }
            }
        });
        egui::ComboBox::from_id_salt("results_component_system")
            .selected_text(system_name(app.doc.project(), rc.system))
            .show_ui(ui, |ui| {
                for (id, name) in crate::editors::coord_system::choices(app.doc.project()) {
                    ui.selectable_value(&mut rc.system, id, name);
                }
            });
        let shown = app.results.plots().current() == Plot::Component;
        if ui
            .button(if shown {
                "Update the plot"
            } else {
                "Show the plot"
            })
            .clicked()
        {
            show_now = true;
        }
    });
    if rc != before {
        app.results.set_component_draft(rc);
        // A plot that is on screen follows the choice at once.
        show_now |= app.results.plots().current() == Plot::Component;
    }
    if show_now {
        match app.results.show_component(app.doc.project(), rc) {
            Ok(()) => {}
            Err(message) => app.status_note = message,
        }
    }
}

/// The short name on a component button: "X", "XY", "radial".
fn component_button(component: Component) -> String {
    match component {
        Component::Xy => "XY".into(),
        Component::Yz => "YZ".into(),
        Component::Zx => "ZX".into(),
        other => other.label().to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rc(quantity: ComponentQuantity, component: Component) -> ResultComponent {
        ResultComponent {
            quantity,
            component,
            system: Some(CsId(3)),
        }
    }

    #[test]
    fn a_displacement_offers_no_shear_components() {
        let d = components_for(ComponentQuantity::Displacement);
        assert_eq!(d.len(), 6);
        assert!(d.iter().all(|c| !c.is_shear()));
        assert!(d.contains(&Component::Hoop) && d.contains(&Component::Radial));
        assert_eq!(components_for(ComponentQuantity::Stress).len(), 9);
    }

    #[test]
    fn switching_to_displacement_replaces_a_shear_and_keeps_the_system() {
        let swapped = with_quantity(
            rc(ComponentQuantity::Stress, Component::Xy),
            ComponentQuantity::Displacement,
        );
        assert_eq!(swapped.component, Component::X);
        assert_eq!(swapped.system, Some(CsId(3)));
        let kept = with_quantity(
            rc(ComponentQuantity::Stress, Component::Hoop),
            ComponentQuantity::Displacement,
        );
        assert_eq!(kept.component, Component::Hoop);
        // Back to stress: nothing changes.
        assert_eq!(
            with_quantity(kept, ComponentQuantity::Stress).component,
            Component::Hoop
        );
    }

    #[test]
    fn buttons_are_named_in_plain_letters() {
        assert_eq!(component_button(Component::Xy), "XY");
        assert_eq!(component_button(Component::X), "X");
        assert_eq!(component_button(Component::Hoop), "hoop");
    }
}

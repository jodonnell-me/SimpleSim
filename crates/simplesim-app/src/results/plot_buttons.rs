//! The ◀ ▶ buttons under the colour scale: they step the plot cycle, the same cycle as the
//! Results tab and the left and right arrow keys (one code path, [`step_plot`]). In Compare
//! there is one pair under the shared scale and it steps every pane together.

use egui::{Area, Button, Id, Order, Rect, Ui, pos2};
use egui_phosphor::regular as icons;

use super::legend;
use crate::app::SimpleSimApp;
use crate::keys::ActionId;

/// Size of one button (points).
const BUTTON: f32 = 22.0;

/// Steps the plot cycle: in Compare the plot every pane shows, otherwise the plot of the
/// single view. The arrow keys and the buttons both come here. Does nothing while no
/// results are shown.
pub fn step_plot(app: &mut SimpleSimApp, forward: bool) {
    if app.compare.is_on() {
        let all = app
            .compare
            .plots(app.doc.project(), &app.store, app.results.criterion());
        let available = crate::simple_mode::visible_plots(app.settings.mode, &all);
        app.compare.step_plot(forward, &available);
    } else if app.results.is_showing() {
        let available =
            crate::simple_mode::visible_plots(app.settings.mode, &app.results.available_plots());
        app.results.step(forward, &available);
    }
}

/// Where the button pair goes: right-aligned under the colour bar's panel in `area` (the
/// same area `results::draw_overlays` or Compare's strip gets).
pub fn rect(area: Rect) -> Rect {
    let bar = legend::bar_area(area);
    let right = area.right() - 12.0;
    let top = bar.bottom() - 12.0 + 4.0;
    Rect::from_min_max(
        pos2(right - 2.0 * BUTTON - 4.0, top),
        pos2(right, top + BUTTON),
    )
}

/// Hover text of a button, with the key the binding table has now.
fn hint(app: &SimpleSimApp, forward: bool) -> String {
    let (what, action) = if forward {
        ("Next plot", ActionId::NextPlot)
    } else {
        ("Previous plot", ActionId::PreviousPlot)
    };
    match app.settings.bindings.label_for(action) {
        Some(key) => format!("{what} ({key})"),
        None => what.to_owned(),
    }
}

/// Draws the button pair under the colour scale of `area`, and steps on a click.
pub fn show(app: &mut SimpleSimApp, ui: &mut Ui, area: Rect) {
    let at = rect(area);
    let mut step = None;
    Area::new(Id::unique("plot_step_buttons"))
        .pivot(egui::Align2::RIGHT_TOP)
        .fixed_pos(at.right_top())
        .order(Order::Middle)
        .show(ui.ctx(), |ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            ui.horizontal(|ui| {
                for (forward, icon) in [(false, icons::CARET_LEFT), (true, icons::CARET_RIGHT)] {
                    let r = ui
                        .add_sized(
                            egui::vec2(BUTTON, BUTTON),
                            Button::new(icon).corner_radius(0),
                        )
                        .on_hover_text(hint(app, forward));
                    if r.clicked() {
                        step = Some(forward);
                    }
                }
            });
        });
    if let Some(forward) = step {
        step_plot(app, forward);
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::layout::work_tree;
    use crate::settings::UiSettings;
    use crate::view3d::widget::triad_origin;

    #[test]
    fn the_buttons_sit_under_the_colour_bar_inside_the_area() {
        let area = Rect::from_min_max(pos2(0.0, 0.0), pos2(1000.0, 700.0));
        let r = rect(area);
        let panel = legend::panel_rect(legend::bar_area(area), 0.0, true);
        assert!(r.top() >= panel.bottom(), "under the panel");
        assert!(r.top() - panel.bottom() <= 8.0, "directly under it");
        assert!(area.contains_rect(r));
        assert_eq!(r.right(), panel.right());
    }

    #[test]
    fn the_hover_text_names_the_current_keys() {
        let mut app = SimpleSimApp::with_settings(UiSettings::default());
        assert_eq!(hint(&app, true), "Next plot (Right arrow)");
        assert_eq!(hint(&app, false), "Previous plot (Left arrow)");
        app.settings
            .bindings
            .clear(ActionId::NextPlot, crate::keys::Slot::Main);
        assert_eq!(hint(&app, true), "Next plot");
    }

    #[test]
    fn the_triad_is_right_of_the_overlay_unfolded_folded_and_with_an_editor() {
        let mut app = SimpleSimApp::with_settings(UiSettings::default());
        let rect = Rect::from_min_max(pos2(0.0, 0.0), pos2(1200.0, 800.0));
        // The triad's axes reach 38 points left of its origin (length and letter).
        let leftmost = |app: &SimpleSimApp| {
            triad_origin(rect, work_tree::right_inset(app)).x - 38.0 - work_tree::right_inset(app)
        };
        app.work_tree_folded = false;
        assert!(leftmost(&app) > 0.0, "unfolded");
        app.work_tree_folded = true;
        assert!(leftmost(&app) > 0.0, "folded to the strip");
        let folded = work_tree::right_inset(&app);
        app.work_tree_folded = false;
        assert!(
            work_tree::right_inset(&app) > folded,
            "the triad follows the width"
        );
        // The measure box replaces the tree and the strip opens up to full width.
        app.work_tree_folded = true;
        app.measure.open = true;
        assert!(work_tree::right_inset(&app) > folded, "box open");
        assert!(leftmost(&app) > 0.0);
    }
}

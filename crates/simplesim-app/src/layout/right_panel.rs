//! The right panel: tabs for Results, Agent, Properties and Materials. The Agent tab
//! is drawn by `agent_tab`.

use egui::{RichText, Ui};

use crate::app::{RightTab, SimpleSimApp};
use crate::layout::materials_tab;
use crate::layout::results_tab;

/// Draws the tab bar and the chosen tab.
pub fn show(app: &mut SimpleSimApp, ui: &mut Ui) {
    // The 2D shape panel takes the place of the tabs while it is open.
    if crate::editors::section::show(app, ui) {
        return;
    }
    ui.horizontal(|ui| {
        for tab in RightTab::ALL {
            let response = ui.selectable_value(&mut app.right_tab, tab, tab.label());
            if tab == RightTab::Agent {
                // New suggestions that nobody has looked at yet.
                crate::layout::agent_tab::paint_badge(
                    ui,
                    response.rect,
                    app.agent.assistant.unseen_count(),
                );
            }
        }
    });
    ui.separator();
    ui.add_space(6.0);
    if app.right_tab == RightTab::Results {
        // The tab now holds tables as well as the plot choice, so it scrolls.
        egui::ScrollArea::vertical()
            .id_salt("results_tab_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| results_tab::show(app, ui));
    } else if app.right_tab == RightTab::Agent {
        egui::ScrollArea::vertical()
            .id_salt("agent_tab_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| crate::layout::agent_tab::show(app, ui));
    } else if app.right_tab == RightTab::Materials {
        materials_tab::show(app, ui);
    } else {
        ui.label(RichText::new(placeholder(app.right_tab)).weak());
    }
}

/// What each tab says until it is built.
pub fn placeholder(tab: RightTab) -> &'static str {
    match tab {
        RightTab::Results => "Results and plots appear here after a run.",
        RightTab::Agent => "The AI assistant: suggestions, questions and the log.",
        RightTab::Properties => "Details of the selected item appear here.",
        RightTab::Materials => "The material library arrives in a later version.",
    }
}

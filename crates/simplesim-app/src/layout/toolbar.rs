//! The toolbar contents and its drawing. Commands are small icon-and-label buttons,
//! stacked two high, in groups separated by lines (`docs/UI.md`, "Top").

use egui::{Button, RichText, Ui};
use egui_phosphor::regular as icons;

use crate::actions::Action;
use crate::app::SimpleSimApp;
use crate::layout::COMING_LATER;
use crate::layout::kind_icons;
use crate::results::Plot;
use crate::ui_help::{self, ids};
use simplesim_core::Dimension;

/// One button. `action: None` means the button is greyed ("Coming in a later version").
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ToolButton {
    /// Plain-English label.
    pub label: &'static str,
    /// Phosphor icon.
    pub icon: &'static str,
    /// What the button starts, if it is active in this milestone.
    pub action: Option<Action>,
}

/// A button, or a drop-down menu ("▾") of buttons.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Entry {
    /// A single button.
    Button(ToolButton),
    /// A drop-down menu.
    Menu {
        /// Menu label.
        label: &'static str,
        /// Phosphor icon.
        icon: &'static str,
        /// Items of the menu.
        items: Vec<ToolButton>,
    },
}

/// A group of buttons: rows (top to bottom), each row a list of entries (left to right).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Group {
    /// The rows of the group.
    pub rows: Vec<Vec<Entry>>,
}

const fn button(label: &'static str, icon: &'static str, action: Option<Action>) -> ToolButton {
    ToolButton {
        label,
        icon,
        action,
    }
}

/// The toolbar, in workflow order. Active in M1: Import part, Material, Fixture ▾ (Fixed),
/// Load ▾ (Force, Pressure, Gravity), Mesh, Run, Stop, Plot ▾. Everything else is greyed.
pub fn groups() -> Vec<Group> {
    vec![
        Group {
            rows: vec![
                vec![Entry::Button(button(
                    "Import part",
                    icons::UPLOAD_SIMPLE,
                    Some(Action::ImportPart),
                ))],
                vec![Entry::Menu {
                    label: "New study",
                    icon: icons::PLUS_SQUARE,
                    items: vec![
                        button("Static (3D)", icons::CUBE, Some(Action::NewStudy3d)),
                        button(
                            "Static 2D — plane stress (thin plate)",
                            icons::SQUARE,
                            Some(Action::NewStudyPlaneStress),
                        ),
                        button(
                            "Static 2D — plane strain (long body)",
                            icons::RECTANGLE,
                            Some(Action::NewStudyPlaneStrain),
                        ),
                        button(
                            "Static 2D — axisymmetric (round body)",
                            icons::CYLINDER,
                            Some(Action::NewStudyAxisymmetric),
                        ),
                    ],
                }],
            ],
        },
        Group {
            rows: vec![
                vec![Entry::Button(button(
                    "Shell",
                    icons::STACK_SIMPLE,
                    Some(Action::Shell),
                ))],
                vec![Entry::Button(button(
                    "Beams",
                    icons::LINE_SEGMENTS,
                    Some(Action::Beams),
                ))],
            ],
        },
        Group {
            rows: vec![
                vec![
                    Entry::Button(button("Material", icons::DROP, Some(Action::Material))),
                    Entry::Button(button(
                        "Face group",
                        icons::SQUARES_FOUR,
                        Some(Action::FaceGroup),
                    )),
                ],
                vec![
                    Entry::Menu {
                        label: "Fixture",
                        icon: kind_icons::FIXED,
                        items: vec![
                            button("Fixed", kind_icons::FIXED, Some(Action::AddFixed)),
                            button("Roller", kind_icons::ROLLER, Some(Action::AddRoller)),
                            button("Hinge", kind_icons::HINGE, Some(Action::AddHinge)),
                            button(
                                "Prescribed displacement",
                                kind_icons::DISPLACEMENT,
                                Some(Action::AddDisplacement),
                            ),
                            button(
                                "Elastic support",
                                kind_icons::ELASTIC,
                                Some(Action::AddElastic),
                            ),
                            button(
                                "Cylindrical fixture",
                                kind_icons::CYLINDRICAL,
                                Some(Action::AddCylindrical),
                            ),
                        ],
                    },
                    Entry::Menu {
                        label: "Load",
                        icon: kind_icons::FORCE,
                        items: vec![
                            button("Force", kind_icons::FORCE, Some(Action::AddForce)),
                            button("Pressure", kind_icons::PRESSURE, Some(Action::AddPressure)),
                            button(
                                "Force per area",
                                kind_icons::FORCE_PER_AREA,
                                Some(Action::AddForcePerArea),
                            ),
                            button(
                                "Centrifugal load",
                                kind_icons::CENTRIFUGAL,
                                Some(Action::AddCentrifugal),
                            ),
                            button("Gravity", kind_icons::GRAVITY, Some(Action::AddGravity)),
                            button("Torque", kind_icons::TORQUE, Some(Action::AddTorque)),
                            button("Bearing", kind_icons::BEARING, Some(Action::AddBearing)),
                            button("Remote load", kind_icons::REMOTE, Some(Action::AddRemote)),
                        ],
                    },
                ],
            ],
        },
        Group {
            rows: vec![
                vec![Entry::Button(button(
                    "Mesh",
                    icons::GRID_FOUR,
                    Some(Action::Mesh),
                ))],
                vec![
                    Entry::Button(button("Run", icons::PLAY, Some(Action::Run))),
                    Entry::Button(button("Stop", icons::STOP, Some(Action::Stop))),
                ],
            ],
        },
        Group {
            rows: vec![
                vec![Entry::Menu {
                    label: "Plot",
                    icon: icons::CHART_LINE,
                    items: vec![
                        button(
                            "Von Mises stress",
                            icons::PALETTE,
                            Some(Action::PlotVonMises),
                        ),
                        button(
                            "Displacement",
                            icons::ARROWS_OUT_SIMPLE,
                            Some(Action::PlotDisplacement),
                        ),
                        button(
                            "Displacement in X (UX)",
                            icons::ARROW_RIGHT,
                            Some(Action::Plot2d(Plot::DisplacementX)),
                        ),
                        button(
                            "Displacement in Y (UY)",
                            icons::ARROW_UP_RIGHT,
                            Some(Action::Plot2d(Plot::DisplacementY)),
                        ),
                        button(
                            "Displacement in Z (UZ)",
                            icons::ARROW_UP,
                            Some(Action::Plot2d(Plot::DisplacementZ)),
                        ),
                        button(
                            "Principal stress P1",
                            icons::ARROW_UP,
                            Some(Action::PlotPrincipalP1),
                        ),
                        button(
                            "Principal stress P2",
                            icons::ARROWS_DOWN_UP,
                            Some(Action::PlotPrincipalP2),
                        ),
                        button(
                            "Principal stress P3",
                            icons::ARROW_DOWN,
                            Some(Action::PlotPrincipalP3),
                        ),
                        button(
                            "Tresca stress (max shear)",
                            icons::SCISSORS,
                            Some(Action::PlotTresca),
                        ),
                        button(
                            "Stress in X (σx)",
                            icons::ARROW_RIGHT,
                            Some(Action::Plot2d(Plot::StressX)),
                        ),
                        button(
                            "Stress in Y (σy)",
                            icons::ARROW_UP_RIGHT,
                            Some(Action::Plot2d(Plot::StressY)),
                        ),
                        button(
                            "Stress in Z (σz)",
                            icons::ARROW_UP,
                            Some(Action::Plot2d(Plot::StressZ)),
                        ),
                        button(
                            "Shear stress XY (τxy)",
                            icons::SCISSORS,
                            Some(Action::Plot2d(Plot::StressXY)),
                        ),
                        button(
                            "Shear stress YZ (τyz)",
                            icons::SCISSORS,
                            Some(Action::Plot2d(Plot::StressYZ)),
                        ),
                        button(
                            "Shear stress ZX (τzx)",
                            icons::SCISSORS,
                            Some(Action::Plot2d(Plot::StressZX)),
                        ),
                        button(
                            "Hoop stress (around the axis)",
                            icons::CIRCLE_DASHED,
                            Some(Action::Plot2d(Plot::HoopStress)),
                        ),
                        button(
                            "Radial stress",
                            icons::ARROWS_OUT_LINE_HORIZONTAL,
                            Some(Action::Plot2d(Plot::RadialStress)),
                        ),
                        button(
                            "Axial stress",
                            icons::ARROWS_OUT_LINE_VERTICAL,
                            Some(Action::Plot2d(Plot::AxialStress)),
                        ),
                        button(
                            "Stress in the u direction",
                            icons::ARROW_RIGHT,
                            Some(Action::Plot2d(Plot::StressU)),
                        ),
                        button(
                            "Stress in the v direction",
                            icons::ARROW_UP_RIGHT,
                            Some(Action::Plot2d(Plot::StressV)),
                        ),
                        button(
                            "Equivalent strain",
                            icons::WAVE_SINE,
                            Some(Action::Plot2d(Plot::EquivalentStrain)),
                        ),
                        button(
                            "Strain in X (εx)",
                            icons::ARROW_RIGHT,
                            Some(Action::Plot2d(Plot::StrainX)),
                        ),
                        button(
                            "Strain in Y (εy)",
                            icons::ARROW_UP_RIGHT,
                            Some(Action::Plot2d(Plot::StrainY)),
                        ),
                        button(
                            "Strain in Z (εz)",
                            icons::ARROW_UP,
                            Some(Action::Plot2d(Plot::StrainZ)),
                        ),
                        button(
                            "Shear strain XY (γxy)",
                            icons::SCISSORS,
                            Some(Action::Plot2d(Plot::ShearXY)),
                        ),
                        button(
                            "Shear strain YZ (γyz)",
                            icons::SCISSORS,
                            Some(Action::Plot2d(Plot::ShearYZ)),
                        ),
                        button(
                            "Shear strain ZX (γzx)",
                            icons::SCISSORS,
                            Some(Action::Plot2d(Plot::ShearZX)),
                        ),
                        button(
                            "Principal strain E1",
                            icons::ARROW_UP,
                            Some(Action::Plot2d(Plot::PrincipalE1)),
                        ),
                        button(
                            "Principal strain E2",
                            icons::ARROWS_DOWN_UP,
                            Some(Action::Plot2d(Plot::PrincipalE2)),
                        ),
                        button(
                            "Principal strain E3",
                            icons::ARROW_DOWN,
                            Some(Action::Plot2d(Plot::PrincipalE3)),
                        ),
                        button(
                            "Strain in the u direction",
                            icons::ARROW_RIGHT,
                            Some(Action::Plot2d(Plot::StrainU)),
                        ),
                        button(
                            "Strain in the v direction",
                            icons::ARROW_UP_RIGHT,
                            Some(Action::Plot2d(Plot::StrainV)),
                        ),
                        button(
                            "Radial strain",
                            icons::ARROWS_OUT_LINE_HORIZONTAL,
                            Some(Action::Plot2d(Plot::StrainRadial)),
                        ),
                        button(
                            "Axial strain",
                            icons::ARROWS_OUT_LINE_VERTICAL,
                            Some(Action::Plot2d(Plot::StrainAxial)),
                        ),
                        button(
                            "Hoop strain",
                            icons::CIRCLE_DASHED,
                            Some(Action::Plot2d(Plot::StrainHoop)),
                        ),
                        button(
                            "Factor of safety",
                            icons::SHIELD_CHECK,
                            Some(Action::PlotFactorOfSafety),
                        ),
                        button(
                            "Mesh quality",
                            icons::GRID_FOUR,
                            Some(Action::PlotMeshQuality),
                        ),
                        button(
                            "Error estimate",
                            icons::WARNING_CIRCLE,
                            Some(Action::Plot2d(Plot::ErrorEstimate)),
                        ),
                        button(
                            "Component in a coordinate system",
                            icons::COMPASS,
                            Some(Action::Plot2d(Plot::Component)),
                        ),
                    ],
                }],
                vec![Entry::Menu {
                    label: "Diagram",
                    icon: icons::CHART_BAR,
                    items: vec![
                        button(
                            "Shear and moment between two points",
                            icons::CHART_LINE_UP,
                            Some(Action::DiagramShearMoment),
                        ),
                        button(
                            "Graph along a path",
                            icons::CHART_LINE,
                            Some(Action::DiagramPath),
                        ),
                    ],
                }],
            ],
        },
        Group {
            rows: vec![
                vec![Entry::Button(button(
                    "Measure",
                    icons::RULER,
                    Some(Action::Measure),
                ))],
                vec![
                    Entry::Button(button("Compare", icons::SIDEBAR, Some(Action::Compare))),
                    Entry::Button(button(
                        "Design study",
                        icons::TABLE,
                        Some(Action::DesignStudy),
                    )),
                ],
            ],
        },
    ]
}

/// Labels of every greyed toolbar button and menu item (for tests and the status note).
pub fn greyed_labels() -> Vec<&'static str> {
    let mut out = Vec::new();
    for group in groups() {
        for row in group.rows {
            for entry in row {
                match entry {
                    Entry::Button(b) if b.action.is_none() => out.push(b.label),
                    Entry::Button(_) => {}
                    Entry::Menu { items, .. } => {
                        out.extend(items.iter().filter(|i| i.action.is_none()).map(|i| i.label));
                    }
                }
            }
        }
    }
    out
}

/// Toolbar items that only work in 3D studies. In a 2D study they are greyed with
/// [`THREE_D_ONLY`](crate::editors::edges::THREE_D_ONLY) as their hover text.
pub const THREE_D_ITEMS: [&str; 7] = [
    "Shell",
    "Beams",
    "Hinge",
    "Torque",
    "Bearing",
    "Remote load",
    "Cylindrical fixture",
];

/// Whether a menu item can be used: it has an action, and it is not a 3D-only item in a
/// 2D study.
pub fn item_usable(item: &ToolButton, two_d: bool) -> bool {
    item.action.is_some() && !(two_d && THREE_D_ITEMS.contains(&item.label))
}

/// The items of a menu that `mode` shows: all of them in Advanced mode, without the
/// advanced ones (`Action::is_advanced`) in Simple mode.
pub fn visible_items(items: &[ToolButton], mode: crate::settings::UiMode) -> Vec<ToolButton> {
    items
        .iter()
        .filter(|i| i.action.is_none_or(|a| a.shown_in(mode)))
        .copied()
        .collect()
}

/// Whether a menu item fits a study of kind `dimension`: every item does, except a plot
/// that [`Plot::applies_to`] refuses for that kind (3D stress components in a 2D study,
/// hoop, radial, axial and u / v plots in a 3D study).
pub fn fits_study(item: &ToolButton, dimension: Dimension) -> bool {
    item.action
        .and_then(Action::plot)
        .is_none_or(|plot| plot.applies_to(dimension))
}

/// The items of a menu that `mode` shows for a study of kind `dimension`: Simple-mode
/// hiding ([`visible_items`]) and then only the plots that fit the study.
pub fn items_for(
    items: &[ToolButton],
    mode: crate::settings::UiMode,
    dimension: Dimension,
) -> Vec<ToolButton> {
    visible_items(items, mode)
        .into_iter()
        .filter(|i| fits_study(i, dimension))
        .collect()
}

/// The label a button shows: "Face group" becomes "Edge group" in a 2D study.
pub fn shown_label(button: &ToolButton, two_d: bool) -> &'static str {
    if two_d && button.action == Some(Action::FaceGroup) {
        "Edge group"
    } else {
        button.label
    }
}

/// The hover text of a greyed item: "3D studies only" for the 3D-only items in a 2D
/// study, "Coming in a later version" otherwise.
pub fn disabled_hint(label: &str, two_d: bool) -> &'static str {
    if two_d && THREE_D_ITEMS.contains(&label) {
        crate::editors::edges::THREE_D_ONLY
    } else {
        COMING_LATER
    }
}

/// Draws the toolbar. Clicking an active button sets `app.pending_action`.
pub fn show(app: &mut SimpleSimApp, ui: &mut Ui) {
    ui.add_space(2.0);
    ui.horizontal(|ui| {
        for (index, group) in groups().iter().enumerate() {
            if index > 0 {
                ui.separator();
            }
            ui.vertical(|ui| {
                for row in &group.rows {
                    ui.horizontal(|ui| {
                        for entry in row {
                            draw_entry(app, ui, entry);
                        }
                    });
                }
            });
        }
    });
    ui.add_space(2.0);
}

fn draw_entry(app: &mut SimpleSimApp, ui: &mut Ui, entry: &Entry) {
    let two_d = app.doc.active_study().is_some_and(|s| s.dimension.is_2d());
    match entry {
        Entry::Button(b) => {
            // Advanced-only buttons (Design study) are not drawn in Simple mode.
            if b.action.is_some_and(|a| !a.shown_in(app.settings.mode)) {
                return;
            }
            let label = shown_label(b, two_d);
            // Compare needs two studies.
            let compare = b.action == Some(Action::Compare);
            // Leaving works also with one study (side by side of a fine model).
            let enabled = item_usable(b, two_d)
                && (!compare
                    || app.compare.is_on()
                    || crate::compare::can_compare(app.doc.project()));
            let response = small_button(ui, b.icon, label, enabled);
            let response = match b.action {
                Some(action) => ui_help::meta(ui, response, ui_help::action_id(action)),
                None => response,
            };
            let response = if enabled {
                response
            } else if compare {
                response.on_disabled_hover_text(crate::compare::NEEDS_TWO)
            } else {
                response.on_disabled_hover_text(disabled_hint(b.label, two_d))
            };
            if response.clicked()
                && let Some(action) = b.action
            {
                app.pending_action = Some(action);
            }
            if b.action == Some(Action::Run) {
                crate::auto_rerun::run_menu(app, ui);
            }
        }
        Entry::Menu { label, icon, items } => {
            let enabled = items.iter().any(|i| i.action.is_some());
            let mode = app.settings.mode;
            let shown = items_for(items, mode, app.plot_dimension());
            // Only items hidden by Simple mode get the "More in Advanced mode" note.
            let hidden_some = visible_items(items, mode).len() < items.len();
            ui.add_enabled_ui(enabled, |ui| {
                let text =
                    RichText::new(format!("{icon} {label} {}", icons::CARET_DOWN)).size(12.0);
                let menu = ui.menu_button(text, |ui| {
                    for item in &shown {
                        let text = RichText::new(format!("{} {}", item.icon, item.label));
                        // 3D-only items are greyed in a 2D study.
                        let usable = item_usable(item, two_d);
                        // The item's current key, at the right (from the binding table).
                        let key = item.action.and_then(|a| {
                            app.settings
                                .bindings
                                .label_for(crate::keys::ActionId::from_action(a))
                        });
                        let button = match key {
                            Some(key) => Button::new(text).shortcut_text(key),
                            None => Button::new(text),
                        };
                        let response = ui.add_enabled(usable, button);
                        let response = match item.action {
                            Some(action) => ui_help::meta(ui, response, ui_help::action_id(action)),
                            None => response,
                        };
                        let clicked = response
                            .on_disabled_hover_text(disabled_hint(item.label, two_d))
                            .clicked();
                        if clicked && let Some(action) = item.action {
                            app.pending_action = Some(action);
                            ui.close();
                        }
                    }
                    if hidden_some {
                        ui.separator();
                        ui.label(
                            RichText::new(crate::simple_mode::MORE_HINT)
                                .weak()
                                .size(11.0),
                        );
                    }
                });
                if let Some(id) = menu_id(label) {
                    ui_help::meta(ui, menu.response, id);
                }
            });
        }
    }
}

/// The [`ui_help`] id of a toolbar menu.
pub fn menu_id(label: &str) -> Option<ui_help::UiId> {
    Some(match label {
        "New study" => ids::MENU_NEW_STUDY,
        "Fixture" => ids::MENU_FIXTURE,
        "Load" => ids::MENU_LOAD,
        "Plot" => ids::MENU_PLOT,
        "Diagram" => ids::MENU_DIAGRAM,
        _ => return None,
    })
}

/// A toolbar-sized button: icon and label on one line, small text.
fn small_button(ui: &mut Ui, icon: &str, label: &str, enabled: bool) -> egui::Response {
    let text = RichText::new(format!("{icon} {label}")).size(12.0);
    ui.add_enabled(enabled, Button::new(text))
}

#[cfg(test)]
mod plot_menu_tests;

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn greyed_toolbar_buttons_are_exactly_the_coming_later_set() {
        let mut labels = greyed_labels();
        labels.sort_unstable();
        // Every button works now (Diagram and Remote load came last).
        let expected: Vec<&str> = Vec::new();
        assert_eq!(labels, expected);
    }

    #[test]
    fn three_d_only_items_say_so_in_a_2d_study() {
        for label in THREE_D_ITEMS {
            assert_eq!(disabled_hint(label, true), "3D studies only");
            assert_eq!(disabled_hint(label, false), COMING_LATER);
        }
        // Items that are only late, not 3D-only, keep the usual text.
        assert_eq!(disabled_hint("Not yet", true), COMING_LATER);
        // Every 3D-only item is a toolbar item (active in 3D, greyed in 2D).
        let all: Vec<&str> = groups()
            .into_iter()
            .flat_map(|g| g.rows)
            .flatten()
            .flat_map(|e| match e {
                Entry::Menu { items, .. } => items.iter().map(|i| i.label).collect::<Vec<_>>(),
                Entry::Button(b) => vec![b.label],
            })
            .collect();
        for label in THREE_D_ITEMS {
            assert!(all.contains(&label), "{label} should be in the toolbar");
        }
    }

    #[test]
    fn hinge_torque_bearing_are_greyed_in_2d_with_the_3d_only_hover() {
        let items: Vec<ToolButton> = groups()
            .into_iter()
            .flat_map(|g| g.rows)
            .flatten()
            .flat_map(|e| match e {
                Entry::Menu { items, .. } => items,
                Entry::Button(b) => vec![b],
            })
            .collect();
        for label in THREE_D_ITEMS {
            let item = items.iter().find(|i| i.label == label).unwrap();
            assert!(item_usable(item, false), "{label} works in 3D");
            assert!(!item_usable(item, true), "{label} is greyed in 2D");
            assert_eq!(disabled_hint(label, true), "3D studies only");
        }
        // Displacement and elastic support work in both.
        for label in ["Prescribed displacement", "Elastic support"] {
            let item = items.iter().find(|i| i.label == label).unwrap();
            assert!(item_usable(item, false) && item_usable(item, true));
        }
        // Remote load works in 3D and is greyed in 2D like the others.
        let remote = items.iter().find(|i| i.label == "Remote load").unwrap();
        assert!(item_usable(remote, false) && !item_usable(remote, true));
    }

    #[test]
    fn face_group_is_called_edge_group_in_a_2d_study() {
        let face_group = groups()
            .into_iter()
            .flat_map(|g| g.rows)
            .flatten()
            .find_map(|e| match e {
                Entry::Button(b) if b.action == Some(Action::FaceGroup) => Some(b),
                _ => None,
            })
            .unwrap();
        assert_eq!(shown_label(&face_group, false), "Face group");
        assert_eq!(shown_label(&face_group, true), "Edge group");
    }

    #[test]
    fn active_buttons_are_the_m1_set() {
        let mut active = Vec::new();
        for group in groups() {
            for row in group.rows {
                for entry in row {
                    match entry {
                        Entry::Button(b) if b.action.is_some() => active.push(b.label),
                        Entry::Button(_) => {}
                        Entry::Menu { label, items, .. } => {
                            active.push(label);
                            active.extend(
                                items.iter().filter(|i| i.action.is_some()).map(|i| i.label),
                            );
                        }
                    }
                }
            }
        }
        for label in [
            "Import part",
            "Material",
            "Fixture",
            "Fixed",
            "Roller",
            "Load",
            "Force",
            "Pressure",
            "Gravity",
            "Hinge",
            "Prescribed displacement",
            "Elastic support",
            "Torque",
            "Bearing",
            "Remote load",
            "Mesh",
            "Face group",
            "New study",
            "Static (3D)",
            "Run",
            "Stop",
            "Plot",
            "Measure",
            "Compare",
            "Diagram",
            "Shear and moment between two points",
            "Graph along a path",
        ] {
            assert!(active.contains(&label), "{label} should be active");
        }
    }

    #[test]
    fn the_new_loads_and_fixture_are_in_their_menus_with_their_own_icons() {
        use crate::settings::UiMode;
        let menu = |name: &str| -> Vec<ToolButton> {
            groups()
                .into_iter()
                .flat_map(|g| g.rows)
                .flatten()
                .find_map(|e| match e {
                    Entry::Menu { label, items, .. } if label == name => Some(items),
                    _ => None,
                })
                .unwrap()
        };
        let loads = menu("Load");
        let fixtures = menu("Fixture");
        let find = |items: &[ToolButton], action: Action| {
            items
                .iter()
                .find(|i| i.action == Some(action))
                .cloned()
                .unwrap()
        };
        let area = find(&loads, Action::AddForcePerArea);
        let spin = find(&loads, Action::AddCentrifugal);
        let cyl = find(&fixtures, Action::AddCylindrical);
        assert_eq!(area.icon, kind_icons::FORCE_PER_AREA);
        assert_eq!(spin.icon, kind_icons::CENTRIFUGAL);
        assert_eq!(cyl.icon, kind_icons::CYLINDRICAL);
        // Simple mode: the two loads stay, the cylindrical fixture is Advanced.
        let simple_loads = visible_items(&loads, UiMode::Simple);
        assert!(
            simple_loads
                .iter()
                .any(|i| i.action == Some(Action::AddForcePerArea))
        );
        assert!(
            simple_loads
                .iter()
                .any(|i| i.action == Some(Action::AddCentrifugal))
        );
        let simple_fixtures = visible_items(&fixtures, UiMode::Simple);
        assert!(
            !simple_fixtures
                .iter()
                .any(|i| i.action == Some(Action::AddCylindrical))
        );
        assert!(
            visible_items(&fixtures, UiMode::Advanced)
                .iter()
                .any(|i| i.action == Some(Action::AddCylindrical))
        );
        // The cylindrical fixture is 3D only; the centrifugal load works in 2D too.
        assert!(item_usable(&spin, true) && item_usable(&spin, false));
        assert!(!item_usable(&cyl, true) && item_usable(&cyl, false));
        assert!(item_usable(&area, true));
    }
}

//! The Plot menu offers only the plots that fit the study, tested through real egui
//! events: the pointer clicks the "Plot" button and the menu's drawn text is read back.
#![allow(clippy::unwrap_used)]

use egui::{Context, Event, Modifiers, PointerButton, Pos2, RawInput, Rect, vec2};
use simplesim_core::{
    Command, Dimension, EdgeId, EdgeKind, InPlaneAxes, PartId, SectionEdge, SectionSource,
    StepFile, StudyId, Vec3,
};

use super::*;
use crate::app::SimpleSimApp;
use crate::document::Document;
use crate::settings::{UiMode, UiSettings};

fn plot_items() -> Vec<ToolButton> {
    for group in groups() {
        for row in group.rows {
            for entry in row {
                if let Entry::Menu {
                    label: "Plot",
                    items,
                    ..
                } = entry
                {
                    return items;
                }
            }
        }
    }
    panic!("no Plot menu");
}

fn edge(id: u32) -> SectionEdge {
    SectionEdge {
        id: EdgeId(id),
        kind: EdgeKind::Line,
        length: 10.0,
        start: Vec3::new(f64::from(id), 0.0, 0.0),
        end: Vec3::new(f64::from(id) + 1.0, 0.0, 0.0),
        midpoint: Vec3::new(f64::from(id) + 0.5, 0.0, 0.0),
        fingerprint: format!("edge {id}"),
    }
}

/// An app whose active study has the given kind (no results yet).
fn app_with(dimension: Dimension, mode: UiMode) -> SimpleSimApp {
    let mut app = SimpleSimApp::with_settings(UiSettings {
        mode,
        ..UiSettings::default()
    });
    let mut doc = Document::new();
    let part = PartId(
        doc.apply(Command::AddPart {
            name: "Plate".into(),
            step: StepFile::new("plate.step", b"x".to_vec()),
            faces: Vec::new(),
            edges: Vec::new(),
        })
        .unwrap()
        .created[0],
    );
    if dimension.is_2d() {
        let axis = matches!(dimension, Dimension::Axisymmetric).then(|| simplesim_core::Axis {
            origin: Vec3::new(0.0, 0.0, 0.0),
            direction: Vec3::new(0.0, 0.0, 1.0),
        });
        let created = doc
            .apply(Command::NewStudy2d {
                name: "Study 2".into(),
                dimension,
                part,
                section_name: "2D shape 1".into(),
                source: SectionSource::Plane {
                    origin: Vec3::new(0.0, 0.0, 0.0),
                    normal: Vec3::new(0.0, -1.0, 0.0),
                },
                axes: InPlaneAxes {
                    u: Vec3::new(1.0, 0.0, 0.0),
                    v: Vec3::new(0.0, 0.0, 1.0),
                },
                axis,
                edges: (1..=4).map(edge).collect(),
            })
            .unwrap();
        doc.set_active_study(StudyId(created.created[1]));
    } else {
        let created = doc
            .apply(Command::NewStudy {
                name: "Study 2".into(),
                dimension,
                part: Some(part),
                section: None,
            })
            .unwrap();
        doc.set_active_study(StudyId(created.created[0]));
    }
    app.doc = doc;
    app
}

fn screen() -> Rect {
    Rect::from_min_size(Pos2::ZERO, vec2(1500.0, 900.0))
}

/// One frame of the toolbar; returns every piece of text drawn (menus included).
fn frame(app: &mut SimpleSimApp, ctx: &Context, events: Vec<Event>) -> String {
    let input = RawInput {
        screen_rect: Some(screen()),
        events,
        ..Default::default()
    };
    let mut out = ctx.run_ui(input, |ui| show(app, ui));
    out.textures_delta.clear();
    let mut text = String::new();
    for clipped in &out.shapes {
        collect_text(&clipped.shape, &mut text);
    }
    text
}

fn collect_text(shape: &egui::Shape, out: &mut String) {
    match shape {
        egui::Shape::Text(t) => {
            out.push_str(t.galley.text());
            out.push('\n');
        }
        egui::Shape::Vec(v) => v.iter().for_each(|s| collect_text(s, out)),
        _ => {}
    }
}

/// Clicks the Plot button with real pointer events and returns the text of the open menu.
fn open_plot_menu(app: &mut SimpleSimApp) -> String {
    let ctx = Context::default();
    for _ in 0..3 {
        frame(app, &ctx, Vec::new());
    }
    let at = crate::ui_help::anchor(&ctx, ui_help::ids::MENU_PLOT)
        .expect("the Plot button is drawn")
        .center();
    let press = |pressed| Event::PointerButton {
        pos: at,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    frame(app, &ctx, vec![Event::PointerMoved(at)]);
    frame(app, &ctx, vec![press(true)]);
    frame(app, &ctx, vec![press(false)]);
    let mut text = String::new();
    for _ in 0..3 {
        text = frame(app, &ctx, Vec::new());
    }
    text
}

#[test]
fn the_plot_menu_lists_exactly_the_plots_that_fit_the_study() {
    let kinds = [
        Dimension::Solid3d,
        Dimension::PlaneStress { thickness: 1.0 },
        Dimension::PlaneStrain,
        Dimension::Axisymmetric,
    ];
    for dimension in kinds {
        for mode in [UiMode::Simple, UiMode::Advanced] {
            let mut app = app_with(dimension, mode);
            assert_eq!(app.plot_dimension(), dimension);
            let text = open_plot_menu(&mut app);
            assert!(text.contains("Von Mises stress"), "menu not open: {text}");
            let mut listed = 0;
            for item in plot_items() {
                let Some(plot) = item.action.and_then(Action::plot) else {
                    continue;
                };
                let expected =
                    plot.applies_to(dimension) && (mode == UiMode::Advanced || !plot.is_advanced());
                assert_eq!(
                    text.contains(item.label),
                    expected,
                    "{} in {dimension:?} / {mode:?}",
                    item.label
                );
                listed += usize::from(expected);
            }
            assert!(listed >= 2, "{dimension:?} {mode:?}");
        }
    }
}

#[test]
fn the_named_plots_are_where_they_belong() {
    let three = open_plot_menu(&mut app_with(Dimension::Solid3d, UiMode::Advanced));
    assert!(three.contains("Stress in X (σx)"));
    for gone in [
        "Hoop stress",
        "Radial stress",
        "Axial stress",
        "Stress in the u direction",
        "Stress in the v direction",
    ] {
        assert!(!three.contains(gone), "{gone} in a 3D study");
    }
    for dimension in [Dimension::PlaneStrain, Dimension::Axisymmetric] {
        let two = open_plot_menu(&mut app_with(dimension, UiMode::Advanced));
        assert!(two.contains("Von Mises stress"));
        for gone in [
            "Stress in X (σx)",
            "Stress in Z (σz)",
            "Shear stress XY (τxy)",
        ] {
            assert!(!two.contains(gone), "{gone} in {dimension:?}");
        }
    }
    let axi = open_plot_menu(&mut app_with(Dimension::Axisymmetric, UiMode::Advanced));
    assert!(axi.contains("Hoop stress"));
    let plane = open_plot_menu(&mut app_with(Dimension::PlaneStrain, UiMode::Advanced));
    assert!(plane.contains("Stress in the u direction"));
    assert!(!plane.contains("Hoop stress"));
}

#[test]
fn simple_mode_still_says_more_is_in_advanced_mode() {
    let text = open_plot_menu(&mut app_with(Dimension::Solid3d, UiMode::Simple));
    assert!(text.contains(crate::simple_mode::MORE_HINT), "{text}");
    assert!(!text.contains("Tresca"));
}

#[test]
fn items_for_applies_both_rules_and_leaves_other_menus_alone() {
    let items = plot_items();
    let two = items_for(&items, UiMode::Advanced, Dimension::PlaneStrain);
    assert!(two.iter().all(|i| fits_study(i, Dimension::PlaneStrain)));
    assert!(two.len() < items.len());
    // A menu with no plots is unchanged by the study kind.
    let load = [button(
        "Force",
        icons::ARROW_LINE_DOWN,
        Some(Action::AddForce),
    )];
    assert_eq!(
        items_for(&load, UiMode::Simple, Dimension::Axisymmetric),
        load
    );
}

/// The "Studies" heading is drawn in full: its painted letters lie inside the clip
/// rectangle of the study manager panel (it was cut at the top).
#[test]
fn the_studies_heading_is_not_clipped() {
    let mut app = app_with(Dimension::Solid3d, UiMode::Simple);
    let ctx = Context::default();
    let mut found = None;
    for _ in 0..4 {
        let input = RawInput {
            screen_rect: Some(screen()),
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| {
            egui::Panel::bottom("study_manager")
                .resizable(true)
                .default_size(240.0)
                .show(ui, |ui| crate::layout::study_manager::show(&mut app, ui));
        });
        out.textures_delta.clear();
        for clipped in &out.shapes {
            heading_in(&clipped.shape, clipped.clip_rect, &mut found);
        }
    }
    let (text_rect, clip) = found.expect("the Studies heading is drawn");
    assert!(
        clip.contains_rect(text_rect),
        "letters {text_rect:?} is outside the clip rectangle {clip:?}"
    );
    // In the real window the letters were cut when they started within about 8 points of the
    // panel's top edge (the check above cannot see that cut), so ask for more room.
    assert!(
        text_rect.min.y - clip.min.y >= 10.0,
        "letters start only {} points below the panel's top edge",
        text_rect.min.y - clip.min.y
    );
}

fn heading_in(shape: &egui::Shape, clip: Rect, found: &mut Option<(Rect, Rect)>) {
    match shape {
        egui::Shape::Text(t) if t.galley.text() == "Studies" => {
            // The painted glyphs (their ink), not the line box: tall letters can reach
            // above the line box.
            let ink = t
                .galley
                .rows
                .iter()
                .map(|r| r.row.visuals.mesh_bounds.translate(r.pos.to_vec2()))
                .reduce(|a, b| a.union(b))
                .unwrap_or(Rect::NOTHING);
            *found = Some((ink.translate(t.pos.to_vec2()), clip));
        }
        egui::Shape::Vec(v) => v.iter().for_each(|s| heading_in(s, clip, found)),
        _ => {}
    }
}

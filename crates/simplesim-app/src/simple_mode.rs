//! Simple mode: what it hides and the one view change that goes with it.
//!
//! Simple mode hides the advanced supports and loads (hinge, prescribed displacement,
//! elastic support, torque, bearing, remote load) and the advanced plots (principal
//! stresses, Tresca, the stress components, every strain plot; mesh quality shows in both modes). One place decides:
//! [`Action::is_advanced`](crate::actions::Action::is_advanced) and
//! [`Plot::is_advanced`](crate::results::Plot::is_advanced). Items already in a project
//! always show in the work tree and the study manager and can be edited, run and saved in
//! either mode: only the menus that *add* things (and the plot lists) follow the mode.

use crate::app::SimpleSimApp;
use crate::results::Plot;
use crate::settings::UiMode;

/// The small grey line at the end of a menu that has hidden entries.
pub const MORE_HINT: &str = "More in Advanced mode";

/// `plots` as `mode` shows them: all in Advanced mode, without the advanced plots in Simple
/// mode.
pub fn visible_plots(mode: UiMode, plots: &[Plot]) -> Vec<Plot> {
    plots
        .iter()
        .copied()
        .filter(|p| mode == UiMode::Advanced || !p.is_advanced())
        .collect()
}

/// Called every frame. When the mode has just changed to Simple while an advanced plot is
/// on screen, shows von Mises stress instead and says so in the status line. This is a view
/// change, not a command, so it is not an undo step.
pub fn follow_mode(app: &mut SimpleSimApp) {
    let mode = app.settings.mode;
    if mode == app.last_mode {
        return;
    }
    app.last_mode = mode;
    if mode == UiMode::Simple {
        let compared = app.compare.plot();
        if compared.is_advanced() {
            app.compare.set_plot(Plot::VonMises);
            app.status_note = format!(
                "Simple mode: Compare shows Von Mises stress ({} is in Advanced mode)",
                compared.label()
            );
        }
        let shown = app.results.plots().current();
        if shown.is_advanced() {
            app.results.select(Plot::VonMises);
            app.status_note = format!(
                "Simple mode: showing Von Mises stress ({} is in Advanced mode)",
                shown.label()
            );
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::actions::Action;
    use crate::layout::toolbar::{Entry, ToolButton, groups, visible_items};
    use crate::settings::UiSettings;
    use simplesim_core::*;
    use std::time::Duration;

    fn menu(label: &str) -> Vec<ToolButton> {
        groups()
            .into_iter()
            .flat_map(|g| g.rows)
            .flatten()
            .find_map(|e| match e {
                Entry::Menu {
                    label: l, items, ..
                } if l == label => Some(items),
                _ => None,
            })
            .unwrap()
    }

    fn labels(items: &[ToolButton]) -> Vec<&'static str> {
        items.iter().map(|i| i.label).collect()
    }

    #[test]
    fn the_fixture_menu_in_simple_mode_has_only_fixed_and_roller() {
        let items = menu("Fixture");
        assert_eq!(
            labels(&visible_items(&items, UiMode::Simple)),
            vec!["Fixed", "Roller"]
        );
        assert_eq!(
            labels(&visible_items(&items, UiMode::Advanced)),
            vec![
                "Fixed",
                "Roller",
                "Hinge",
                "Prescribed displacement",
                "Elastic support",
                "Cylindrical fixture"
            ]
        );
    }

    #[test]
    fn the_load_menu_in_simple_mode_has_the_everyday_loads() {
        let items = menu("Load");
        assert_eq!(
            labels(&visible_items(&items, UiMode::Simple)),
            vec![
                "Force",
                "Pressure",
                "Force per area",
                "Centrifugal load",
                "Gravity"
            ]
        );
        assert_eq!(
            labels(&visible_items(&items, UiMode::Advanced)),
            vec![
                "Force",
                "Pressure",
                "Force per area",
                "Centrifugal load",
                "Gravity",
                "Torque",
                "Bearing",
                "Remote load"
            ]
        );
    }

    #[test]
    fn the_plot_menu_in_simple_mode_has_no_advanced_plots() {
        let items = menu("Plot");
        let simple = labels(&visible_items(&items, UiMode::Simple));
        for kept in [
            "Von Mises stress",
            "Displacement",
            "Factor of safety",
            "Mesh quality",
        ] {
            assert!(simple.contains(&kept), "{kept} missing: {simple:?}");
        }
        for item in &items {
            let advanced = item.action.is_some_and(Action::is_advanced);
            assert_eq!(
                simple.contains(&item.label),
                !advanced,
                "{} in the Plot menu",
                item.label
            );
        }
        for hidden in [
            "Principal stress P1",
            "Principal stress P2",
            "Principal stress P3",
        ] {
            assert!(!simple.contains(&hidden), "{hidden} shown in Simple mode");
            let all = labels(&visible_items(&items, UiMode::Advanced));
            assert!(all.contains(&hidden), "{hidden} missing in Advanced mode");
        }
        // Advanced mode shows every entry.
        assert_eq!(visible_items(&items, UiMode::Advanced), items);
    }

    #[test]
    fn the_face_menu_only_starts_simple_mode_actions() {
        // "Add fixture here" opens the fixed support and "Add load here" the force.
        for action in [Action::AddFixed, Action::AddForce, Action::Measure] {
            assert!(action.shown_in(UiMode::Simple), "{action:?}");
        }
    }

    #[test]
    fn visible_plots_follow_the_mode() {
        let all = Plot::ALL.to_vec();
        assert_eq!(visible_plots(UiMode::Advanced, &all), all);
        let simple = visible_plots(UiMode::Simple, &all);
        assert!(simple.iter().all(|p| !p.is_advanced()));
        assert!(simple.contains(&Plot::VonMises) && simple.contains(&Plot::StressU));
        assert!(!simple.contains(&Plot::Tresca));
        // Mesh quality is one of the four fixed plots, so Simple mode has it too.
        assert!(simple.contains(&Plot::MeshQuality));
        assert!(Action::PlotMeshQuality.shown_in(UiMode::Simple));
    }

    #[test]
    fn simple_mode_can_step_through_all_four_fixed_plots() {
        let mut app = SimpleSimApp::with_settings(UiSettings::default());
        app.settings.mode = UiMode::Simple;
        let available = visible_plots(UiMode::Simple, &Plot::ALL);
        let mut seen = vec![app.results.plots().current()];
        for _ in 0..3 {
            app.results.step(true, &available);
            seen.push(app.results.plots().current());
        }
        assert_eq!(seen, crate::results::groups::TOP_FOUR.to_vec());
    }

    #[test]
    fn switching_to_simple_while_tresca_is_shown_shows_von_mises_and_says_so() {
        let mut app = SimpleSimApp::with_settings(UiSettings {
            mode: UiMode::Advanced,
            ..UiSettings::default()
        });
        app.results.select(Plot::Tresca);
        follow_mode(&mut app);
        assert_eq!(app.results.plots().current(), Plot::Tresca, "no change yet");
        app.settings.mode = UiMode::Simple;
        follow_mode(&mut app);
        assert_eq!(app.results.plots().current(), Plot::VonMises);
        assert!(app.status_note.contains("Von Mises"), "{}", app.status_note);
        assert!(app.status_note.contains("Tresca"), "{}", app.status_note);
        // A view change, not a project change.
        assert!(!app.doc.can_undo());
    }

    #[test]
    fn switching_to_simple_keeps_a_plot_that_stays_and_switching_back_changes_nothing() {
        let mut app = SimpleSimApp::with_settings(UiSettings {
            mode: UiMode::Advanced,
            ..UiSettings::default()
        });
        app.results.select(Plot::Displacement);
        app.settings.mode = UiMode::Simple;
        follow_mode(&mut app);
        assert_eq!(app.results.plots().current(), Plot::Displacement);
        assert_eq!(app.status_note, "Ready");
        app.results.select(Plot::Tresca);
        app.settings.mode = UiMode::Advanced;
        follow_mode(&mut app);
        assert_eq!(app.results.plots().current(), Plot::Tresca);
    }

    #[test]
    fn compare_plot_list_and_plot_follow_simple_mode() {
        let mut app = SimpleSimApp::with_settings(UiSettings {
            mode: UiMode::Advanced,
            ..UiSettings::default()
        });
        app.compare.set_plot(Plot::Tresca);
        app.settings.mode = UiMode::Simple;
        follow_mode(&mut app);
        assert_eq!(app.compare.plot(), Plot::VonMises);
        assert!(app.status_note.contains("Compare"), "{}", app.status_note);
        let model = crate::compare::view::bar_model(&app);
        assert!(model.plots.iter().all(|p| !p.is_advanced()));
    }

    /// A steel tube, fixed at the bottom, with a hinge in the bore and a torque on the outside.
    fn tube_app() -> Option<(SimpleSimApp, StudyId)> {
        use simplesim_mesh::Solid;
        if !simplesim_mesh::is_available() {
            assert!(
                !std::env::var("SIMPLESIM_REQUIRE_GMSH").is_ok_and(|v| v == "1"),
                "Gmsh is required (SIMPLESIM_REQUIRE_GMSH=1) but could not be loaded"
            );
            eprintln!("SKIPPED: the Gmsh library is not available");
            return None;
        }
        let tube = Solid::cylinder([0.0; 3], [0.0, 0.0, 40.0], 10.0).cut(Solid::cylinder(
            [0.0, 0.0, -1.0],
            [0.0, 0.0, 42.0],
            5.0,
        ));
        let bytes = simplesim_mesh::build_step(&tube).unwrap();
        let part = simplesim_mesh::import_cad("tube.step", &bytes).unwrap();
        let round = |outer: bool| {
            part.faces
                .iter()
                .filter(|f| f.kind == FaceKind::Cylinder)
                .find(|f| (f.radius.unwrap_or(0.0) > 7.0) == outer)
                .unwrap()
        };
        let bottom = part
            .faces
            .iter()
            .find(|f| f.normal.is_some_and(|n| (n.z + 1.0).abs() < 1e-9))
            .unwrap()
            .id;
        let (outer, bore) = (round(true).clone(), round(false).id);
        let mut app = SimpleSimApp::with_settings(UiSettings::default());
        assert_eq!(app.settings.mode, UiMode::Simple);
        let part_id =
            crate::import::add_part(&mut app.doc, "tube.step", bytes, part.faces).unwrap();
        let study = StudyId(
            app.doc
                .apply(Command::NewStudy {
                    name: "Study 1".into(),
                    dimension: Dimension::Solid3d,
                    part: Some(part_id),
                    section: None,
                })
                .unwrap()
                .created[0],
        );
        app.doc.set_active_study(study);
        let steel = MaterialId(
            app.doc
                .apply(Command::AddMaterial {
                    material: Material {
                        orthotropic: None,
                        id: MaterialId(0),
                        name: "Steel".into(),
                        youngs_modulus: 200_000.0,
                        poisson_ratio: 0.3,
                        density: 7.85e-9,
                        yield_strength: Some(250.0),
                        ultimate_strength: None,
                        compressive_strength: None,
                        notes: String::new(),
                        source: MaterialSource::User,
                    },
                })
                .unwrap()
                .created[0],
        );
        app.doc
            .apply(Command::SetStudyMaterial {
                study,
                material: Some(steel),
            })
            .unwrap();
        let on = |face| Target::Faces {
            part: part_id,
            faces: vec![face],
        };
        for (name, face, kind) in [
            ("Base", bottom, FixtureKind::Fixed),
            ("Pin", bore, FixtureKind::Hinge),
        ] {
            app.doc
                .apply(Command::AddFixture {
                    study,
                    name: name.into(),
                    target: on(face),
                    kind,
                })
                .unwrap();
        }
        app.doc
            .apply(Command::AddLoad {
                study,
                name: "Twist".into(),
                target: on(outer.id),
                kind: LoadKind::Torque {
                    value: 1000.0,
                    axis: outer.axis.unwrap(),
                },
            })
            .unwrap();
        Some((app, study))
    }

    #[test]
    fn a_project_with_a_hinge_and_a_torque_shows_edits_and_runs_in_simple_mode() {
        let _idle = crate::testing::WaitForGmsh;
        let Some((mut app, study)) = tube_app() else {
            return;
        };
        assert_eq!(app.settings.mode, UiMode::Simple);
        // Both show in the work tree.
        let rows = crate::status::tree_rows(
            app.doc.project(),
            app.doc.active_study(),
            &app.run,
            &app.store,
        );
        let children: Vec<(&str, Option<u64>)> = rows
            .iter()
            .flat_map(|r| r.children.iter().map(|c| (c.name.as_str(), c.id)))
            .collect();
        let pin = children
            .iter()
            .find(|c| c.0 == "Pin")
            .expect("hinge in tree");
        let twist = children
            .iter()
            .find(|c| c.0 == "Twist")
            .expect("torque in tree");
        // And open for editing (double-click in the tree).
        crate::editors::edit_item(&mut app, pin.1.unwrap());
        assert!(
            matches!(
                app.setup.editor,
                Some(crate::editors::Editor::FixtureKind(_))
            ),
            "the hinge editor opens in Simple mode"
        );
        app.setup.editor = None;
        crate::editors::edit_item(&mut app, twist.1.unwrap());
        assert!(
            matches!(app.setup.editor, Some(crate::editors::Editor::LoadKind(_))),
            "the torque editor opens in Simple mode"
        );
        app.setup.editor = None;
        // And the study runs.
        app.start_run();
        let ctx = egui::Context::default();
        let start = std::time::Instant::now();
        while !app.store.is_fresh(app.doc.project(), study) {
            assert!(
                start.elapsed() < Duration::from_secs(90),
                "run took too long"
            );
            app.run_frame(&ctx);
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}

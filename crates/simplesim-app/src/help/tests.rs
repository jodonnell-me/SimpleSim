//! Tests of the help pages, the search and the window state.
#![allow(clippy::unwrap_used)]

use super::*;
use crate::settings::UiSettings;

fn help_dir() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("help")
}

#[test]
fn the_page_ids_are_the_ones_the_tooltips_use() {
    let ids: Vec<&str> = PAGES.iter().map(|(id, _)| *id).collect();
    assert_eq!(
        ids,
        [
            "getting-started",
            "import-part",
            "parts",
            "joints",
            "shells-and-beams",
            "shells",
            "beams",
            "beam-graphs",
            "thin-limits",
            "connectors",
            "new-study",
            "material",
            "face-groups",
            "supports",
            "loads",
            "formulas",
            "mesh",
            "adaptive",
            "convergence",
            "split-lines",
            "run",
            "fine-models",
            "results",
            "plots",
            "report",
            "diagrams",
            "measure",
            "section-view",
            "iso-clip",
            "studies",
            "compare",
            "two-d",
            "ai-assistant",
            "units",
            "accuracy",
            "keys-and-mouse",
        ]
    );
}

#[test]
fn every_page_id_has_a_file_and_every_file_is_a_page() {
    for (id, _) in PAGES {
        assert!(
            help_dir().join(format!("{id}.md")).is_file(),
            "{id}.md is missing"
        );
        assert!(page_source(id).is_some(), "{id} is not compiled in");
    }
    let mut files: Vec<String> = std::fs::read_dir(help_dir())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    files.sort();
    let mut expected: Vec<String> = PAGES.iter().map(|(id, _)| format!("{id}.md")).collect();
    expected.sort();
    assert_eq!(files, expected, "every file in help/ must be in PAGES");
}

#[test]
fn the_compiled_text_is_the_text_of_the_file() {
    for (id, _) in PAGES {
        let on_disk = std::fs::read_to_string(help_dir().join(format!("{id}.md"))).unwrap();
        assert_eq!(page_source(id), Some(on_disk.as_str()), "{id}");
    }
}

#[test]
fn every_link_points_to_an_existing_page() {
    for (id, _) in PAGES {
        let blocks = render::parse(page_source(id).unwrap());
        for target in render::link_targets(&blocks) {
            assert!(page_exists(&target), "{id} links to \"{target}\"");
        }
    }
}

#[test]
fn every_page_title_is_its_first_heading() {
    for (id, title) in PAGES {
        let blocks = render::parse(page_source(id).unwrap());
        match blocks.first() {
            Some(render::Block::Heading { level: 1, spans }) => {
                assert_eq!(&render::plain(spans), title, "{id}");
            }
            other => panic!("{id} must start with a # heading, found {other:?}"),
        }
    }
}

#[test]
fn no_page_is_empty_and_each_is_100_to_400_words() {
    for (id, _) in PAGES {
        let words = page_source(id).unwrap().split_whitespace().count();
        assert!(
            (100..=400).contains(&words),
            "{id} has {words} words, it must have 100 to 400"
        );
    }
}

#[test]
fn page_ids_are_unique_and_titles_are_unique() {
    for (i, (id, title)) in PAGES.iter().enumerate() {
        for (other_id, other_title) in &PAGES[i + 1..] {
            assert_ne!(id, other_id);
            assert_ne!(title, other_title);
        }
    }
}

#[test]
fn no_ai_model_is_named_and_no_html_is_used() {
    for (id, _) in PAGES {
        let text = page_source(id).unwrap().to_lowercase();
        for banned in [
            "claude opus",
            "sonnet",
            "haiku",
            "gpt",
            "<div",
            "<br",
            "<img",
        ] {
            assert!(!text.contains(banned), "{id} holds \"{banned}\"");
        }
    }
}

#[test]
fn page_exists_knows_the_ids() {
    assert!(page_exists("supports"));
    assert!(!page_exists("no-such-page"));
    assert!(!page_exists(""));
}

#[test]
fn an_empty_search_lists_every_page() {
    let hits = search("");
    assert_eq!(hits.len(), PAGES.len());
    assert!(hits.iter().all(|h| h.line.is_none()));
    assert_eq!(search("   ").len(), PAGES.len());
}

#[test]
fn search_finds_a_page_by_a_word_only_in_its_body() {
    // "ParaView" is in the Results page text and in no title.
    let hits = search("paraview");
    assert!(
        PAGES
            .iter()
            .all(|(_, t)| !t.to_lowercase().contains("paraview")),
        "the word must not be in a title"
    );
    assert!(hits.iter().any(|h| h.id == "results"), "{hits:?}");
    let hit = hits.iter().find(|h| h.id == "results").unwrap();
    assert!(
        hit.line
            .as_deref()
            .unwrap()
            .to_lowercase()
            .contains("paraview")
    );
}

#[test]
fn search_ignores_case_and_matches_titles() {
    let upper = search("SUPPORTS");
    let lower = search("supports");
    assert_eq!(upper, lower);
    assert!(upper.iter().any(|h| h.id == "supports"));
    assert!(search("zzzz-no-such-word").is_empty());
}

#[test]
fn a_search_result_shows_the_first_matching_line_without_marks() {
    let hits = search("soft springs");
    let supports = hits.iter().find(|h| h.id == "supports").unwrap();
    let line = supports.line.as_deref().unwrap();
    assert!(line.to_lowercase().contains("soft springs"), "{line}");
    assert!(!line.contains("**"), "{line}");
}

#[test]
fn open_help_opens_the_window_on_the_page() {
    let mut app = SimpleSimApp::with_settings(UiSettings::default());
    assert!(!app.help.is_open());
    app.open_help("supports");
    assert!(app.help.is_open());
    assert_eq!(app.help.page(), "supports");
}

#[test]
fn an_unknown_page_opens_getting_started_and_leaves_a_note() {
    let mut app = SimpleSimApp::with_settings(UiSettings::default());
    app.open_help("not-a-page");
    assert!(app.help.is_open());
    assert_eq!(app.help.page(), "getting-started");
    assert!(
        app.status_note.contains("not-a-page"),
        "{}",
        app.status_note
    );
}

#[test]
fn back_returns_to_the_page_before() {
    let mut app = SimpleSimApp::with_settings(UiSettings::default());
    app.open_help("loads");
    app.open_help("mesh");
    assert_eq!(app.help.page(), "mesh");
    assert!(app.help.back());
    assert_eq!(app.help.page(), "loads");
    assert!(!app.help.back());
}

#[test]
fn the_window_draws_every_page_in_both_colour_modes() {
    for dark in [false, true] {
        let mut app = SimpleSimApp::with_settings(UiSettings {
            dark,
            ..UiSettings::default()
        });
        let ctx = egui::Context::default();
        for (id, _) in PAGES {
            app.open_help(id);
            app.help.set_query("the");
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                show(&mut app, ui.ctx());
            });
            output.textures_delta.clear();
        }
        assert!(app.help.is_open());
    }
}

#[test]
fn the_help_button_is_in_the_quick_access_row() {
    let source = include_str!("../layout/quick_access.rs");
    assert!(source.contains("icons::QUESTION"));
    assert!(source.contains("open_help"));
}

#[test]
fn f1_opens_the_first_page() {
    let mut app = SimpleSimApp::with_settings(UiSettings::default());
    let ctx = egui::Context::default();
    let input = egui::RawInput {
        events: vec![egui::Event::Key {
            key: egui::Key::F1,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }],
        ..Default::default()
    };
    let mut output = ctx.run_ui(input, |ui| {
        app.shortcuts(ui.ctx());
    });
    output.textures_delta.clear();
    assert!(app.help.is_open());
    assert_eq!(app.help.page(), "getting-started");
}

#[test]
fn a_long_matching_line_is_cut_so_the_match_stays_in_view() {
    let line = "word ".repeat(30) + "needle here";
    let cut = snippet(&line, "needle");
    assert!(cut.starts_with('\u{2026}'));
    assert!(cut.contains("needle"));
    assert!(cut.len() < line.len());
    assert_eq!(snippet("short needle", "needle"), "short needle");
}

/// One frame of the help window with the given events. Returns every piece of text drawn,
/// with its place.
fn help_frame(
    app: &mut SimpleSimApp,
    ctx: &egui::Context,
    events: Vec<egui::Event>,
) -> Vec<(String, egui::Rect)> {
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(1500.0, 900.0),
        )),
        events,
        ..Default::default()
    };
    let mut out = ctx.run_ui(input, |ui| show(app, ui.ctx()));
    out.textures_delta.clear();
    let mut found = Vec::new();
    fn walk(shape: &egui::Shape, found: &mut Vec<(String, egui::Rect)>) {
        match shape {
            egui::Shape::Text(t) => {
                found.push((
                    t.galley.text().to_owned(),
                    t.galley.rect.translate(t.pos.to_vec2()),
                ));
            }
            egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, found)),
            _ => {}
        }
    }
    for clipped in &out.shapes {
        walk(&clipped.shape, &mut found);
    }
    found
}

fn click_text(app: &mut SimpleSimApp, ctx: &egui::Context, label: &str) {
    let frame = help_frame(app, ctx, Vec::new());
    let at = frame
        .iter()
        .find(|(text, _)| text == label)
        .unwrap_or_else(|| panic!("\"{label}\" is not drawn"))
        .1
        .center();
    let press = |pressed| egui::Event::PointerButton {
        pos: at,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    help_frame(app, ctx, vec![egui::Event::PointerMoved(at)]);
    help_frame(app, ctx, vec![press(true)]);
    help_frame(app, ctx, vec![press(false)]);
}

fn all_text(frame: &[(String, egui::Rect)]) -> String {
    frame
        .iter()
        .map(|(t, _)| t.as_str())
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn a_click_on_about_simplesim_shows_the_version_and_the_licence_list() {
    let mut app = SimpleSimApp::with_settings(UiSettings::default());
    let ctx = egui::Context::default();
    app.open_help("supports");
    for _ in 0..3 {
        help_frame(&mut app, &ctx, Vec::new());
    }
    assert!(!app.help.shows_about());
    let before = all_text(&help_frame(&mut app, &ctx, Vec::new()));
    assert!(!before.contains("Third-party licences"), "{before}");
    click_text(&mut app, &ctx, "About SimpleSim");
    assert!(app.help.shows_about());
    let mut text = String::new();
    for _ in 0..3 {
        text = all_text(&help_frame(&mut app, &ctx, Vec::new()));
    }
    assert!(
        text.contains(&format!("Version {}", env!("CARGO_PKG_VERSION"))),
        "{text}"
    );
    assert!(text.contains("Built on 20"), "{text}");
    assert!(text.contains("GNU General Public License"), "{text}");
    assert!(text.contains(crate::about::SOURCE_URL), "{text}");
    assert!(text.contains("Gmsh"), "{text}");
    // A crate that is in the list because the window needs it.
    assert!(text.contains("\negui 0."), "{text}");
    assert!(text.contains("Licence: MIT"), "{text}");
}

#[test]
fn a_page_in_the_list_leaves_the_about_entry() {
    let mut app = SimpleSimApp::with_settings(UiSettings::default());
    let ctx = egui::Context::default();
    app.open_help("supports");
    for _ in 0..3 {
        help_frame(&mut app, &ctx, Vec::new());
    }
    click_text(&mut app, &ctx, "About SimpleSim");
    assert!(app.help.shows_about());
    click_text(&mut app, &ctx, "Loads");
    assert!(!app.help.shows_about());
    assert_eq!(app.help.page(), "loads");
}

#[test]
fn the_about_search_box_narrows_the_list() {
    let mut app = SimpleSimApp::with_settings(UiSettings::default());
    let ctx = egui::Context::default();
    app.help.open_about();
    for _ in 0..3 {
        help_frame(&mut app, &ctx, Vec::new());
    }
    app.help.about_state_mut().set_filter("faer");
    let text = all_text(&help_frame(&mut app, &ctx, Vec::new()));
    assert!(text.contains("faer "), "{text}");
    assert!(!text.contains("\negui 0."), "{text}");
    assert!(!text.contains("\nserde 1."), "{text}");
}

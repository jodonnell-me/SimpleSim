//! Guard: the window library must be built with its clipboard part, or every Copy button
//! (Ask AI about this, the Agent tab's settings line, Measure, picked points) silently does
//! nothing in the real app. Owner decision 2026-12-19.

#[test]
fn the_window_library_is_built_with_the_clipboard() {
    let manifest = include_str!("../../../Cargo.toml");
    let eframe = manifest
        .lines()
        .find(|line| line.trim_start().starts_with("eframe ="))
        .unwrap_or_default();
    assert!(
        eframe.contains("\"clipboard\""),
        "eframe needs its \"clipboard\" feature: {eframe}"
    );
}

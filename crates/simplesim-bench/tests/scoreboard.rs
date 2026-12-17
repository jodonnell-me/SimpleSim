//! The scoreboard snapshot (issue #40): a fixed results file gives exactly the stored
//! Markdown, and a version 1 results file still reads and renders (issue #40).
#![allow(clippy::unwrap_used, clippy::expect_used)]

use simplesim_bench::cli::read_json;
use simplesim_bench::run::SCHEMA_VERSION;
use simplesim_bench::scoreboard::render;
use std::path::PathBuf;

fn data(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("data")
        .join(name)
}

#[test]
fn a_fixed_report_gives_the_stored_scoreboard() {
    let report = read_json(&data("scoreboard_input.json")).unwrap();
    assert_eq!(report.schema_version, SCHEMA_VERSION);
    let text = render(std::slice::from_ref(&report));
    // Same input, same output: nothing else is read from the machine.
    assert_eq!(text, render(&[report]));
    let expected = std::fs::read_to_string(data("scoreboard_expected.md")).unwrap();
    // Git may check the file out with Windows line endings.
    let expected = expected.replace("\r\n", "\n");
    assert_eq!(
        text, expected,
        "the scoreboard changed; if the change is intended, regenerate tests/data/scoreboard_expected.md"
    );
}

#[test]
fn a_version_1_report_still_reads_and_renders() {
    let report = read_json(&data("results_v1.json")).unwrap();
    assert_eq!(report.schema_version, 1);
    assert!(report.info.is_none() && report.speed.is_empty());
    let text = render(&[report]);
    // Without run information the header says so, and the optional sections are absent.
    assert!(
        text.contains("| pr | unknown | unknown | unknown | 0.1.0 |"),
        "{text}"
    );
    assert!(!text.contains("## Speed") && !text.contains("## Draft mesh against"));
    assert!(
        text.contains(
            "| cantilever | tip deflection (UZ) | -0.500000 mm |  | - | - | 0.10 % | - | ✓ |"
        ),
        "{text}"
    );
}

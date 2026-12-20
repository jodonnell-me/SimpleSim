//! File format version 8 (issue #306 review): each design study table row keeps the
//! fingerprint of the base study's inputs it was run from, so a table whose study changed
//! afterwards reads as out of date. A version 7 file has no fingerprints.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use simplesim_core::design::RowState;
use simplesim_core::design_table::{current_inputs_hash, is_out_of_date, to_csv};
use simplesim_core::*;
use std::path::Path;

fn sample() -> Project {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/format_v7_sample.ssim");
    file::open(&path).unwrap()
}

#[test]
fn format_v7_sample_opens_and_its_table_reads_as_out_of_date() {
    const { assert!(FORMAT_VERSION >= 8) };
    let raw: serde_json::Value = {
        let bytes = std::fs::read(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/format_v7_sample.ssim"),
        )
        .unwrap();
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
        serde_json::from_reader(zip.by_name("project.json").unwrap()).unwrap()
    };
    assert_eq!(raw["format_version"], 7);
    let p = sample();
    assert_eq!(p.format_version, FORMAT_VERSION);
    let ds = &p.design_studies[0];
    assert_eq!(ds.table.len(), 3);
    assert_eq!(ds.table[0].state, RowState::Done);
    assert!(ds.table.iter().all(|r| r.inputs_hash.is_none()));
    assert!(is_out_of_date(&p, ds), "no fingerprint means out of date");
    let csv = to_csv(&p, ds, DisplayUnits::MmNMpa);
    assert!(csv.contains("Done (out of date)"), "{csv}");
    // Saves as the current version and reopens equal.
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("v8.ssim");
    file::save(&p, &out).unwrap();
    let back = file::open(&out).unwrap();
    assert_eq!(back, p);
    assert_eq!(back.format_version, FORMAT_VERSION);
}

#[test]
fn a_row_keeps_its_fingerprint_and_editing_the_varied_load_makes_the_table_out_of_date() {
    let p = sample();
    let ds = p.design_studies[0].clone();
    let hash = current_inputs_hash(&p, &ds).unwrap();
    let mut s = Session::new(p);
    for i in 0..2 {
        let mut row = ds.table[i].clone();
        row.inputs_hash = Some(hash.clone());
        s.apply(Command::RecordDesignRow {
            id: ds.id,
            index: i,
            row,
        })
        .unwrap();
    }
    let fresh = s.project().design_study(ds.id).unwrap().clone();
    assert!(!is_out_of_date(s.project(), &fresh));
    assert!(!to_csv(s.project(), &fresh, DisplayUnits::MmNMpa).contains("out of date"));
    // Saved and reopened, the fingerprints are still there.
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("v8.ssim");
    file::save(s.project(), &out).unwrap();
    let back = file::open(&out).unwrap();
    assert_eq!(
        back.design_studies[0].table[0].inputs_hash.as_deref(),
        Some(hash.as_str())
    );
    assert!(!is_out_of_date(&back, &back.design_studies[0]));
    // Edit the load the design study varies: the table is now from before a change.
    let simplesim_core::design::DesignParameter::Load { load, .. } = fresh.parameter else {
        panic!("a load setting");
    };
    let study = s.project().study(fresh.study).unwrap().clone();
    let old = s
        .project()
        .load_cell(study.load_cell)
        .unwrap()
        .loads
        .iter()
        .find(|l| l.id == load)
        .unwrap()
        .clone();
    let LoadKind::Force { distribution, .. } = old.kind.clone() else {
        panic!("a force");
    };
    s.apply(Command::UpdateLoad {
        id: load,
        name: old.name.clone(),
        target: old.target.clone(),
        kind: LoadKind::Force {
            direction: ForceDirection::Vector {
                force: Vec3::new(0.0, 0.0, 999.0),
                system: None,
            },
            distribution,
        },
    })
    .unwrap();
    let after = s.project().design_study(ds.id).unwrap();
    assert!(is_out_of_date(s.project(), after));
    assert!(to_csv(s.project(), after, DisplayUnits::MmNMpa).contains("Done (out of date)"));
    // Undo brings it back.
    s.undo();
    assert!(!is_out_of_date(
        s.project(),
        s.project().design_study(ds.id).unwrap()
    ));
}

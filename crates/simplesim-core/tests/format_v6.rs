//! Acceptance tests for file format version 6 (issue #275): the recorded direction and
//! colour of links between study cells (`Project::links`), with undo/redo, save and open,
//! and the stable rule for files of version 5.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use simplesim_core::links::{COLOUR_COUNT, link_of};
use simplesim_core::*;
use std::path::Path;

fn face(id: u32) -> Face {
    Face {
        id: FaceId(id),
        kind: FaceKind::Plane,
        area: 100.0,
        centroid: Vec3::new(id as f64, 0.0, 0.0),
        normal: Some(Vec3::new(0.0, 0.0, 1.0)),
        axis: None,
        radius: None,
        fingerprint: format!("plane-{id}"),
    }
}

/// One part, three 3D studies A, B, C (each with its own cells; geometry shared).
fn world() -> (Session, Vec<StudyId>) {
    let mut s = Session::new(Project::new("Links"));
    let part = PartId(
        s.apply(Command::AddPart {
            name: "Bracket".into(),
            step: StepFile::new("bracket.step", b"x".to_vec()),
            faces: vec![face(1), face(2)],
            edges: Vec::new(),
        })
        .unwrap()
        .created[0],
    );
    let ids = ["A", "B", "C"]
        .iter()
        .map(|n| {
            StudyId(
                s.apply(Command::NewStudy {
                    name: (*n).into(),
                    dimension: Dimension::Solid3d,
                    part: Some(part),
                    section: None,
                })
                .unwrap()
                .created[0],
            )
        })
        .collect();
    (s, ids)
}

fn link(from: StudyId, to: StudyId, cell: CellKind) -> Command {
    Command::LinkCell {
        from_study: from,
        to_study: to,
        cell,
    }
}

fn links_of(p: &Project, cell: CellKind) -> Vec<(StudyId, StudyId)> {
    p.links
        .iter()
        .filter(|l| l.cell == cell)
        .map(|l| (l.from, l.to))
        .collect()
}

#[test]
fn shared_geometry_of_new_studies_follows_the_stable_rule() {
    let (s, ids) = world();
    let p = s.project();
    // Three studies on one part share the geometry: A -> B, B -> C (study order).
    assert_eq!(
        links_of(p, CellKind::Geometry),
        vec![(ids[0], ids[1]), (ids[1], ids[2])]
    );
    assert!(links_of(p, CellKind::Material).is_empty());
}

#[test]
fn linking_records_the_direction_given_and_undo_redo_keep_it() {
    let (mut s, ids) = world();
    let before = s.project().links.clone();
    // Dragged from C, dropped on A: the arrow points C -> A, not by study order.
    let outcome = s.apply(link(ids[2], ids[0], CellKind::Material)).unwrap();
    // The undo label reads in the arrow's direction.
    assert_eq!(
        outcome.description,
        "Link the material of study 'C' to study 'A'"
    );
    let after = s.project().links.clone();
    assert_eq!(
        links_of(s.project(), CellKind::Material),
        vec![(ids[2], ids[0])]
    );
    let l = link_of(s.project(), ids[0], CellKind::Material).unwrap();
    assert_eq!((l.from, l.to), (ids[2], ids[0]));
    // The cell it came from shows the same link.
    assert_eq!(link_of(s.project(), ids[2], CellKind::Material), Some(l));
    assert_eq!(link_of(s.project(), ids[1], CellKind::Material), None);
    s.undo().unwrap();
    assert_eq!(s.project().links, before);
    s.redo().unwrap();
    assert_eq!(s.project().links, after);
}

#[test]
fn a_link_keeps_its_colour_when_another_link_is_removed() {
    let (mut s, ids) = world();
    s.apply(link(ids[0], ids[1], CellKind::Material)).unwrap();
    s.apply(link(ids[0], ids[2], CellKind::Mesh)).unwrap();
    s.apply(link(ids[1], ids[2], CellKind::Loads)).unwrap();
    let colour = |p: &Project, cell| link_of(p, ids[2], cell).unwrap().colour;
    let mesh = colour(s.project(), CellKind::Mesh);
    let loads = colour(s.project(), CellKind::Loads);
    // Every link has its own colour while there are enough colours.
    let mut all: Vec<u8> = s.project().links.iter().map(|l| l.colour).collect();
    all.sort_unstable();
    all.dedup();
    assert_eq!(all.len(), s.project().links.len());
    assert!(all.iter().all(|c| *c < COLOUR_COUNT));
    s.apply(Command::UnlinkCell {
        study: ids[1],
        cell: CellKind::Material,
    })
    .unwrap();
    assert!(links_of(s.project(), CellKind::Material).is_empty());
    assert_eq!(colour(s.project(), CellKind::Mesh), mesh);
    assert_eq!(colour(s.project(), CellKind::Loads), loads);
    // A new link reuses the freed colour, not one in use.
    let freed: Vec<u8> = (0..COLOUR_COUNT)
        .filter(|c| !s.project().links.iter().any(|l| l.colour == *c))
        .collect();
    s.apply(link(ids[2], ids[0], CellKind::Fixtures)).unwrap();
    let new = link_of(s.project(), ids[0], CellKind::Fixtures).unwrap();
    assert_eq!(new.colour, freed[0]);
}

#[test]
fn deleting_a_study_or_copying_over_a_link_drops_it() {
    let (mut s, ids) = world();
    s.apply(link(ids[0], ids[1], CellKind::Material)).unwrap();
    s.apply(link(ids[0], ids[2], CellKind::Loads)).unwrap();
    s.apply(Command::CopyCell {
        from_study: ids[1],
        to_study: ids[0],
        cell: CellKind::Loads,
    })
    .unwrap();
    // A got its own copy of B's loads: A and C no longer share loads.
    assert!(links_of(s.project(), CellKind::Loads).is_empty());
    s.apply(Command::Delete { id: ids[1].0 }).unwrap();
    let p = s.project();
    assert!(links_of(p, CellKind::Material).is_empty());
    assert_eq!(links_of(p, CellKind::Geometry), vec![(ids[0], ids[2])]);
    assert!(
        p.links
            .iter()
            .all(|l| p.study(l.from).is_some() && p.study(l.to).is_some())
    );
}

#[test]
fn links_round_trip_through_a_file() {
    let (mut s, ids) = world();
    s.apply(link(ids[2], ids[1], CellKind::Material)).unwrap();
    s.apply(link(ids[1], ids[0], CellKind::Mesh)).unwrap();
    let bytes = file::to_bytes(s.project()).unwrap();
    let back = file::from_bytes(&bytes).unwrap();
    assert_eq!(back.links, s.project().links);
    assert_eq!(&back, s.project());
}

#[test]
fn format_v5_sample_opens_with_the_stable_rule() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/format_v5_sample.ssim");
    let p = file::open(&path).unwrap();
    const { assert!(FORMAT_VERSION >= 6) };
    assert_eq!(p.format_version, FORMAT_VERSION);
    assert_eq!(p.name, "Format 5 sample");
    let ids: Vec<StudyId> = p.studies.iter().map(|s| s.id).collect();
    assert_eq!(
        p.studies
            .iter()
            .map(|s| s.name.as_str())
            .collect::<Vec<_>>(),
        ["A", "B", "C"]
    );
    // In the file the material was dragged from C onto A and B, and the fixtures from C
    // onto B, but a version 5 file did not record that. The stable rule takes the studies
    // in order and links each from the one before it.
    assert_eq!(
        links_of(&p, CellKind::Geometry),
        vec![(ids[0], ids[1]), (ids[1], ids[2])]
    );
    assert_eq!(
        links_of(&p, CellKind::Material),
        vec![(ids[0], ids[1]), (ids[1], ids[2])]
    );
    assert_eq!(links_of(&p, CellKind::Fixtures), vec![(ids[1], ids[2])]);
    assert!(links_of(&p, CellKind::Mesh).is_empty());
    assert!(links_of(&p, CellKind::Loads).is_empty());
    // Colours in the order the rule made them: Geometry, Material, then Fixtures.
    let colours: Vec<u8> = p.links.iter().map(|l| l.colour).collect();
    assert_eq!(colours, [0, 1, 2, 3, 4]);
    // The sharing itself is unchanged.
    assert_eq!(p.studies[0].material_cell, p.studies[2].material_cell);
    assert_eq!(p.studies[1].fixture_cell, p.studies[2].fixture_cell);
    assert_ne!(p.studies[0].fixture_cell, p.studies[1].fixture_cell);
    assert!(p.validate().is_empty(), "{:?}", p.validate());
    // Saved again it is a version 6 file with the links written out, and opens equal.
    let saved = file::to_bytes(&p).unwrap();
    let back = file::from_bytes(&saved).unwrap();
    assert_eq!(back, p);
}

#[test]
fn a_version_5_project_json_gets_an_empty_list_then_the_rule() {
    // The migration step alone: a v5 project without `links` gains the field.
    let (s, _) = world();
    let mut value = serde_json::to_value(s.project()).unwrap();
    let obj = value.as_object_mut().unwrap();
    obj.remove("links");
    obj.insert("format_version".into(), 5.into());
    let mut zipped = Vec::new();
    {
        let mut w = zip::ZipWriter::new(std::io::Cursor::new(&mut zipped));
        let opts = zip::write::SimpleFileOptions::default();
        w.start_file("project.json", opts).unwrap();
        std::io::Write::write_all(&mut w, serde_json::to_string(&value).unwrap().as_bytes())
            .unwrap();
        for part in &s.project().parts {
            w.start_file(format!("parts/{}.step", part.id.0), opts)
                .unwrap();
            std::io::Write::write_all(&mut w, &part.step.bytes).unwrap();
        }
        w.finish().unwrap();
    }
    let p = file::from_bytes(&zipped).unwrap();
    assert_eq!(p.format_version, FORMAT_VERSION);
    assert_eq!(p.links, s.project().links);
}

#[test]
fn a_version_6_file_keeps_its_links_and_drops_only_ones_that_do_not_match() {
    let (mut s, ids) = world();
    s.apply(link(ids[2], ids[1], CellKind::Material)).unwrap();
    let mut p = s.project().clone();
    let good = p.links.clone();
    // A link between two studies that do not share their loads cannot be drawn.
    p.links.push(CellLink {
        cell: CellKind::Loads,
        from: ids[0],
        to: ids[1],
        colour: 7,
    });
    let back = file::from_bytes(&file::to_bytes(&p).unwrap()).unwrap();
    assert_eq!(back.links, good);
    // A version 6 file with no links at all keeps none (nothing is guessed).
    p.links.clear();
    let back = file::from_bytes(&file::to_bytes(&p).unwrap()).unwrap();
    assert!(back.links.is_empty());
}

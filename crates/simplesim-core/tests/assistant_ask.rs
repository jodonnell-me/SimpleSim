//! Acceptance tests for "Ask AI about this" (issue #194): the details, the data and the
//! ready-made question for set-up items, results, warnings and hot spots.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use simplesim_core::assistant_ask::{ask, plain, subject_of_item};
use simplesim_core::*;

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

/// A project: part bracket.step, study "Bracket", steel (yield 350 MPa), fixture 'Base'
/// on face 1, load 'Push' 750 N in -Z on face 2.
fn project() -> (Project, StudyId) {
    let mut s = Session::new(Project::new("Test"));
    s.apply(Command::AddPart {
        name: "Bracket part".into(),
        step: StepFile::new("bracket.step", b"STEP DATA".to_vec()),
        faces: vec![face(1), face(2), face(12)],
        edges: Vec::new(),
    })
    .unwrap();
    s.apply(Command::NewStudy {
        name: "Bracket".into(),
        dimension: Dimension::Solid3d,
        part: Some(PartId(1)),
        section: None,
    })
    .unwrap();
    let study = s.project().studies[0].id;
    let mut steel = materials::starter_materials()
        .into_iter()
        .next()
        .expect("a starter material");
    steel.name = "Steel AISI 1020".into();
    steel.yield_strength = Some(350.0);
    s.apply(Command::AddMaterial { material: steel }).unwrap();
    let material = s.project().materials.last().unwrap().id;
    s.apply(Command::SetStudyMaterial {
        study,
        material: Some(material),
    })
    .unwrap();
    s.apply(Command::AddFixture {
        study,
        name: "Base".into(),
        target: Target::Faces {
            part: PartId(1),
            faces: vec![FaceId(1)],
        },
        kind: FixtureKind::Fixed,
    })
    .unwrap();
    s.apply(Command::AddLoad {
        study,
        name: "Push".into(),
        target: Target::Faces {
            part: PartId(1),
            faces: vec![FaceId(2)],
        },
        kind: LoadKind::Force {
            direction: ForceDirection::Vector {
                force: Vec3::new(0.0, 0.0, -750.0),
                system: None,
            },
            distribution: ForceDistribution::Total,
        },
    })
    .unwrap();
    (s.project().clone(), study)
}

fn load_id(p: &Project) -> LoadId {
    p.load_cells
        .iter()
        .flat_map(|c| &c.loads)
        .next()
        .unwrap()
        .id
}

fn fos_spot() -> Spot {
    Spot {
        value: 0.8,
        value_text: "0.8".into(),
        lowest: true,
        point: [40.0, 0.0, 10.0],
        part: None,
        face: Some(FaceId(12)),
        edge: None,
        on_boundary: true,
    }
}

#[test]
fn a_load_gives_its_size_direction_and_face() {
    let (p, study) = project();
    let d = ask_details(&p, study, &AskSubject::Load(load_id(&p))).unwrap();
    assert_eq!(d.title, "Load 'Push' 750 N in -Z");
    assert_eq!(
        d.question,
        "Can you check load 'Push' (750 N in -Z) in my SimpleSim study 'Bracket'?"
    );
    assert!(
        d.details
            .contains("Load 'Push' 750 N in -Z on 1 face (face 2)")
    );
    // The load's number is in the data with its unit.
    assert_eq!(d.data["subject"]["kind"], "load");
    assert_eq!(
        d.data["subject"]["settings"]["force"]["magnitude"]["unit"],
        "N"
    );
    assert_eq!(
        d.data["subject"]["settings"]["force"]["magnitude"]["value"],
        750.0
    );
    assert_eq!(d.data["study"]["name"], "Bracket");
}

#[test]
fn a_fixture_says_what_it_does_and_where() {
    let (p, study) = project();
    let id = p
        .fixture_cells
        .iter()
        .flat_map(|c| &c.fixtures)
        .next()
        .unwrap()
        .id;
    let d = ask_details(&p, study, &AskSubject::Fixture(id)).unwrap();
    assert_eq!(d.title, "Fixture 'Base' fixed on 1 face (face 1)");
    assert!(d.question.starts_with("Can you check fixture 'Base'"));
    assert_eq!(d.data["subject"]["type"], "fixed");
    assert_eq!(d.data["subject"]["acts_on"]["face_ids"][0], 1);
    // subject_of_item finds both kinds from a work tree id.
    assert_eq!(subject_of_item(&p, id.0), Some(AskSubject::Fixture(id)));
    let l = load_id(&p);
    assert_eq!(subject_of_item(&p, l.0), Some(AskSubject::Load(l)));
    assert_eq!(subject_of_item(&p, 9999), None);
}

#[test]
fn results_ask_why_with_the_value_and_where_it_is() {
    let (p, study) = project();
    let subject = AskSubject::Results {
        field: "Factor of safety".into(),
        unit: String::new(),
        spot: Some(fos_spot()),
        warning: None,
    };
    let d = ask_details(&p, study, &subject).unwrap();
    assert_eq!(d.title, "Results: factor of safety 0.8, on face 12");
    assert_eq!(
        d.question,
        "Why is the factor of safety 0.8 in my SimpleSim study 'Bracket'?"
    );
    assert!(d.context.starts_with(
        "Part: bracket.step. Material: Steel AISI 1020 (yield 350 MPa). Lowest factor of safety 0.8 at (40, 0, 10) mm, on face 12."
    ));
    assert!(
        d.context
            .contains("Fixture 'Base' fixed on 1 face (face 1)")
    );
    assert!(
        d.context
            .contains("load 'Push' 750 N in -Z on 1 face (face 2)")
    );
    assert!(d.context.contains("Mesh: Draft (Tet4)."));
    let spot = &d.data["subject"]["value_to_watch"];
    assert_eq!(spot["face_id"], 12);
    assert_eq!(spot["point"]["unit"], "mm");
    assert_eq!(spot["point"]["z"], 10.0);
}

#[test]
fn the_clipboard_text_has_the_three_parts_of_the_mock_up() {
    let (p, study) = project();
    let mut assistant = Assistant::new();
    let subject = AskSubject::Results {
        field: "Factor of safety".into(),
        unit: String::new(),
        spot: Some(fos_spot()),
        warning: None,
    };
    let (id, text) = ask(&mut assistant, &p, study, &subject).unwrap();
    assert_eq!(id.to_string(), "q1");
    let parts: Vec<&str> = text.split("\n\n").collect();
    assert_eq!(parts.len(), 3);
    assert!(parts[0].starts_with("Why is the factor of safety 0.8"));
    assert!(parts[1].starts_with("Part: bracket.step."));
    assert_eq!(
        parts[2],
        "SimpleSim is connected: read item 'q1' in Questions for the AI for the details."
    );
    // The list entry carries the same details for the AI.
    let q = assistant.question(id).unwrap();
    assert_eq!(q.title, "Results: factor of safety 0.8, on face 12");
    assert!(q.details.contains("Study: 'Bracket'"));
    assert_eq!(q.data["subject"]["kind"], "results");
    let (id2, text2) = ask(&mut assistant, &p, study, &AskSubject::Mesh).unwrap();
    assert_eq!(id2.to_string(), "q2");
    assert!(text2.contains("read item 'q2'"));
}

#[test]
fn a_warning_asks_what_it_means() {
    let (p, study) = project();
    let subject = AskSubject::Warning {
        text: "Forces do not balance (0.5 %).".into(),
    };
    let d = ask_details(&p, study, &subject).unwrap();
    assert_eq!(
        d.question,
        "SimpleSim shows this warning: Forces do not balance (0.5 %). What does it mean and what should I change?"
    );
    assert_eq!(d.title, "Warning: Forces do not balance (0.5 %)");
    assert_eq!(d.data["subject"]["kind"], "warning");
    assert!(ask_details(&p, study, &AskSubject::Warning { text: "  ".into() }).is_none());
}

#[test]
fn a_hot_spot_names_its_rank_value_and_place() {
    let (p, study) = project();
    let subject = AskSubject::HotSpot {
        field: "Von Mises stress".into(),
        unit: "MPa".into(),
        rank: 2,
        spot: Spot {
            value: 250.0,
            value_text: "250 MPa".into(),
            lowest: false,
            point: [1.0, 2.0, 3.0],
            part: None,
            face: Some(FaceId(1)),
            edge: None,
            on_boundary: false,
        },
    };
    let d = ask_details(&p, study, &subject).unwrap();
    assert_eq!(
        d.title,
        "Hot spot 2: von Mises stress 250 MPa, inside, nearest face 1"
    );
    assert!(d.question.contains("hot spot 2"));
    assert!(d.question.contains("250 MPa"));
    assert_eq!(d.data["subject"]["rank"], 2);
    assert_eq!(d.data["subject"]["spot"]["unit"], "MPa");
    assert_eq!(d.data["subject"]["spot"]["on_boundary"], false);
}

#[test]
fn numbers_follow_the_display_units() {
    let (mut p, study) = project();
    p.display_units = DisplayUnits::Ips;
    let d = ask_details(&p, study, &AskSubject::Load(load_id(&p))).unwrap();
    // 750 N is 168.607 lbf.
    assert!(d.title.contains("lbf"), "{}", d.title);
    assert!(d.title.contains("168.607"), "{}", d.title);
    assert!(!d.title.contains(" N "));
    assert!(d.context.contains("168.607 lbf"));
    assert_eq!(
        d.data["subject"]["settings"]["force"]["magnitude"]["unit"],
        "lbf"
    );
    assert_eq!(d.data["subject"]["display_units"]["length"], "in");
    // The material's yield is in psi: 350 MPa = 50763 psi.
    assert!(d.context.contains("yield 50763.2 psi"), "{}", d.context);
}

#[test]
fn a_tiny_value_is_never_written_as_zero() {
    assert_eq!(plain(0.0), "0");
    assert_eq!(plain(1.23e-7), "1.23e-7");
    assert_eq!(plain(0.00012), "0.00012");
    assert_eq!(plain(750.0), "750");
    assert_eq!(plain(2.5), "2.5");
    // And through a whole load: 1e-6 N stays visible.
    let (mut p, study) = project();
    let id = load_id(&p);
    for cell in &mut p.load_cells {
        for l in &mut cell.loads {
            if l.id == id {
                l.kind = LoadKind::Force {
                    direction: ForceDirection::Vector {
                        force: Vec3::new(0.0, 0.0, -1e-6),
                        system: None,
                    },
                    distribution: ForceDistribution::Total,
                };
            }
        }
    }
    let d = ask_details(&p, study, &AskSubject::Load(id)).unwrap();
    assert!(
        d.title.contains("0.000001 N") || d.title.contains("1e-6 N"),
        "{}",
        d.title
    );
    assert!(!d.title.contains("0 N"));
}

#[test]
fn things_without_a_meaning_give_nothing() {
    let (p, study) = project();
    assert!(ask_details(&p, study, &AskSubject::Load(LoadId(9999))).is_none());
    assert!(ask_details(&p, StudyId(9999), &AskSubject::Part).is_none());
    let empty = Project::new("Empty");
    assert!(ask_details(&empty, StudyId(1), &AskSubject::Study).is_none());
    // A study without loads has no "Loads" entry.
    let mut p2 = p.clone();
    for c in &mut p2.load_cells {
        c.loads.clear();
    }
    assert!(ask_details(&p2, study, &AskSubject::Loads).is_none());
    assert!(ask_details(&p, study, &AskSubject::Loads).is_some());
}

#[test]
fn asking_does_not_change_the_project() {
    let (p, study) = project();
    let before = p.clone();
    let mut assistant = Assistant::new();
    for subject in [
        AskSubject::Part,
        AskSubject::Material,
        AskSubject::Fixtures,
        AskSubject::Loads,
        AskSubject::Mesh,
        AskSubject::Study,
    ] {
        assert!(ask(&mut assistant, &p, study, &subject).is_some());
    }
    assert_eq!(p, before);
    assert_eq!(assistant.questions().len(), 6);
}

#[test]
fn a_study_without_a_part_has_nothing_to_ask_about() {
    let mut s = Session::new(Project::new("Empty"));
    s.apply(Command::NewStudy {
        name: "Empty".into(),
        dimension: Dimension::Solid3d,
        part: None,
        section: None,
    })
    .unwrap();
    let study = s.project().studies[0].id;
    for subject in [AskSubject::Part, AskSubject::Mesh, AskSubject::Study] {
        assert!(ask_details(s.project(), study, &subject).is_none());
    }
}

fn stress_spot(value: f64, rank_text: &str) -> Spot {
    Spot {
        value,
        value_text: rank_text.into(),
        lowest: false,
        point: [25.4, 0.0, 50.8],
        part: None,
        face: Some(FaceId(1)),
        edge: None,
        on_boundary: true,
    }
}

#[test]
fn results_and_hot_spots_follow_the_display_units() {
    let (mut p, study) = project();
    let results = AskSubject::Results {
        field: "Von Mises stress".into(),
        unit: "MPa".into(),
        spot: Some(stress_spot(250.0, "250 MPa")),
        warning: None,
    };
    // In mm / N / MPa the value stays 250 MPa.
    let d = ask_details(&p, study, &results).unwrap();
    assert!(d.title.contains("250 MPa"), "{}", d.title);
    p.display_units = DisplayUnits::Ips;
    let d = ask_details(&p, study, &results).unwrap();
    // 250 MPa = 36259.4 psi (250 / 0.006894757), whole psi; the place in inches.
    assert!(d.title.contains("36259 psi"), "{}", d.title);
    assert!(!d.title.contains("MPa"), "{}", d.title);
    assert!(d.question.contains("36259 psi"), "{}", d.question);
    assert!(d.context.contains("(1, 0, 2) in"), "{}", d.context);
    let spot = &d.data["subject"]["value_to_watch"];
    assert_eq!(spot["unit"], "psi");
    let v = spot["value"].as_f64().unwrap();
    assert!((v - 36259.43).abs() < 0.5, "{v}");

    let hot = AskSubject::HotSpot {
        field: "Displacement (total)".into(),
        unit: "mm".into(),
        rank: 1,
        spot: stress_spot(2.54, "2.54 mm"),
    };
    let d = ask_details(&p, study, &hot).unwrap();
    assert!(d.title.contains("0.1 in"), "{}", d.title);
    assert_eq!(d.data["subject"]["spot"]["unit"], "in");
    let v = d.data["subject"]["spot"]["value"].as_f64().unwrap();
    assert!((v - 0.1).abs() < 1e-9, "{v}");

    // A tiny displacement is never written as 0.
    let tiny = AskSubject::HotSpot {
        field: "Displacement (total)".into(),
        unit: "mm".into(),
        rank: 1,
        spot: stress_spot(1.0e-9, "1e-9 mm"),
    };
    let d = ask_details(&p, study, &tiny).unwrap();
    assert!(d.title.contains("e-"), "{}", d.title);
}

#[test]
fn the_factor_of_safety_has_no_unit() {
    let (mut p, study) = project();
    p.display_units = DisplayUnits::Ips;
    let subject = AskSubject::Results {
        field: "Factor of safety".into(),
        unit: String::new(),
        spot: Some(fos_spot()),
        warning: None,
    };
    let d = ask_details(&p, study, &subject).unwrap();
    assert!(
        d.question.contains("factor of safety 0.8 in"),
        "{}",
        d.question
    );
    assert_eq!(d.data["subject"]["value_to_watch"]["unit"], "");
    assert_eq!(d.data["subject"]["value_to_watch"]["value"], 0.8);
}

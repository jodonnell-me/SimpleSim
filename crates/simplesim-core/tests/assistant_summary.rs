//! Tests of the one-line summaries of suggestions (issue #205).
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::time::Duration;

use simplesim_core::assistant_summary::number;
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

fn faces(list: &[u32]) -> Target {
    Target::Faces {
        part: PartId(1),
        faces: list.iter().map(|f| FaceId(*f)).collect(),
    }
}

fn force(n: f64) -> LoadKind {
    LoadKind::Force {
        direction: ForceDirection::Vector {
            force: Vec3::new(0.0, 0.0, -n),
            system: None,
        },
        distribution: ForceDistribution::Total,
    }
}

/// Part (faces 1-3) and study "Bracket"; the fixture "Base" (fixed, face 1) and the load
/// "Push" (500 N down, face 3).
fn base() -> (Session, StudyId, FixtureId, LoadId) {
    let mut s = Session::new(Project::new("Test"));
    s.apply(Command::AddPart {
        name: "Bracket part".into(),
        step: StepFile::new("bracket.step", b"STEP DATA".to_vec()),
        faces: vec![face(1), face(2), face(3)],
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
    let f = s
        .apply(Command::AddFixture {
            study,
            name: "Base".into(),
            target: faces(&[1]),
            kind: FixtureKind::Fixed,
        })
        .unwrap();
    let l = s
        .apply(Command::AddLoad {
            study,
            name: "Push".into(),
            target: faces(&[3]),
            kind: force(500.0),
        })
        .unwrap();
    (s, study, FixtureId(f.created[0]), LoadId(l.created[0]))
}

fn summary(s: &Session, commands: Vec<Command>) -> String {
    let mut a = Assistant::new();
    let id = a
        .propose(
            s.project(),
            None,
            "Because.".into(),
            SuggestedChange::Commands(commands),
            "claude".into(),
        )
        .unwrap();
    a.get(id).unwrap().summary.clone()
}

fn inch(s: &mut Session) {
    s.apply(Command::SetDisplayUnits {
        units: DisplayUnits::Ips,
    })
    .unwrap();
}

#[test]
fn numbers_are_short_and_never_round_to_zero() {
    assert_eq!(number(0.0), "0");
    assert_eq!(number(750.0), "750");
    assert_eq!(number(112.404), "112.4");
    assert_eq!(number(0.5), "0.5");
    assert_eq!(number(12345.6), "12346");
    assert_eq!(number(0.00004), "4e-5");
    assert_eq!(number(-2.0), "-2");
    assert_eq!(number(3.0e9), "3e9");
    assert_ne!(number(0.0004), "0");
}

#[test]
fn add_fixture_says_kind_and_faces() {
    let (s, study, ..) = base();
    let add = |kind, t: Target| Command::AddFixture {
        study,
        name: "N".into(),
        target: t,
        kind,
    };
    assert_eq!(
        summary(&s, vec![add(FixtureKind::Fixed, faces(&[2]))]),
        "Add fixture 'N': fixed, on 1 face"
    );
    assert_eq!(
        summary(&s, vec![add(FixtureKind::Roller, faces(&[1, 2]))]),
        "Add fixture 'N': roller, on 2 faces"
    );
    assert_eq!(
        summary(
            &s,
            vec![add(
                FixtureKind::Displacement {
                    x: Some(0.5),
                    y: None,
                    z: Some(0.0),
                    system: None
                },
                faces(&[2])
            )]
        ),
        "Add fixture 'N': prescribed displacement X 0.5 mm, Z 0 mm, on 1 face"
    );
    assert_eq!(
        summary(
            &s,
            vec![add(
                FixtureKind::Elastic {
                    stiffness_per_area: 50.0
                },
                faces(&[2])
            )]
        ),
        "Add fixture 'N': elastic support 50 N/mm³ per area, on 1 face"
    );
}

#[test]
fn a_fixture_on_a_face_group_names_the_group() {
    let (mut s, study, ..) = base();
    let g = s
        .apply(Command::AddFaceGroup {
            name: "Bottom".into(),
            part: PartId(1),
            faces: vec![FaceId(1), FaceId(2)],
        })
        .unwrap();
    let text = summary(
        &s,
        vec![Command::AddFixture {
            study,
            name: "G".into(),
            target: Target::FaceGroup {
                group: FaceGroupId(g.created[0]),
            },
            kind: FixtureKind::Fixed,
        }],
    );
    assert_eq!(
        text,
        "Add fixture 'G': fixed, on face group 'Bottom' (2 faces)"
    );
}

#[test]
fn update_fixture_says_old_and_new() {
    let (s, _, fixture, _) = base();
    let text = summary(
        &s,
        vec![Command::UpdateFixture {
            id: fixture,
            name: "Base".into(),
            target: faces(&[1, 2]),
            kind: FixtureKind::Roller,
        }],
    );
    assert_eq!(
        text,
        "Change fixture 'Base': fixed → roller, on 1 face → on 2 faces"
    );
}

#[test]
fn add_load_says_value_direction_and_faces() {
    let (s, study, ..) = base();
    let add = |kind| Command::AddLoad {
        study,
        name: "L".into(),
        target: faces(&[2]),
        kind,
    };
    assert_eq!(
        summary(&s, vec![add(force(1000.0))]),
        "Add load 'L': force 1000 N along -Z, on 1 face"
    );
    assert_eq!(
        summary(
            &s,
            vec![add(LoadKind::Pressure {
                value: simplesim_core::Magnitude::Value(2.0)
            })]
        ),
        "Add load 'L': pressure 2 MPa, on 1 face"
    );
    assert_eq!(
        summary(
            &s,
            vec![add(LoadKind::Pressure {
                value: simplesim_core::Magnitude::Value(0.0004)
            })]
        ),
        "Add load 'L': pressure 4e-4 MPa, on 1 face"
    );
    let text = summary(
        &s,
        vec![Command::AddLoad {
            study,
            name: "G".into(),
            target: Target::Body,
            kind: LoadKind::standard_gravity(),
        }],
    );
    assert!(
        text.starts_with("Add load 'G': gravity 9807 mm/s² along -Z, on the whole part"),
        "{text}"
    );
}

#[test]
fn a_changed_load_says_old_to_new_in_display_units() {
    let (s, _, _, load) = base();
    let update = |kind, t| Command::UpdateLoad {
        id: load,
        name: "Push".into(),
        target: t,
        kind,
    };
    assert_eq!(
        summary(&s, vec![update(force(750.0), faces(&[3]))]),
        "Change load 'Push': 500 N → 750 N"
    );
    // A change of direction is not hidden behind the same size.
    let turned = LoadKind::Force {
        direction: ForceDirection::Vector {
            force: Vec3::new(500.0, 0.0, 0.0),
            system: None,
        },
        distribution: ForceDistribution::Total,
    };
    assert_eq!(
        summary(&s, vec![update(turned, faces(&[3]))]),
        "Change load 'Push': force 500 N along -Z → force 500 N along +X"
    );
    assert_eq!(
        summary(&s, vec![update(force(500.0), faces(&[2, 3]))]),
        "Change load 'Push': on 1 face → on 2 faces"
    );
}

#[test]
fn inch_units_are_used_with_their_labels() {
    let (mut s, study, _, load) = base();
    inch(&mut s);
    assert_eq!(
        summary(
            &s,
            vec![Command::UpdateLoad {
                id: load,
                name: "Push".into(),
                target: faces(&[3]),
                kind: force(750.0),
            }]
        ),
        "Change load 'Push': 112.4 lbf → 168.6 lbf"
    );
    assert_eq!(
        summary(
            &s,
            vec![Command::AddLoad {
                study,
                name: "P".into(),
                target: faces(&[2]),
                kind: LoadKind::Pressure {
                    value: simplesim_core::Magnitude::Value(2.0)
                },
            }]
        ),
        "Add load 'P': pressure 290.1 psi, on 1 face"
    );
    let text = summary(
        &s,
        vec![Command::AddFixture {
            study,
            name: "D".into(),
            target: faces(&[2]),
            kind: FixtureKind::Displacement {
                x: Some(25.4),
                y: None,
                z: None,
                system: None,
            },
        }],
    );
    assert_eq!(
        text,
        "Add fixture 'D': prescribed displacement X 1 in, on 1 face"
    );
}

#[test]
fn removing_and_switching_off_name_the_object() {
    let (s, _, fixture, load) = base();
    assert_eq!(
        summary(&s, vec![Command::Delete { id: load.0 }]),
        "Remove load 'Push'"
    );
    assert_eq!(
        summary(&s, vec![Command::Delete { id: fixture.0 }]),
        "Remove fixture 'Base'"
    );
    assert_eq!(
        summary(
            &s,
            vec![Command::SetSuppressed {
                id: load.0,
                suppressed: true
            }]
        ),
        "Switch off load 'Push'"
    );
}

#[test]
fn material_changes_say_old_and_new() {
    let (mut s, study, ..) = base();
    let mats = materials::builtin_materials();
    let (steel, alu) = (mats[0].1.clone(), mats[1].1.clone());
    let a = s
        .apply(Command::AddMaterial {
            material: steel.clone(),
        })
        .unwrap();
    let b = s
        .apply(Command::AddMaterial {
            material: alu.clone(),
        })
        .unwrap();
    let (a, b) = (MaterialId(a.created[0]), MaterialId(b.created[0]));
    s.apply(Command::SetStudyMaterial {
        study,
        material: Some(a),
    })
    .unwrap();
    assert_eq!(
        summary(
            &s,
            vec![Command::SetStudyMaterial {
                study,
                material: Some(b)
            }]
        ),
        format!("Material of study 'Bracket': {} → {}", steel.name, alu.name)
    );
    let mut stiffer = s.project().material(a).unwrap().clone();
    stiffer.youngs_modulus *= 2.0;
    let text = summary(
        &s,
        vec![Command::UpdateMaterial {
            id: a,
            material: stiffer.clone(),
        }],
    );
    assert!(
        text.starts_with(&format!("Change material '{}': E ", steel.name))
            && text.contains(&format!(
                "{} MPa → {} MPa",
                number(steel.youngs_modulus),
                number(stiffer.youngs_modulus)
            )),
        "{text}"
    );
}

#[test]
fn mesh_and_solver_settings_say_what_changes() {
    let (s, study, ..) = base();
    let text = summary(
        &s,
        vec![Command::SetMeshSettings {
            study,
            settings: MeshSettings {
                element: ElementOrder::Quadratic,
                size: MeshSize::Value { size: 2.0 },
                ..MeshSettings::default()
            },
        }],
    );
    assert_eq!(
        text,
        "Mesh settings of study 'Bracket': draft elements → high-quality elements, size automatic → 2 mm"
    );
    let text = summary(
        &s,
        vec![Command::SetSolverSettings {
            study,
            settings: SolverSettings {
                free_parts: FreeParts::SoftSprings,
            },
        }],
    );
    assert_eq!(
        text,
        "Parts without enough fixtures (study 'Bracket'): stop and say what is missing → add soft springs"
    );
}

#[test]
fn cells_and_duplicates_name_the_studies() {
    let (mut s, a, ..) = base();
    s.apply(Command::DuplicateStudy {
        study: a,
        name: "Second".into(),
    })
    .unwrap();
    let b = s.project().studies[1].id;
    assert_eq!(
        summary(
            &s,
            vec![Command::LinkCell {
                from_study: a,
                to_study: b,
                cell: CellKind::Loads
            }]
        ),
        "Make study 'Second' share the loads of study 'Bracket'"
    );
    assert_eq!(
        summary(
            &s,
            vec![Command::CopyCell {
                from_study: a,
                to_study: b,
                cell: CellKind::Fixtures
            }]
        ),
        "Give study 'Second' its own copy of the fixtures of study 'Bracket'"
    );
    assert_eq!(
        summary(
            &s,
            vec![Command::DuplicateStudy {
                study: a,
                name: "Third".into()
            }]
        ),
        "Duplicate study 'Bracket' as 'Third' (needs a run)"
    );
    s.apply(Command::LinkCell {
        from_study: a,
        to_study: b,
        cell: CellKind::Loads,
    })
    .unwrap();
    assert_eq!(
        summary(
            &s,
            vec![Command::UnlinkCell {
                study: b,
                cell: CellKind::Loads
            }]
        ),
        "Give study 'Second' its own copy of its shared loads"
    );
}

#[test]
fn several_commands_are_joined() {
    let (s, study, _, load) = base();
    let text = summary(
        &s,
        vec![
            Command::AddFixture {
                study,
                name: "Side".into(),
                target: faces(&[2]),
                kind: FixtureKind::Fixed,
            },
            Command::UpdateLoad {
                id: load,
                name: "Push".into(),
                target: faces(&[3]),
                kind: force(750.0),
            },
        ],
    );
    assert_eq!(
        text,
        "Add fixture 'Side': fixed, on 1 face; Change load 'Push': 500 N → 750 N"
    );
}

#[test]
fn a_run_has_the_time_when_known() {
    let (s, study, ..) = base();
    let run = |took| {
        let mut a = Assistant::new();
        let id = a
            .propose_timed(
                s.project(),
                None,
                "Ready.".into(),
                SuggestedChange::Run { study },
                "claude".into(),
                took,
            )
            .unwrap();
        a.get(id).unwrap().summary.clone()
    };
    assert_eq!(run(None), "Run study 'Bracket'");
    assert_eq!(
        run(Some(Duration::from_millis(3600))),
        "Run study 'Bracket' (about 4 s)"
    );
    assert_eq!(
        run(Some(Duration::from_millis(100))),
        "Run study 'Bracket' (about 1 s)"
    );
}

#[test]
fn the_ais_own_summary_joins_the_reason() {
    let (s, study, ..) = base();
    let mut a = Assistant::new();
    let id = a
        .propose(
            s.project(),
            Some("Hold the base".into()),
            "the part can slide in X".into(),
            SuggestedChange::Commands(vec![Command::AddFixture {
                study,
                name: "Base".into(),
                target: faces(&[2]),
                kind: FixtureKind::Fixed,
            }]),
            "claude".into(),
        )
        .unwrap();
    let sug = a.get(id).unwrap();
    assert_eq!(sug.summary, "Add fixture 'Base': fixed, on 1 face");
    assert_eq!(sug.reason, "Hold the base — the part can slide in X");
}

#[test]
fn a_small_real_change_is_never_hidden_behind_equal_looking_numbers() {
    let (mut s, study, fixture, load) = base();
    // Load: 1500 N → 1500.4 N (the same to four figures).
    s.apply(Command::UpdateLoad {
        id: load,
        name: "Push".into(),
        target: faces(&[3]),
        kind: force(1500.0),
    })
    .unwrap();
    assert_eq!(
        summary(
            &s,
            vec![Command::UpdateLoad {
                id: load,
                name: "Push".into(),
                target: faces(&[3]),
                kind: force(1500.4),
            }]
        ),
        "Change load 'Push': 1500 N → 1500.4 N"
    );
    // Fixture: a displacement of 0.5 mm → 0.50004 mm.
    s.apply(Command::UpdateFixture {
        id: fixture,
        name: "Base".into(),
        target: faces(&[1]),
        kind: FixtureKind::Displacement {
            x: Some(0.5),
            y: None,
            z: None,
            system: None,
        },
    })
    .unwrap();
    assert_eq!(
        summary(
            &s,
            vec![Command::UpdateFixture {
                id: fixture,
                name: "Base".into(),
                target: faces(&[1]),
                kind: FixtureKind::Displacement {
                    x: Some(0.50004),
                    y: None,
                    z: None,
                    system: None
                },
            }]
        ),
        "Change fixture 'Base': prescribed displacement X 0.5 mm → prescribed displacement X 0.50004 mm"
    );
    // Mesh size: 2 mm → 2.00001 mm.
    let mesh = |size| MeshSettings {
        size: MeshSize::Value { size },
        ..MeshSettings::default()
    };
    s.apply(Command::SetMeshSettings {
        study,
        settings: mesh(2.0),
    })
    .unwrap();
    assert_eq!(
        summary(
            &s,
            vec![Command::SetMeshSettings {
                study,
                settings: mesh(2.00001)
            }]
        ),
        "Mesh settings of study 'Bracket': size 2 mm → 2.00001 mm"
    );
    // The same in inches.
    inch(&mut s);
    let text = summary(
        &s,
        vec![Command::SetMeshSettings {
            study,
            settings: mesh(2.00001),
        }],
    );
    assert!(
        text.contains("size 0.07874") && text.contains(" → "),
        "{text}"
    );
    let (a, b) = text.split_once(" → ").unwrap();
    assert_ne!(a.rsplit(' ').nth(1), b.split(' ').next(), "{text}");
}

#[test]
fn a_small_material_change_shows_both_values() {
    let (mut s, ..) = base();
    let steel = materials::builtin_materials()[0].1.clone();
    let id = MaterialId(
        s.apply(Command::AddMaterial { material: steel })
            .unwrap()
            .created[0],
    );
    let mut m = s.project().material(id).unwrap().clone();
    m.youngs_modulus = 210_000.0;
    s.apply(Command::UpdateMaterial {
        id,
        material: m.clone(),
    })
    .unwrap();
    m.youngs_modulus = 210_000.4;
    m.poisson_ratio = s.project().material(id).unwrap().poisson_ratio + 0.00001;
    let text = summary(&s, vec![Command::UpdateMaterial { id, material: m }]);
    assert!(text.contains("E 210000 MPa → 210000.4 MPa"), "{text}");
    assert!(text.contains("Poisson's ratio "), "{text}");
    let ratio = text.split("Poisson's ratio ").nth(1).unwrap();
    let (a, b) = ratio.split_once(" → ").unwrap();
    assert_ne!(a, b, "{text}");
}

#[test]
fn a_mesh_command_that_changes_nothing_listed_has_no_dangling_colon() {
    let (s, study, ..) = base();
    let same = s
        .project()
        .mesh_cell(s.project().study(study).unwrap().mesh_cell)
        .unwrap()
        .settings
        .clone();
    let text = summary(
        &s,
        vec![Command::SetMeshSettings {
            study,
            settings: same,
        }],
    );
    assert_eq!(text, "Mesh settings of study 'Bracket': other mesh values");
}

#[test]
fn a_change_of_how_a_force_is_shared_is_said() {
    let (s, _, _, load) = base();
    // Same name, faces, direction and size: only the sharing of a total over faces differs.
    let text = summary(
        &s,
        vec![Command::UpdateLoad {
            id: load,
            name: "Push".into(),
            target: faces(&[3]),
            kind: LoadKind::Force {
                direction: ForceDirection::Vector {
                    force: Vec3::new(0.0, 0.0, -500.0),
                    system: None,
                },
                distribution: ForceDistribution::PerFace,
            },
        }],
    );
    assert_eq!(
        text,
        "Change load 'Push': force 500 N along -Z → force 500 N along -Z, per face"
    );
}

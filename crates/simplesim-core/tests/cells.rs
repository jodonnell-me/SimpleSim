//! Cell link / copy rules, summaries and Duplicate study (issue #140).
#![allow(clippy::unwrap_used, clippy::expect_used)]

use simplesim_core::cells::{cell_summary, link_check, shared_with};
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

fn edge(id: u32) -> SectionEdge {
    SectionEdge {
        id: EdgeId(id),
        kind: EdgeKind::Line,
        length: 10.0,
        start: Vec3::new(0.0, 0.0, 0.0),
        end: Vec3::new(10.0, 0.0, 0.0),
        midpoint: Vec3::new(5.0, 0.0, 0.0),
        fingerprint: format!("e{id}"),
    }
}

fn steel() -> Material {
    Material {
        orthotropic: None,
        id: MaterialId(0),
        name: "Steel AISI 1020".into(),
        youngs_modulus: 200_000.0,
        poisson_ratio: 0.3,
        density: 7.85e-9,
        yield_strength: Some(250.0),
        ultimate_strength: None,
        compressive_strength: None,
        notes: String::new(),
        source: MaterialSource::User,
    }
}

fn two_d(name: &str, dimension: Dimension, axis: Option<Axis>) -> Command {
    Command::NewStudy2d {
        name: name.into(),
        dimension,
        part: PartId(1),
        section_name: format!("Shape of {name}"),
        source: SectionSource::Plane {
            origin: Vec3::default(),
            normal: Vec3::new(0.0, 0.0, 1.0),
        },
        axes: InPlaneAxes {
            u: Vec3::new(1.0, 0.0, 0.0),
            v: Vec3::new(0.0, 1.0, 0.0),
        },
        axis,
        edges: vec![edge(1), edge(2)],
    }
}

struct W {
    s: Session,
    a: StudyId,
    b: StudyId,
    p: StudyId,
    q: StudyId,
}

/// Part 1 (bracket.step), steel, 3D studies A and B, plane-strain studies P and Q, each
/// with its own section.
fn world() -> W {
    let mut s = Session::new(Project::new("T"));
    s.apply(Command::AddPart {
        name: "Bracket".into(),
        step: StepFile::new("bracket.step", b"x".to_vec()),
        faces: vec![face(1), face(2)],
        edges: Vec::new(),
    })
    .unwrap();
    s.apply(Command::AddMaterial { material: steel() }).unwrap();
    let mut id = |c: Command| StudyId(s.apply(c).unwrap().created[0]);
    let a = id(Command::NewStudy {
        name: "A".into(),
        dimension: Dimension::Solid3d,
        part: Some(PartId(1)),
        section: None,
    });
    let b = id(Command::NewStudy {
        name: "B".into(),
        dimension: Dimension::Solid3d,
        part: Some(PartId(1)),
        section: None,
    });
    let p = StudyId(
        s.apply(two_d("P", Dimension::PlaneStrain, None))
            .unwrap()
            .created[1],
    );
    let q = StudyId(
        s.apply(two_d("Q", Dimension::PlaneStrain, None))
            .unwrap()
            .created[1],
    );
    W { s, a, b, p, q }
}

fn link(from: StudyId, to: StudyId, cell: CellKind) -> Command {
    Command::LinkCell {
        from_study: from,
        to_study: to,
        cell,
    }
}

fn refused(s: &mut Session, cmd: Command, expect: &str) {
    let before = s.project().clone();
    let depth = s.history().count();
    let err = s.apply(cmd).expect_err("should be refused").to_string();
    assert!(err.contains(expect), "message was: {err}");
    assert_eq!(s.project(), &before);
    assert_eq!(s.history().count(), depth);
}

fn edge_fixture(study: StudyId, section: SectionId) -> Command {
    Command::AddFixture {
        study,
        name: "Wall".into(),
        target: Target::Edges {
            section,
            edges: vec![EdgeId(1)],
        },
        kind: FixtureKind::Fixed,
    }
}

fn section_of(p: &Project, s: StudyId) -> SectionId {
    p.study(s).unwrap().section.unwrap()
}

#[test]
fn material_links_3d_to_2d_other_cells_are_refused() {
    let mut w = world();
    w.s.apply(Command::SetStudyMaterial {
        study: w.a,
        material: Some(MaterialId(2)),
    })
    .unwrap();
    w.s.apply(link(w.a, w.p, CellKind::Material)).unwrap();
    assert_eq!(
        w.s.project().study(w.a).unwrap().material_cell,
        w.s.project().study(w.p).unwrap().material_cell
    );
    assert!(w.s.project().validate().is_empty());
    let only = "Only the material can be shared between a 3D study and a 2D study.";
    refused(&mut w.s, link(w.a, w.p, CellKind::Geometry), only);
    refused(&mut w.s, link(w.p, w.a, CellKind::Mesh), only);
    refused(
        &mut w.s,
        link(w.a, w.p, CellKind::Fixtures),
        "Fixtures on faces cannot go to a 2D study \u{2014} 2D studies use edges.",
    );
    refused(
        &mut w.s,
        Command::CopyCell {
            from_study: w.p,
            to_study: w.a,
            cell: CellKind::Loads,
        },
        "Loads on edges cannot go to a 3D study \u{2014} 3D studies use faces.",
    );
    assert!(link_check(w.s.project(), w.a, w.p, CellKind::Loads).is_err());
    assert!(link_check(w.s.project(), w.a, w.p, CellKind::Material).is_ok());
}

#[test]
fn two_d_fixtures_need_the_same_section() {
    let mut w = world();
    let sp = section_of(w.s.project(), w.p);
    w.s.apply(edge_fixture(w.p, sp)).unwrap();
    refused(
        &mut w.s,
        link(w.p, w.q, CellKind::Fixtures),
        "These fixtures are on another 2D shape. Link the Geometry first.",
    );
    // Link the geometry first: now the fixtures can follow.
    w.s.apply(link(w.p, w.q, CellKind::Geometry)).unwrap();
    w.s.apply(link(w.p, w.q, CellKind::Fixtures)).unwrap();
    assert!(w.s.project().validate().is_empty());
    assert_eq!(
        shared_with(w.s.project(), w.p, CellKind::Fixtures),
        vec![w.q]
    );
}

#[test]
fn two_d_geometry_link_sets_part_and_section_and_undo_restores() {
    let mut w = world();
    let before = w.s.project().clone();
    let sp = section_of(&before, w.p);
    w.s.apply(link(w.p, w.q, CellKind::Geometry)).unwrap();
    let q = w.s.project().study(w.q).unwrap();
    assert_eq!(q.section, Some(sp));
    assert_eq!(q.part, Some(PartId(1)));
    assert_eq!(q.status, StudyStatus::NeedsReRun);
    assert!(w.s.project().validate().is_empty());
    assert_eq!(
        shared_with(w.s.project(), w.p, CellKind::Geometry),
        vec![w.q]
    );
    w.s.undo().unwrap();
    assert_eq!(w.s.project(), &before);
}

#[test]
fn geometry_link_needs_a_symmetry_axis_for_axisymmetric() {
    let mut w = world();
    let axis = Axis {
        origin: Vec3::default(),
        direction: Vec3::new(0.0, 1.0, 0.0),
    };
    let r = StudyId(
        w.s.apply(two_d("R", Dimension::Axisymmetric, Some(axis)))
            .unwrap()
            .created[1],
    );
    refused(
        &mut w.s,
        link(w.p, r, CellKind::Geometry),
        "has no symmetry axis",
    );
    // The other way round is fine.
    w.s.apply(link(r, w.p, CellKind::Geometry)).unwrap();
    assert!(w.s.project().validate().is_empty());
}

#[test]
fn geometry_link_refused_when_own_fixtures_sit_on_the_old_shape() {
    let mut w = world();
    let sq = section_of(w.s.project(), w.q);
    w.s.apply(edge_fixture(w.q, sq)).unwrap();
    let err = link_check(w.s.project(), w.p, w.q, CellKind::Geometry).unwrap_err();
    assert!(
        err.contains(
            "'Q' has fixtures on edges of its own 2D shape. Link or copy its Fixtures, Loads and Mesh after the Geometry, or delete them first."
        ),
        "{err}"
    );
}

#[test]
fn copy_is_independent_link_is_shared() {
    let mut w = world();
    let f = |s: &mut Session, study| {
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
    };
    f(&mut w.s, w.a);
    w.s.apply(Command::CopyCell {
        from_study: w.a,
        to_study: w.b,
        cell: CellKind::Fixtures,
    })
    .unwrap();
    assert!(shared_with(w.s.project(), w.a, CellKind::Fixtures).is_empty());
    f(&mut w.s, w.a);
    let n = |w: &W, s| {
        let st = w.s.project().study(s).unwrap();
        w.s.project()
            .fixture_cell(st.fixture_cell)
            .unwrap()
            .fixtures
            .len()
    };
    assert_eq!((n(&w, w.a), n(&w, w.b)), (2, 1));

    // Link: both change, both need a re-run.
    w.s.apply(link(w.a, w.b, CellKind::Fixtures)).unwrap();
    let mut p = w.s.project().clone();
    for st in &mut p.studies {
        st.status = StudyStatus::UpToDate;
    }
    w.s = Session::new(p);
    f(&mut w.s, w.b);
    assert_eq!((n(&w, w.a), n(&w, w.b)), (3, 3));
    for id in [w.a, w.b] {
        assert_eq!(
            w.s.project().study(id).unwrap().status,
            StudyStatus::NeedsReRun
        );
    }
}

#[test]
fn unlink_gives_own_copy_and_refuses_when_not_shared() {
    let mut w = world();
    refused(
        &mut w.s,
        Command::UnlinkCell {
            study: w.a,
            cell: CellKind::Loads,
        },
        "not linked",
    );
    w.s.apply(link(w.a, w.b, CellKind::Loads)).unwrap();
    assert_eq!(shared_with(w.s.project(), w.b, CellKind::Loads), vec![w.a]);
    w.s.apply(Command::UnlinkCell {
        study: w.b,
        cell: CellKind::Loads,
    })
    .unwrap();
    assert!(shared_with(w.s.project(), w.b, CellKind::Loads).is_empty());
    assert!(w.s.project().validate().is_empty());
}

#[test]
fn duplicate_study_copies_everything_in_one_step() {
    let mut w = world();
    let sp = section_of(w.s.project(), w.p);
    w.s.apply(edge_fixture(w.p, sp)).unwrap();
    w.s.apply(Command::SetStudyMaterial {
        study: w.a,
        material: Some(MaterialId(2)),
    })
    .unwrap();
    w.s.apply(link(w.a, w.p, CellKind::Material)).unwrap();
    let before = w.s.project().clone();
    let depth = w.s.history().count();
    let o =
        w.s.apply(Command::DuplicateStudy {
            study: w.p,
            name: "P copy".into(),
        })
        .unwrap();
    assert_eq!(w.s.history().count(), depth + 1);
    assert_eq!(o.created[0], before.next_id);
    let new = w.s.project().study(StudyId(o.created[0])).unwrap().clone();
    let old = w.s.project().study(w.p).unwrap().clone();
    assert_eq!(new.name, "P copy");
    assert_eq!(new.dimension, old.dimension);
    assert_eq!((new.part, new.section), (old.part, old.section));
    assert_eq!(new.status, StudyStatus::NeedsReRun);
    assert_ne!(new.material_cell, old.material_cell);
    assert_ne!(new.fixture_cell, old.fixture_cell);
    let nf =
        &w.s.project()
            .fixture_cell(new.fixture_cell)
            .unwrap()
            .fixtures;
    let of =
        &w.s.project()
            .fixture_cell(old.fixture_cell)
            .unwrap()
            .fixtures;
    assert_eq!(nf.len(), 1);
    assert_ne!(nf[0].id, of[0].id);
    assert_eq!(nf[0].target, of[0].target);
    // The material is the same, in its own cell (shared with nobody).
    assert_eq!(
        cell_summary(w.s.project(), new.id, CellKind::Material),
        "Steel AISI 1020"
    );
    assert!(shared_with(w.s.project(), new.id, CellKind::Material).is_empty());
    // Geometry is shared with the original (same part and shape).
    assert_eq!(
        shared_with(w.s.project(), new.id, CellKind::Geometry),
        vec![w.p]
    );
    assert!(w.s.project().validate().is_empty());
    // Same commands, same ids.
    let mut again = Session::new(before.clone());
    let o2 = again
        .apply(Command::DuplicateStudy {
            study: w.p,
            name: "P copy".into(),
        })
        .unwrap();
    assert_eq!(o2.created, o.created);
    w.s.undo().unwrap();
    assert_eq!(w.s.project(), &before);
    refused(
        &mut w.s,
        Command::DuplicateStudy {
            study: w.p,
            name: " ".into(),
        },
        "name",
    );
}

#[test]
fn deleting_a_study_leaves_no_orphan_cells() {
    let mut w = world();
    for c in [
        CellKind::Material,
        CellKind::Mesh,
        CellKind::Fixtures,
        CellKind::Loads,
    ] {
        w.s.apply(link(w.a, w.b, c)).unwrap();
    }
    let count = |p: &Project| {
        (
            p.material_cells.len(),
            p.mesh_cells.len(),
            p.fixture_cells.len(),
            p.load_cells.len(),
        )
    };
    // A and B share one set of cells; P and Q have their own: 3 sets.
    assert_eq!(count(w.s.project()), (3, 3, 3, 3));
    w.s.apply(Command::Delete { id: w.a.0 }).unwrap();
    assert_eq!(count(w.s.project()), (3, 3, 3, 3), "B still uses them");
    w.s.apply(Command::Delete { id: w.b.0 }).unwrap();
    assert_eq!(count(w.s.project()), (2, 2, 2, 2));
    assert!(w.s.project().validate().is_empty());
}

#[test]
fn summaries_in_mm_and_inches() {
    let mut w = world();
    w.s.apply(Command::SetStudyMaterial {
        study: w.a,
        material: Some(MaterialId(2)),
    })
    .unwrap();
    w.s.apply(edge_fixture(w.p, section_of(w.s.project(), w.p)))
        .unwrap();
    w.s.apply(Command::AddLoad {
        study: w.a,
        name: "g".into(),
        target: Target::Body,
        kind: LoadKind::standard_gravity(),
    })
    .unwrap();
    let p = w.s.project().clone();
    let sum = |p: &Project, s, c| cell_summary(p, s, c);
    assert_eq!(sum(&p, w.a, CellKind::Material), "Steel AISI 1020");
    assert_eq!(sum(&p, w.b, CellKind::Material), "No material");
    assert_eq!(sum(&p, w.a, CellKind::Mesh), "Draft (Tet4)");
    assert_eq!(sum(&p, w.p, CellKind::Mesh), "Draft (Tri3)");
    assert_eq!(sum(&p, w.a, CellKind::Fixtures), "No fixtures");
    assert_eq!(sum(&p, w.p, CellKind::Fixtures), "1 fixture");
    assert_eq!(sum(&p, w.a, CellKind::Loads), "1 load");
    assert_eq!(sum(&p, w.a, CellKind::Geometry), "bracket.step");
    assert_eq!(sum(&p, w.p, CellKind::Geometry), "bracket.step + 2D shape");
    w.s.apply(Command::SetMeshSettings {
        study: w.p,
        settings: MeshSettings {
            element: ElementOrder::Quadratic,
            size: MeshSize::Value { size: 5.08 },
            ..Default::default()
        },
    })
    .unwrap();
    assert_eq!(
        sum(w.s.project(), w.p, CellKind::Mesh),
        "High (Tri6), 5.08 mm"
    );
    w.s.apply(Command::SetDisplayUnits {
        units: DisplayUnits::Ips,
    })
    .unwrap();
    assert_eq!(
        sum(w.s.project(), w.p, CellKind::Mesh),
        "High (Tri6), 0.2 in"
    );
}

#[test]
fn three_d_cells_must_match_the_part() {
    let mut w = world();
    let o =
        w.s.apply(Command::AddPart {
            name: "Other".into(),
            step: StepFile::new("other.step", b"y".to_vec()),
            faces: vec![face(1)],
            edges: Vec::new(),
        })
        .unwrap();
    let other = PartId(o.created[0]);
    // B moves to the other part; A keeps fixtures on part 1.
    w.s.apply(Command::SetStudyPart {
        study: w.b,
        part: Some(other),
    })
    .unwrap();
    w.s.apply(Command::AddFixture {
        study: w.a,
        name: "Base".into(),
        target: Target::Faces {
            part: PartId(1),
            faces: vec![FaceId(1)],
        },
        kind: FixtureKind::Fixed,
    })
    .unwrap();
    refused(
        &mut w.s,
        link(w.a, w.b, CellKind::Fixtures),
        "These fixtures are on another part. Link the Geometry first.",
    );
    refused(
        &mut w.s,
        Command::CopyCell {
            from_study: w.a,
            to_study: w.b,
            cell: CellKind::Fixtures,
        },
        "on another part",
    );
    // Empty cells are fine.
    w.s.apply(link(w.a, w.b, CellKind::Loads)).unwrap();
    // Geometry link over a study whose own fixtures sit on its old part.
    w.s.apply(Command::AddFixture {
        study: w.b,
        name: "Own".into(),
        target: Target::Faces {
            part: other,
            faces: vec![FaceId(1)],
        },
        kind: FixtureKind::Fixed,
    })
    .unwrap();
    refused(
        &mut w.s,
        link(w.a, w.b, CellKind::Geometry),
        "'B' has fixtures on faces of its own part.",
    );
    // The other way round is refused too: A's fixtures are on part 1.
    refused(
        &mut w.s,
        link(w.b, w.a, CellKind::Geometry),
        "'A' has fixtures on faces of its own part.",
    );
}

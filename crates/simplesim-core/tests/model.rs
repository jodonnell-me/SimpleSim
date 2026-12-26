//! Acceptance tests for the data model.
#![allow(clippy::unwrap_used)]

use simplesim_core::*;
use std::sync::Arc;

fn v(x: f64, y: f64, z: f64) -> Vec3 {
    Vec3::new(x, y, z)
}

fn face(id: u32) -> Face {
    Face {
        id: FaceId(id),
        kind: FaceKind::Plane,
        area: 100.0,
        centroid: v(0.0, 0.0, 0.0),
        normal: Some(UP),
        axis: None,
        radius: None,
        fingerprint: "plane:100".into(),
    }
}

/// Builds a valid project with one of everything.
fn full() -> Project {
    let mut p = Project::new("Bracket");
    let part = PartId(p.allocate_id());
    p.parts.push(Part {
        body: None,
        placement: None,
        file_geometry: None,
        shell: None,
        id: part,
        name: "Bracket".into(),
        step: StepFile::new("a.step", b"SECRET-STEP-BYTES".to_vec()),
        faces: Arc::new(vec![face(1), face(2)]),
        edges: Default::default(),
        division: None,
        split_lines: Vec::new(),
    });
    let fg = FaceGroupId(p.allocate_id());
    p.face_groups.push(FaceGroup {
        id: fg,
        name: "base".into(),
        part,
        faces: vec![FaceId(1)],
    });
    let mat = MaterialId(p.allocate_id());
    p.materials.push(Material {
        orthotropic: None,
        id: mat,
        name: "Steel".into(),
        youngs_modulus: 210000.0,
        poisson_ratio: 0.3,
        density: 7.85e-9,
        yield_strength: Some(250.0),
        ultimate_strength: None,
        compressive_strength: None,
        notes: String::new(),
        source: MaterialSource::BuiltIn {
            reference: "test".into(),
        },
    });
    let mc = MaterialCellId(p.allocate_id());
    p.material_cells.push(MaterialCell {
        orientation: MaterialOrientation::default(),
        id: mc,
        name: "mat".into(),
        material: Some(mat),
        own: Vec::new(),
        own_frames: Vec::new(),
    });
    let me = MeshCellId(p.allocate_id());
    p.mesh_cells.push(MeshCell {
        id: me,
        name: "mesh".into(),
        settings: MeshSettings {
            size: MeshSize::Value { size: 2.0 },
            controls: vec![MeshControl {
                region: MeshRegion::Sphere {
                    centre: v(0.0, 0.0, 0.0),
                    radius: 5.0,
                },
                size: 1.0,
                growth: 1.3,
            }],
            ..Default::default()
        },
    });
    let sec = SectionId(p.allocate_id());
    p.sections.push(Section {
        id: sec,
        name: "cut".into(),
        part,
        source: SectionSource::Plane {
            origin: v(0.0, 0.0, 0.0),
            normal: v(0.0, 1.0, 0.0),
        },
        axes: InPlaneAxes {
            u: v(1.0, 0.0, 0.0),
            v: v(0.0, 0.0, 1.0),
        },
        axis: Some(Axis {
            origin: v(0.0, 0.0, 0.0),
            direction: UP,
        }),
        edges: Default::default(),
        division: None,
        split_points: Vec::new(),
    });
    let eg = EdgeGroupId(p.allocate_id());
    p.edge_groups.push(EdgeGroup {
        id: eg,
        name: "left".into(),
        section: sec,
        edges: vec![EdgeId(0)],
    });

    // 3D cells
    let fc3 = FixtureCellId(p.allocate_id());
    let fx = FixtureId(p.allocate_id());
    p.fixture_cells.push(FixtureCell {
        id: fc3,
        name: "fix3d".into(),
        fixtures: vec![Fixture {
            id: fx,
            name: "Fixed base".into(),
            suppressed: false,
            target: Target::FaceGroup { group: fg },
            kind: FixtureKind::Fixed,
        }],
    });
    let lc3 = LoadCellId(p.allocate_id());
    let mut loads3 = Vec::new();
    for (name, target, kind) in [
        (
            "Pull",
            Target::Faces {
                part,
                faces: vec![FaceId(2)],
            },
            LoadKind::Force {
                direction: ForceDirection::Vector {
                    force: v(0.0, 0.0, 100.0),
                    system: None,
                },
                distribution: ForceDistribution::Total,
            },
        ),
        (
            "Push",
            Target::Faces {
                part,
                faces: vec![FaceId(2)],
            },
            LoadKind::Pressure {
                value: simplesim_core::Magnitude::Value(1.5),
            },
        ),
        ("Gravity", Target::Body, LoadKind::standard_gravity()),
    ] {
        loads3.push(Load {
            id: LoadId(p.allocate_id()),
            name: name.into(),
            suppressed: false,
            target,
            kind,
        });
    }
    p.load_cells.push(LoadCell {
        id: lc3,
        name: "loads3d".into(),
        loads: loads3,
    });
    // 2D cells
    let fc2 = FixtureCellId(p.allocate_id());
    let fx2 = FixtureId(p.allocate_id());
    p.fixture_cells.push(FixtureCell {
        id: fc2,
        name: "fix2d".into(),
        fixtures: vec![Fixture {
            id: fx2,
            name: "Roller".into(),
            suppressed: false,
            target: Target::EdgeGroup { group: eg },
            kind: FixtureKind::Roller,
        }],
    });
    let lc2 = LoadCellId(p.allocate_id());
    let l2 = LoadId(p.allocate_id());
    p.load_cells.push(LoadCell {
        id: lc2,
        name: "loads2d".into(),
        loads: vec![Load {
            id: l2,
            name: "Edge pressure".into(),
            suppressed: false,
            target: Target::Edges {
                section: sec,
                edges: vec![EdgeId(1)],
            },
            kind: LoadKind::Pressure {
                value: simplesim_core::Magnitude::Value(2.0),
            },
        }],
    });
    for (name, dim, fc, lc, section) in [
        ("Static 3D", Dimension::Solid3d, fc3, lc3, None),
        (
            "Static plane",
            Dimension::PlaneStress { thickness: 5.0 },
            fc2,
            lc2,
            Some(sec),
        ),
        ("Static axi", Dimension::Axisymmetric, fc2, lc2, Some(sec)),
    ] {
        let id = StudyId(p.allocate_id());
        p.studies.push(Study {
            id,
            name: name.into(),
            kind: StudyKind::StaticStress,
            dimension: dim,
            section,
            part: Some(part),
            material_cell: mc,
            mesh_cell: me,
            fixture_cell: fc,
            load_cell: lc,
            solver_settings: SolverSettings::default(),
            status: StudyStatus::default(),
            assembly: Assembly::default(),
            fine_models: Vec::new(),
        });
    }
    p
}

fn has(p: &Project, needle: &str) -> bool {
    p.validate().iter().any(|x| x.message.contains(needle))
}

#[test]
fn new_project_is_empty_and_valid() {
    let p = Project::new("Bracket");
    assert_eq!(p.format_version, FORMAT_VERSION);
    assert_eq!(p.display_units, DisplayUnits::MmNMpa);
    assert!(p.parts.is_empty() && p.studies.is_empty() && p.materials.is_empty());
    assert!(p.validate().is_empty());
}

#[test]
fn full_project_is_valid() {
    assert_eq!(full().validate(), vec![]);
}

#[test]
fn json_round_trip() {
    let p = full();
    let json = serde_json::to_string_pretty(&p).unwrap();
    assert!(json.contains("\"type\": \"plane_stress\""));
    assert!(json.contains("\"type\": \"fixed\""));
    assert!(!json.contains("SECRET-STEP-BYTES"));
    let mut back: Project = serde_json::from_str(&json).unwrap();
    assert!(back.parts[0].step.bytes.is_empty());
    back.parts[0].step.bytes = p.parts[0].step.bytes.clone();
    assert_eq!(back, p);
}

#[test]
fn step_file_hash() {
    let s = StepFile::new("a.step", b"abc".to_vec());
    assert_eq!(
        s.sha256,
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    assert_eq!(s.size_bytes, 3);
}

#[test]
fn ids_are_sequential_and_global() {
    let mut p = Project::new("x");
    assert_eq!(
        (p.allocate_id(), p.allocate_id(), p.allocate_id()),
        (1, 2, 3)
    );
    let q = full();
    assert_eq!(q.name_of(1), Some("Bracket"));
    assert_eq!(q.name_of(q.next_id - 1), Some("Static axi"));
    assert!(q.name_of(9999).is_none());
}

#[test]
fn rule1_references() {
    let mut p = full();
    p.studies[0].part = Some(PartId(777));
    assert!(has(&p, "Study 'Static 3D' uses part 777"));
    let mut p = full();
    p.material_cells[0].material = Some(MaterialId(888));
    assert!(has(&p, "Material cell 'mat'"));
    let mut p = full();
    p.fixture_cells[0].fixtures[0].target = Target::FaceGroup {
        group: FaceGroupId(555),
    };
    assert!(has(&p, "Fixture 'Fixed base'"));
}

#[test]
fn rule2_ids() {
    let mut p = full();
    p.parts[0].id = PartId(2);
    assert!(has(&p, "reuses id 2"));
    let mut p = full();
    p.next_id = 2;
    assert!(has(&p, "next free id"));
}

#[test]
fn rule3_section_vs_dimension() {
    let mut p = full();
    p.studies[0].section = p.studies[1].section;
    assert!(has(&p, "'Static 3D' is 3D"));
    let mut p = full();
    p.studies[1].section = None;
    assert!(has(&p, "'Static plane' is 2D, so it needs a section"));
    let mut p = full();
    p.parts.push(Part {
        body: None,
        placement: None,
        file_geometry: None,
        shell: None,
        id: PartId(900),
        name: "Other".into(),
        step: StepFile::new("b.step", vec![]),
        faces: Arc::new(vec![]),
        edges: Default::default(),
        division: None,
        split_lines: Vec::new(),
    });
    p.next_id = 1000;
    p.studies[1].part = Some(PartId(900));
    assert!(has(&p, "different parts"));
}

#[test]
fn rule4_axisymmetric_needs_axis() {
    let mut p = full();
    p.sections[0].axis = None;
    assert!(has(&p, "'Static axi' is axisymmetric"));
}

#[test]
fn rule5_numbers() {
    let mut p = full();
    p.studies[1].dimension = Dimension::PlaneStress { thickness: 0.0 };
    assert!(has(&p, "'Static plane' needs a thickness"));
    let mut p = full();
    p.materials[0].youngs_modulus = 0.0;
    assert!(has(&p, "Material 'Steel' needs a stiffness"));
    let mut p = full();
    p.materials[0].poisson_ratio = 0.5;
    assert!(has(&p, "Poisson"));
    let mut p = full();
    p.materials[0].density = -1.0;
    assert!(has(&p, "Material 'Steel' needs a density"));
}

#[test]
fn rule6_targets_match_dimension() {
    let mut p = full();
    p.fixture_cells[1].fixtures[0].target = Target::FaceGroup {
        group: FaceGroupId(2),
    };
    assert!(has(&p, "Fixture 'Roller' is set on faces"));
    let mut p = full();
    p.load_cells[0].loads[0].target = Target::Edges {
        section: SectionId(6),
        edges: vec![],
    };
    assert!(has(&p, "Load 'Pull' is set on edges"));
}

#[test]
fn rule7_three_d_only_kinds() {
    let mut p = full();
    p.fixture_cells[1].fixtures[0].kind = FixtureKind::Hinge;
    assert!(has(&p, "Fixture 'Roller' is a hinge"));
    let mut p = full();
    p.load_cells[1].loads[0].kind = LoadKind::Bearing {
        force: v(1.0, 0.0, 0.0),
    };
    assert!(has(&p, "Load 'Edge pressure' only works in 3D"));
}

#[test]
fn rule8_faces_exist_on_part() {
    let mut p = full();
    p.face_groups[0].faces.push(FaceId(99));
    assert!(has(&p, "Face group 'base' includes face 99"));
    let mut p = full();
    p.load_cells[0].loads[0].target = Target::Faces {
        part: PartId(1),
        faces: vec![FaceId(42)],
    };
    assert!(has(&p, "Load 'Pull' uses face 42"));
    // No CAD faces listed: skip the check.
    let mut p = full();
    p.parts[0].faces = Arc::new(vec![]);
    assert_eq!(p.validate(), vec![]);
}

// ---------------------------------------------------------------------------------
// 2D rules (issue #104). The section in `full()` is the plane Y = 0 with u = X, v = Z
// and the symmetry axis along Z through the origin.

fn sec_edge(id: u32) -> SectionEdge {
    SectionEdge {
        id: EdgeId(id),
        kind: EdgeKind::Line,
        length: 1.0,
        start: v(0.0, 0.0, 0.0),
        end: v(1.0, 0.0, 0.0),
        midpoint: v(0.5, 0.0, 0.0),
        fingerprint: format!("line-{id}"),
    }
}

#[test]
fn rule9_edges_exist_in_section() {
    let mut p = full();
    p.sections[0].edges = Arc::new(vec![sec_edge(0), sec_edge(1)]);
    assert_eq!(p.validate(), vec![]);
    p.edge_groups[0].edges.push(EdgeId(5));
    assert!(has(
        &p,
        "Edge group 'left' includes edge 5, which is not on section 'cut'."
    ));
    let mut p = full();
    p.sections[0].edges = Arc::new(vec![sec_edge(0), sec_edge(1)]);
    p.load_cells[1].loads[0].target = Target::Edges {
        section: p.sections[0].id,
        edges: vec![EdgeId(7)],
    };
    assert!(has(
        &p,
        "Load 'Edge pressure' uses edge 7, which is not on section 'cut'."
    ));
}

#[test]
fn rule10_target_on_the_study_section() {
    let mut p = full();
    let mut other = p.sections[0].clone();
    other.id = SectionId(p.allocate_id());
    other.name = "other".into();
    let other_id = other.id;
    p.sections.push(other);
    p.load_cells[1].loads[0].target = Target::Edges {
        section: other_id,
        edges: vec![EdgeId(1)],
    };
    assert!(has(
        &p,
        "Load 'Edge pressure' is on section 'other', but study 'Static plane' uses section 'cut'."
    ));
    let mut p = full();
    let mut other = p.sections[0].clone();
    other.id = SectionId(p.allocate_id());
    other.name = "other".into();
    let other_id = other.id;
    p.sections.push(other);
    p.edge_groups[0].section = other_id;
    assert!(has(
        &p,
        "Fixture 'Roller' is on section 'other', but study 'Static axi' uses section 'cut'."
    ));
}

#[test]
fn rule11_force_in_section_plane() {
    let force = |f: Vec3| LoadKind::Force {
        direction: ForceDirection::Vector {
            force: f,
            system: None,
        },
        distribution: ForceDistribution::Total,
    };
    let mut p = full();
    p.load_cells[1].loads[0].kind = force(v(10.0, 0.0, -5.0));
    assert_eq!(p.validate(), vec![]);
    p.load_cells[1].loads[0].kind = force(v(10.0, 1.0, 0.0));
    assert!(has(
        &p,
        "Load 'Edge pressure' points out of the section plane. In 2D study 'Static plane' a force must lie in the section plane."
    ));
}

#[test]
fn rule12_axisymmetric_gravity_along_axis() {
    let mut p = full();
    let id = LoadId(p.allocate_id());
    p.load_cells[1].loads.push(Load {
        id,
        name: "Weight".into(),
        suppressed: false,
        target: Target::Body,
        kind: LoadKind::standard_gravity(),
    });
    assert_eq!(p.validate(), vec![]);
    p.load_cells[1].loads[1].kind = LoadKind::Gravity {
        acceleration: v(-9806.65, 0.0, 0.0),
    };
    let msgs: Vec<String> = p.validate().into_iter().map(|x| x.message).collect();
    assert_eq!(
        msgs,
        vec![
            "Load 'Weight' is gravity, which in axisymmetric study 'Static axi' can only act along the symmetry axis."
        ]
    );
}

#[test]
fn rule13_section_axes() {
    let mut p = full();
    p.sections[0].axes.u = v(2.0, 0.0, 0.0);
    assert!(has(
        &p,
        "Section 'cut': its in-plane directions (u and v) must each be 1 long."
    ));
    let mut p = full();
    p.sections[0].axes.v = v(0.6, 0.0, 0.8);
    assert!(has(
        &p,
        "Section 'cut': its in-plane directions (u and v) must be at right angles."
    ));
    let mut p = full();
    p.sections[0].axes.v = v(0.0, 1.0, 0.0);
    assert!(has(
        &p,
        "Section 'cut': its in-plane directions (u and v) must lie in the section plane."
    ));
    let mut p = full();
    p.sections[0].axis = Some(Axis {
        origin: v(0.0, 0.0, 0.0),
        direction: v(1.0, 0.0, 0.0),
    });
    assert!(has(
        &p,
        "Section 'cut': the symmetry axis must point along the second in-plane direction (v)."
    ));
    let mut p = full();
    p.sections[0].axis = Some(Axis {
        origin: v(0.0, 5.0, 0.0),
        direction: UP,
    });
    assert!(has(
        &p,
        "Section 'cut': the symmetry axis must lie in the section plane."
    ));
    // A tiny rounding error is fine.
    let mut p = full();
    p.sections[0].axes.u = v(1.0 + 1e-12, 1e-13, 0.0);
    assert_eq!(p.validate(), vec![]);
}

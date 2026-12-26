//! Tests for the run types: the study inputs hash, 2D meshes and 2D results.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use simplesim_core::run::{
    FeMesh, PlaneFrame, RunResults, SolveChecks, study_inputs_hash, tri_area,
};
use simplesim_core::*;
use std::collections::BTreeMap;
use std::sync::Arc;

fn setup() -> (Session, StudyId, PartId) {
    let mut s = Session::new(Project::new("Test"));
    let part = s
        .apply(Command::AddPart {
            name: "Block".into(),
            step: StepFile::new("block.step", b"STEP".to_vec()),
            faces: vec![Face {
                id: FaceId(1),
                kind: FaceKind::Plane,
                area: 1.0,
                centroid: Vec3::default(),
                normal: Some(UP),
                axis: None,
                radius: None,
                fingerprint: "p".into(),
            }],
            edges: Vec::new(),
        })
        .unwrap()
        .created[0];
    let study = s
        .apply(Command::NewStudy {
            name: "Study 1".into(),
            dimension: Dimension::Solid3d,
            part: Some(PartId(part)),
            section: None,
        })
        .unwrap()
        .created[0];
    (s, StudyId(study), PartId(part))
}

#[test]
fn hash_ignores_renames_but_sees_loads() {
    let (mut s, study, part) = setup();
    let h0 = study_inputs_hash(s.project(), study).unwrap();
    s.apply(Command::Rename {
        id: study.0,
        name: "Renamed".into(),
    })
    .unwrap();
    assert_eq!(study_inputs_hash(s.project(), study).unwrap(), h0);
    s.apply(Command::AddLoad {
        study,
        name: "Push".into(),
        target: Target::Faces {
            part,
            faces: vec![FaceId(1)],
        },
        kind: LoadKind::Pressure {
            value: simplesim_core::Magnitude::Value(1.0),
        },
    })
    .unwrap();
    let h1 = study_inputs_hash(s.project(), study).unwrap();
    assert_ne!(h1, h0);
    s.undo();
    s.undo();
    assert_eq!(study_inputs_hash(s.project(), study).unwrap(), h0);
}

#[test]
fn hash_of_missing_study_is_none() {
    let (s, _, _) = setup();
    assert!(study_inputs_hash(s.project(), StudyId(999)).is_none());
}

fn steel() -> Material {
    Material {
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
    }
}

#[test]
fn hash_sees_material_values_and_suppression_but_not_names() {
    let (mut s, study, part) = setup();
    let mat = MaterialId(
        s.apply(Command::AddMaterial { material: steel() })
            .unwrap()
            .created[0],
    );
    s.apply(Command::SetStudyMaterial {
        study,
        material: Some(mat),
    })
    .unwrap();
    let fix = s
        .apply(Command::AddFixture {
            study,
            name: "Base".into(),
            target: Target::Faces {
                part,
                faces: vec![FaceId(1)],
            },
            kind: FixtureKind::Fixed,
        })
        .unwrap()
        .created[0];
    let h0 = study_inputs_hash(s.project(), study).unwrap();

    // Renames of the material and the fixture do not count.
    s.apply(Command::Rename {
        id: mat.0,
        name: "Mild steel".into(),
    })
    .unwrap();
    s.apply(Command::Rename {
        id: fix,
        name: "Bottom".into(),
    })
    .unwrap();
    assert_eq!(study_inputs_hash(s.project(), study).unwrap(), h0);

    // Material values do.
    let mut stiffer = steel();
    stiffer.youngs_modulus = 210_000.0;
    s.apply(Command::UpdateMaterial {
        id: mat,
        material: stiffer,
    })
    .unwrap();
    assert_ne!(study_inputs_hash(s.project(), study).unwrap(), h0);
    s.undo();
    let mut stronger = steel();
    stronger.yield_strength = Some(300.0);
    s.apply(Command::UpdateMaterial {
        id: mat,
        material: stronger,
    })
    .unwrap();
    assert_ne!(study_inputs_hash(s.project(), study).unwrap(), h0);
    s.undo();
    assert_eq!(study_inputs_hash(s.project(), study).unwrap(), h0);

    // Suppression does.
    s.apply(Command::SetSuppressed {
        id: fix,
        suppressed: true,
    })
    .unwrap();
    assert_ne!(study_inputs_hash(s.project(), study).unwrap(), h0);
}

#[test]
fn hash_follows_used_face_groups_only() {
    let (mut s, study, part) = setup();
    let used = FaceGroupId(
        s.apply(Command::AddFaceGroup {
            name: "Used".into(),
            part,
            faces: vec![FaceId(1)],
        })
        .unwrap()
        .created[0],
    );
    let unused = FaceGroupId(
        s.apply(Command::AddFaceGroup {
            name: "Unused".into(),
            part,
            faces: vec![FaceId(1)],
        })
        .unwrap()
        .created[0],
    );
    s.apply(Command::AddLoad {
        study,
        name: "Push".into(),
        target: Target::FaceGroup { group: used },
        kind: LoadKind::Pressure {
            value: simplesim_core::Magnitude::Value(1.0),
        },
    })
    .unwrap();
    let h0 = study_inputs_hash(s.project(), study).unwrap();
    s.apply(Command::SetFaceGroupFaces {
        id: unused,
        faces: vec![],
    })
    .unwrap();
    assert_eq!(study_inputs_hash(s.project(), study).unwrap(), h0);
    s.apply(Command::SetFaceGroupFaces {
        id: used,
        faces: vec![],
    })
    .unwrap();
    assert_ne!(study_inputs_hash(s.project(), study).unwrap(), h0);
}

// ---------------------------------------------------------------------------------
// 2D meshes and results (issue #104).

/// A tilted frame: u and v unit, at right angles, not along world axes.
fn tilted_frame() -> PlaneFrame {
    let s = 0.5f64.sqrt();
    let (a, b) = (0.6, 0.8);
    PlaneFrame {
        origin: [12.5, -3.0, 40.0],
        // u = (s, s, 0); v = (−a s, a s, b): unit and orthogonal to u.
        u: [s, s, 0.0],
        v: [-a * s, a * s, b],
    }
}

#[test]
fn plane_frame_round_trip() {
    let f = tilted_frame();
    for st in [[0.0, 0.0], [1.0, 2.0], [-37.25, 1e3], [123.456, -0.001]] {
        let back = f.to_local(f.to_world(st));
        assert!((back[0] - st[0]).abs() < 1e-12 && (back[1] - st[1]).abs() < 1e-12);
    }
    let p = [3.0, 4.0, 5.0];
    let q = f.to_world(f.to_local(p));
    // p is not on the plane: the round trip gives its projection, off along the normal.
    let n = f.normal();
    let d: f64 = (0..3).map(|i| (p[i] - f.origin[i]) * n[i]).sum();
    for i in 0..3 {
        assert!((q[i] + d * n[i] - p[i]).abs() < 1e-12);
    }
}

fn two_tris(frame: PlaneFrame) -> FeMesh {
    let nodes = [[0.0, 0.0], [10.0, 0.0], [10.0, 5.0], [0.0, 5.0]]
        .map(|st| frame.to_world(st))
        .to_vec();
    FeMesh {
        nodes,
        tris: vec![[0, 1, 2], [0, 2, 3]],
        edge_segs: BTreeMap::from([(EdgeId(1), vec![[0, 1]]), (EdgeId(2), vec![[1, 2]])]),
        plane: Some(frame),
        ..FeMesh::default()
    }
}

#[test]
fn fe_mesh_2d_counts_and_validate() {
    let f = tilted_frame();
    let m = two_tris(f);
    assert!(m.is_2d());
    assert_eq!(m.validate(), Ok(()));
    assert_eq!(m.element_name(), "Tri3");
    assert_eq!(m.element_count(), 2);
    assert_eq!(m.equation_count(), 8);
    assert!((tri_area(&f, &m.nodes, &m.tris[0]) - 25.0).abs() < 1e-12);

    // Clockwise triangle refused.
    let mut cw = m.clone();
    cw.tris[1] = [0, 3, 2];
    assert!(cw.validate().unwrap_err().contains("negative area"));
    // Bad index, wrong mid-node count, no elements.
    let mut bad = m.clone();
    bad.edge_segs.insert(EdgeId(3), vec![[0, 9]]);
    assert!(bad.validate().is_err());
    let mut bad = m.clone();
    bad.tri_mid = vec![[0, 1, 2]];
    assert!(bad.validate().is_err());
    let mut bad = m.clone();
    bad.tris.clear();
    assert!(bad.validate().is_err());

    // Tri6: mid-edge nodes of (0,1), (1,2), (2,0).
    let mut q = m.clone();
    let mut mids = Vec::new();
    for t in &m.tris {
        let mut mid = [0usize; 3];
        for (k, (a, b)) in [(0, 1), (1, 2), (2, 0)].into_iter().enumerate() {
            let p = std::array::from_fn(|c| 0.5 * (m.nodes[t[a]][c] + m.nodes[t[b]][c]));
            q.nodes.push(p);
            mid[k] = q.nodes.len() - 1;
        }
        mids.push(mid);
    }
    q.tri_mid = mids;
    assert_eq!(q.validate(), Ok(()));
    assert_eq!(q.element_name(), "Tri6");
    assert!(q.is_quadratic());
    assert_eq!(q.equation_count(), 2 * q.nodes.len());

    // 3D meshes are unchanged.
    let tet = FeMesh {
        nodes: vec![[0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
        tets: vec![[0, 1, 2, 3]],
        ..FeMesh::default()
    };
    assert!(!tet.is_2d());
    assert_eq!(tet.element_name(), "Tet4");
    assert_eq!(tet.equation_count(), 12);
}

fn results(dimension: Dimension, frame: PlaneFrame, states: &[[f64; 4]]) -> RunResults {
    let mesh = two_tris(frame);
    let stress: Vec<[f64; 6]> = states.iter().map(|s| frame.stress_to_world(*s)).collect();
    RunResults {
        error_estimate: None,
        adaptive: None,
        assembly: None,
        thin: None,
        strain: Vec::new(),
        reactions: Vec::new(),
        study: StudyId(1),
        dimension,
        inputs_hash: String::new(),
        displacement: vec![[0.0; 3]; mesh.nodes.len()],
        von_mises: stress.iter().map(run::von_mises).collect(),
        stress,
        mesh: Arc::new(mesh),
        yield_strength: None,
        ultimate_strength: None,
        compressive_strength: None,
        reaction_total: [0.0; 3],
        applied_total: [0.0; 3],
        checks: SolveChecks::default(),
        mesh_seconds: 0.0,
        solve_seconds: 0.0,
    }
}

#[test]
fn section_components_and_hoop_stress_round_trip() {
    let f = tilted_frame();
    let states = [
        [100.0, -20.0, 24.0, 15.0],
        [0.0, 0.0, 0.0, 0.0],
        [-3.5, 250.0, 70.0, -40.0],
        [1e-3, 2e-3, 0.0, 5.0],
    ];
    let r = results(Dimension::Axisymmetric, f, &states);
    let back = r.section_components().unwrap();
    for (a, b) in back.iter().zip(&states) {
        for k in 0..4 {
            assert!((a[k] - b[k]).abs() < 1e-12, "{a:?} vs {b:?}");
        }
    }
    let hoop = r.hoop_stress().unwrap();
    for (h, s) in hoop.iter().zip(&states) {
        assert!((h - s[2]).abs() < 1e-12);
    }
    // The world tensor is a real rotation: von Mises and the trace are unchanged.
    for (w, s) in r.stress.iter().zip(&states) {
        let trace = w[0] + w[1] + w[2];
        assert!((trace - (s[0] + s[1] + s[2])).abs() < 1e-12);
        let local = [s[0], s[1], s[2], s[3], 0.0, 0.0];
        assert!((run::von_mises(w) - run::von_mises(&local)).abs() < 1e-9);
    }

    let plane = results(Dimension::PlaneStrain, f, &states);
    assert!(plane.section_components().is_some());
    assert!(plane.hoop_stress().is_none());
    let mut solid = results(Dimension::Solid3d, f, &states);
    assert!(solid.section_components().is_none());
    solid.dimension = Dimension::PlaneStress { thickness: 1.0 };
    Arc::make_mut(&mut solid.mesh).plane = None;
    assert!(solid.section_components().is_none());
}

#[test]
fn hash_sees_section_edges_dimension_and_thickness() {
    let (mut s, _, part) = setup();
    let edge = |id: u32, fp: &str| SectionEdge {
        id: EdgeId(id),
        kind: EdgeKind::Arc,
        length: 3.0,
        start: Vec3::default(),
        end: Vec3::new(1.0, 0.0, 0.0),
        midpoint: Vec3::new(0.5, 0.1, 0.0),
        fingerprint: fp.into(),
    };
    let o = s
        .apply(Command::NewStudy2d {
            name: "Plane".into(),
            dimension: Dimension::PlaneStress { thickness: 1.0 },
            part,
            section_name: "Cut".into(),
            source: SectionSource::Plane {
                origin: Vec3::default(),
                normal: UP,
            },
            axes: InPlaneAxes {
                u: Vec3::new(1.0, 0.0, 0.0),
                v: Vec3::new(0.0, 1.0, 0.0),
            },
            axis: None,
            edges: vec![edge(1, "a")],
        })
        .unwrap();
    let sec = SectionId(o.created[0]);
    let study = StudyId(o.created[1]);
    let h0 = study_inputs_hash(s.project(), study).unwrap();
    // Renaming the section does not change it.
    s.apply(Command::Rename {
        id: sec.0,
        name: "Other".into(),
    })
    .unwrap();
    assert_eq!(study_inputs_hash(s.project(), study).unwrap(), h0);
    // New edges do.
    let mut sec_now = s.project().section(sec).unwrap().clone();
    s.apply(Command::UpdateSection {
        id: sec,
        source: sec_now.source.clone(),
        axes: sec_now.axes,
        axis: None,
        edges: vec![edge(1, "a"), edge(2, "b")],
    })
    .unwrap();
    let h1 = study_inputs_hash(s.project(), study).unwrap();
    assert_ne!(h1, h0);
    // The section plane does.
    sec_now.source = SectionSource::Plane {
        origin: Vec3::new(0.0, 0.0, 1.0),
        normal: UP,
    };
    s.apply(Command::UpdateSection {
        id: sec,
        source: sec_now.source.clone(),
        axes: sec_now.axes,
        axis: None,
        edges: vec![edge(1, "a"), edge(2, "b")],
    })
    .unwrap();
    let h2 = study_inputs_hash(s.project(), study).unwrap();
    assert_ne!(h2, h1);
    // Thickness and dimension do.
    s.apply(Command::SetStudyDimension {
        study,
        dimension: Dimension::PlaneStress { thickness: 2.0 },
        section: Some(sec),
    })
    .unwrap();
    let h3 = study_inputs_hash(s.project(), study).unwrap();
    assert_ne!(h3, h2);
    s.apply(Command::SetStudyDimension {
        study,
        dimension: Dimension::PlaneStrain,
        section: Some(sec),
    })
    .unwrap();
    assert_ne!(study_inputs_hash(s.project(), study).unwrap(), h3);
}

#[test]
fn plane_frame_for_section_uses_axis_origin() {
    let (mut s, _, part) = setup();
    let o = s
        .apply(Command::NewStudy2d {
            name: "Axi".into(),
            dimension: Dimension::Axisymmetric,
            part,
            section_name: "Cut".into(),
            source: SectionSource::Plane {
                origin: Vec3::new(5.0, 0.0, 7.0),
                normal: Vec3::new(0.0, 1.0, 0.0),
            },
            axes: InPlaneAxes {
                u: Vec3::new(1.0, 0.0, 0.0),
                v: Vec3::new(0.0, 0.0, 1.0),
            },
            axis: Some(Axis {
                origin: Vec3::new(2.0, 0.0, 0.0),
                direction: UP,
            }),
            edges: vec![],
        })
        .unwrap();
    let p = s.project();
    let sec = p.section(SectionId(o.created[0])).unwrap();
    let f = PlaneFrame::for_section(p, sec).unwrap();
    assert_eq!(f.origin, [2.0, 0.0, 0.0]);
    // r = 3, a = 4 for the point (5, 0, 4).
    assert_eq!(f.to_local([5.0, 0.0, 4.0]), [3.0, 4.0]);
}

#[test]
fn stress_to_world_known_answers() {
    let (a, b, c, d) = (100.0, -20.0, 7.0, 15.0);
    let close = |got: [f64; 6], want: [f64; 6]| {
        for k in 0..6 {
            assert!((got[k] - want[k]).abs() < 1e-12, "{got:?} vs {want:?}");
        }
    };
    // u = X, v = Z, n = u × v = −Y: xx = σuu, zz = σvv, yy = σnn, zx = τuv.
    let f = PlaneFrame {
        origin: [0.0; 3],
        u: [1.0, 0.0, 0.0],
        v: [0.0, 0.0, 1.0],
    };
    assert_eq!(f.normal(), [0.0, -1.0, 0.0]);
    close(f.stress_to_world([a, b, c, d]), [a, c, b, 0.0, 0.0, d]);

    // u = (s, s, 0) with s = 1/√2, v = Z, n = (s, −s, 0). By hand (σ = Σ σ_ab a ⊗ b):
    // xx = yy = (a + c)/2, zz = b, xy = (a − c)/2, yz = zx = d s.
    let s = 0.5f64.sqrt();
    let g = PlaneFrame {
        origin: [1.0, 2.0, 3.0],
        u: [s, s, 0.0],
        v: [0.0, 0.0, 1.0],
    };
    close(
        g.stress_to_world([a, b, c, d]),
        [(a + c) / 2.0, (a + c) / 2.0, b, (a - c) / 2.0, d * s, d * s],
    );
}

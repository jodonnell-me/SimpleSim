//! Material directions turn with their part (issue #340, owner decision 2026-12-22): a part of
//! wood that is turned, with its load turned as well, is the same problem seen from another
//! side, so everything must be the same to round-off: u' = R u, the same von Mises stress, and
//! reactions R r. Both runs use one mesh (the second one turned), as another mesh would add
//! its own error.

use super::*;
use simplesim_core::Placement;

/// Meshes the study as it was before it was turned, and turns the mesh.
struct Turned {
    before: Project,
    by: Placement,
}

impl StudyMesher for Turned {
    fn mesh_part(
        &self,
        part: &Part,
        settings: &MeshSettings,
        sizes: Option<&SizeField>,
        control: &RunControl,
    ) -> Result<FeMesh, String> {
        let part = self.before.part(part.id).unwrap();
        let m = GmshMesher.mesh_part(part, settings, sizes, control)?;
        Ok(self.turn(m))
    }

    fn mesh_section(
        &self,
        _: &Part,
        _: &Section,
        _: &MeshSettings,
        _: Option<&SizeField>,
        _: &RunControl,
    ) -> Result<FeMesh, String> {
        Err("3D only".into())
    }

    fn mesh_assembly(
        &self,
        _: &AssemblyToMesh,
        settings: &MeshSettings,
        sizes: Option<&SizeField>,
        control: &RunControl,
    ) -> Result<FeMesh, String> {
        let job = AssemblyToMesh::of(&self.before, self.before.studies[0].id).unwrap();
        let m = GmshMesher.mesh_assembly(&job, settings, sizes, control)?;
        Ok(self.turn(m))
    }
}

impl Turned {
    fn turn(&self, mut m: FeMesh) -> FeMesh {
        for x in &mut m.nodes {
            *x = self.by.point(Vec3::new(x[0], x[1], x[2])).to_array();
        }
        m
    }
}

/// Spruce-like values; only that they differ matters.
fn wood(m: &mut Model) {
    let id = m.material("Wood", 11_000.0, 0.37);
    let w = m.p.materials.last_mut().unwrap();
    w.orthotropic = Some(Orthotropic {
        e1: 11_000.0,
        e2: 900.0,
        e3: 500.0,
        g12: 700.0,
        g13: 600.0,
        g23: 60.0,
        nu12: 0.37,
        nu13: 0.42,
        nu23: 0.47,
    });
    m.p.material_cells[0].material = Some(id);
}

/// `m` with all parts turned and the force too; its mesher.
fn turned(m: &Model, by: Placement, f: Point) -> (Model, Turned) {
    let mut s = Session::new(m.p.clone());
    let place = m.p.parts.iter().map(|part| Command::SetPartPlacement {
        part: part.id,
        placement: Some(by),
    });
    let (_, problems) = apply_with_joints(&mut s, place.collect()).unwrap();
    assert!(problems.is_empty(), "{problems:?}");
    let mut out = Model {
        p: s.project().clone(),
        study: m.study,
    };
    let target = out.p.load_cells[0].loads[0].target.clone();
    out.p.load_cells[0].loads.clear();
    out.force(target, by.direction(Vec3::new(f[0], f[1], f[2])).to_array());
    let before = m.p.clone();
    (out, Turned { before, by })
}

#[test]
fn a_turned_part_of_wood_with_its_load_gives_the_same_results() {
    if !gmsh() {
        return;
    }
    let f = [30.0, -50.0, 20.0];
    let by = Placement {
        offset: Vec3::new(5.0, -7.0, 11.0),
        angles_deg: [25.0, -40.0, 70.0],
    };
    let one = || Model::new(&[Solid::cuboid([0.0; 3], [40.0, 12.0, 8.0])]);
    let two = || {
        Model::new(&[
            Solid::cuboid([0.0; 3], [20.0, 12.0, 8.0]),
            Solid::cuboid([20.0, 0.0, 0.0], [20.0, 12.0, 8.0]),
        ])
    };
    for (mut m, what) in [(one(), "one part"), (two(), "two bonded parts")] {
        wood(&mut m);
        m.fix(m.plane(0, 0, 0.0), FixtureKind::Fixed);
        let last = m.p.parts.len() - 1;
        m.force(m.plane(last, 0, 40.0), f);
        let part = m.p.parts[0].id;
        let Target::Faces { faces, .. } = m.plane(0, 2, 8.0) else {
            unreachable!()
        };
        let sources = [
            OrientationSource::PartAxes {
                direction1: PartAxis::Y,
                stacked: PartAxis::X,
            },
            OrientationSource::Edge {
                direction: Vec3::new(2.0, 1.0, 0.0),
                stacked: PartAxis::Z,
            },
            OrientationSource::Face {
                part,
                face: Some(faces[0]),
                normal_is: NormalIs::Direction3,
                other: PartAxis::X,
            },
        ];
        for source in sources {
            m.p.material_cells[0].orientation =
                simplesim_core::orthotropic::resolve_orientation(&m.p, &source).unwrap();
            let a = m.run();
            let (t, mesher) = turned(&m, by, f);
            let b = t.run_with(&mesher);
            let top = a.displacement_magnitude().into_iter().fold(0.0, f64::max);
            let most = a.von_mises.iter().copied().fold(0.0, f64::max);
            let (mut du, mut ds) = (0.0_f64, 0.0_f64);
            for n in 0..a.mesh.nodes.len() {
                let u = a.displacement[n];
                let want = by.direction(Vec3::new(u[0], u[1], u[2])).to_array();
                du = du.max(norm(sub(b.displacement[n], want)) / top);
                ds = ds.max((a.von_mises[n] - b.von_mises[n]).abs() / most);
            }
            near(du, 0.0, ROUND_OFF, &format!("{what}, turned: movement"));
            near(ds, 0.0, ROUND_OFF, &format!("{what}, turned: stress"));
            let (ea, eb) = (&a.error_estimate, &b.error_estimate);
            near(
                eb.as_ref().unwrap().overall_percent / ea.as_ref().unwrap().overall_percent,
                1.0,
                1e-6,
                "turned: error estimate",
            );
            // Where the directions point now is in the notes, only when the part is turned.
            let says = |r: &RunResults| r.mesh.notes.iter().any(|n| n.contains("which is turned"));
            assert!(says(&b) && !says(&a));
            // The material does matter: with directions left behind the answer is another.
            let mut left = t.p.clone();
            let back = by.inverse();
            let o = &mut left.material_cells[0].orientation;
            o.direction1 = back.direction(o.direction1);
            o.direction2 = back.direction(o.direction2);
            o.direction3 = back.direction(o.direction3);
            let wrong =
                simplesim_solver::adaptive::run(&left, t.study, &mesher, &RunControl::new())
                    .unwrap();
            let other = wrong
                .displacement_magnitude()
                .into_iter()
                .fold(0.0, f64::max);
            assert!((other / top - 1.0).abs() > 0.01, "{other} {top}");
        }
    }
}

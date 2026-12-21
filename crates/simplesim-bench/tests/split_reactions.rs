//! Loads on part of a face, against statics (issue #327): a pressure on one piece of a
//! split face, or of a split edge in 2D, must give a support force of pressure × area.
//! The parts are meshed by Gmsh and run as studies, the way the app runs them. Needs
//! Gmsh; without it the test is skipped unless `SIMPLESIM_REQUIRE_GMSH=1`.
//!
//! Reference values (elementary statics and areas, derived here, no book needed): the
//! resultant of a uniform pressure p
//! - on a flat piece of area A is p A along its inward normal: A = π d²/4 for a circle,
//!   width × length for a strip;
//! - on a piece of a cylinder (radius r, length L along Z) cut off by the plane x = a is
//!   p · 2√(r² − a²) · L along −X. (The pressure forces on a closed surface cancel, so the
//!   force on the round piece is that on the flat rectangle through its straight edges,
//!   whatever is between: −∫ n dA depends on the border only.)
//! - on a length s of an edge of a plate of thickness t is p s t.
//!
//! The strip, the cylinder and the edge have straight borders, which the mesh follows
//! exactly, so these are matched to round-off. The circle's border is followed by
//! parabolas (Tet10), so its area is very slightly off: 0.05 % is allowed.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::f64::consts::PI;

use simplesim_core::run::{Point, RunControl, RunResults};
use simplesim_core::*;
use simplesim_mesh::{Solid, build_step, import_cad, split};

/// Pressure (MPa) of every load here.
const P: f64 = 2.5;
/// Relative tolerance of the cases the mesh follows exactly.
const EXACT: f64 = 1e-8;
/// Relative tolerance of the circle.
const CIRCLE: f64 = 5e-4;

fn gmsh() -> bool {
    if simplesim_mesh::is_available() {
        return true;
    }
    assert!(
        !std::env::var("SIMPLESIM_REQUIRE_GMSH").is_ok_and(|v| v == "1"),
        "Gmsh is required (SIMPLESIM_REQUIRE_GMSH=1) but could not be loaded"
    );
    eprintln!("Gmsh not available: test skipped");
    false
}

struct Model {
    s: Session,
    part: PartId,
    study: StudyId,
}

impl Model {
    /// The part with a steel 3D study, elements of `size` mm.
    fn new(solid: &Solid, size: f64) -> Self {
        let bytes = build_step(solid).unwrap();
        let cad = import_cad("part.step", &bytes).unwrap();
        let mut s = Session::new(Project::new("Split"));
        let part = Command::AddPart {
            name: "Part".into(),
            step: StepFile::new("part.step", bytes),
            faces: cad.faces,
            edges: cad.edges,
        };
        let part = PartId(s.apply(part).unwrap().created[0]);
        let mut m = Self {
            s,
            part,
            study: StudyId(0),
        };
        m.study = m.new_study(Dimension::Solid3d, None, size);
        m
    }

    fn new_study(
        &mut self,
        dimension: Dimension,
        section: Option<SectionId>,
        size: f64,
    ) -> StudyId {
        let study = Command::NewStudy {
            name: "Static".into(),
            dimension,
            part: Some(self.part),
            section,
        };
        let study = StudyId(self.s.apply(study).unwrap().created[0]);
        let steel = Command::AddMaterial {
            material: Material {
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
            },
        };
        let material = Some(MaterialId(self.s.apply(steel).unwrap().created[0]));
        self.s
            .apply(Command::SetStudyMaterial { study, material })
            .unwrap();
        let settings = MeshSettings {
            size: MeshSize::Value { size },
            element: ElementOrder::Quadratic,
            ..Default::default()
        };
        self.s
            .apply(Command::SetMeshSettings { study, settings })
            .unwrap();
        study
    }

    fn part(&self) -> &Part {
        self.s.project().part(self.part).unwrap()
    }

    fn flat(&self, n: [f64; 3]) -> FaceId {
        let mut faces = self.part().whole_faces().iter();
        let n = Vec3::new(n[0], n[1], n[2]);
        let found = faces.find(|f| f.normal.is_some_and(|m| m.minus(n).length() < 1e-9));
        found.unwrap().id
    }

    fn split(&mut self, kind: SplitLineKind) {
        let cmd = split::add_line(self.s.project(), self.part, "Split", kind).unwrap();
        self.s.apply(cmd).unwrap();
    }

    /// The piece of a face with the smallest area, and that area.
    fn smallest(&self, face: FaceId) -> (FaceId, f64) {
        let pieces = self.part().pieces_of(face).unwrap();
        let area = |f: FaceId| self.part().find_face(f).unwrap().area;
        let all = pieces.into_iter().map(|f| (f, area(f)));
        all.min_by(|a, b| a.1.total_cmp(&b.1)).unwrap()
    }

    fn fix_and_press(&mut self, fixed: Target, pressed: Target) {
        let study = self.study;
        self.s
            .apply(Command::AddFixture {
                study,
                name: "Fixed".into(),
                target: fixed,
                kind: FixtureKind::Fixed,
            })
            .unwrap();
        self.s
            .apply(Command::AddLoad {
                study,
                name: "Pressure".into(),
                target: pressed,
                kind: LoadKind::Pressure { value: P.into() },
            })
            .unwrap();
    }

    fn faces(&self, faces: Vec<FaceId>) -> Target {
        Target::Faces {
            part: self.part,
            faces,
        }
    }

    fn run(&self) -> RunResults {
        let project = self.s.project();
        let r = simplesim_solver::run_study(
            project,
            self.study,
            |p, st, c| simplesim_mesh::mesh_part(p, st, c).map_err(|e| e.to_string()),
            &RunControl::new(),
        )
        .unwrap();
        assert!(r.checks.all_ok(), "{:?}", r.checks.lines());
        r
    }
}

fn check(what: &str, r: &RunResults, want: Point, tolerance: f64) {
    let size = want.iter().map(|v| v.abs()).fold(0.0, f64::max);
    println!("{what}: reaction {:?}, statics {want:?}", r.reaction_total);
    for (got, want) in r.reaction_total.iter().zip(want) {
        assert!(
            (got - want).abs() <= tolerance * size,
            "{what}: {got} against {want}"
        );
    }
}

/// 40 × 30 × 10 plate.
fn plate() -> Solid {
    Solid::cuboid([0.0; 3], [40.0, 30.0, 10.0])
}

#[test]
fn pressure_on_a_circle_of_a_flat_face() {
    if !gmsh() {
        return;
    }
    let mut m = Model::new(&plate(), 4.0);
    let top = m.flat([0.0, 0.0, 1.0]);
    m.split(SplitLineKind::Circle {
        face: top,
        centre: Vec3::new(17.0, 14.0, 10.0),
        diameter: 16.0,
    });
    let (disc, area) = m.smallest(top);
    let exact = PI * 16.0 * 16.0 / 4.0;
    assert!((area - exact).abs() < 1e-9 * exact);
    m.fix_and_press(m.faces(vec![m.flat([0.0, 0.0, -1.0])]), m.faces(vec![disc]));
    check("circle", &m.run(), [0.0, 0.0, P * exact], CIRCLE);
}

#[test]
fn pressure_on_a_strip_of_a_flat_face() {
    if !gmsh() {
        return;
    }
    let mut m = Model::new(&plate(), 4.0);
    let top = m.flat([0.0, 0.0, 1.0]);
    m.split(SplitLineKind::Plane {
        faces: vec![top],
        plane: SplitPlane::Axis {
            axis: PartAxis::X,
            position: 13.0,
        },
    });
    let (strip, _) = m.smallest(top);
    m.fix_and_press(
        m.faces(vec![m.flat([0.0, 0.0, -1.0])]),
        m.faces(vec![strip]),
    );
    check("strip", &m.run(), [0.0, 0.0, P * 13.0 * 30.0], EXACT);
}

#[test]
fn pressure_on_a_piece_of_a_round_face() {
    if !gmsh() {
        return;
    }
    let (r, l, a) = (10.0f64, 50.0, 6.0);
    let mut m = Model::new(&Solid::cylinder([0.0; 3], [0.0, 0.0, l], r), 4.0);
    let round = |m: &Model| {
        let mut faces = m.part().whole_faces().iter();
        faces.find(|f| f.kind == FaceKind::Cylinder).unwrap().id
    };
    let side = round(&m);
    m.split(SplitLineKind::Plane {
        faces: vec![side],
        plane: SplitPlane::Axis {
            axis: PartAxis::X,
            position: a,
        },
    });
    let (piece, _) = m.smallest(side);
    m.fix_and_press(
        m.faces(vec![m.flat([0.0, 0.0, -1.0])]),
        m.faces(vec![piece]),
    );
    // The pressure pushes the piece to −X; the support pushes back.
    let force = P * 2.0 * (r * r - a * a).sqrt() * l;
    check("round face", &m.run(), [force, 0.0, 0.0], EXACT);
}

#[test]
fn a_load_on_a_whole_face_is_the_same_after_a_split() {
    if !gmsh() {
        return;
    }
    let mut m = Model::new(&plate(), 4.0);
    let top = m.flat([0.0, 0.0, 1.0]);
    m.fix_and_press(m.faces(vec![m.flat([0.0, 0.0, -1.0])]), m.faces(vec![top]));
    let want = [0.0, 0.0, P * 40.0 * 30.0];
    check("before", &m.run(), want, EXACT);
    m.split(SplitLineKind::Circle {
        face: top,
        centre: Vec3::new(17.0, 14.0, 10.0),
        diameter: 16.0,
    });
    m.split(SplitLineKind::Plane {
        faces: vec![top, m.flat([0.0, 0.0, -1.0])],
        plane: SplitPlane::Axis {
            axis: PartAxis::X,
            position: 13.0,
        },
    });
    // The two pieces of the support and the four of the load share all their area.
    check("after", &m.run(), want, EXACT);
}

#[test]
fn pressure_on_part_of_an_edge_in_2d() {
    if !gmsh() {
        return;
    }
    let mut m = Model::new(&plate(), 4.0);
    let source = SectionSource::Plane {
        origin: Vec3::new(0.0, 0.0, 5.0),
        normal: Vec3::new(0.0, 0.0, 1.0),
    };
    let axes = InPlaneAxes {
        u: Vec3::new(1.0, 0.0, 0.0),
        v: Vec3::new(0.0, 1.0, 0.0),
    };
    let shape = simplesim_mesh::section_shape(m.part(), &source, &axes, None).unwrap();
    let edge_at = |y: f64| {
        let mut edges = shape.edges.iter();
        edges.find(|e| (e.midpoint.y - y).abs() < 1e-9).unwrap().id
    };
    let (bottom, top) = (edge_at(0.0), edge_at(30.0));
    let section = Command::AddSection {
        name: "Cut".into(),
        part: m.part,
        source,
        axes,
        axis: None,
        edges: shape.edges.clone(),
    };
    let section = SectionId(m.s.apply(section).unwrap().created[0]);
    for (name, from, at) in [
        ("A", EdgeEnd::Start, SplitAt::Distance { distance: 7.0 }),
        ("B", EdgeEnd::End, SplitAt::Percent { percent: 45.0 }),
    ] {
        let place = SplitPointPlace {
            edge: top,
            from,
            at,
        };
        let cmd = split::add_point(m.s.project(), section, name, place).unwrap();
        m.s.apply(cmd).unwrap();
    }
    // The middle piece runs from 7 mm to 55 % of 40 mm = 22 mm.
    let pieces =
        m.s.project()
            .section(section)
            .unwrap()
            .pieces_of(top)
            .unwrap();
    let thickness = 6.0;
    m.study = m.new_study(Dimension::PlaneStress { thickness }, Some(section), 3.0);
    let edges = |edges| Target::Edges { section, edges };
    m.fix_and_press(edges(vec![bottom]), edges(vec![pieces[1]]));
    let r = simplesim_solver::run_study_2d(
        m.s.project(),
        m.study,
        |p, sec, st, c| simplesim_mesh::mesh_section(p, sec, st, c).map_err(|e| e.to_string()),
        &RunControl::new(),
    )
    .unwrap();
    assert!(r.checks.all_ok(), "{:?}", r.checks.lines());
    check("edge", &r, [0.0, P * 15.0 * thickness, 0.0], EXACT);
}

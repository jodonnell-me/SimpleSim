//! NAFEMS LE3 and LE5 with shell elements: the thin-shell tests that [`super::nafems_le3()`] and
//! [`super::nafems_le5()`] run with solids, as shells (gated).

use super::nafems_le3::patch_centre;
use crate::case::{
    Case, FacePick, FixtureSpec, Geometry, Level, LoadSpec, PartEdgeFixtureSpec, PartEdgeLoadSpec,
    PartEdgePick,
};
use simplesim_core::{FaceKind, FixtureKind, ForceDirection, ForceDistribution, LoadKind, Vec3};

fn force(x: f64, y: f64) -> LoadKind {
    LoadKind::Force {
        direction: ForceDirection::Vector {
            force: Vec3::new(x, y, 0.0),
            system: None,
        },
        distribution: ForceDistribution::Total,
    }
}

/// Radius of the middle of the shell of LE3 (mm).
const R: f64 = 10_000.0;
/// Radius of the patches of LE3 that stand in for points (mm).
const PATCH: f64 = 100.0;

/// The hemisphere of radius [`R`], dome up, with a round patch of radius [`PATCH`] at the top and
/// half of one at each of the four loaded points on the rim.
fn hemisphere() -> String {
    // The seam of the sphere is turned away from the loads. Its flat side goes.
    format!(
        "Sphere(1) = {{0,0,0, {R}, 0, Pi/2, 2*Pi}};
Rotate {{ {{0,0,1}}, {{0,0,0}}, Pi/4 }} {{ Volume{{1}}; }}
Cylinder(2) = {{-{far},0,0, {long},0,0, {PATCH}}};
Cylinder(3) = {{0,-{far},0, 0,{long},0, {PATCH}}};
Cylinder(4) = {{0,0,{near}, 0,0,{far}, {PATCH}}};
s() = Abs(Boundary{{ Volume{{1}}; }});
Delete {{ Volume{{1}}; }}
Recursive Delete {{ Surface{{s(1)}}; }}
p() = BooleanIntersection{{ Surface{{s(0)}}; }}{{ Volume{{2,3,4}}; }};
q() = BooleanDifference{{ Surface{{s(0)}}; Delete; }}{{ Volume{{2,3,4}}; Delete; }};
Coherence;",
        far = 1.5 * R,
        long = 3.0 * R,
        near = 0.5 * R,
    )
}

/// NAFEMS LE3 with shell elements: a hemisphere of radius 10 m, 0.04 m thick, pulled outwards at
/// two opposite points of its rim and pushed inwards at the two between them. Gated.
///
/// Case sheet: geometry, material, thickness and target are those of [`super::nafems_le3()`],
/// which also says what is not confirmed. The differences:
/// * The whole hemisphere instead of a quarter. A symmetry support on the edge of a shell must
///   hold turns too, and the fixtures on edges hold either all turns or none.
/// * So the loads are 4 kN at each of the four points: on the quarter model 2 kN each, half of
///   it on each side of the plane of symmetry.
/// * The surface is the middle of the shell. The loads act on half discs of radius 100 mm, as in
///   the solid case.
/// * **What the patch costs.** The 100 mm patches take about 0.6 % off the movement: with 30, 100 and
///   400 mm it is 0.25, 0.88 and 3.6 % below the target (found in the review of 0.9.6). A series
///   solution for true point loads gives 184.97 mm. So what remains of the error is the model of the
///   load and not the element. (Patches stay at 100 mm, as in the solid case.)
/// * Held by a patch of radius 100 mm at the top, "Fixed". The load turned by 90° about Z is its
///   own opposite, and it is the same in the mirrors x = 0 and y = 0: so the point at the top
///   does not move and does not turn, and the support carries no force. Held over the size of the patch
///   it makes the shell stiffer by an amount that vanishes with the patch.
pub fn nafems_le3_shell() -> Case {
    // Half a disc has its centre of area as far from its straight edge as a quarter disc.
    let [along, across, _] = patch_centre(R);
    let patch = |centre: [f64; 3]| {
        vec![
            FacePick::any()
                .with_kind(FaceKind::Sphere)
                .with_centre(centre),
        ]
    };
    let load = |name: &str, [x, y]: [f64; 2], out: f64| LoadSpec {
        name: name.into(),
        faces: patch([x * along, y * along, across]),
        kind: force(out * x * 4000.0, out * y * 4000.0),
    };
    Case {
        name: "nafems-le3-shell".into(),
        description:
            "NAFEMS LE3 with shell elements: a thin hemispherical shell pushed and pulled \
                      by point loads at the rim."
                .into(),
        geometry: Geometry::Surfaces {
            script: hemisphere(),
            thickness: 40.0,
        },
        fixtures: vec![FixtureSpec {
            name: "Top".into(),
            faces: patch([0.0, 0.0, along]),
            kind: FixtureKind::Fixed,
        }],
        loads: vec![
            load("Outward at +X", [1.0, 0.0], 1.0),
            load("Outward at -X", [-1.0, 0.0], 1.0),
            load("Inward at +Y", [0.0, 1.0], -1.0),
            load("Inward at -Y", [0.0, -1.0], -1.0),
        ],
        gated: true,
        sizes: [2000.0, 1000.0, 500.0],
        level: Level::Pr,
        // 9 s of 15 s for all runs of the case.
        fine_level: Level::Nightly,
        extra_constraints: None,
        ..super::nafems_le3()
    }
}

/// Length of the beam of LE5 along X (mm).
const LENGTH: f64 = 10_000.0;

/// NAFEMS LE5 with shell elements: a Z-section 10 m long with walls of 0.1 m, held at one end and
/// twisted by forces on the ends of its flanges. Gated.
///
/// Case sheet: material, target and what is not confirmed are those of [`super::nafems_le5()`].
/// The surfaces are the middles of the walls: the web at y = 0 from z = -1000 to 1000, the upper
/// flange to y = 1000 and the lower one to y = -1000. The end x = 0 is "Fixed"; each force of
/// 0.6 MN is spread evenly over the end edge of its flange. The stress is that in the middle of
/// the sheet, at the free edge of the lower flange.
pub fn nafems_le5_shell() -> Case {
    let solid = super::nafems_le5();
    let end = |name: &str, z: f64, fy: f64| PartEdgeLoadSpec {
        name: name.into(),
        edges: vec![PartEdgePick::OnPlanes(vec![
            ([1.0, 0.0, 0.0], LENGTH),
            ([0.0, 0.0, 1.0], z),
        ])],
        kind: force(0.0, fy),
    };
    Case {
        name: "nafems-le5-shell".into(),
        description:
            "NAFEMS LE5 with shell elements: a Z-section beam fixed at one end and twisted \
                      at the other."
                .into(),
        geometry: Geometry::Surfaces {
            // A rectangle in the XZ plane is one in the XY plane, turned about X.
            script: format!(
                "Rectangle(1) = {{0,-1000,0, {LENGTH},2000}};
Rotate {{ {{1,0,0}}, {{0,0,0}}, Pi/2 }} {{ Surface{{1}}; }}
Rectangle(2) = {{0,0,1000, {LENGTH},1000}};
Rectangle(3) = {{0,-1000,-1000, {LENGTH},1000}};
Coherence;"
            ),
            thickness: 100.0,
        },
        fixtures: Vec::new(),
        loads: Vec::new(),
        part_edge_fixtures: vec![PartEdgeFixtureSpec {
            name: "Fixed end".into(),
            edges: vec![PartEdgePick::OnPlanes(vec![([1.0, 0.0, 0.0], 0.0)])],
            kind: FixtureKind::Fixed,
        }],
        part_edge_loads: vec![
            end("Upper flange end force", 1000.0, 600_000.0),
            end("Lower flange end force", -1000.0, -600_000.0),
        ],
        gated: true,
        sizes: [500.0, 250.0, 125.0],
        level: Level::Pr,
        fine_level: Level::Pr,
        ..solid
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    /// Same target, material and wall as the solid cases, and the loads are in balance.
    #[test]
    fn the_shell_cases_are_those_of_the_solids() {
        for (shell, solid, wall) in [
            (nafems_le3_shell(), super::super::nafems_le3(), 40.0),
            (nafems_le5_shell(), super::super::nafems_le5(), 100.0),
        ] {
            assert!(shell.check().is_ok(), "{:?}", shell.check());
            assert!(shell.gated && !solid.gated);
            assert_eq!(shell.measures, solid.measures);
            assert_eq!(shell.material, solid.material);
            let Geometry::Surfaces { thickness, .. } = shell.geometry else {
                panic!("not a shell");
            };
            assert_eq!(thickness, wall);
        }
    }
    /// The surface of LE3 is the hemisphere and nothing else, with a patch at each load.
    #[test]
    fn the_hemisphere_is_open_and_has_its_patches() {
        if !simplesim_mesh::is_available() {
            return;
        }
        let bytes = simplesim_mesh::testing::cad_of_script(&hemisphere(), "step").unwrap();
        let cad = simplesim_mesh::read_cad("dome.step", &bytes).unwrap();
        let faces = cad.surfaces.unwrap().part.faces;
        assert_eq!(faces.len(), 6);
        assert!(faces.iter().all(|f| f.kind == FaceKind::Sphere));
        let area: f64 = faces.iter().map(|f| f.area).sum();
        assert!((area / (std::f64::consts::TAU * R * R) - 1.0).abs() < 1e-9);
    }
}

//! NAFEMS LE3, the hemispherical shell with point loads (a thin-shell test, run here with
//! solids and tracked, not gated).

use crate::case::{
    Case, Component, FacePick, FixtureSpec, Geometry, Level, LoadSpec, Location, MaterialSpec,
    Measure,
};
use simplesim_core::run::FeMesh;
use simplesim_core::{FaceKind, FixtureKind, ForceDirection, ForceDistribution, LoadKind, Vec3};
use simplesim_mesh::Solid;

/// Mid-surface radius (mm).
const R: f64 = 10_000.0;
/// Wall thickness (mm).
const T: f64 = 40.0;
/// Radius of the patch that stands in for a point load (mm).
const PATCH: f64 = 100.0;
/// Force on each patch in the quarter model (N): the 2 kN of the published quarter-model
/// description (see the case sheet of [`nafems_le3`]).
const PATCH_FORCE: f64 = 2_000.0;

/// The quarter hemisphere (x, y, z >= 0, dome up, equator at z = 0) with a round patch
/// marked on its outer face at A = (R, 0, 0) and at C = (0, R, 0).
///
/// The shell is the ball of radius R + t/2 minus the ball of radius R - t/2, cut to the
/// first octant. A patch is the part of the outer face inside a cylinder of radius
/// [`PATCH`] around the X axis (at A) or the Y axis (at C), split off with
/// [`Solid::imprint`]; the shape is unchanged.
fn quarter_shell() -> Solid {
    let shell = Solid::sphere([0.0; 3], R + T / 2.0)
        .cut(Solid::sphere([0.0; 3], R - T / 2.0))
        .intersect(Solid::cuboid([0.0; 3], [R + 100.0; 3]));
    let at_a = Solid::cylinder([R - 200.0, 0.0, 0.0], [400.0, 0.0, 0.0], PATCH);
    let at_c = Solid::cylinder([0.0, R - 200.0, 0.0], [0.0, 400.0, 0.0], PATCH);
    shell.imprint(at_a).imprint(at_c)
}

/// Centre of area of the quarter-disc patch cut out of the outer sphere (radius `rs`)
/// by a cylinder of radius [`PATCH`] whose axis runs through the sphere centre and
/// along the line of sight, as (along the axis, across one, across the other) in mm.
///
/// Surface points are (x, rho cos f, rho sin f) with x = sqrt(rs^2 - rho^2), 0 <= f <=
/// pi/2 and area element (rs / x) rho d rho d f, so the centre of area is
/// x_c = int rho rs d rho / int rho rs / x d rho and, because int cos f = int sin f = 1
/// over the quarter and the f-range is pi/2, c = int rho^2 rs / x d rho /
/// (pi/2 int rho rs / x d rho). (Integrals over rho from 0 to the patch radius, by
/// Simpson's rule.)
pub(super) fn patch_centre(rs: f64) -> [f64; 3] {
    let n = 20_000;
    let h = PATCH / n as f64;
    let (mut a, mut b, mut c) = (0.0, 0.0, 0.0);
    for i in 0..=n {
        let rho = i as f64 * h;
        let w = if i == 0 || i == n {
            1.0
        } else if i % 2 == 1 {
            4.0
        } else {
            2.0
        };
        let x = (rs * rs - rho * rho).sqrt();
        a += w * rho * rs;
        b += w * rho * rs / x;
        c += w * rho * rho * rs / x;
    }
    [a / b, c / (std::f64::consts::FRAC_PI_2 * b), 0.0]
}

/// The one node held against movement in Z (direction 2): the mesh node nearest the
/// equator mid-surface point 45 degrees between A and C, (R cos 45, R sin 45, 0).
///
/// The two symmetry rollers leave the shell free to slide in Z as a whole. The loads are
/// all in the XY plane and balance each other, so the force this single pin carries is
/// zero (up to round-off) and it does not change the answer; it only stops the
/// rigid-body slide.
pub fn pin_z(mesh: &FeMesh) -> Vec<(usize, usize)> {
    let c = R * std::f64::consts::FRAC_1_SQRT_2;
    let dist = |p: &[f64; 3]| (p[0] - c).powi(2) + (p[1] - c).powi(2) + p[2].powi(2);
    mesh.nodes
        .iter()
        .enumerate()
        .min_by(|a, b| dist(a.1).total_cmp(&dist(b.1)))
        .map(|(i, _)| vec![(i, 2)])
        .unwrap_or_default()
}

/// The pick for the patch at A (axis X) or at C (axis Y).
fn patch_pick(at_c: bool) -> FacePick {
    let [along, across, _] = patch_centre(R + T / 2.0);
    // At A the patch is the quarter disc y, z >= 0 about the X axis, so its centre is
    // (along, across, across); at C it is x, z >= 0 about the Y axis.
    let centre = if at_c {
        [across, along, across]
    } else {
        [along, across, across]
    };
    FacePick::any()
        .with_kind(FaceKind::Sphere)
        .with_centre(centre)
}

/// NAFEMS LE3: a thin hemispherical shell, R = 10 m, wall 0.04 m, loaded by radial point
/// forces at the equator (outward at two opposite points, inward at the two points 90
/// degrees away; 2 kN on each quarter of the model, see below). Modelled as one quarter
/// with symmetry rollers. Tracked, not
/// gated.
///
/// Case sheet
///
/// * Why tracked: LE3 is a thin-shell test (wall 0.04 m on R = 10 m, t / R = 1/250), and
///   the target is a shell result. A solid model needs several elements through the wall
///   and many along it; even the finest mesh run here is far from that, so the Tet10
///   result is expected to be stiff and well off the target. Owner decision of
///   2026-12-17: show it on the scoreboard, gate it once shell elements exist.
/// * Geometry: see `quarter_shell` (built in code). The dome is z >= 0 with its equator
///   (free edge) at z = 0; the quarter is x, y >= 0. R is read as the mid-surface radius
///   (the solid runs from R - 20 mm to R + 20 mm). UNCONFIRMED: whether NAFEMS quotes R
///   to the mid-surface, and whether NAFEMS LE3 has an 18 degree polar hole at the top.
///   This model has no hole (the full hemisphere is closed at the pole).
/// * Material: E = 68 250 MPa (68.25 GPa), nu = 0.3.
/// * Supports: symmetry rollers on the plane x = 0 (no movement in X) and the plane
///   y = 0 (no movement in Y). The equator edge and the dome are free. The symmetry
///   leaves the shell free to slide in Z, so one node on the equator, 45 degrees from A
///   and C, is held in Z (bench-only extra constraint [`pin_z`]). The loads balance in
///   the XY plane, so that pin carries no force and does not alter the result.
/// * Loads: a point load needs a point, and a solid has none (the answer under a true
///   point load is not finite). So each load is the equivalent total force spread
///   evenly over a round patch of radius 100 mm (2.5 wall thicknesses; the quarter of it
///   inside the model is a quarter disc) on the outer face: 2 kN along +X on the patch at
///   A = (R, 0, 0) and 2 kN along -Y on the patch at C = (0, R, 0). Why 2 kN and not
///   1 kN: the published quarter-model description has 2 kN on each quarter, and the
///   Altair OptiStruct listing (OS-V 0030) describes the full hemisphere as two pairs
///   of 4000 N, which is 4 kN across the symmetry plane = 2 kN on each half. (The first
///   version of this case used 1 kN, reading the 2 kN as the full-model load; the
///   Tet10 fine result was then 91.7 mm, about half the target, and the two listings
///   above say that reading was wrong.) Both listings are secondary and unverified. The
///   patch is cut in the geometry (imprint), not meshed specially; with a coarse mesh
///   the patch is only a few elements wide.
/// * Measure: ux at A on the mid-surface, point (R, 0, 0) = (10 000, 0, 0) mm,
///   0.185 m = 185 mm. The patch spreads the load, so the value read at the middle of the
///   patch differs a little from a true point load; this is part of why the case is not
///   gated.
/// * Reference: 0.185 m outward at the loaded point A, quoted for the Abaqus Benchmarks
///   Manual (section 4.2.3), the ESRD NAFEMS Benchmarks guide and Altair OptiStruct
///   verification OS-V 0030. SECONDARY LISTING, UNVERIFIED: those documents could not be
///   read when this case was written; the numbers come from search summaries only, so
///   section numbers and loads must be checked. The original is *The Standard NAFEMS
///   Benchmarks* (TNSB), NAFEMS (referenced, not copied).
pub fn nafems_le3() -> Case {
    Case {
        name: "nafems-le3".into(),
        description: "NAFEMS LE3: a thin hemispherical shell pushed and pulled by point loads \
                      at the equator, one quarter modelled (thin-walled; tracked, not gated)."
            .into(),
        geometry: Geometry::Built(quarter_shell()),
        material: MaterialSpec {
            orthotropic: None,
            youngs_modulus: 68_250.0,
            poisson_ratio: 0.3,
            density: 2.7e-9,
            yield_strength: None,
        },
        fixtures: vec![
            FixtureSpec {
                name: "Symmetry plane x = 0".into(),
                faces: vec![FacePick::plane([-1.0, 0.0, 0.0], 0.0)],
                kind: FixtureKind::Roller,
            },
            FixtureSpec {
                name: "Symmetry plane y = 0".into(),
                faces: vec![FacePick::plane([0.0, -1.0, 0.0], 0.0)],
                kind: FixtureKind::Roller,
            },
        ],
        loads: vec![
            LoadSpec {
                name: "Outward load at A".into(),
                faces: vec![patch_pick(false)],
                kind: LoadKind::Force {
                    direction: ForceDirection::Vector {
                        force: Vec3::new(PATCH_FORCE, 0.0, 0.0),
                        system: None,
                    },
                    distribution: ForceDistribution::Total,
                },
            },
            LoadSpec {
                name: "Inward load at C".into(),
                faces: vec![patch_pick(true)],
                kind: LoadKind::Force {
                    direction: ForceDirection::Vector {
                        force: Vec3::new(0.0, -PATCH_FORCE, 0.0),
                        system: None,
                    },
                    distribution: ForceDistribution::Total,
                },
            },
        ],
        measures: vec![Measure {
            name: "displacement in X at A (UX)".into(),
            component: Component::Ux,
            location: Location::Point([R, 0.0, 0.0]),
            reference: 185.0,
            source: "NAFEMS LE3 (The Standard NAFEMS Benchmarks), target ux = 0.185 m = 185 mm \
                     at the loaded point A, as listed for the Abaqus Benchmarks Manual \
                     (4.2.3), the ESRD NAFEMS Benchmarks guide and Altair OS-V 0030; \
                     secondary listing, unverified (documents not read); 18 degree polar \
                     hole unconfirmed"
                .into(),
        }],
        gated: false,
        // Wall 40 mm.
        sizes: [400.0, 200.0, 100.0],
        level: Level::Nightly,
        fine_level: Level::Pr,
        extra_constraints: Some(pin_z),
        part_edge_fixtures: Vec::new(),
        part_edge_loads: Vec::new(),
        two_d: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_case_is_well_formed_and_tracked() {
        let c = nafems_le3();
        assert!(c.check().is_ok(), "{:?}", c.check());
        assert!(!c.gated);
        assert_eq!(c.level, Level::Nightly);
        assert_eq!(c.measures[0].reference, 185.0);
        assert!(c.measures[0].source.contains("unverified"));
    }

    #[test]
    fn the_patch_centre_is_where_a_quarter_disc_on_a_sphere_has_it() {
        // A flat quarter disc of radius a has its centre at 4a / (3 pi) from both
        // straight edges (Beer & Johnston, Mechanics for Engineers, table of centroids);
        // the sphere is so shallow here (a / R = 0.01) that the cap differs by < 1e-4 of
        // that, and the centre sits just under the sphere's top, at R - a^2 / (4 R) or so.
        let rs = R + T / 2.0;
        let [along, across, zero] = patch_centre(rs);
        let flat = 4.0 * PATCH / (3.0 * std::f64::consts::PI);
        assert!((across - flat).abs() < 1e-3 * flat, "{across} vs {flat}");
        assert_eq!(zero, 0.0);
        // Depth below the top of the sphere: a few mm at most.
        assert!(rs - along > 0.0 && rs - along < 1.0, "{along}");
    }

    #[test]
    fn pin_z_holds_the_node_nearest_the_45_degree_equator_point() {
        let c = R * std::f64::consts::FRAC_1_SQRT_2;
        let mesh = FeMesh {
            nodes: vec![
                [R, 0.0, 0.0],
                [c + 1.0, c, 0.0],
                [c, c, 500.0],
                [0.0, R, 0.0],
            ],
            ..FeMesh::default()
        };
        assert_eq!(pin_z(&mesh), vec![(1, 2)]);
        assert!(pin_z(&FeMesh::default()).is_empty());
    }

    #[test]
    fn the_loads_are_the_published_quarter_model_ones_in_the_right_directions() {
        let c = nafems_le3();
        let force = |i: usize| match &c.loads[i].kind {
            LoadKind::Force {
                direction: ForceDirection::Vector { force, .. },
                ..
            } => (force.x, force.y, force.z),
            _ => (0.0, 0.0, 0.0),
        };
        assert_eq!(force(0), (2000.0, 0.0, 0.0));
        assert_eq!(force(1), (0.0, -2000.0, 0.0));
    }
}

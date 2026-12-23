//! NAFEMS LE5, the Z-section cantilever (a thin-shell test, run here with solids and
//! tracked, not gated).

use crate::case::{
    Case, Component, FacePick, FixtureSpec, Geometry, Level, LoadSpec, Location, MaterialSpec,
    Measure,
};
use simplesim_core::{FixtureKind, ForceDirection, ForceDistribution, LoadKind, Vec3};
use simplesim_mesh::Solid;

/// Length of the beam along X (mm).
const LENGTH: f64 = 10_000.0;
/// Wall thickness (mm).
const T: f64 = 100.0;
/// Distance from the web mid-line to each flange mid-line (half the 2 m web), mm.
const HALF_WEB: f64 = 1_000.0;
/// Flange width, from the web mid-line to the flange tip mid-line (mm).
const FLANGE: f64 = 1_000.0;
/// Each flange end force (N): 0.6 MN, a couple of 0.6 MN x 2 m = 1.2 MN m.
const END_FORCE: f64 = 600_000.0;

/// The Z-section solid: web and two flanges, extruded along X, with the end faces left
/// as three separate faces (web, upper flange, lower flange) so each flange end can be
/// loaded alone.
///
/// The published sizes are taken as mid-surface (centre-line) sizes: the web mid-line is
/// 2000 mm long at y = 0 from z = -1000 to +1000, the upper flange mid-line runs from
/// the web to y = +1000 at z = +1000 and the lower one to y = -1000 at z = -1000. The
/// solid adds half the thickness on each side of those lines: a flange is 100 mm thick
/// (z = 950 to 1050 for the upper one) and the web is 100 mm thick (y = -50 to 50) and
/// meets the flanges along their faces at z = +-950. Each flange ends exactly at its
/// mid-surface width, y = +1000 (upper) or -1000 (lower), so the flange tip face is at
/// the end of the 1 m mid-line. (The first version made the flanges 50 mm longer, to
/// y = +-1050, which put the measure point 50 mm inside the tip; fixed in
/// `fix/le5-flange-width`.)
fn section() -> Solid {
    let web_half = HALF_WEB - T / 2.0;
    let web = Solid::cuboid([0.0, -T / 2.0, -web_half], [LENGTH, T, 2.0 * web_half]);
    let upper = Solid::cuboid([0.0, -T / 2.0, web_half], [LENGTH, FLANGE + T / 2.0, T]);
    let lower = Solid::cuboid(
        [0.0, -FLANGE, -(web_half + T)],
        [LENGTH, FLANGE + T / 2.0, T],
    );
    // `join` keeps the seams, so the end face stays in three pieces.
    web.join(upper).join(lower)
}

/// Centre of area of the free end face of the upper flange (mm): y from -50 to 1000.
const UPPER_END: [f64; 3] = [LENGTH, (FLANGE - T / 2.0) / 2.0, HALF_WEB];
/// Centre of area of the free end face of the lower flange (mm): y from -1000 to 50.
const LOWER_END: [f64; 3] = [LENGTH, -(FLANGE - T / 2.0) / 2.0, -HALF_WEB];

/// NAFEMS LE5: a Z-section cantilever 10 m long, fixed at x = 0, twisted by a torque of
/// 1.2 MN m about X, applied as two 0.6 MN shear forces on the flange ends. Steel
/// (E = 210 000 MPa, nu = 0.3). Tracked: the numbers are shown on the scoreboard but do
/// not fail a run.
///
/// Case sheet
///
/// * Why tracked: LE5 is a thin-shell test (wall 0.1 m on a 10 m beam). As a solid model
///   the wall needs a very fine mesh before the answer settles, and the published target
///   is a shell result. Owner decision of 2026-12-17: show it on the scoreboard, gate it
///   once shell elements exist.
/// * Geometry: see `section` (built in code, mm). Section sizes 1 m flanges, 2 m web,
///   0.1 m wall are read as mid-surface sizes. UNCONFIRMED: whether NAFEMS quotes them
///   as mid-surface or outer sizes.
/// * Support: the end x = 0 fixed on all its faces (a full clamp, including the warping).
/// * Load: the torque is a couple of two forces, not a torque load on a face: 0.6 MN
///   along Y on each flange end face, upper flange +Y and lower flange -Y, each spread
///   over its end face. The couple is 0.6 MN x 2 m = 1.2 MN m about -X. The direction
///   of the torque in NAFEMS is UNCONFIRMED. The first trial run with the opposite
///   direction put the lower tip in tension (+96 MPa) instead of compression; since the
///   target is compressive and nothing else fixes the sign, the direction was reversed
///   so that the lower tip is in compression. Only the sign was decided that way: the
///   size of the load, the point and the mesh were not adjusted.
/// * Measure: sigma_xx at the lower flange tip mid-surface, 2.5 m from the fixed end
///   (point (2500, -1000, -1000) mm). UNCONFIRMED: which side of the section point A is
///   on, and whether it is at the flange tip or at the web junction. The warping stress
///   is largest at the flange tips and zero at the web, so the tip was chosen before any
///   result was looked at; the choice is a guess, not a fit.
/// * Result history: with the first geometry (flanges 50 mm too long, point 50 mm
///   inside the tip) the Tet10 error was about 10 %; with the flanges ending at the
///   mid-surface width the point is on the tip and the Tet10 error is 1.0 to 1.5 %.
///   Reported as measured; the reference was not changed.
/// * Reference: -108 MPa for sigma_xx at A, quoted for the Abaqus Benchmarks Manual
///   (section 4.2.5), the Ansys Verification Manual (VMFEBSTA-LE5) and Altair OptiStruct
///   verification OS-V 0040. SECONDARY LISTING, UNVERIFIED: those manuals could not be
///   read when this case was written; the numbers come from search summaries only, so
///   section and test numbers must be checked. The original is *The Standard NAFEMS
///   Benchmarks* (TNSB), NAFEMS (referenced, not copied).
pub fn nafems_le5() -> Case {
    let end = |name: &str, centre: [f64; 3], fy: f64| LoadSpec {
        name: name.into(),
        faces: vec![FacePick::plane([1.0, 0.0, 0.0], LENGTH).with_centre(centre)],
        kind: LoadKind::Force {
            direction: ForceDirection::Vector {
                force: Vec3::new(0.0, fy, 0.0),
                system: None,
            },
            distribution: ForceDistribution::Total,
        },
    };
    Case {
        name: "nafems-le5".into(),
        description: "NAFEMS LE5: a Z-section beam fixed at one end and twisted at the other \
                      (thin-walled; tracked, not gated)."
            .into(),
        geometry: Geometry::Built(section()),
        material: MaterialSpec {
            orthotropic: None,
            youngs_modulus: 210_000.0,
            poisson_ratio: 0.3,
            density: 7.85e-9,
            yield_strength: None,
        },
        fixtures: vec![FixtureSpec {
            name: "Fixed end".into(),
            faces: vec![FacePick::plane([-1.0, 0.0, 0.0], 0.0)],
            kind: FixtureKind::Fixed,
        }],
        loads: vec![
            end("Upper flange end force", UPPER_END, END_FORCE),
            end("Lower flange end force", LOWER_END, -END_FORCE),
        ],
        measures: vec![Measure {
            name: "stress in X at A (SX), lower flange tip".into(),
            component: Component::Sxx,
            location: Location::Point([2500.0, -FLANGE, -HALF_WEB]),
            reference: -108.0,
            source: "NAFEMS LE5 (The Standard NAFEMS Benchmarks), target -108 MPa for sigma_xx \
                     at A, as listed for the Abaqus Benchmarks Manual (4.2.5), Ansys \
                     Verification Manual (VMFEBSTA-LE5) and Altair OS-V 0040; secondary \
                     listing, unverified (manuals not read); position of A unconfirmed"
                .into(),
        }],
        gated: false,
        // Wall 100 mm.
        sizes: [200.0, 120.0, 70.0],
        level: Level::Nightly,
        fine_level: Level::Pr,
        extra_constraints: None,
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
        let c = nafems_le5();
        assert!(c.check().is_ok(), "{:?}", c.check());
        assert!(!c.gated);
        assert_eq!(c.level, Level::Nightly);
        assert_eq!(c.measures[0].reference, -108.0);
        assert!(c.measures[0].source.contains("unverified"));
    }

    #[test]
    fn the_end_forces_make_the_published_torque() {
        // Two forces along Y of 0.6 MN at z = +-1000 mm: |Mx| = |sum(-z Fy)|.
        let c = nafems_le5();
        let (mut mx, mut net) = (0.0, 0.0);
        for (load, z) in c.loads.iter().zip([HALF_WEB, -HALF_WEB]) {
            if let LoadKind::Force {
                direction: ForceDirection::Vector { force, .. },
                ..
            } = &load.kind
            {
                mx += -z * force.y;
                net += force.y;
            }
        }
        assert!((mx + 1.2e9).abs() < 1e-3, "{mx} N mm");
        assert!(net.abs() < 1e-9);
    }
}

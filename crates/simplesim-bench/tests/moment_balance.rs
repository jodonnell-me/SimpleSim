//! The moment balance check (issue #245) on the benchmark cases with a known reaction
//! moment, meshed by Gmsh at their coarse size (Tet10 and Tet4) and run as a study, the
//! way the app runs them. Needs Gmsh; without it the test is skipped unless
//! `SIMPLESIM_REQUIRE_GMSH=1`.
//!
//! Statics (the moments of the loads and of the reactions about any point cancel; the
//! moment of a force f at x about w is (x − w) × f — e.g. Beer & Johnston, *Vector
//! Mechanics for Engineers: Statics*, ch. 3 and 4, chapter numbers from memory, to be
//! checked), with each case's own numbers (see the case files):
//! - `cantilever`: F = 1000 N down (−Z) on the end x = L = 200 mm, wall at x = 0: the
//!   wall's moment about its centre (0, 10, 10) is −(L, 0, 0) × (0, 0, −F) = (0, −F L, 0).
//! - `torsion`: T = 100 000 N·mm about +Z on the end z = 100 of a shaft on the Z axis,
//!   fixed at z = 0: the fixed end's moment about the origin is (0, 0, −T).
//! - `torsion-remote`: the same shaft, the same T as a remote moment (rigid): (0, 0, −T).
//! - `remote-cantilever`: F = 1000 N down at (L + d, 10, 10), d = 50 mm, rigid: the wall's
//!   moment about (0, 10, 10) is (0, −F (L + d), 0).
#![allow(clippy::unwrap_used, clippy::expect_used)]

use simplesim_bench::cases;
use simplesim_bench::run::{SizeLabel, prepare};
use simplesim_core::run::{Point, RunControl};
use simplesim_core::{ElementOrder, MeshSettings};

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

fn cross3(a: Point, b: Point) -> Point {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

/// For each case, Tet10 and Tet4 at the coarse size: the moment check passes, and its
/// reaction moment, moved from its reference point c to the point w of the statics above
/// (M_w = M_c + (c − w) × R, R the reaction force), matches statics to 1e-6 relative.
#[test]
fn reaction_moments_of_the_benchmark_cases_match_statics() {
    if !gmsh() {
        return;
    }
    let (f, l, d, t) = (1000.0, 200.0, 50.0, 100_000.0);
    let checks: [(simplesim_bench::case::Case, Point, Point); 4] = [
        (cases::cantilever(), [0.0, 10.0, 10.0], [0.0, -f * l, 0.0]),
        (cases::torsion(), [0.0; 3], [0.0, 0.0, -t]),
        (cases::torsion_remote(), [0.0; 3], [0.0, 0.0, -t]),
        (
            cases::remote_cantilever(),
            [0.0, 10.0, 10.0],
            [0.0, -f * (l + d), 0.0],
        ),
    ];
    for (case, w, want) in checks {
        let mut prep = prepare(&case).unwrap();
        for order in [ElementOrder::Quadratic, ElementOrder::Linear] {
            prep.set_mesh_settings(MeshSettings {
                element: order,
                size: SizeLabel::Coarse.mesh_size(&case),
                min_size: None,
                curvature: None,
                controls: Vec::new(),
                adaptive: None,
                draft_shells: false,
            })
            .unwrap();
            let project = prep.project();
            let study = project.studies[0].id;
            let r = simplesim_solver::run_study(
                project,
                study,
                |part, settings, ctl| {
                    simplesim_mesh::mesh_part(part, settings, ctl).map_err(|e| e.to_string())
                },
                &RunControl::new(),
            )
            .unwrap();
            let m = r.checks.moment_balance.expect("the moments were checked");
            let shift = cross3(
                [
                    m.reference[0] - w[0],
                    m.reference[1] - w[1],
                    m.reference[2] - w[2],
                ],
                r.reaction_total,
            );
            let at_w: Point = std::array::from_fn(|k| m.reaction[k] + shift[k]);
            let size = want.iter().map(|v| v.abs()).fold(0.0, f64::max);
            println!(
                "{} {order:?}: {} nodes, reaction moment about {w:?} {at_w:?} (statics \
                 {want:?}), imbalance {:.2e}",
                case.name,
                r.mesh.nodes.len(),
                m.imbalance()
            );
            assert!(r.checks.moment_ok(), "{}: {m:?}", case.name);
            assert!(r.checks.all_ok(), "{}: {:?}", case.name, r.checks.lines());
            for k in 0..3 {
                assert!(
                    (at_w[k] - want[k]).abs() < 1e-6 * size,
                    "{} {order:?}: {at_w:?} vs {want:?}",
                    case.name
                );
            }
        }
    }
}

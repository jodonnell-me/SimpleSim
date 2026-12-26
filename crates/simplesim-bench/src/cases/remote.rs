//! Remote and bearing loads (issue #153): a shaft twisted by a remote moment, a
//! cantilever with a remote force, and a pin-loaded plate.

use crate::case::{
    Case, Component, FacePick, FixtureSpec, Geometry, Level, LoadSpec, Location, MaterialSpec,
    Measure,
};
use simplesim_core::{FixtureKind, LoadKind, RemoteConnection, Vec3};
use simplesim_mesh::Solid;
use std::f64::consts::PI;

fn steel() -> MaterialSpec {
    MaterialSpec {
        orthotropic: None,
        youngs_modulus: 200_000.0,
        poisson_ratio: 0.3,
        density: 7.85e-9,
        yield_strength: Some(250.0),
    }
}

/// The `torsion` shaft (R 10 mm, L 100 mm, steel, fixed at z = 0) twisted by a remote
/// moment T = 100 000 N·mm about +Z at P = (0, 0, 120), joined rigidly to the free end.
///
/// Case sheet: a circular section stays plane in torsion (Saint-Venant), so a rigid end
/// face carries the same answer as the exact traction T r / J of `torsion`: rim movement
/// φ R = T L R / (G J) = 0.08276 mm at (10, 0, 100) and τ = T R / J = 63.66 MPa at mid-length
/// (Timoshenko & Goodier, *Theory of Elasticity*, 3rd ed., section 101; Gere & Goodno,
/// *Mechanics of Materials*, 8th ed., eqs. 3-11 and 3-15 — section and equation numbers
/// from memory, to be checked, as in `torsion`). Gated, nightly.
pub fn torsion_remote() -> Case {
    let (r, len, t, e, nu): (f64, f64, f64, f64, f64) = (10.0, 100.0, 100_000.0, 200_000.0, 0.3);
    let j = PI * r.powi(4) / 2.0;
    let g = e / (2.0 * (1.0 + nu));
    Case {
        fine_level: Level::Nightly,
        name: "torsion-remote".into(),
        description: "The round shaft of 'torsion' twisted by a remote moment on its end \
                      (rigid connection): the same twist and shear stress."
            .into(),
        geometry: Geometry::Built(Solid::cylinder([0.0; 3], [0.0, 0.0, len], r)),
        material: steel(),
        fixtures: vec![FixtureSpec {
            name: "Fixed end".into(),
            faces: vec![FacePick::plane([0.0, 0.0, -1.0], 0.0)],
            kind: FixtureKind::Fixed,
        }],
        loads: vec![LoadSpec {
            name: "Remote twist".into(),
            faces: vec![FacePick::plane([0.0, 0.0, 1.0], len)],
            kind: LoadKind::Remote {
                point: Vec3::new(0.0, 0.0, len + 20.0),
                force: Vec3::default(),
                moment: Vec3::new(0.0, 0.0, t),
                mass: None,
                connection: RemoteConnection::Rigid,
            },
        }],
        measures: vec![
            Measure {
                name: "rim movement at the end (UY)".into(),
                component: Component::Uy,
                location: Location::Point([r, 0.0, len]),
                reference: t * len / (g * j) * r,
                source: "Timoshenko & Goodier, Theory of Elasticity, 3rd ed., section 101 \
                         (section number from memory, to be checked against the book), twist \
                         phi = T L / (G J), rim movement phi R = 0.08276 mm; Gere & Goodno, \
                         Mechanics of Materials, 8th ed., eq. 3-15"
                    .into(),
            },
            Measure {
                name: "shear stress at the surface (SYZ)".into(),
                component: Component::Syz,
                location: Location::Point([r, 0.0, len / 2.0]),
                reference: t * r / j,
                source: "Timoshenko & Goodier, Theory of Elasticity, 3rd ed., section 101 \
                         (section number from memory, to be checked against the book), \
                         tau = T R / J = 63.66 MPa; Gere & Goodno, Mechanics of Materials, \
                         8th ed., eq. 3-11"
                    .into(),
            },
        ],
        gated: true,
        sizes: [9.0, 4.5, 2.5],
        level: Level::Nightly,
        extra_constraints: None,
        part_edge_fixtures: Vec::new(),
        part_edge_loads: Vec::new(),
        two_d: None,
    }
}

/// The `cantilever` beam (200 × 20 × 20 mm, steel, wall at x = 0) with a remote force of
/// 1000 N down at P = (250, 10, 10), 50 mm beyond the end, joined rigidly to the end
/// face: the end carries F and the moment F d.
///
/// Case sheet: Timoshenko beam (as `cantilever`): tip deflection
/// F L³/(3EI) + F d L²/(2EI) + F L/(κ G A) with Cowper's κ (J. Appl. Mech. 33(2), 1966),
/// the end-moment term M L²/(2EI) (Gere & Goodno, *Mechanics of Materials*, table of
/// cantilever deflections — to be checked); bending stress at L/2:
/// F (L/2 + d) c / I = 112.5 MPa. The 3D clamped root makes the beam about 0.7 % stiffer
/// than the formula (see `cantilever`), and the rigid end a little more, so the case is
/// tracked, not gated; nightly.
pub fn remote_cantilever() -> Case {
    let (e, nu, l, w, f, d): (f64, f64, f64, f64, f64, f64) =
        (200_000.0, 0.3, 200.0, 20.0, 1000.0, 50.0);
    let i = w.powi(4) / 12.0;
    let g = e / (2.0 * (1.0 + nu));
    let kappa = 10.0 * (1.0 + nu) / (12.0 + 11.0 * nu);
    let tip =
        f * l.powi(3) / (3.0 * e * i) + f * d * l * l / (2.0 * e * i) + f * l / (kappa * g * w * w);
    Case {
        fine_level: Level::Nightly,
        name: "remote-cantilever".into(),
        description: "A square beam fixed at one end, pulled down by a force 50 mm beyond its \
                      free end through a rigid remote load: tip deflection and bending stress."
            .into(),
        geometry: Geometry::Built(Solid::cuboid([0.0; 3], [l, w, w])),
        material: steel(),
        fixtures: vec![FixtureSpec {
            name: "Wall".into(),
            faces: vec![FacePick::plane([-1.0, 0.0, 0.0], 0.0)],
            kind: FixtureKind::Fixed,
        }],
        loads: vec![LoadSpec {
            name: "Remote force".into(),
            faces: vec![FacePick::plane([1.0, 0.0, 0.0], l)],
            kind: LoadKind::Remote {
                point: Vec3::new(l + d, w / 2.0, w / 2.0),
                force: Vec3::new(0.0, 0.0, -f),
                moment: Vec3::default(),
                mass: None,
                connection: RemoteConnection::Rigid,
            },
        }],
        measures: vec![
            Measure {
                name: "tip deflection (UZ)".into(),
                component: Component::Uz,
                location: Location::Point([l, w / 2.0, w / 2.0]),
                reference: -tip,
                source: "Timoshenko beam: F L^3/(3EI) + F d L^2/(2EI) + F L/(kappa G A), \
                         Cowper (1966) J. Appl. Mech. 33(2) 335-340 for kappa; end-moment term \
                         from Gere & Goodno, Mechanics of Materials (to be checked)"
                    .into(),
            },
            Measure {
                name: "bending stress at L/2 (SX)".into(),
                component: Component::Sxx,
                location: Location::Point([l / 2.0, w / 2.0, w]),
                reference: f * (l / 2.0 + d) * (w / 2.0) / i,
                source: "Gere & Goodno, Mechanics of Materials, 8th ed., flexure formula \
                         (eq. 5-13), sigma = F (L/2 + d) c / I = 112.5 MPa"
                    .into(),
            },
        ],
        gated: false,
        sizes: [10.0, 6.0, 4.0],
        level: Level::Nightly,
        extra_constraints: None,
        part_edge_fixtures: Vec::new(),
        part_edge_loads: Vec::new(),
        two_d: None,
    }
}

/// A pin-loaded plate: 200 × 40 × 5 mm, a hole of radius 5 mm at (20, 20), fixed at the
/// far end x = 200, the pin pulling with 10 000 N along −X (a bearing load on the hole).
///
/// Case sheet: away from the hole and the fixed end the plate is in plain tension, so
/// the stress across a section is the net-section value F / (W t) = 50 MPa (statics;
/// Saint-Venant). Read at the middle of the section x = 110 (2.25 widths from
/// each disturbance). Tracked, not gated (a point reading of a statics value); nightly.
pub fn bearing_plate() -> Case {
    let (l, w, t, r, f) = (200.0, 40.0, 5.0, 5.0, 10_000.0);
    let plate = Solid::cuboid([0.0; 3], [l, w, t]).cut(Solid::cylinder(
        [20.0, w / 2.0, -1.0],
        [0.0, 0.0, t + 2.0],
        r,
    ));
    Case {
        fine_level: Level::Nightly,
        name: "bearing-plate".into(),
        description: "A plate pulled by a pin in a hole near one end (bearing load) and held at \
                      the other: the stress across the plate is the pull over the section."
            .into(),
        geometry: Geometry::Built(plate),
        material: steel(),
        fixtures: vec![FixtureSpec {
            name: "Far end".into(),
            faces: vec![FacePick::plane([1.0, 0.0, 0.0], l)],
            kind: FixtureKind::Fixed,
        }],
        loads: vec![LoadSpec {
            name: "Pin".into(),
            faces: vec![FacePick::cylinder(r)],
            kind: LoadKind::Bearing {
                force: Vec3::new(-f, 0.0, 0.0),
            },
        }],
        measures: vec![Measure {
            name: "stress across the plate (SX)".into(),
            component: Component::Sxx,
            location: Location::Point([110.0, w / 2.0, t / 2.0]),
            reference: f / (w * t),
            source: "statics: net-section stress F / (W t) = 50 MPa away from the hole and \
                     the fixed end (Saint-Venant)"
                .into(),
        }],
        gated: false,
        sizes: [8.0, 4.0, 2.0],
        level: Level::Nightly,
        extra_constraints: None,
        part_edge_fixtures: Vec::new(),
        part_edge_loads: Vec::new(),
        two_d: None,
    }
}

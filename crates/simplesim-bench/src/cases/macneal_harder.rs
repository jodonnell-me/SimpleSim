//! MacNeal and Harder's set of standard problems, as solid models: the straight
//! cantilever, the curved beam, the twisted beam and the thick-walled cylinder.
//!
//! The paper is R. H. MacNeal and R. L. Harder, "A proposed standard set of problems to
//! test finite element accuracy", *Finite Elements in Analysis and Design* 1 (1985) 3-20.
//! The paper was **not** available when these case sheets were written: every MacNeal
//! and Harder target value below is quoted *from memory, to be checked against the
//! source* (the paper, or the Abaqus Benchmarks Manual "MacNeal-Harder" section, or the
//! Code_Aster SSLV tests). Where a value could be rebuilt from theory, the theory value
//! is the reference and the remembered number is only discussed on the sheet.
//!
//! ## Units
//! The paper gives no units. These cases use the SimpleSim set (mm, N, MPa) with the
//! paper's numbers multiplied by a length scale `S = 100` mm per paper unit (so every
//! length is 100 times the paper's), the paper's Young's modulus kept as a number in MPa
//! and the loads scaled so that the problem stays the same problem:
//! * lengths x 100 (S); forces x S^2 = 10 000 (so that F / (E L^2) is unchanged);
//! * torques x S^3 = 1 000 000;
//! * displacements x 100 (so that displacement / length is unchanged);
//! * rotations and stresses are unchanged.
//!
//! Every case is a solid-element test: the full 3D solid, fully fixed at the root.

use crate::case::{
    Case, Component, FacePick, FixtureSpec, Geometry, Level, LoadSpec, Location, MaterialSpec,
    Measure,
};
use simplesim_core::{Axis, FixtureKind, ForceDirection, ForceDistribution, LoadKind, Vec3};
use simplesim_mesh::Solid;

/// Millimetres per paper length unit (see the module notes).
const S: f64 = 100.0;
/// Force scale: paper unit force becomes this many newtons.
const FORCE: f64 = S * S;

fn material(e: f64, nu: f64) -> MaterialSpec {
    MaterialSpec {
        orthotropic: None,
        youngs_modulus: e,
        poisson_ratio: nu,
        density: 7.85e-9,
        yield_strength: None,
    }
}

fn wall(face: FacePick) -> Vec<FixtureSpec> {
    vec![FixtureSpec {
        name: "Fixed root".into(),
        faces: vec![face],
        kind: FixtureKind::Fixed,
    }]
}

fn tip_force(face: FacePick, force: Vec3) -> Vec<LoadSpec> {
    vec![LoadSpec {
        name: "Tip load".into(),
        faces: vec![face],
        kind: LoadKind::Force {
            direction: ForceDirection::Vector {
                force,
                system: None,
            },
            distribution: ForceDistribution::Total,
        },
    }]
}

// ---------------------------------------------------------------- straight cantilever

/// Straight cantilever: paper size 6.0 long, 0.2 deep (Y), 0.1 thick (Z); here 600 x 20 x
/// 10 mm, E = 1e7 MPa, nu = 0.30, fixed at x = 0.
const STRAIGHT_E: f64 = 1.0e7;
const STRAIGHT_NU: f64 = 0.3;
const STRAIGHT: [f64; 3] = [6.0 * S, 0.2 * S, 0.1 * S];

fn straight(name: &str, description: &str, load: LoadSpec, measure: Measure) -> Case {
    Case {
        name: name.into(),
        description: description.into(),
        geometry: Geometry::Built(Solid::cuboid([0.0; 3], STRAIGHT)),
        material: material(STRAIGHT_E, STRAIGHT_NU),
        fixtures: wall(FacePick::plane([-1.0, 0.0, 0.0], 0.0)),
        loads: vec![load],
        measures: vec![measure],
        gated: true,
        sizes: [10.0, 6.0, 4.0],
        level: Level::Pr,
        fine_level: Level::Pr,
        extra_constraints: None,
        part_edge_fixtures: Vec::new(),
        part_edge_loads: Vec::new(),
        two_d: None,
    }
}

fn straight_tip() -> FacePick {
    FacePick::plane([1.0, 0.0, 0.0], STRAIGHT[0])
}

fn straight_measure(name: &str, component: Component, at: [f64; 3], reference: f64) -> Measure {
    Measure {
        name: name.into(),
        component,
        location: Location::Point(at),
        reference,
        source: "MacNeal & Harder (1985), FEAD 1, 3-20, straight cantilever, unit tip load \
                 (value from memory, to be checked against the source); agrees with beam \
                 theory with shear deformation (Timoshenko & Goodier, Theory of Elasticity, \
                 for the bending term)"
            .into(),
    }
}

/// Straight cantilever, pull along the length (extension). Unit force 1 on the paper
/// beam of cross-section 0.2 x 0.1 gives u = F L / (E A) = 3.0e-5 (the paper's value,
/// from memory, equals this closed form: 1 x 6 / (1e7 x 0.02)). Here 10 000 N, so
/// 3.0e-5 x 100 = 3.0e-3 mm.
///
/// Case sheet: the fixed root also holds the section against sideways (Poisson)
/// shrinking, which makes the real 3D bar a little stiffer than the textbook value near
/// the wall; at L / h = 30 that effect is a few hundredths of a percent.
pub fn macneal_harder_extension() -> Case {
    let mut c = straight(
        "mh-straight-extension",
        "MacNeal-Harder straight cantilever pulled along its length: tip movement in X.",
        tip_force(straight_tip(), Vec3::new(FORCE, 0.0, 0.0)).remove(0),
        straight_measure(
            "tip extension (UX)",
            Component::Ux,
            [STRAIGHT[0], STRAIGHT[1] / 2.0, STRAIGHT[2] / 2.0],
            // u = F L / (E A) = 1e4 * 600 / (1e7 * 200) = 3.0e-3 mm.
            FORCE * STRAIGHT[0] / (STRAIGHT_E * STRAIGHT[1] * STRAIGHT[2]),
        ),
    );
    c.level = Level::Nightly;
    c
}

/// Straight cantilever, tip shear in the deep direction (Y, "in-plane"). Paper target
/// 0.1081 (from memory, to be checked), times 100 = 10.81 mm.
///
/// Case sheet: the paper value is bending plus shear deformation. Check with beam theory:
/// F L^3 / (3 E I) with I = 0.1 x 0.2^3 / 12 gives 0.1080 and the shear term adds
/// 0.0001, matching 0.1081.
pub fn macneal_harder_in_plane_shear() -> Case {
    straight(
        "mh-straight-in-plane",
        "MacNeal-Harder straight cantilever, tip load across the deep side: tip movement in Y.",
        tip_force(straight_tip(), Vec3::new(0.0, FORCE, 0.0)).remove(0),
        straight_measure(
            "tip deflection, in-plane (UY)",
            Component::Uy,
            [STRAIGHT[0], STRAIGHT[1] / 2.0, STRAIGHT[2] / 2.0],
            0.1081 * S,
        ),
    )
}

/// Straight cantilever, tip shear in the thin direction (Z, "out-of-plane"). Paper
/// target 0.4321 (from memory, to be checked), times 100 = 43.21 mm. Beam theory:
/// 0.4320 bending plus 0.0001 shear.
pub fn macneal_harder_out_of_plane_shear() -> Case {
    let mut c = straight(
        "mh-straight-out-of-plane",
        "MacNeal-Harder straight cantilever, tip load across the thin side: tip movement in Z.",
        tip_force(straight_tip(), Vec3::new(0.0, 0.0, FORCE)).remove(0),
        straight_measure(
            "tip deflection, out-of-plane (UZ)",
            Component::Uz,
            [STRAIGHT[0], STRAIGHT[1] / 2.0, STRAIGHT[2] / 2.0],
            0.4321 * S,
        ),
    );
    c.level = Level::Nightly;
    c
}

/// Torsion constant of a solid rectangle, Saint-Venant series: with sides `2a >= 2b`,
/// `J = (16/3) a b^3 [1 - (192 b / (pi^5 a)) sum_{n odd} tanh(n pi a / (2 b)) / n^5]`
/// (Timoshenko & Goodier, *Theory of Elasticity*, 3rd ed., torsion of rectangular bars;
/// the series form, from memory). `long` and `short` are the full side lengths.
pub fn rectangle_torsion_constant(long: f64, short: f64) -> f64 {
    let (a, b) = (long / 2.0, short / 2.0);
    let pi = std::f64::consts::PI;
    let sum: f64 = (0..60)
        .map(|k| {
            let n = (2 * k + 1) as f64;
            (n * pi * a / (2.0 * b)).tanh() / n.powi(5)
        })
        .sum();
    16.0 / 3.0 * a * b.powi(3) * (1.0 - 192.0 * b / (pi.powi(5) * a) * sum)
}

/// Straight cantilever twisted by a unit torque about its axis (paper torque 1.0 gives
/// 1.0 x 100^3 = 1e6 N mm here). The tip rotation is read from the Z movement of the
/// middle of a deep edge of the tip face, 10 mm from the axis: u_z = theta x 10.
///
/// Case sheet: the reference is the Saint-Venant torsion of a 0.2 x 0.1 rectangle,
/// theta = T L / (G J) with `G = E / (2 (1 + nu))` and J from
/// [`rectangle_torsion_constant`]: J = 4.574e-5 (paper units), theta = 0.0341 rad. The
/// MacNeal-Harder paper value is remembered as 0.03208, which does **not** match the
/// theory (about 6 % lower); the remembered number is probably wrong or the paper uses a
/// different torque definition, so it is **not** used as the reference (unverified; to be
/// settled against the paper). Approved by the owner 2026-12-17. The torque is applied as a traction that grows linearly with
/// distance from the axis (the app's torque load); that is not the exact torsion
/// distribution but its effect on the end rotation is an end effect of the size of the
/// section, small at L / h = 30. The fully fixed root also restrains warping, which
/// stiffens the beam; a Vlasov-type estimate puts that at roughly 0.5 to 1 %, so part of
/// the 0.65 % residual on the fine mesh may be this effect and not mesh error (not
/// separated here).
///
/// Result (Tet10, fixed sizes 10, 6, 4 mm): 7.5 %, 2.2 %, 0.65 % error, so the fine mesh
/// passes. The *default* (automatic) mesh has about one element across the 10 mm
/// thickness and is 8.4 % off, outside the 5 % default band: a real finding about the
/// default mesh in torsion of thin sections, not a locking effect, so the case stays
/// gated and runs nightly only (it would fail the pull-request run).
pub fn macneal_harder_twist() -> Case {
    let torque = 1.0 * S * S * S;
    let (l, w, t) = (STRAIGHT[0], STRAIGHT[1], STRAIGHT[2]);
    let g = STRAIGHT_E / (2.0 * (1.0 + STRAIGHT_NU));
    let theta = torque * l / (g * rectangle_torsion_constant(w, t));
    let load = LoadSpec {
        name: "Tip torque".into(),
        faces: vec![straight_tip()],
        kind: LoadKind::Torque {
            value: torque,
            axis: Axis {
                origin: Vec3::new(l, w / 2.0, t / 2.0),
                direction: Vec3::new(1.0, 0.0, 0.0),
            },
        },
    };
    let mut c = straight(
        "mh-straight-twist",
        "MacNeal-Harder straight cantilever twisted at the tip: movement of the tip edge in Z.",
        load,
        Measure {
            name: "tip edge movement from twist (UZ)".into(),
            component: Component::Uz,
            location: Location::Point([l, w, t / 2.0]),
            reference: theta * (w / 2.0),
            source: "Saint-Venant torsion of a rectangular bar, theta = T L / (G J), \
                     Timoshenko & Goodier, Theory of Elasticity, 3rd ed. (series for J from \
                     memory, to be checked); the remembered MacNeal & Harder (1985) value \
                     0.03208 differs from this by about 6 % and is not used"
                .into(),
        },
    );
    c.level = Level::Nightly;
    c
}

// ---------------------------------------------------------------- curved beam

/// Curved beam: a 90 degree arc, inner radius 4.12, outer radius 4.32, 0.1 thick in Z
/// (paper units), E = 1e7, nu = 0.25. Root at y = 0, tip at x = 0, in the XY plane.
const CURVED_E: f64 = 1.0e7;
const CURVED_NU: f64 = 0.25;
const CURVED_RI: f64 = 4.12 * S;
const CURVED_RO: f64 = 4.32 * S;
const CURVED_T: f64 = 0.1 * S;

fn curved(name: &str, description: &str, force: Vec3, measure: Measure) -> Case {
    let ring = Solid::cylinder([0.0, 0.0, 0.0], [0.0, 0.0, CURVED_T], CURVED_RO).cut(
        Solid::cylinder([0.0, 0.0, 0.0], [0.0, 0.0, CURVED_T], CURVED_RI),
    );
    let quadrant = Solid::cuboid([0.0, 0.0, 0.0], [CURVED_RO, CURVED_RO, CURVED_T]);
    let tip = FacePick::plane([-1.0, 0.0, 0.0], 0.0);
    Case {
        name: name.into(),
        description: description.into(),
        geometry: Geometry::Built(ring.intersect(quadrant)),
        material: material(CURVED_E, CURVED_NU),
        fixtures: wall(FacePick::plane([0.0, -1.0, 0.0], 0.0)),
        loads: tip_force(tip, force),
        measures: vec![measure],
        gated: true,
        sizes: [10.0, 6.0, 3.5],
        level: Level::Nightly,
        fine_level: Level::Pr,
        extra_constraints: None,
        part_edge_fixtures: Vec::new(),
        part_edge_loads: Vec::new(),
        two_d: None,
    }
}

fn curved_measure(name: &str, component: Component, reference: f64) -> Measure {
    Measure {
        name: name.into(),
        component,
        // Middle of the tip face: x = 0, mean radius, mid-thickness.
        location: Location::Point([0.0, (CURVED_RI + CURVED_RO) / 2.0, CURVED_T / 2.0]),
        reference,
        source: "MacNeal & Harder (1985), FEAD 1, 3-20, curved beam, unit tip load (value \
                 from memory, to be checked against the source)"
            .into(),
    }
}

/// In-plane tip deflection of a 90 degree curved bar of rectangular section, fixed at one
/// end and loaded at the free end by a force `p` perpendicular to the bar's direction
/// there, in the plane of the arc. Winkler curved-bar energy with the bending, axial,
/// bending-axial coupling and shear terms (Castigliano; S. P. Timoshenko, *Strength of
/// Materials*, Part I, curved bars, and Roark's *Formulas for Stress and Strain*, curved
/// beams; section numbers to be checked):
/// `U = int [M^2 / (2 A e E R) + N^2 / (2 A E) - M N / (A E R) + alpha V^2 / (2 A G)] R dphi`
/// with `M = P R sin(phi)`, `N = P sin(phi)`, `V = P cos(phi)` (phi from the tip), `R` the
/// centroid radius, `e = R - h / ln(r_o / r_i)` and `alpha = 6/5`. Every integral is
/// `pi / 4`, so the deflection is closed: `P (pi/4) [R^2 / (A e E) - R / (A E) + alpha R / (A G)]`
/// (the axial and coupling terms add to `-R / (A E)`). `r_i`, `r_o` are the inner and outer
/// radii, `width` the thickness across the plane.
pub fn curved_beam_in_plane_tip(
    p: f64,
    r_i: f64,
    r_o: f64,
    width: f64,
    e_mod: f64,
    nu: f64,
) -> f64 {
    let h = r_o - r_i;
    let r = (r_i + r_o) / 2.0;
    let a = h * width;
    let g = e_mod / (2.0 * (1.0 + nu));
    let ecc = r - h / (r_o / r_i).ln();
    p * std::f64::consts::FRAC_PI_4
        * (r * r / (a * ecc * e_mod) - r / (a * e_mod) + 1.2 * r / (a * g))
}

/// Curved beam with a unit tip load in the plane of the arc, across the beam (along +Y;
/// perpendicular to the beam's direction at the tip).
///
/// Case sheet: the reference is the closed-form curved-beam value
/// ([`curved_beam_in_plane_tip`]) = 0.08856 paper units, 8.856 mm here (bending alone
/// 0.08854, Winkler 0.08852, axial, coupling and shear terms add 1.6e-5). Owner
/// decision 2026-12-17: use this textbook value, gated. The value remembered from
/// MacNeal & Harder (1985) is 0.08734, **unverified and 1.3 % lower**; it is not used and
/// must be re-checked when the paper can be read. The solid result is 8.85 mm on every
/// mesh (converged, not mesh error), 0.07 % from the reference.
pub fn macneal_harder_curved_in_plane() -> Case {
    curved(
        "mh-curved-in-plane",
        "MacNeal-Harder curved beam (90 degree arc), tip load in the plane of the arc.",
        Vec3::new(0.0, FORCE, 0.0),
        Measure {
            reference: curved_beam_in_plane_tip(
                FORCE, CURVED_RI, CURVED_RO, CURVED_T, CURVED_E, CURVED_NU,
            ),
            source: "Closed-form curved-bar deflection (Castigliano with Winkler bending, \
                     axial, coupling and shear terms), S. P. Timoshenko, Strength of \
                     Materials Part I, curved bars, or Roark's Formulas for Stress and \
                     Strain, curved beams (section to be checked); MacNeal & Harder (1985) \
                     value 0.08734 remembered, unverified, 1.3 % lower, not used"
                .into(),
            ..curved_measure("tip deflection, in-plane (UY)", Component::Uy, 0.0)
        },
    )
}

/// Curved beam with a unit tip load out of the plane of the arc (+Z). Paper target
/// 0.5022 (from memory), times 100 = 50.22 mm. Thin-ring hand check (bending plus
/// torsion, R = 4.22): 0.5004; the remembered paper value is 0.36 % above that. The solid
/// result converges from below and is 0.95 % off the remembered value at the finest size,
/// a thin margin against the 1 % band (it passes, but only just).
pub fn macneal_harder_curved_out_of_plane() -> Case {
    curved(
        "mh-curved-out-of-plane",
        "MacNeal-Harder curved beam (90 degree arc), tip load out of the plane of the arc.",
        Vec3::new(0.0, 0.0, FORCE),
        curved_measure(
            "tip deflection, out-of-plane (UZ)",
            Component::Uz,
            0.5022 * S,
        ),
    )
}

// ---------------------------------------------------------------- twisted beam

/// Twisted beam: length 12, width 1.1, thickness 0.32 (paper units), turning 90 degrees
/// from root to tip about the X axis, E = 29e6, nu = 0.22, unit tip load. The model is
/// built in Rust as a smooth loft through 19 sections (`Solid::twisted_bar`): the root
/// section at x = 0 has its width along Y; the tip section at x = 1200 mm has its width
/// along Z.
fn twisted(
    name: &str,
    description: &str,
    force: Vec3,
    component: Component,
    label: &str,
    reference: f64,
) -> Case {
    Case {
        name: name.into(),
        description: description.into(),
        geometry: Geometry::Built(Solid::twisted_bar(
            12.0 * S,
            1.1 * S,
            0.32 * S,
            std::f64::consts::FRAC_PI_2,
            18,
        )),
        material: material(29.0e6, 0.22),
        fixtures: wall(FacePick::plane([-1.0, 0.0, 0.0], 0.0)),
        loads: tip_force(FacePick::plane([1.0, 0.0, 0.0], 12.0 * S), force),
        measures: vec![Measure {
            name: label.into(),
            component,
            location: Location::Point([12.0 * S, 0.0, 0.0]),
            reference,
            source: "MacNeal & Harder (1985), FEAD 1, 3-20, twisted beam, thickness 0.32, unit \
                     tip load (value from memory, to be checked against the source)"
                .into(),
        }],
        gated: true,
        sizes: [32.0, 20.0, 12.0],
        level: Level::Nightly,
        fine_level: Level::Pr,
        extra_constraints: None,
        part_edge_fixtures: Vec::new(),
        part_edge_loads: Vec::new(),
        two_d: None,
    }
}

/// Twisted beam, tip load along the wide direction of the tip section (global Z, called
/// "in-plane" in the paper). Paper target 5.424e-3 (from memory), times 100 = 0.5424 mm.
///
/// Case sheet: only the thickness 0.32 version is modelled. The thin version (0.0032)
/// needs shell elements; as a solid it would need millions of unknowns. The beam is
/// meshed with the root fixed in all directions. Result: Tet10 within 0.15 % at every
/// size (0.01 % on the fine mesh), so the remembered target, the directions and the loft
/// geometry agree with each other.
pub fn macneal_harder_twisted_in_plane() -> Case {
    twisted(
        "mh-twisted-in-plane",
        "MacNeal-Harder twisted beam (90 degrees), tip load along the wide side of the tip.",
        Vec3::new(0.0, 0.0, FORCE),
        Component::Uz,
        "tip deflection, in-plane (UZ)",
        5.424e-3 * S,
    )
}

/// Twisted beam, tip load along the thin direction of the tip section (global Y, "out of
/// plane"). Paper target 1.754e-3 (from memory), times 100 = 0.1754 mm.
pub fn macneal_harder_twisted_out_of_plane() -> Case {
    twisted(
        "mh-twisted-out-of-plane",
        "MacNeal-Harder twisted beam (90 degrees), tip load along the thin side of the tip.",
        Vec3::new(0.0, FORCE, 0.0),
        Component::Uy,
        "tip deflection, out-of-plane (UY)",
        1.754e-3 * S,
    )
}

// ---------------------------------------------------------------- thick-walled cylinder

/// Radial displacement at the inner surface of a thick cylinder in plane strain under
/// internal pressure `p` (Lame): `u = (1 + nu) p a [(1 - 2 nu) a^2 + b^2] / (E (b^2 - a^2))`
/// (Timoshenko & Goodier, *Theory of Elasticity*, 3rd ed., thick-walled cylinder; the
/// closed form is rebuilt from the Lame stresses with plane-strain compliance).
pub fn lame_inner_displacement(p: f64, a: f64, b: f64, e: f64, nu: f64) -> f64 {
    (1.0 + nu) * p * a * ((1.0 - 2.0 * nu) * a * a + b * b) / (e * (b * b - a * a))
}

fn thick_cylinder(name: &str, nu: f64, gated: bool) -> Case {
    // Paper numbers kept as they are: inner radius 3, outer radius 9, pressure 1, E = 1000
    // (mm, MPa); the model is a 1 mm slab of a quarter cylinder held flat on both faces
    // (plane strain).
    let (a, b, e, p, h) = (3.0, 9.0, 1000.0, 1.0, 1.0);
    let ring = Solid::cylinder([0.0, 0.0, 0.0], [0.0, 0.0, h], b).cut(Solid::cylinder(
        [0.0, 0.0, 0.0],
        [0.0, 0.0, h],
        a,
    ));
    let quadrant = Solid::cuboid([0.0, 0.0, 0.0], [b, b, h]);
    Case {
        name: name.into(),
        description: format!(
            "MacNeal-Harder thick-walled cylinder, internal pressure, Poisson's ratio {nu}: \
             radial movement of the bore."
        ),
        geometry: Geometry::Built(ring.intersect(quadrant)),
        material: material(e, nu),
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
            FixtureSpec {
                name: "Flat bottom (plane strain)".into(),
                faces: vec![FacePick::plane([0.0, 0.0, -1.0], 0.0)],
                kind: FixtureKind::Roller,
            },
            FixtureSpec {
                name: "Flat top (plane strain)".into(),
                faces: vec![FacePick::plane([0.0, 0.0, 1.0], h)],
                kind: FixtureKind::Roller,
            },
        ],
        loads: vec![LoadSpec {
            name: "Internal pressure".into(),
            faces: vec![FacePick::cylinder(a)],
            // Positive pressure pushes into the material, which is what a pressurised bore does.
            kind: LoadKind::Pressure {
                value: simplesim_core::Magnitude::Value(p),
            },
        }],
        measures: vec![Measure {
            name: "bore radial movement (UX)".into(),
            component: Component::Ux,
            location: Location::Point([a, 0.0, h / 2.0]),
            reference: lame_inner_displacement(p, a, b, e, nu),
            source: "Lame thick-walled cylinder in plane strain, Timoshenko & Goodier, \
                     Theory of Elasticity, 3rd ed. (closed form rebuilt from the Lame \
                     stresses; article number to be checked). MacNeal & Harder (1985) \
                     give published numbers for this problem that were not available here"
                .into(),
        }],
        gated,
        sizes: [1.2, 0.8, 0.5],
        level: Level::Nightly,
        fine_level: Level::Pr,
        extra_constraints: None,
        part_edge_fixtures: Vec::new(),
        part_edge_loads: Vec::new(),
        two_d: None,
    }
}

/// Thick-walled cylinder, nu = 0.49. Gated.
///
/// Case sheet: inner radius 3, outer radius 9, internal pressure 1 MPa, E = 1000 MPa (the
/// paper's numbers, used as mm and MPa, no scaling). The reference is the exact Lame
/// plane-strain solution; a quarter of the ring is modelled as a 1 mm slab with rollers
/// on both symmetry planes and on both flat faces (so the slab cannot stretch in Z).
/// The case tests how a solid element copes as the material approaches incompressible
/// (nu close to 0.5). Result (Tet10, sizes 1.2, 0.8, 0.5 mm): 0.40 %, 0.05 %, 0.003 % at
/// nu = 0.49, and the same shape at 0.499 and 0.4999: the quadratic tetrahedron does
/// **not** lock here, so all three variants are gated (Tet4 does lock: 70 % off at
/// nu = 0.4999 on the default mesh, shown but never gating).
pub fn macneal_harder_cylinder_049() -> Case {
    thick_cylinder("mh-cylinder-nu-0.49", 0.49, true)
}

/// Thick-walled cylinder, nu = 0.499. Gated. See [`macneal_harder_cylinder_049`].
pub fn macneal_harder_cylinder_0499() -> Case {
    thick_cylinder("mh-cylinder-nu-0.499", 0.499, true)
}

/// Thick-walled cylinder, nu = 0.4999: a locking test. See
/// [`macneal_harder_cylinder_049`]. Tet10 is within 0.03 % on the fine mesh and 0.24 % on
/// the default mesh, so there is no locking to excuse and it stays gated.
pub fn macneal_harder_cylinder_04999() -> Case {
    thick_cylinder("mh-cylinder-nu-0.4999", 0.4999, true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn torsion_constant_of_a_2_to_1_rectangle() {
        // Square: J = 0.1406 a^4 (Roark; Timoshenko & Goodier table, beta = 0.141).
        let sq = rectangle_torsion_constant(1.0, 1.0);
        assert!((sq - 0.1406).abs() < 1e-3, "{sq}");
        // 2:1 rectangle, 0.2 x 0.1 (the MacNeal-Harder beam): 4.574e-5, hand calculation.
        let j = rectangle_torsion_constant(0.2, 0.1);
        assert!((j - 4.574e-5).abs() < 1e-7, "{j}");
    }

    #[test]
    fn lame_displacement_hand_calculation() {
        // nu = 0.3, a = 3, b = 9, p = 1, E = 1000: 1.3 * 3 * (0.4 * 9 + 81) / (1000 * 72).
        let u = lame_inner_displacement(1.0, 3.0, 9.0, 1000.0, 0.3);
        assert!((u - 1.3 * 3.0 * 84.6 / 72_000.0).abs() < 1e-12);
    }

    #[test]
    fn the_remembered_beam_values_agree_with_beam_theory() {
        // Timoshenko beam, paper units: bending + shear, shear coefficient 5/6 of a rectangle
        // is close enough here (the shear term is 0.1 % of the answer).
        let (e, nu, l): (f64, f64, f64) = (1.0e7, 0.3, 6.0);
        let g = e / (2.0 * (1.0 + nu));
        let bend = |i: f64| l.powi(3) / (3.0 * e * i);
        let shear = l / (5.0 / 6.0 * g * 0.02);
        let in_plane = bend(0.1 * 0.2_f64.powi(3) / 12.0) + shear;
        let out_plane = bend(0.2 * 0.1_f64.powi(3) / 12.0) + shear;
        assert!((in_plane - 0.1081).abs() < 2e-4, "{in_plane}");
        assert!((out_plane - 0.4321).abs() < 2e-4, "{out_plane}");
        let c = macneal_harder_in_plane_shear();
        assert!((c.measures[0].reference - 10.81).abs() < 1e-9);
    }

    #[test]
    fn curved_beam_closed_form_matches_the_hand_breakdown() {
        // Paper units: P = 1, R_i = 4.12, R_o = 4.32, width 0.1, E = 1e7, nu = 0.25.
        let d = curved_beam_in_plane_tip(1.0, 4.12, 4.32, 0.1, 1.0e7, 0.25);
        assert!((d - 0.08856).abs() < 5e-6, "{d}");
        // Bending-only thin-ring value P R^3 pi / (4 E I) is 0.08854.
        let i = 0.1 * 0.2_f64.powi(3) / 12.0;
        let thin = 4.22_f64.powi(3) * std::f64::consts::PI / (4.0 * 1.0e7 * i);
        assert!((thin - 0.08854).abs() < 5e-6, "{thin}");
        let c = macneal_harder_curved_in_plane();
        let want =
            curved_beam_in_plane_tip(FORCE, CURVED_RI, CURVED_RO, CURVED_T, CURVED_E, CURVED_NU);
        assert!((c.measures[0].reference - want).abs() < 1e-12);
        assert!((want - 8.856).abs() < 5e-4, "{want}");
    }

    #[test]
    fn extension_reference_is_force_times_length_over_ea() {
        let c = macneal_harder_extension();
        assert!((c.measures[0].reference - 3.0e-3).abs() < 1e-12);
    }
}

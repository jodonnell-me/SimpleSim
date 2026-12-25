//! The error estimate of shells against the true error, on problems with a known answer (issue
//! #369), on Gmsh's meshes. docs/BENCHMARKS.md, section 18, has the numbers.
//!
//! The answers are those of the shell model itself (Reissner-Mindlin, with 1 + z/R in curved sheets),
//! derived where they are used: against another theory the difference of the two would look like an
//! error of the mesh.

use super::*;
use simplesim_solver::shell_error_against;

/// The band for estimated over true error in these cases, that of docs/BENCHMARKS.md, section 10. Section
/// 18 says where it does not hold.
const LOW: f64 = 0.8;
const HIGH: f64 = 1.25;

/// The exact stress for a point in the middle of the sheet and a height above it.
pub(super) type Exact<'a> = &'a dyn Fn(Point, f64) -> [f64; 6];

/// Estimated and true overall error (%), and estimated over true.
pub(super) fn compare(m: &Model, r: &RunResults, exact: Exact) -> [f64; 3] {
    let est = r.error_estimate.as_ref().unwrap();
    assert_eq!(est.element_percent.len(), r.mesh.shells.tris.len());
    let truth = shell_error_against(&m.project(), m.study, r, exact).unwrap();
    let sum = |v: &[f64]| v.iter().sum::<f64>();
    let (truth, estimate) = (sum(&truth), sum(&est.element_error_energy));
    let energy = sum(&est.element_energy);
    [
        est.overall_percent,
        100.0 * (truth / (truth + energy)).sqrt(),
        (estimate / truth).sqrt(),
    ]
}

/// Runs a model with six and with three nodes at several sizes.
fn sweep(name: &str, m: &Model, exact: Exact, six: &[f64], three: &[f64]) {
    for (draft, sizes) in [(false, six), (true, three)] {
        for size in sizes {
            m.mesh(|s| {
                s.size = MeshSize::Value { size: *size };
                s.draft_shells = draft;
            });
            let r = m.run();
            let [estimate, truth, ratio] = compare(m, &r, exact);
            println!(
                "| {name} | {} | {size} | {} | {truth:.2} % | {estimate:.2} % | {ratio:.2} |",
                if draft { 3 } else { 6 },
                r.mesh.shells.tris.len(),
            );
            assert!((LOW..=HIGH).contains(&ratio), "{name}: {ratio}");
        }
    }
}

/// A tensor from its parts along a unit vector `a`, along `b` square to it, and across the sheet.
fn tensor(a: Point, b: Point, n: Point, [aa, bb, an]: [f64; 3]) -> [f64; 6] {
    let at =
        |i: usize, j: usize| aa * a[i] * a[j] + bb * b[i] * b[j] + an * (a[i] * n[j] + n[i] * a[j]);
    [at(0, 0), at(1, 1), at(2, 2), at(0, 1), at(1, 2), at(2, 0)]
}

/// A round plate with a hole, held all round outside; it spins, and a pressure pushes on it.
///
/// *In its plane:* u'' + u'/r − u/r² = −(1 − ν²) ρω² r/E has u = A r + B/r − (1 − ν²) ρω² r³/(8E), with
/// u(b) = 0 and σ_r(a) = 0.
/// *Bending:* the plate carries Q = q (r² − a²)/(2r), and the turn ψ of the normal follows from
/// D (ψ'' + ψ'/r − ψ/r²) = Q (which holds with the shear of the model too, as ψ is the turn and not
/// the slope): ψ = c₁ r + c₂/r + q/(2D) (r³/8 − a² r ln r/2), with ψ(b) = 0 and M_r(a) = 0.
pub(super) struct Disc {
    pub a: f64,
    pub b: f64,
    pub t: f64,
    /// ρω² (N/mm⁴) and the pressure on the top (MPa).
    pub spin: f64,
    pub q: f64,
}

impl Disc {
    /// N_r/t, N_θ/t, and 12/t³ times M_r and M_θ, and Q/t, at the radius r.
    fn at(&self, r: f64) -> [f64; 5] {
        let Self { a, b, t, spin, q } = *self;
        let e = E / (1.0 - NU * NU);
        // From a turn or movement f and its slope: in-plane stress and moment have the same form.
        let both = |f: f64, slope: f64, r: f64| (slope + NU * f / r, f / r + NU * slope);
        // f = c₁ r + c₂/r + p(r) with f(b) = 0 and slope + ν f/r = 0 at a.
        let solve = |p: &dyn Fn(f64) -> (f64, f64)| {
            let (pb, _) = p(b);
            let (pa, sa) = p(a);
            // c₁ b + c₂/b = −p(b);  (1 + ν) c₁ − (1 − ν) c₂/a² = −(p' + ν p/a)(a)
            let (k1, k2) = (1.0 + NU, -(1.0 - NU) / (a * a));
            let right = -(sa + NU * pa / a);
            let det = b * k2 - k1 / b;
            let c1 = (-pb * k2 - right / b) / det;
            let c2 = (b * right + pb * k1) / det;
            let (p, s) = p(r);
            both(c1 * r + c2 / r + p, c1 - c2 / (r * r) + s, r)
        };
        let c = spin / (8.0 * e);
        let (nr, nt) = solve(&|r| (-c * r.powi(3), -3.0 * c * r * r));
        let k = q / (2.0 * e * t.powi(3) / 12.0);
        let (mr, mt) = solve(&|r| {
            let l = r.ln();
            (
                k * (r.powi(3) / 8.0 - a * a * r * l / 2.0),
                k * (3.0 * r * r / 8.0 - a * a * (l + 1.0) / 2.0),
            )
        });
        [
            e * nr,
            e * nt,
            e * mr,
            e * mt,
            q * (r * r - a * a) / (2.0 * r * t),
        ]
    }

    pub(super) fn stress(&self, x: Point, z: f64) -> [f64; 6] {
        let r = x[0].hypot(x[1]);
        let (a, b) = ([x[0] / r, x[1] / r, 0.0], [-x[1] / r, x[0] / r, 0.0]);
        let [nr, nt, mr, mt, q] = self.at(r);
        tensor(a, b, [0.0, 0.0, 1.0], [nr + z * mr, nt + z * mt, q])
    }

    pub(super) fn model(&self) -> Model {
        let m = Model::new();
        let Self { a, b, t, spin, q } = *self;
        let script = format!(
            "Disk(1) = {{0,0,0, {b}, {b}}}; Disk(2) = {{0,0,0, {a}, {a}}};
BooleanDifference {{ Surface{{1}}; Delete; }}{{ Surface{{2}}; Delete; }}"
        );
        let p = m.surface("Disc", &script, t);
        assert!(m.project().part(p).unwrap().faces[0].normal.unwrap().z > 0.0);
        let rim = m.edges(p, |x| x[0].hypot(x[1]) > 0.9 * b);
        m.fix(rim, FixtureKind::Fixed);
        if q != 0.0 {
            m.pressure(m.faces(p, |_| true), q);
        }
        if spin != 0.0 {
            let omega = (spin / 7.85e-9_f64).sqrt();
            m.load(
                Target::Body,
                LoadKind::Centrifugal {
                    rpm: omega * 30.0 / std::f64::consts::PI,
                    axis: SpinAxis::Global { axis: PartAxis::Z },
                    angular_acceleration: 0.0,
                },
            );
        }
        m
    }
}

/// The formulas of [`Disc`] fulfil the equations of balance, and at the rim nothing moves.
#[test]
fn the_disc_is_in_balance() {
    let d = Disc {
        a: 10.0,
        b: 50.0,
        t: 4.0,
        spin: 2e-3,
        q: 0.3,
    };
    let h = 1e-4;
    for r in [12.0, 25.0, 44.0] {
        let [_, nt, _, mt, q] = d.at(r);
        let (up, down) = (d.at(r + h), d.at(r - h));
        let slope = |k: usize| ((r + h) * up[k] - (r - h) * down[k]) / (2.0 * h);
        // d(r σ_r)/dr − σ_θ + ρω² r² = 0
        assert!((slope(0) - nt + d.spin * r * r).abs() < 1e-6 * nt.abs());
        // d(r M_r)/dr − M_θ = r Q, with M = m t³/12 and Q = q t.
        let i = d.t.powi(3) / 12.0;
        assert!((i * (slope(2) - mt) - r * q * d.t).abs() < 1e-6 * (r * q * d.t));
    }
    let inner = d.at(d.a);
    assert!(inner[0].abs() < 1e-9 && inner[2].abs() < 1e-9 && inner[4] == 0.0);
    let rim = d.at(d.b);
    assert!((rim[1] - NU * rim[0]).abs() < 1e-9 && (rim[3] - NU * rim[2]).abs() < 1e-9);
}

#[test]
fn the_estimate_of_a_flat_sheet() {
    if !gmsh() {
        return;
    }
    let disc = |t: f64, spin: f64, q: f64| Disc {
        a: 10.0,
        b: 50.0,
        t,
        spin,
        q,
    };
    let (six, three) = ([12.0, 6.0, 3.0], [6.0, 3.0, 1.5]);
    for (name, d) in [
        ("flat, pull", disc(2.0, 2e-3, 0.0)),
        ("flat, bending, t = 5", disc(5.0, 0.0, 0.5)),
        ("flat, bending, t = 1", disc(1.0, 0.0, 0.02)),
        ("flat, both", disc(3.0, 1e-3, 0.1)),
    ] {
        sweep(name, &d.model(), &|x, z| d.stress(x, z), &six, &three);
    }
}

/// A strip bent to a quarter of a circle, fixed at one end and loaded at the other, with ν = 0: a
/// curved beam, whose forces follow from balance alone. At the angle φ from the fixed end, with the
/// load P at the end: N = P·t, Q = P·r (t along the arc, r outwards) and M = (x_end − x) × P. The
/// strain (ε₀ + z κ)/(1 + z/R) of a straight cross-section then has ε₀ and κ from ∫σ dz = N and
/// ∫σ z dz = M. The shear strain of the model is γ₀/(1 + z/R), so its stress is Q/(1 + z/R) over
/// ∫dz/(1 + z/R).
#[test]
fn the_estimate_of_an_arch() {
    if !gmsh() {
        return;
    }
    const R: f64 = 50.0;
    for (name, t, sizes) in [
        ("arch, t = 1", 1.0, [20.0, 12.0, 6.0]),
        ("arch, t = 5", 5.0, [20.0, 12.0, 6.0]),
    ] {
        let width = 20.0;
        let m = Model::new();
        let soft = m.material("No side strain", E, 0.0);
        m.ok(Command::SetStudyMaterial {
            study: m.study,
            material: Some(soft),
        });
        let script = format!(
            "Circle(1) = {{0,0,0, {R}, 0, Pi/2}};
Extrude {{0,0,{width}}} {{ Curve{{1}}; }}"
        );
        let p = m.surface("Arch", &script, t);
        m.fix(m.edges(p, |x| x[1].abs() < 1e-6), FixtureKind::Fixed);
        let load = [3.0 * t * t, -2.0 * t * t, 0.0];
        m.force(m.edges(p, |x| x[0].abs() < 1e-6), load);
        let up = m.run();
        let v = &shell_of(&up).values[0];
        let x = up.mesh.nodes[v.node];
        // Whether the top is outside.
        let out = (v.normal[0] * x[0] + v.normal[1] * x[1]).signum();
        let per = load.map(|f| f / width);
        let a0 = R * ((R + t / 2.0) / (R - t / 2.0)).ln();
        let a1 = R * (t - a0);
        let a2 = -R * a1;
        let exact = |x: Point, z: f64| {
            let r = x[0].hypot(x[1]);
            let (c, s) = (x[0] / r, x[1] / r);
            let pull = -s * per[0] + c * per[1];
            let across = c * per[0] + s * per[1];
            let moment = -c * R * per[1] - (R - R * s) * per[0];
            let det = a0 * a2 - a1 * a1;
            let e0 = (pull * a2 - moment * a1) / det;
            let k = (moment * a0 - pull * a1) / det;
            let z = z * out;
            let stress = (e0 + z * k) / (1.0 + z / R);
            let (along, up) = ([-s, c, 0.0], [c, s, 0.0]);
            let shear = across / (a0 * (1.0 + z / R));
            tensor(along, [0.0, 0.0, 1.0], up, [stress, 0.0, shear])
        };
        sweep(name, &m, &exact, &sizes, &[6.0, 3.0, 1.5]);
    }
}

/// A tube with pressure inside, fixed at one end and free at the other. Without a pull along it,
/// with the movement w outwards, the turn β and S = κ G t:
///
/// ```text
///   Q = S (w' + β),   M = D β',   M' = Q,   Q' = E t w/R² − p
/// ```
///
/// give M''''/k − M''/S + M/D = 0 with k = E t/R², so M = Re(C e^(−λx)), λ⁴/k − λ²/S + 1/D = 0, and
/// w = (M'' + p)/k. C follows from w = β = 0 at the fixed end; the other one is far away.
/// Curvature terms t/R of the model are left out here: 0.5 % of the stress.
pub(super) fn tube() -> (Model, impl Fn(Point, f64) -> [f64; 6]) {
    let (r, t, l) = (50.0, 0.5, 40.0);
    let m = Model::new();
    let script = format!(
        "Circle(1) = {{0,0,0, {r}, 0, 2*Pi}};
Extrude {{0,0,{l}}} {{ Curve{{1}}; }}"
    );
    let part = m.surface("Tube", &script, t);
    m.fix(m.edges(part, |x| x[2].abs() < 1e-6), FixtureKind::Fixed);
    m.pressure_on_the_middle(m.faces(part, |_| true), 1.0);
    m.size(6.0);
    let first = m.run();
    let v = &shell_of(&first).values[0];
    let x = first.mesh.nodes[v.node];
    let out = (v.normal[0] * x[0] + v.normal[1] * x[1]).signum();
    // The pressure pushes against the normal.
    let p = -out;
    let k = E * t / (r * r);
    let s = 5.0 / 6.0 * E / (2.0 * (1.0 + NU)) * t;
    let d = E * t.powi(3) / (12.0 * (1.0 - NU * NU));
    // Complex numbers as pairs.
    type Z = [f64; 2];
    let mul = move |a: Z, b: Z| [a[0] * b[0] - a[1] * b[1], a[0] * b[1] + a[1] * b[0]];
    // λ² = k (1/S + √(1/S² − 4/(k D)))/2, with a negative number under the root.
    let square = [
        k / (2.0 * s),
        k / 2.0 * (4.0 / (k * d) - 1.0 / (s * s)).sqrt(),
    ];
    let size = square[0].hypot(square[1]);
    let lambda = [
        ((size + square[0]) / 2.0).sqrt(),
        ((size - square[0]) / 2.0).sqrt(),
    ];
    let cube = mul(square, lambda);
    // Re(C λ²) = −p, and β(0) = M'/S − w' = 0: Re(C (−λ/S + λ³/k)) = 0. With C = a + ib,
    // Re(C z) = a Re z − b Im z.
    let q: Z = std::array::from_fn(|i| -lambda[i] / s + cube[i] / k);
    let det = square[1] * q[0] - square[0] * q[1];
    let c: Z = [p * q[1] / det, p * q[0] / det];
    let at = move |z: f64| -> [f64; 3] {
        let size = (-lambda[0] * z).exp();
        let turn = lambda[1] * z;
        let e = mul(c, [size * turn.cos(), -size * turn.sin()]);
        // M, Q = M' and N round the tube = k w R.
        [e[0], -mul(e, lambda)[0], (mul(e, square)[0] + p) * r]
    };
    assert!(at(0.0)[2].abs() < 1e-9 * r);
    let exact = move |x: Point, z: f64| {
        let n = x[0].hypot(x[1]);
        let up = [x[0] / n, x[1] / n, 0.0];
        let round = [-up[1], up[0], 0.0];
        let [moment, across, pull] = at(x[2]);
        let bend = 12.0 * moment * z * out / t.powi(3);
        tensor(
            [0.0, 0.0, 1.0],
            round,
            up,
            [bend, pull / t + NU * bend, across / t],
        )
    };
    (m, exact)
}

#[test]
fn the_estimate_of_a_tube() {
    if !gmsh() {
        return;
    }
    let (m, exact) = tube();
    sweep(
        "tube, fixed edge",
        &m,
        &exact,
        &[6.0, 4.0, 2.5],
        &[2.5, 1.5, 1.0],
    );
}

/// A square plate of 100 with a pressure on it, held up at all four edges, which can turn freely: also
/// along the edge, where a simply supported plate of the usual tables cannot.
pub(super) fn plate_held_up(t: f64) -> Model {
    let m = Model::new();
    let p = m.surface("Plate", "Rectangle(1) = {0,0,0, 100,100, 0};", t);
    let rim = |x: Point| x[0].min(x[1]) < 1e-6 || x[0].max(x[1]) > 99.999;
    m.hold(m.edges(p, rim), [false, false, true]);
    m.hold(m.edges(p, |x| x[0] < 1e-6), [true, true, false]);
    m.pressure(m.faces(p, |_| true), 0.01 * t * t);
    m
}

/// The energy of a study with loads only, by the stresses on a mesh, and with the error that is left added.
pub(super) fn energies(r: &RunResults) -> (f64, f64) {
    let est = r.error_estimate.as_ref().unwrap();
    let energy: f64 = est.element_energy.iter().sum();
    (
        energy,
        energy + est.element_error_energy.iter().sum::<f64>(),
    )
}

/// The energy of the exact solution of the shell model, from a mesh with elements of `bulk` that are
/// `rim` at all edges.
pub(super) fn exact_energy(m: &Model, bulk: f64, rim: f64) -> f64 {
    let before = m.project().mesh_cells[0].settings.clone();
    m.mesh(|x| *x = MeshSettings::default());
    let lines = m.run().mesh;
    let controls: Vec<MeshControl> = (lines.edge_lines.values())
        .map(|l| {
            let at = |k: usize| l.iter().flatten().map(move |n| (*n, k));
            let place = |(n, k): (usize, usize)| lines.nodes[n][k];
            let lo = |k| at(k).map(place).fold(f64::INFINITY, f64::min) - rim;
            let hi = |k| at(k).map(place).fold(f64::NEG_INFINITY, f64::max) + rim;
            MeshControl {
                region: MeshRegion::Box {
                    min: Vec3::new(lo(0), lo(1), lo(2)),
                    max: Vec3::new(hi(0), hi(1), hi(2)),
                },
                size: rim,
                growth: 1.25,
            }
        })
        .collect();
    m.mesh(|x| {
        x.size = MeshSize::Value { size: bulk };
        x.controls = controls.clone();
    });
    let fine = m.run();
    let left = fine.error_estimate.as_ref().unwrap().overall_percent;
    println!(
        "reference: {} nodes, estimated error {left:.2} %",
        fine.mesh.nodes.len()
    );
    assert!(left < 1.0);
    m.mesh(|x| *x = before.clone());
    energies(&fine).1
}

/// The thin layer at an edge that can turn freely, and at a fold (`simplesim_solver`, `thin/rims.rs`). Elements that are
/// larger than the sheet is thick cannot follow it, and patch recovery does not see it. The true error is
/// from the energies: that of the exact solution less that of the mesh is the squared error, as only
/// loads act.
#[test]
fn the_layer_at_the_edges_of_a_sheet() {
    if !gmsh() {
        return;
    }
    let fold = || {
        let m = Model::new();
        let script = "Rectangle(1) = {0,0,0, 50,40}; Extrude {0,0,40} { Curve{2}; }";
        let p = m.surface("Fold", script, 1.0);
        m.fix(m.edges(p, |x| x[0].abs() < 1e-6), FixtureKind::Fixed);
        m.force(m.edges(p, |x| x[2] > 39.9), [30.0, 10.0, 5.0]);
        m
    };
    for (name, m, [bulk, rim]) in [
        ("held up, t = 1", plate_held_up(1.0), [4.0, 0.3]),
        ("held up, t = 5", plate_held_up(5.0), [3.0, 1.0]),
        ("fold, t = 1", fold(), [2.5, 0.3]),
    ] {
        let exact = exact_energy(&m, bulk, rim);
        for (draft, sizes) in [
            (false, [Some(25.0), Some(12.0), None, Some(3.0)]),
            (true, [Some(12.0), Some(6.0), None, Some(3.0)]),
        ] {
            for size in sizes {
                m.mesh(|x| {
                    x.size = size.map_or(MeshSize::Auto, |size| MeshSize::Value { size });
                    x.draft_shells = draft;
                });
                let r = m.run();
                let truth = 100.0 * (1.0 - energies(&r).0 / exact).sqrt();
                let estimate = r.error_estimate.as_ref().unwrap().overall_percent;
                let ratio = estimate / truth;
                println!(
                    "| {name} | {} | {} | {} | {truth:.2} % | {estimate:.2} % | {ratio:.2} |",
                    if draft { 3 } else { 6 },
                    size.map_or("automatic".into(), |s| s.to_string()),
                    r.mesh.nodes.len(),
                );
                assert!((LOW..=HIGH).contains(&ratio), "{name}: {ratio}");
            }
        }
    }
}

/// Where the stress really jumps, nothing is averaged: strips with ν = 0 whose stress is linear along
/// each piece are exact with six nodes, so the estimate must be nothing too. A mean over the fold, or
/// over the step in the thickness, would show an error of many percent.
#[test]
fn folds_and_steps_in_the_thickness_are_no_error() {
    if !gmsh() {
        return;
    }
    let strip = |script: &str, change: &dyn Fn(usize, &mut ShellFace), force: Point| {
        let m = Model::new();
        let soft = m.material("No side strain", E, 0.0);
        m.ok(Command::SetStudyMaterial {
            study: m.study,
            material: Some(soft),
        });
        let p = m.surface("Strip", script, 2.0);
        let count = std::cell::Cell::new(0);
        m.sheet(p, |f| {
            change(count.get(), f);
            count.set(count.get() + 1);
        });
        m.fix(m.edges(p, |x| x[0].abs() < 1e-6), FixtureKind::Fixed);
        let end = m.edges(p, |x| (x[0].hypot(x[2]) - 50.0).abs() < 1e-6);
        m.force(end, force);
        m.size(5.0);
        m
    };
    let flat = "Rectangle(1) = {0,0,0, 20,10}; Rectangle(2) = {20,0,0, 30,10}; Coherence;";
    // 30 along X, then 40 up: the end is 50 from the origin.
    let folded = "Rectangle(1) = {0,0,0, 30,10};
Extrude {0,0,40} { Curve{2}; }";
    let step = |i: usize, f: &mut ShellFace| {
        if i == 1 {
            f.typed = Some(4.0);
        }
    };
    let same = |_: usize, _: &mut ShellFace| {};
    for (name, m) in [
        ("step, pull", strip(flat, &step, [500.0, 0.0, 0.0])),
        ("step, bending", strip(flat, &step, [0.0, 0.0, 5.0])),
        ("fold", strip(folded, &same, [20.0, 0.0, 30.0])),
    ] {
        let r = m.run();
        let e = r.error_estimate.as_ref().unwrap();
        println!("{name}: {:.2e} %", e.overall_percent);
        assert!(e.overall_percent < 1e-3, "{name}: {}", e.overall_percent);
        assert!(r.highest_von_mises() > 1.0);
    }
}

/// Turning a sheet over changes nothing in the estimate: both of its sides count the same.
#[test]
fn both_sides_of_a_sheet_count_the_same() {
    if !gmsh() {
        return;
    }
    let run = |position: SurfacePosition, offset: f64, force: f64| {
        let m = Model::new();
        let script = format!("Rectangle(1) = {{0,0,{offset}, 60,30, 6}};");
        let p = m.surface("Plate", &script, 3.0);
        m.position(p, position);
        m.fix(m.edges(p, |x| x[0].abs() < 1e-6), FixtureKind::Fixed);
        m.force(m.edges(p, |x| x[0] > 59.9), [2.0 * force, 0.0, force]);
        m.size(8.0);
        m.run().error_estimate.unwrap()
    };
    // The same sheet, with its surface in the middle, on its top and on its bottom, and with the
    // load turned round.
    let one = run(SurfacePosition::Middle, 0.0, 10.0);
    assert!(one.overall_percent > 1.0, "{}", one.overall_percent);
    for other in [
        run(SurfacePosition::Top, 1.5, 10.0),
        run(SurfacePosition::Bottom, -1.5, 10.0),
        run(SurfacePosition::Middle, 0.0, -10.0),
    ] {
        let (a, b) = (&one.element_error_energy, &other.element_error_energy);
        let largest = a.iter().copied().fold(0.0, f64::max);
        assert!((a.iter().zip(b)).all(|(a, b)| (a - b).abs() < 1e-8 * largest));
    }
}

/// Solids and shells in one study have the errors that they have alone, added up; beams are left out,
/// and it says so.
#[test]
fn the_errors_of_solids_and_shells_add_up() {
    use super::mixed::{Which, study};
    if !gmsh() {
        return;
    }
    let all = study(&[Which::Solid, Which::Shell, Which::Frame]).run();
    let est = all.error_estimate.as_ref().unwrap();
    let solid = study(&[Which::Solid]).run().error_estimate.unwrap();
    let shell = study(&[Which::Shell]).run().error_estimate.unwrap();
    let count = all.mesh.tets.len();
    assert_eq!(
        est.element_percent.len(),
        count + all.mesh.shells.tris.len()
    );
    for (whole, pick) in [
        (&est.element_error_energy, 0),
        (&est.element_energy, 1),
        (&est.element_volume, 2),
    ] {
        let of = |e: &simplesim_core::error_estimate::ErrorEstimate| match pick {
            0 => e.element_error_energy.clone(),
            1 => e.element_energy.clone(),
            _ => e.element_volume.clone(),
        };
        let alone = [of(&solid), of(&shell)].concat();
        let largest = alone.iter().copied().fold(0.0, f64::max);
        assert!((whole.iter().zip(&alone)).all(|(a, b)| (a - b).abs() < 1e-6 * largest));
    }
    println!(
        "{:.2} %, solid alone {:.2} %, shell alone {:.2} %",
        est.overall_percent, solid.overall_percent, shell.overall_percent
    );
    let between =
        |a: f64, b: f64| a.min(b) <= est.overall_percent && est.overall_percent <= a.max(b);
    assert!(between(solid.overall_percent, shell.overall_percent));
    assert_eq!(est.beams_left_out, all.mesh.beams.elements.len());
    assert!(est.beams_left_out > 0);
    assert!(est.overall_line().ends_with("% (without the beams)"));
    assert!(!solid.overall_line().contains("beams"));
    // The nearest face of the worst shell element is one of its own part.
    let hint = est.refine_hint(&all.mesh, est.element_percent.len(), 5.0);
    let plate = Some(all.mesh.shells.parts[0].part);
    assert!(
        hint.faces.iter().any(|(p, _)| *p == plate),
        "{:?}",
        hint.faces
    );
    let frames = study(&[Which::Frame]).run();
    assert!(frames.error_estimate.is_none());
}

//! Tests of the section values and the stress in a section. `cargo test -- --nocapture
//! section_tests` prints the largest errors and the comparisons.
//!
//! # Published values
//! W. D. Pilkey, *Analysis and Design of Elastic Beams: Computational Methods*, Wiley 2002,
//! examples 6.5 (p. 264), 6.7 (p. 268), B.2 (p. 437) and B.3 (p. 441). The book itself was not
//! opened: the numbers are read from the validation tests of the open-source program
//! sectionproperties 3.10.2 (R. van Leeuwen, `tests/validation/test_pilkey.py` in the source
//! package on pypi.org, opened 2026-12-23), which quotes them with these pages.
//!
//! Values marked "sectionproperties" are results of that program (six-node triangles, a mesh
//! independent of ours) run on 2026-12-23. All others are theory, worked out here.
#![allow(clippy::unwrap_used)]

use crate::beam::{Forces, Material};
use crate::section_solution::{Cells, Solution};
use crate::section_values::{CORNER_SHARE, SectionValues, Stress, inside_corner_factor};
use simplesim_core::cross_section::SectionShape::{self, *};
use std::f64::consts::PI;

const NONE: Forces = Forces {
    axial: 0.0,
    shear_y: 0.0,
    shear_z: 0.0,
    torque: 0.0,
    moment_y: 0.0,
    moment_z: 0.0,
};

fn values(shape: SectionShape, nu: f64) -> SectionValues {
    SectionValues::new(&shape, nu).unwrap()
}

fn rectangle(height: f64, width: f64) -> SectionShape {
    Rectangle { height, width }
}

fn channel(height: f64, width: f64, web: f64, flange: f64) -> SectionShape {
    Channel {
        height,
        width,
        web,
        flange,
    }
}

fn i_section(height: f64, width: f64, web: f64, flange: f64) -> SectionShape {
    ISection {
        height,
        width,
        web,
        flange,
    }
}

fn t_section(height: f64, width: f64, web: f64, flange: f64) -> SectionShape {
    TSection {
        height,
        width,
        web,
        flange,
    }
}

fn angle(height: f64, width: f64, thickness: f64) -> SectionShape {
    Angle {
        height,
        width,
        thickness,
    }
}

fn tube(height: f64, width: f64, wall: f64) -> SectionShape {
    RectangularTube {
        height,
        width,
        wall,
    }
}

/// Usual, thin and thick ones of every kind made of rectangles.
fn shapes() -> Vec<SectionShape> {
    vec![
        rectangle(30.0, 10.0),
        rectangle(5.0, 100.0),
        tube(60.0, 40.0, 4.0),
        tube(40.0, 40.0, 15.0),
        i_section(100.0, 60.0, 5.0, 8.0),
        channel(100.0, 50.0, 6.0, 8.5),
        channel(200.0, 75.0, 2.0, 2.0),
        channel(100.0, 50.0, 30.0, 30.0),
        angle(60.0, 40.0, 5.0),
        angle(50.0, 80.0, 25.0),
        t_section(80.0, 60.0, 6.0, 10.0),
    ]
}

/// Checks `got` against `want` and prints the error.
fn near(what: &str, got: f64, want: f64, limit: f64) {
    let error = (got / want - 1.0).abs();
    println!("{what}: {got:.7e}, not {want:.7e}: {error:.1e} (limit {limit:.0e})");
    assert!(error <= limit, "{what}: {got} is not {want}: {error:e}");
}

/// The same for the largest of many errors, without a line for each.
struct Worst(&'static str, f64, f64);

impl Worst {
    fn check(&mut self, error: f64, scale: f64, what: &str) {
        let relative = error.abs() / scale;
        assert!(
            relative <= self.2,
            "{}, {what}: {relative:e} > {:e}",
            self.0,
            self.2
        );
        self.1 = self.1.max(relative);
    }
}

impl Drop for Worst {
    fn drop(&mut self) {
        println!(
            "largest error, {}: {:.1e} (limit {:.0e})",
            self.0, self.1, self.2
        );
    }
}

fn solved(shape: &SectionShape, degree: usize, layers: usize) -> Solution {
    let o = shape.outline(3);
    let loops: Vec<&[[f64; 2]]> = [Some(&o.outer), o.inner.as_ref()]
        .into_iter()
        .flatten()
        .map(Vec::as_slice)
        .collect();
    Solution::with(&Cells::new(&loops), degree, layers).unwrap()
}

/// Mixes of forces that give stresses of a like size, always the same ones.
fn mixes(v: &SectionValues, count: usize) -> Vec<Forces> {
    let mut seed = 7_u64;
    let mut next = || {
        // Knuth's linear congruential generator; any numbers do.
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        (seed >> 33) as f64 / (1_u64 << 30) as f64 - 1.0
    };
    let size = v.area.sqrt();
    (0..count)
        .map(|_| {
            // Some forces are left out now and then.
            let mut some = |scale: f64| if next() > 0.4 { 0.0 } else { next() * scale };
            Forces {
                axial: some(v.area),
                shear_y: some(v.area),
                shear_z: some(v.area),
                torque: some(v.torsion_constant / size * 3.0),
                moment_y: some(v.second_moment_y / size),
                moment_z: some(v.second_moment_z / size),
            }
        })
        .filter(|f| f.list().iter().any(|f| *f != 0.0))
        .collect()
}

/// Green's theorem on the outline, a way independent of the sums over rectangles:
/// ∫ y² dA = Σ c (y₁² + y₁y₂ + y₂²)/12 with c = y₁z₂ − y₂z₁, and so on.
#[test]
fn area_and_second_moments() {
    let mut worst = Worst(
        "area and second moments, against Green's theorem",
        0.0,
        1e-12,
    );
    for shape in shapes() {
        let start = std::time::Instant::now();
        let v = values(shape, 0.3);
        println!("{:.1?} for {shape:?}", start.elapsed());
        let o = shape.outline(3);
        let [mut a, mut yy, mut zz, mut yz] = [0.0; 4];
        for l in [Some(o.outer), o.inner].into_iter().flatten() {
            for (i, p) in l.iter().enumerate() {
                let q = l[(i + 1) % l.len()];
                let c = p[0] * q[1] - q[0] * p[1];
                a += c / 2.0;
                yy += c * (p[0] * p[0] + p[0] * q[0] + q[0] * q[0]) / 12.0;
                zz += c * (p[1] * p[1] + p[1] * q[1] + q[1] * q[1]) / 12.0;
                yz += c * (2.0 * (p[0] * p[1] + q[0] * q[1]) + p[0] * q[1] + q[0] * p[1]) / 24.0;
            }
        }
        worst.check(v.area - a, a, "A");
        worst.check(v.second_moment_z - yy, yy, "I_z");
        worst.check(v.second_moment_y - zz, zz, "I_y");
        worst.check(v.product - yz, yy.max(zz), "I_yz");

        // Principal axes: turned there, the product is zero and the moments are these.
        let p = v.principal();
        let (s, c) = p.angle.sin_cos();
        let along = c * c * yy + 2.0 * s * c * yz + s * s * zz;
        let across = s * s * yy - 2.0 * s * c * yz + c * c * zz;
        let mixed = (c * c - s * s) * yz - s * c * (yy - zz);
        worst.check(p.largest - along, along, "largest");
        worst.check(p.smallest - across, across, "smallest");
        worst.check(mixed, along, "product about the principal axes");
        assert!(p.largest >= p.smallest);
    }
    // By hand: an angle's legs lie towards −y+z and +y−z, so I_yz is below zero.
    assert!(values(angle(60.0, 40.0, 5.0), 0.3).product < 0.0);
    let flat = values(rectangle(5.0, 100.0), 0.3).principal();
    assert!((flat.angle.abs() - PI / 2.0).abs() < 1e-9);
}

/// The Fourier series of the torsion of a rectangle h × b with b ≤ h (S. P. Timoshenko and
/// J. N. Goodier, *Theory of Elasticity*, 3rd ed., section 109 — to be checked; it is the
/// solution of ∇²φ = −2, φ = 0 on the outline, in cosines across b):
/// J = h b³/3 (1 − 192 b/(π⁵ h) Σ tanh(nπh/2b)/n⁵) and, in the middle of the long sides,
/// τ = T b/J (1 − 8/π² Σ 1/(n² cosh(nπh/2b))), n = 1, 3, 5, …
fn rectangle_series(h: f64, b: f64) -> (f64, f64) {
    let (mut j, mut tau) = (0.0, 0.0);
    for n in (1..400).step_by(2).map(f64::from) {
        let x = n * PI * h / (2.0 * b);
        j += x.tanh() / n.powi(5);
        tau += 1.0 / (n * n * x.cosh());
    }
    (
        h * b.powi(3) / 3.0 * (1.0 - 192.0 * b / (PI.powi(5) * h) * j),
        b * (1.0 - 8.0 / (PI * PI) * tau),
    )
}

#[test]
fn torsion_of_rectangles_against_the_series() {
    for (h, b) in [
        (1.0, 1.0),
        (30.0, 10.0),
        (25.0, 20.0),
        (100.0, 5.0),
        (1000.0, 1.0),
    ] {
        let (j, tau) = rectangle_series(h, b);
        let v = values(rectangle(h, b), 0.3);
        near(&format!("J of {h} × {b}"), v.torsion_constant, j, 5e-5);
        near(
            "the same, on its side",
            values(rectangle(b, h), 0.3).torsion_constant,
            j,
            5e-5,
        );
        let top = v.highest_shear(&Forces { torque: j, ..NONE });
        near("its highest shear stress", top.shear_size(), tau, 2e-4);
        // At the middle of a long side; far from the ends of a slender one it hardly changes.
        if h > b {
            assert!((top.at[1].abs() - b / 2.0).abs() < 1e-9 * h);
            assert!(h > 4.0 * b || top.at[0].abs() < 0.1 * h);
        }
    }
}

/// A f along the side `h` of a rectangle h × w, exact, worked out here. The part of τ that
/// ν̄ brings has no divergence, so it is (∂φ/∂z, −∂φ/∂y) with ∇²φ = k z, k = 12/(w h³),
/// and φ = 0 on the outline. In sines across w, with b = w/2, λ = nπ/b and the terms
/// k β sin λz of k z, β = ±2b/(nπ), φ has the terms −k β/λ² (1 − cosh λy/cosh(λh/2)). Its
/// energy −∫ φ k z dA is Σ k² β² b/λ² (h − 2 tanh(λh/2)/λ); it does no work on the parabola,
/// which gives 6/5.
fn rectangle_shear_series(h: f64, w: f64, nu: f64) -> f64 {
    let (b, k, nu_bar) = (w / 2.0, 12.0 / (w * h.powi(3)), nu / (1.0 + nu));
    let terms = (1..20_000).map(f64::from).map(|n| {
        let (beta, l) = (2.0 * b / (n * PI), n * PI / b);
        beta * beta * b / (l * l) * (h - 2.0 * (l * h / 2.0).tanh() / l)
    });
    1.2 + nu_bar * nu_bar * h * w * k * k * terms.sum::<f64>()
}

#[test]
fn shear_of_rectangles() {
    for (h, w) in [(1.0, 1.0), (1.0, 2.0), (30.0, 10.0), (5.0, 100.0)] {
        for nu in [0.0, 0.3, 0.5] {
            let v = values(rectangle(h, w), nu);
            let [along_y, both, along_z] = v.shear_flexibility.map(|f| f * v.area);
            let what = format!("{h} × {w}, ν = {nu}, shear along");
            near(
                &format!("{what} y"),
                along_y,
                rectangle_shear_series(h, w, nu),
                1e-5,
            );
            near(
                &format!("{what} z"),
                along_z,
                rectangle_shear_series(w, h, nu),
                1e-5,
            );
            assert!(both.abs() < 1e-8);
        }
    }
    // Pilkey, example 6.5, 1 × 2.
    for (nu, short, long) in [(0.3, 1.27479, 1.20056), (0.5, 1.35605, 1.20118)] {
        let v = values(rectangle(1.0, 2.0), nu);
        let [along_y, _, along_z] = v.shear_flexibility.map(|f| f * v.area);
        near(
            &format!("Pilkey 6.5, ν = {nu}, short side"),
            along_y,
            short,
            1e-5,
        );
        near(
            &format!("Pilkey 6.5, ν = {nu}, long side"),
            along_z,
            long,
            1e-5,
        );
    }
    // ν = 0: exactly the parabola 3V/2A (1 − 4y²/h²), all over the width.
    let v = values(rectangle(30.0, 10.0), 0.0);
    let mut worst = Worst("parabola of the shear stress", 0.0, 1e-9);
    for s in v.stresses(&Forces {
        shear_y: 300.0,
        ..NONE
    }) {
        worst.check(
            s.shear[0] - 1.5 * (1.0 - s.at[0] * s.at[0] / 225.0),
            1.5,
            "along",
        );
        worst.check(s.shear[1], 1.5, "across");
    }
}

/// Pilkey, examples B.2 (channel), B.3 (angle) and 6.7 (two angles).
///
/// His values are numerical too, from a mesh without refinement at the corner. An energy
/// from finite elements is always above the exact J, so of two such values the lower one is
/// closer: ours are the lower ones, by up to 0.2 %. Hence the wider limit for J. For the first
/// angle of 6.7 sectionproperties gives 6.5410, 6.5310 and 6.5299 with ever finer meshes, and
/// we get 6.5291. The energy of the shear problem is always below the exact one instead, and
/// ours are the higher values, by up to 0.15 %.
#[test]
fn channels_and_angles_against_published_values() {
    let v = values(channel(19.0, 8.5, 1.0, 1.0), 0.33333);
    near("channel B.2: A", v.area, 34.0, 1e-9);
    near("I_z", v.second_moment_z, 1787.83333, 1e-8);
    near("I_y", v.second_moment_y, 223.30208, 1e-7);
    near("J", v.torsion_constant, 11.28862, 3e-3);
    // From the middle of the web; the centre of the area is 1.875 from it.
    near("shear centre", v.shear_centre[1] + 1.875, -2.86759, 1e-3);
    near(
        "shear, along the web",
        v.shear_flexibility[0] * v.area,
        2.15337,
        1e-3,
    );
    near(
        "shear, along the flanges",
        v.shear_flexibility[2] * v.area,
        3.40789,
        2e-3,
    );
    near("C_w", v.warping_constant, 12763.15184, 1e-3);
    assert!(v.shear_centre[0].abs() < 1e-7);

    let v = values(angle(8.0, 6.0, 0.75), 0.33333);
    near("angle B.3: A", v.area, 9.9375, 1e-9);
    near("I_z", v.second_moment_z, 63.42455, 1e-6);
    near("I_y", v.second_moment_y, 30.72142, 1e-6);
    near("I_yz", v.product, -25.85377, 1e-6);
    let p = v.principal();
    near("largest", p.largest, 77.66369, 1e-6);
    near("smallest", p.smallest, 16.48228, 1e-6);
    // The stiffest direction is 28.84407° from the long leg, away from the short one.
    near("angle", p.angle.to_degrees(), -28.84407, 1e-6);
    // Printed from where the middle lines of the legs meet: 0.05735 up and 0.00313 across.
    // Both are small differences there, so they are compared from the centre of the area.
    near(
        "shear centre up",
        v.shear_centre[0],
        0.05735 - 2.18868,
        1e-3,
    );
    near(
        "shear centre across",
        v.shear_centre[1],
        0.00313 - 1.18868,
        1e-3,
    );

    for (height, j, up, across, f_up, f_across, f_both) in [
        (
            10.5, 6.539189, -2.464750, -2.464750, 2.301059, 2.301059, 0.014969,
        ),
        (
            15.5, 8.211705, -4.423925, -1.997641, 1.898375, 3.058207, 0.039510,
        ),
    ] {
        let v = values(angle(height, 10.5, 1.0), 0.0);
        near(
            &format!("angle 6.7, {height} high: J"),
            v.torsion_constant,
            j,
            3e-3,
        );
        near("shear centre up", v.shear_centre[0], up, 1e-3);
        near("shear centre across", v.shear_centre[1], across, 1e-3);
        let f = v.shear_flexibility.map(|f| f * v.area);
        near("shear along the leg", f[0], f_up, 2e-3);
        near("shear across", f[2], f_across, 2e-3);
        // A small difference of large terms, so on their scale.
        near("both", f[2] + f[1], f_across + f_both, 1e-3);
    }
}

/// sectionproperties 3.10.2, ν = 0.3, largest triangles 0.05 mm² (86 000 nodes) and 0.2 mm²
/// (67 000): a thin and a very thick channel 100 × 50 mm.
#[test]
fn channels_against_another_program() {
    for (web, flange, j, across, f_y, f_z, c_w) in [
        (
            6.0,
            8.5,
            24_948.59,
            -32.502484,
            2.7354635,
            2.6399380,
            4.9688628e8,
        ),
        (
            30.0,
            30.0,
            1_193_214.5,
            -12.487483,
            1.6626395,
            1.5136691,
            6.7701454e8,
        ),
    ] {
        let v = values(channel(100.0, 50.0, web, flange), 0.3);
        near(
            &format!("walls {web} and {flange}: J"),
            v.torsion_constant,
            j,
            5e-4,
        );
        near("shear centre", v.shear_centre[1], across, 5e-4);
        near("shear along y", v.shear_flexibility[0] * v.area, f_y, 5e-4);
        near("shear along z", v.shear_flexibility[2] * v.area, f_z, 5e-4);
        near("C_w", v.warping_constant, c_w, 5e-3);
    }
}

/// More layers at the corners and a higher degree: the values must not move.
#[test]
fn the_numerical_solution_has_settled() {
    let of = |s: &Solution| {
        let mut sums = [0.0; 5];
        s.integrate(|[y, z], w, here| {
            let (t, [a, b]) = (here.torsion(), here.shear(0.25));
            sums[0] += w * (t[0] * t[0] + t[1] * t[1]);
            sums[1] += w * (a[0] * a[0] + a[1] * a[1]);
            sums[2] += w * (b[0] * b[0] + b[1] * b[1]);
            sums[3] += w * y * here.warping;
            sums[4] += w * z * here.warping;
        });
        sums
    };
    let mut worst = Worst("degree 5 and 3 layers against 7 and 5", 0.0, 5e-5);
    println!("J at rising degree and layers, against degree 7 and 5 layers:");
    for shape in [
        channel(100.0, 50.0, 6.0, 8.5),
        channel(100.0, 50.0, 30.0, 30.0),
        angle(60.0, 40.0, 5.0),
        t_section(80.0, 60.0, 6.0, 10.0),
        tube(40.0, 40.0, 15.0),
    ] {
        let best = of(&solved(&shape, 7, 5));
        let mut last = f64::INFINITY;
        for (degree, layers) in [(2, 1), (3, 2), (4, 3), (5, 3)] {
            let j = of(&solved(&shape, degree, layers))[0] / best[0] - 1.0;
            print!("  {j:.1e}");
            // From above, as an energy must, and less each time.
            assert!(j > 0.0 && j < last);
            last = j;
        }
        println!("  {shape:?}");
        let got = of(&solved(&shape, 5, 3));
        let size = best[3].hypot(best[4]);
        for i in 0..5 {
            let scale = if i < 3 {
                best[i]
            } else {
                size.max(1e-6 * best[0])
            };
            if i < 3 || size > 1e-6 * best[0] {
                worst.check(got[i] - best[i], scale, &format!("{shape:?}, {i}"));
            }
        }
    }
}

/// For ν = 0 the stress of the shear problem alone has no work with a twist, so its own
/// torque is that of a force through the shear centre: a second way to it, from the shear
/// problems in place of the torsion problem, on a finer mesh. The limit is the accuracy that
/// `the_numerical_solution_has_settled` asks for.
#[test]
fn shear_centre_from_the_shear_stress() {
    let mut worst = Worst("shear centre in two ways, against the size", 0.0, 5e-5);
    for shape in shapes() {
        let v = values(shape, 0.3);
        let (mut torque, mut force) = ([0.0; 2], [[0.0; 2]; 2]);
        solved(&shape, 6, 4).integrate(|[y, z], w, here| {
            for (k, tau) in here.shear(0.0).into_iter().enumerate() {
                torque[k] += w * (y * tau[1] - z * tau[0]);
                (0..2).for_each(|c| force[k][c] += w * tau[c]);
            }
        });
        let size = v.area.sqrt();
        let [y, z] = v.shear_centre;
        for k in 0..2 {
            // T = e_y V_z − e_z V_y, with the forces of k_y = 1 and k_z = 1.
            let want = y * force[k][1] - z * force[k][0];
            let scale = force[k][0].hypot(force[k][1]) * size;
            worst.check(torque[k] - want, scale, &format!("{shape:?}"));
        }
        // And those forces are the second moments.
        worst.check(force[0][0] - v.second_moment_z, v.second_moment_z, "V_y");
        worst.check(force[1][1] - v.second_moment_y, v.second_moment_y, "V_z");
        worst.check(force[0][1] - v.product, v.second_moment_y, "V_z of k_y");
    }
}

/// Middle-line formulas, worked out here for thin walls (shear flow q = V S/I, torque by q
/// times the distance; J = Σ b t³/3 for open sections, 4 A_m² t/perimeter — Bredt — for tubes).
///
/// Channel with middle-line height h and flange b: a flange carries V b² h t_f/4I, so the shear
/// centre is e = b² h² t_f/4I beyond the web, I = t_w h³/12 + t_f b h²/2.
fn channel_thin(h: f64, w: f64, tw: f64, tf: f64) -> (f64, f64) {
    let (h, b) = (h - tf, w - tw / 2.0);
    let i = tw * h.powi(3) / 12.0 + tf * b * h * h / 2.0;
    let e = b * b * h * h * tf / (4.0 * i);
    // From the centre of the area, both on the middle lines.
    let centre = b * b * tf / (2.0 * b * tf + h * tw);
    let j = (2.0 * b * tf.powi(3) + h * tw.powi(3)) / 3.0;
    (-(e + centre), j)
}

#[test]
fn thin_wall_formulas_are_the_limit() {
    println!("thin-wall formula against the exact solution (formula / solution − 1):");
    println!("  channel 100 × 50, all walls t:  shear centre (of the height), J");
    let mut last = f64::INFINITY;
    for t in [30.0, 16.0, 8.0, 4.0, 2.0, 1.0, 0.5] {
        let v = values(channel(100.0, 50.0, t, t), 0.3);
        let (e, j) = channel_thin(100.0, 50.0, t, t);
        let (e, j) = (
            (e - v.shear_centre[1]) / 100.0,
            j / v.torsion_constant - 1.0,
        );
        println!("    t = {t}: {:.2} %, {:.2} %", e * 100.0, j * 100.0);
        assert!(j.abs() < last);
        last = j.abs();
        if t <= 0.5 {
            assert!(e.abs() < 1e-3 && j.abs() < 2e-3);
        }
    }
    println!("  others at a thickness of 1/200 and of 1/10 of the height: J, shear centre");
    for t in [0.5_f64, 10.0] {
        let limit = if t < 1.0 { 3e-3 } else { f64::INFINITY };
        let show = |what: &str, got: f64, want: f64| {
            println!("    t = {t}, {what}: {:.2} %", (want / got - 1.0) * 100.0);
            assert!(
                (want / got - 1.0).abs() < limit,
                "{what}: {got}, not {want}"
            );
        };
        let third = t.powi(3) / 3.0;
        let v = values(i_section(100.0, 60.0, t, t), 0.3);
        show("I: J", v.torsion_constant, third * (120.0 + 100.0 - t));
        let v = values(t_section(100.0, 60.0, t, t), 0.3);
        show("T: J", v.torsion_constant, third * (60.0 + 100.0 - t / 2.0));
        // The shear centre is where the middle lines meet.
        let i_point = 100.0 - t / 2.0 - t_centre(100.0, 60.0, t);
        show("T: shear centre", v.shear_centre[0], i_point);
        let v = values(angle(100.0, 60.0, t), 0.3);
        show("L: J", v.torsion_constant, third * (160.0 - t));
        let (a1, a2) = (100.0 * t, (60.0 - t) * t);
        let centre_y = (a1 * 50.0 + a2 * t / 2.0) / (a1 + a2);
        show("L: shear centre", v.shear_centre[0], t / 2.0 - centre_y);
        let v = values(tube(100.0, 60.0, t), 0.3);
        let (h, b) = (100.0 - t, 60.0 - t);
        show(
            "tube: J (Bredt)",
            v.torsion_constant,
            2.0 * t * (h * b).powi(2) / (h + b),
        );
    }
    // I of 1/200: the web carries nearly all of V_y, as V/(I t_w) times the first moment.
    let v = values(i_section(100.0, 60.0, 0.5, 0.5), 0.0);
    let middle = v.highest_shear(&Forces {
        shear_y: 1.0,
        ..NONE
    });
    let flow = (60.0 * 0.5 * 49.75 + 0.5 * 49.5 * 49.5 / 2.0) / (v.second_moment_z * 0.5);
    near("web of an I, V S/(I t)", middle.shear_size(), flow, 1e-2);
}

/// Height of a T's centre of area above its lower end.
fn t_centre(h: f64, w: f64, t: f64) -> f64 {
    let (web, flange) = ((h - t) * t, w * t);
    (web * (h - t) / 2.0 + flange * (h - t / 2.0)) / (web + flange)
}

/// The closed form for round sections: put into the equations by differences, and integrated
/// by sums.
#[test]
fn round_sections() {
    let mut worst = Worst("round sections: resultants and energy by sums", 0.0, 1e-5);
    let mut equations = Worst("round sections: the equations by differences", 0.0, 1e-6);
    for (a, b, nu) in [
        (0.0, 10.0, 0.3),
        (0.0, 4.0, 0.0),
        (6.0, 10.0, 0.3),
        (9.9, 10.0, 0.5),
    ] {
        let shape = if a == 0.0 {
            RoundBar { diameter: 2.0 * b }
        } else {
            RoundTube {
                diameter: 2.0 * b,
                wall: b - a,
            }
        };
        let v = values(shape, nu);
        near("round: A", v.area, PI * (b * b - a * a), 1e-12);
        near(
            "I",
            v.second_moment_y,
            PI / 4.0 * (b.powi(4) - a.powi(4)),
            1e-12,
        );
        near(
            "J",
            v.torsion_constant,
            PI / 2.0 * (b.powi(4) - a.powi(4)),
            1e-12,
        );
        let forces = Forces {
            shear_y: 3.0,
            shear_z: -2.0,
            torque: 5.0,
            ..NONE
        };
        let at = |y: f64, z: f64| v.round_stress(&forces, y.hypot(z), z.atan2(y));
        let [k_y, k_z] = [3.0, -2.0].map(|f| f / v.second_moment_y);
        let nu_bar = nu / (1.0 + nu);
        let twice_twist = 2.0 * 5.0 / v.torsion_constant;
        let (rings, turns) = (400, 60);
        let (dr, da) = ((b - a) / rings as f64, 2.0 * PI / turns as f64);
        let [mut f_y, mut f_z, mut t, mut energy] = [0.0; 4];
        for i in 0..rings {
            let r = a + (i as f64 + 0.5) * dr;
            for j in 0..turns {
                let angle = j as f64 * da;
                let (y, z) = (r * angle.cos(), r * angle.sin());
                let s = at(y, z);
                let w = r * dr * da;
                f_y += w * s[0];
                f_z += w * s[1];
                t += w * (y * s[1] - z * s[0]);
                energy += w * (s[0] * s[0] + s[1] * s[1]);
                if i % 80 == 40 && j % 7 == 0 {
                    // div τ = −s and the curl of the module notes of `section_solution`.
                    let d = 1e-3 * b.min(b - a);
                    let slope = |c: usize, dy: f64, dz: f64| {
                        (at(y + dy, z + dz)[c] - at(y - dy, z - dz)[c]) / (2.0 * d)
                    };
                    let div = slope(0, d, 0.0) + slope(1, 0.0, d);
                    let curl = slope(1, d, 0.0) - slope(0, 0.0, d);
                    let scale = (k_y.abs() + k_z.abs()) * b + twice_twist;
                    equations.check(div + k_y * y + k_z * z, scale, "balance");
                    let want = nu_bar * (k_z * y - k_y * z) + twice_twist;
                    equations.check(curl - want, scale, "strains fit");
                }
            }
        }
        worst.check(f_y - 3.0, 3.0, "V_y");
        worst.check(f_z + 2.0, 2.0, "V_z");
        worst.check(t - 5.0, 5.0, "T");
        let want = v.shear_flexibility[0] * 13.0 + 25.0 / v.torsion_constant;
        worst.check(energy - want, want, "energy");
        for r in [a, b].into_iter().filter(|r| *r > 0.0) {
            for angle in [0.3, 2.0, 4.0] {
                let s = v.round_stress(&forces, r, angle);
                let out = s[0] * f64::cos(angle) + s[1] * f64::sin(angle);
                equations.check(out, 13.0_f64.sqrt() / v.area, "free outline");
            }
        }
    }
    // A thin tube: the flow V sin φ/(π r t) has twice the energy of an even one.
    let v = values(
        RoundTube {
            diameter: 100.0,
            wall: 0.05,
        },
        0.3,
    );
    near(
        "thin round tube, A f",
        v.shear_flexibility[0] * v.area,
        2.0,
        1e-5,
    );
    let top = v.highest_shear(&Forces {
        shear_y: v.area,
        ..NONE
    });
    near("its highest shear stress", top.shear_size(), 2.0, 2e-3);
    // A solid bar under a shear force: highest in the middle, (3 − ν̄)/2 V/A by the formula.
    let v = values(RoundBar { diameter: 20.0 }, 0.3);
    let top = v.highest_shear(&Forces {
        shear_y: v.area,
        ..NONE
    });
    near(
        "round bar, middle",
        top.shear_size(),
        (3.0 - 0.3 / 1.3) / 2.0,
        1e-9,
    );
    assert!(top.at[0].hypot(top.at[1]) < 1e-6);
}

/// σ must give back N, M_y and M_z, and be linear; done with exact sums over the cells.
#[test]
fn stress_along_the_beam_gives_back_the_moments() {
    let mut worst = Worst("N, M_y and M_z from the stress", 0.0, 1e-10);
    for shape in shapes() {
        let v = values(shape, 0.3);
        let f = Forces {
            axial: v.area * 2.0,
            moment_y: 3.0 * v.second_moment_y,
            moment_z: -2.0 * v.second_moment_z,
            ..NONE
        };
        let mut got = [0.0; 3];
        solved(&shape, 2, 1).integrate(|[y, z], w, _| {
            let s = v.stress_along(&f, [y, z]);
            got = [got[0] + w * s, got[1] + w * z * s, got[2] - w * y * s];
        });
        let size = v.area.sqrt();
        let scale = f.axial.abs() * size + f.moment_y.abs() + f.moment_z.abs();
        worst.check((got[0] - f.axial) * size, scale, "N");
        worst.check(got[1] - f.moment_y, scale, "M_y");
        worst.check(got[2] - f.moment_z, scale, "M_z");
    }
    // Signs: M_y above zero pulls the side z > 0, M_z above zero pushes the side y > 0.
    let v = values(rectangle(30.0, 10.0), 0.3);
    assert!(
        v.stress_along(
            &Forces {
                moment_y: 1.0,
                ..NONE
            },
            [0.0, 5.0]
        ) > 0.0
    );
    assert!(
        v.stress_along(
            &Forces {
                moment_z: 1.0,
                ..NONE
            },
            [15.0, 0.0]
        ) < 0.0
    );
}

/// Whatever the shear stress looks like, its sum over a cut through a wall is fixed by the
/// balance of the piece beyond it: V S/I. The points across a wall are evenly spaced.
#[test]
fn shear_stress_across_a_wall_carries_what_balance_says() {
    let mut worst = Worst("shear force in the web, V S/I", 0.0, 1e-4);
    for (h, b, tw, tf) in [(100.0, 50.0, 6.0, 8.5), (100.0, 50.0, 20.0, 25.0)] {
        let v = values(channel(h, b, tw, tf), 0.3);
        // Through the centre of the area, so with a twist, which adds nothing to the sum.
        let all = v.stresses(&Forces {
            shear_y: 1.0,
            ..NONE
        });
        let mut web: Vec<_> = all.iter().filter(|s| s.at[0].abs() < 1e-9 * h).collect();
        web.sort_by(|a, b| a.at[1].total_cmp(&b.at[1]));
        web.dedup_by(|a, b| (a.at[1] - b.at[1]).abs() < 1e-9);
        assert!((web[web.len() - 1].at[1] - web[0].at[1] - tw).abs() < 1e-9);
        // The trapezium rule on the points, which are close enough.
        let sum: f64 = (web.windows(2))
            .map(|w| (w[1].at[1] - w[0].at[1]) * (w[0].shear[0] + w[1].shear[0]) / 2.0)
            .sum();
        let half = h / 2.0 - tf;
        let first_moment = b * tf * (h - tf) / 2.0 + tw * half * half / 2.0;
        worst.check(sum - first_moment / v.second_moment_z, sum, "web");
    }
}

/// The shear stress at the points, added up over the section, must give back V_y, V_z and the
/// torque about the centre of the area. This is a rough sum: the trapezium rule on the points,
/// with almost no cut-off at the inside corners, where the real stress counts; but a wrong
/// sign anywhere shows at once.
#[test]
fn shear_stress_gives_back_the_forces() {
    let mut worst = Worst("V_y, V_z and T from the stress points", 0.0, 0.03);
    for shape in [
        rectangle(30.0, 10.0),
        angle(60.0, 40.0, 5.0),
        angle(50.0, 80.0, 25.0),
        channel(100.0, 50.0, 6.0, 8.5),
        t_section(80.0, 60.0, 6.0, 10.0),
    ] {
        let v = SectionValues::of_rectangles(&shape, 0.3 / 1.3, 40, 1e-3).unwrap();
        let cells = Cells::new(&loops(&shape).iter().map(Vec::as_slice).collect::<Vec<_>>());
        let size = v.area.sqrt();
        // One at a time; the torque of a side force alone is zero about the centre.
        for i in 0..3 {
            let mut want = [0.0; 3];
            want[i] = 1.0;
            let forces = Forces {
                shear_y: want[0],
                shear_z: want[1],
                torque: want[2] * size,
                ..NONE
            };
            let all = v.stresses(&forces);
            let key = |c: f64| (c / size * 1e8).round() as i64;
            let at: std::collections::HashMap<_, _> = (all.iter())
                .map(|s| ((key(s.at[0]), key(s.at[1])), s))
                .collect();
            // The lines of the grid: those that carry many points.
            let lines = [0, 1].map(|k| {
                let mut count = std::collections::BTreeMap::new();
                all.iter()
                    .for_each(|s| *count.entry(key(s.at[k])).or_insert(0) += 1);
                count.retain(|_, n| *n > 20);
                count.into_keys().collect::<Vec<_>>()
            });
            let mut got = [0.0; 3];
            for y in lines[0].windows(2) {
                for z in lines[1].windows(2) {
                    let middle = |l: &[i64]| (l[0] + l[1]) as f64 / 2e8 * size;
                    let place =
                        |k: usize, c: f64| cells.lines[k].partition_point(|l| *l < c) as isize - 1;
                    if !cells.is_filled(place(0, middle(y)), place(1, middle(z))) {
                        continue;
                    }
                    let w =
                        ((y[1] - y[0]) as f64 / 1e8 * size) * ((z[1] - z[0]) as f64 / 1e8 * size);
                    for (a, b) in [(0, 0), (0, 1), (1, 0), (1, 1)] {
                        let to = [y[a], z[b]].map(|c| c as f64 / 1e8 * size);
                        let far = |s: &&Stress| (s.at[0] - to[0]).hypot(s.at[1] - to[1]);
                        let nearest = || all.iter().min_by(|a, b| far(a).total_cmp(&far(b)));
                        let s = at.get(&(y[a], z[b])).copied().or_else(nearest).unwrap();
                        got[0] += w / 4.0 * s.shear[0];
                        got[1] += w / 4.0 * s.shear[1];
                        got[2] += w / 4.0 * (to[0] * s.shear[1] - to[1] * s.shear[0]) / size;
                    }
                }
            }
            for (got, want) in got.iter().zip(want) {
                worst.check(
                    got - want,
                    1.0,
                    &format!("{shape:?}, {i}: {got}, not {want}"),
                );
            }
        }
    }
}

/// The highest stress on the points against a grid almost three times as fine (rectangles) and
/// against a dense search (round).
#[test]
fn the_highest_stress_is_not_missed() {
    let mut found = Worst("highest von Mises stress missed by", 0.0, 5e-3);
    let mut shear = Worst("highest shear stress missed by", 0.0, 5e-3);
    for shape in shapes() {
        let v = values(shape, 0.3);
        let fine = SectionValues::of_rectangles(&shape, 0.3 / 1.3, 40, CORNER_SHARE).unwrap();
        for f in mixes(&v, 60) {
            let what = format!("{shape:?} {f:?}");
            let (a, b) = (v.highest_von_mises(&f), fine.highest_von_mises(&f));
            found.check(
                (b.von_mises() - a.von_mises()).max(0.0),
                b.von_mises(),
                &what,
            );
            let (a, b) = (v.highest_shear(&f), fine.highest_shear(&f));
            if b.shear_size() > 0.0 {
                shear.check(
                    (b.shear_size() - a.shear_size()).max(0.0),
                    b.shear_size(),
                    &what,
                );
            }
        }
    }
    let mut round = Worst("highest stress of round sections missed by", 0.0, 1e-6);
    for shape in [
        RoundBar { diameter: 20.0 },
        RoundTube {
            diameter: 40.0,
            wall: 3.0,
        },
        RoundTube {
            diameter: 40.0,
            wall: 15.0,
        },
    ] {
        let v = values(shape, 0.3);
        let (outer, inner) = match shape {
            RoundTube { diameter, wall } => (diameter / 2.0, diameter / 2.0 - wall),
            _ => (10.0, 0.0),
        };
        for f in mixes(&v, 40) {
            let highest = v.highest_von_mises(&f).von_mises();
            for i in 0..=40 {
                let r = inner + (outer - inner) * f64::from(i) / 40.0;
                for j in 0..720 {
                    let angle = PI * f64::from(j) / 360.0;
                    let t = v.round_stress(&f, r, angle);
                    let s = v.stress_along(&f, [r * angle.cos(), r * angle.sin()]);
                    let here = (s * s + 3.0 * (t[0] * t[0] + t[1] * t[1])).sqrt();
                    round.check((here - highest).max(0.0), highest, &format!("{shape:?}"));
                }
            }
        }
    }
}

/// The stress that the results show counts the peak in inside corners: 1.6 times the shear
/// stress there, and nothing else.
#[test]
fn the_shown_stress_counts_the_peak_in_inside_corners() {
    let peak = inside_corner_factor(1.0, 1.0).unwrap();
    for shape in shapes() {
        let v = values(shape, 0.3);
        // Without shear the peak changes nothing.
        let f = Forces {
            axial: 100.0,
            moment_y: 2e4,
            moment_z: -7e3,
            ..NONE
        };
        assert_eq!(
            v.highest_with_corners(&f, 0.0).stress.von_mises(),
            v.highest_von_mises(&f).von_mises()
        );
        for f in mixes(&v, 40) {
            let plain = v.highest_von_mises(&f).von_mises();
            let shown = v.highest_with_corners(&f, 0.0);
            let value = shown.stress.von_mises();
            // Never below the stress without it, and never above all of it times the factor.
            assert!(value >= plain * (1.0 - 1e-12), "{shape:?}: {value} {plain}");
            assert!(value <= plain * peak * (1.0 + 1e-12), "{shape:?}");
            assert!(
                shown.in_corner || value <= plain * (1.0 + 1e-12),
                "{shape:?}"
            );
        }
    }
    // An angle under a torque alone. Its inside corner has about as much shear stress as its
    // walls, so nearly the whole peak shows.
    let f = Forces {
        torque: 1e4,
        ..NONE
    };
    let v = values(angle(50.0, 50.0, 5.0), 0.3);
    let (plain, shown) = (v.highest_von_mises(&f), v.highest_with_corners(&f, 0.0));
    let ratio = shown.stress.von_mises() / plain.von_mises();
    println!("angle under torque: {ratio:.3} times the stress without the peak");
    assert!(shown.in_corner && ratio > 1.3 && ratio <= peak);
}

/// What the cut-off at inside corners does, and that it is as the module notes say.
#[test]
fn inside_corners_are_cut_off_at_the_stated_distance() {
    println!("highest shear stress of a torque against T t/J (tube: Bredt), from the corner:");
    for (shape, t) in [
        (angle(60.0, 40.0, 5.0), 5.0),
        (channel(100.0, 50.0, 6.0, 6.0), 6.0),
        (i_section(100.0, 60.0, 6.0, 6.0), 6.0),
        (t_section(80.0, 60.0, 6.0, 6.0), 6.0),
        (tube(60.0, 40.0, 4.0), 4.0),
    ] {
        let v = values(shape, 0.3);
        assert!(v.corner_wall.is_some());
        let torque = Forces {
            torque: 1.0,
            ..NONE
        };
        let nominal = match shape {
            RectangularTube { height, width, .. } => 1.0 / (2.0 * t * (height - t) * (width - t)),
            _ => t / v.torsion_constant,
        };
        let solution = solved(&shape, 7, 5);
        let corners = Cells::new(&loops(&shape).iter().map(Vec::as_slice).collect::<Vec<_>>())
            .inside_corners();
        let c = corners[0];
        // Along the wall, at shares of its thickness from the corner.
        print!("  {}:", shape.label());
        let mut last = 0.0;
        for share in [1.0, 0.5, 0.25, 0.1, 0.01, 0.001] {
            let at = [c.at[0] + share * t * c.empty[0], c.at[1]];
            let [y, z] = solution.at(at).unwrap().torsion();
            let size = y.hypot(z) / v.torsion_constant / nominal;
            print!("  {share} t: {size:.2}");
            // It grows towards the corner without end; near it by 10^(1/3) = 2.15 per tenth.
            assert!(size > last);
            if share == 0.001 {
                assert!((size / last / 10.0_f64.cbrt() - 1.0).abs() < 0.05);
            }
            last = size;
        }
        let top = v.highest_shear(&torque);
        println!("; reported: {:.2}", top.shear_size() / nominal);
        assert!((c.shortest - t).abs() < 1e-9 && CORNER_SHARE == 0.5);

        // Bending is not cut off: the corner itself is a point, with its own σ.
        let bend = Forces {
            moment_y: 1.0,
            ..NONE
        };
        let here: Vec<_> = (v.stresses(&bend).into_iter())
            .filter(|s| s.at == c.at)
            .collect();
        assert_eq!(here.len(), 13);
        assert!(here.iter().all(|s| s.along == v.stress_along(&bend, c.at)));
        // And no other point is closer than the distance.
        for s in v.stresses(&bend) {
            let far = (s.at[0] - c.at[0]).hypot(s.at[1] - c.at[1]);
            assert!(s.at == c.at || far > 0.4999 * t);
        }
    }
    assert!(!values(rectangle(30.0, 10.0), 0.3).corner_wall.is_some());
    assert!(
        !values(
            RoundTube {
                diameter: 40.0,
                wall: 3.0
            },
            0.3
        )
        .corner_wall
        .is_some()
    );
}

fn loops(shape: &SectionShape) -> Vec<Vec<[f64; 2]>> {
    let o = shape.outline(3);
    [Some(o.outer), o.inner].into_iter().flatten().collect()
}

/// The numbers in the module notes of `section_values` on ends that cannot warp.
#[test]
fn how_much_held_warping_would_change() {
    let steel = Material::isotropic(210_000.0, 0.3).unwrap();
    // The share of the calculated twist that is left: 1 − tanh(u)/u, u = L/λ.
    let left = |length: f64, lambda: f64| {
        let u = length / lambda;
        1.0 - u.tanh() / u
    };
    println!("held at one end, twisted at the other: λ and share of the calculated twist left");
    for shape in [
        channel(100.0, 50.0, 6.0, 8.5),
        i_section(100.0, 55.0, 4.1, 5.7),
        angle(60.0, 40.0, 5.0),
        t_section(80.0, 60.0, 6.0, 10.0),
        tube(60.0, 40.0, 4.0),
        rectangle(30.0, 10.0),
    ] {
        let lambda = values(shape, 0.3).warping_length(&steel);
        let shares = [250.0, 500.0, 1000.0, 3000.0].map(|l| (l, (left(l, lambda) * 100.0).round()));
        println!("  {}: λ = {lambda:.0} mm; {shares:?}", shape.label());
        if let Channel { .. } = shape {
            assert!((lambda - 228.0).abs() < 0.5);
            assert_eq!([shares[0].1, shares[2].1, shares[3].1], [27.0, 77.0, 92.0]);
        }
    }
    // Thin-wall theory for a channel: C_w = t_f b³ h²/12 (3 b t_f + 2 h t_w)/(6 b t_f + h t_w)
    // (tables of thin-walled sections — to be checked), only as a rough second opinion.
    let v = values(channel(200.0, 75.0, 2.0, 2.0), 0.3);
    let (h, b, t) = (198.0_f64, 74.0_f64, 2.0);
    let want = t * b.powi(3) * h * h / 12.0 * (3.0 * b + 2.0 * h) / (6.0 * b + h);
    near("C_w of a thin channel", v.warping_constant, want, 1e-2);
}

#[test]
fn unusable_sections_are_refused() {
    let error = |s: SectionShape, nu| SectionValues::new(&s, nu).err().unwrap().to_string();
    assert_eq!(
        error(channel(20.0, 5.0, 5.0, 2.0), 0.3),
        "The cross-section cannot be used: the web must be thinner than the width."
    );
    for nu in [-1.0, 0.6, f64::NAN] {
        assert_eq!(
            error(rectangle(1.0, 1.0), nu),
            "Poisson's ratio of the beam's material must be above -1 and at most 0.5."
        );
    }
    // Walls, steps and gaps too small for the size, which gave wrong numbers without a word
    // before: a tube, and steps of a millionth of a millimetre beside walls of many.
    for (shape, words) in [
        (tube(1000.0, 1000.0, 0.001), "too thin for the size"),
        (channel(1000.0, 400.0, 1e-3, 1e-3), "too thin for the size"),
        (
            t_section(100.0, 60.000002, 60.0, 10.0),
            "too thin for the size",
        ),
        (
            t_section(100.0, 60.000005, 60.0, 10.0),
            "too thin for the size",
        ),
        (
            i_section(100.0, 60.000001, 60.0, 8.0),
            "too thin for the size",
        ),
        (
            t_section(100.0, 60.1, 60.0, 10.0),
            "a step or gap is far smaller",
        ),
        (tube(40.0, 40.0, 19.95), "a step or gap is far smaller"),
        (angle(1000.0, 1000.0, 999.0), "a step or gap is far smaller"),
    ] {
        let error = error(shape, 0.3);
        println!("{shape:?}: {error}");
        assert!(error.contains(words), "{shape:?}: {error}");
    }
}

/// The largest and the smallest sizes that are let through, with thin walls against the
/// middle-line formulas and small steps against the section without the step.
#[test]
fn sizes_at_the_limits_give_right_values() {
    for wall in [1.0, 0.3, 0.12] {
        thin_channel(1000.0, 400.0, wall, 5e-3);
        thin_tube(1000.0, wall, 5e-3);
    }
    // Steps of 1/50 of the wall. The bending stress is that of the section without them, and
    // so is the shear stress away from the corner.
    let plain = values(rectangle(100.0, 60.0), 0.3);
    let v = values(t_section(100.0, 60.4, 60.0, 10.0), 0.3);
    near(
        "T with a tiny step: J",
        v.torsion_constant,
        plain.torsion_constant,
        1e-2,
    );
    let bend = Forces {
        moment_z: 1e7,
        ..NONE
    };
    let (a, b) = (v.highest_von_mises(&bend), plain.highest_von_mises(&bend));
    near("its bending stress", a.von_mises(), b.von_mises(), 1e-2);
    let turn = Forces {
        torque: 1e6,
        ..NONE
    };
    let (a, b) = (v.highest_shear(&turn), plain.highest_shear(&turn));
    println!(
        "its highest shear stress: {:.2} times the plain one",
        a.shear_size() / b.shear_size()
    );
    assert!(a.shear_size() < 3.0 * b.shear_size());
    for shape in [
        t_section(100.0, 60.4, 60.0, 10.0),
        i_section(100.0, 60.4, 60.0, 8.0),
        tube(40.0, 40.0, 19.7),
        tube(1000.0, 1000.0, 0.12),
        angle(1000.0, 1000.0, 980.0),
        channel(1000.0, 1000.0, 950.0, 0.5),
        t_section(1000.0, 5.0, 4.0, 0.2),
    ] {
        let start = std::time::Instant::now();
        let v = SectionValues::new(&shape, 0.3);
        println!("{:.0?} for {shape:?}: {:?}", start.elapsed(), v.err());
    }
}

/// Shear flexibility (ν hardly counts here) and C_w of thin channels by integrals along the
/// middle lines, with x = h/b and I per unit of wall t:
/// * V_y: the flow in a flange grows evenly to q_f = V b t (h/2)/I, and in the web like
///   q_f + V t (h²/4 − y²)/2I, so f_yy = (2 q_f² b/3 + ∫ q_w² dy)/(t V²);
/// * C_w: ω = (h/2)(b − e − s) along a flange and e y in the web, e from the web.
fn thin_channel(height: f64, width: f64, t: f64, limit: f64) {
    let v = values(channel(height, width, t, t), 0.3);
    let (h, b) = (height - t, width - t / 2.0);
    let i = t * h.powi(3) / 12.0 + t * b * h * h / 2.0;
    let (q, k) = (b * t * h / (2.0 * i), t / (2.0 * i));
    // ∫ (q + k (h²/4 − y²))² dy over the web.
    let web = q * q * h + 2.0 * q * k * h.powi(3) / 6.0 + k * k * h.powi(5) / 30.0;
    let f_yy = (2.0 * q * q * b / 3.0 + web) / t;
    let e = b * b * h * h * t / (4.0 * i);
    let flange = h * h / 4.0 * ((b - e).powi(3) + e.powi(3)) / 3.0;
    let c_w = t * (2.0 * flange + e * e * h.powi(3) / 12.0);
    let (centre, j) = channel_thin(height, width, t, t);
    println!("channel {height} × {width}, walls of {t}:");
    near("J", v.torsion_constant, j, limit);
    near("shear centre", v.shear_centre[1], centre, limit);
    near("shear along the web", v.shear_flexibility[0], f_yy, limit);
    near("C_w", v.warping_constant, c_w, limit);
    near(
        "largest warping",
        v.largest_warping,
        h / 2.0 * (b - e).max(e),
        limit,
    );
    assert!(v.shear_flexibility[1].abs() < limit * v.shear_flexibility[0]);
}

/// The same for a square tube: each half of it carries V/2 like a channel cut at the middle
/// of the flanges, and A f = 12/5 for thin walls (I = 2 t h³/3, flow q = V t (h/2) s/I in half a
/// flange, then the parabola of the web on top of it; added up in small steps below).
fn thin_tube(size: f64, t: f64, limit: f64) {
    let v = values(tube(size, size, t), 0.3);
    let h = size - t;
    let i = 2.0 * t * h.powi(3) / 3.0;
    // A quarter: half a flange from its middle, then half a web to the axis.
    let n = 2000;
    let step = h / 2.0 / f64::from(n);
    let quarter: f64 = (0..n)
        .map(|k| {
            let s = (f64::from(k) + 0.5) * step;
            let flange = t * h / 2.0 * s / i;
            let y = h / 2.0 - s;
            let web = t * (h * h / 4.0 + (h * h / 4.0 - y * y) / 2.0) / i;
            (flange * flange + web * web) / t * step
        })
        .sum();
    println!("square tube {size}, walls of {t}:");
    near(
        "the sums against 12/5",
        4.0 * quarter * 4.0 * h * t,
        2.4,
        1e-6,
    );
    near(
        "shear along y",
        v.shear_flexibility[0],
        4.0 * quarter,
        limit,
    );
    near(
        "shear along z",
        v.shear_flexibility[2],
        4.0 * quarter,
        limit,
    );
    near("J (Bredt)", v.torsion_constant, t * h.powi(3), limit);
    assert!(v.shear_flexibility[1].abs() < 1e-4 * v.shear_flexibility[0]);
    assert!(v.warping_constant < 1e-4 * t * h.powi(5));
}

/// Round-off must not choose a direction.
#[test]
fn sections_without_a_strong_direction() {
    for shape in [
        tube(25.0, 25.0, 1.5),
        tube(40.0, 40.0, 4.0),
        tube(33.3, 33.3, 0.7),
        rectangle(17.3, 17.3),
        RoundBar { diameter: 9.0 },
    ] {
        let p = values(shape, 0.3).principal();
        assert_eq!(p.angle, 0.0, "{shape:?}");
        assert_eq!(p.largest, p.smallest);
    }
    // But an even angle has one, at 45° from the legs, and an almost square bar too.
    let p = values(angle(50.0, 50.0, 5.0), 0.3).principal();
    near("even angle", p.angle.to_degrees(), -45.0, 1e-9);
    assert_eq!(
        values(rectangle(17.300_1, 17.3), 0.3).principal().angle,
        0.0
    );
    let p = values(rectangle(17.3, 17.300_1), 0.3).principal();
    assert!(p.largest > p.smallest && (p.angle.abs() - PI / 2.0).abs() < 1e-6);
}

/// The estimate for held warping. The reference stresses are those of three-dimensional solid
/// models (module notes of `section_values`), for a torque of 1 N·mm.
#[test]
fn held_warping_stress() {
    let steel = Material::isotropic(210_000.0, 0.3).unwrap();
    println!("largest warping, σ_w for 1 N·mm, against the shear stress, solid model against it");
    // Shape, length, then the solid model: its J, C_w and largest ω (from a solution of the
    // plane problem of its own), and its highest stress at half a wall thickness.
    for (shape, length, j, c_w, warping, solid) in [
        (
            rectangle(60.0, 5.0),
            400.0,
            2368.7,
            1.8175e5,
            68.99,
            4.4462e-3,
        ),
        (
            angle(60.0, 40.0, 5.0),
            400.0,
            3874.1,
            8.2373e5,
            136.93,
            3.3257e-3,
        ),
        (
            t_section(80.0, 60.0, 6.0, 10.0),
            400.0,
            23752.0,
            3.8041e6,
            215.00,
            7.5995e-4,
        ),
        (
            channel(100.0, 50.0, 6.0, 8.5),
            700.0,
            24953.0,
            4.9665e8,
            1544.98,
            7.5958e-4,
        ),
        (
            i_section(100.0, 60.0, 5.0, 8.0),
            1500.0,
            23117.0,
            6.0764e8,
            1479.78,
            6.8265e-4,
        ),
    ] {
        let v = values(shape, 0.3);
        near("J", v.torsion_constant, j, 2e-3);
        near("C_w", v.warping_constant, c_w, 1e-3);
        near("largest warping", v.largest_warping, warping, 1e-3);
        let held = v.held_warping_stress(1.0, &steel, Some(length));
        let shear = v
            .highest_shear(&Forces {
                torque: 1.0,
                ..NONE
            })
            .shear_size();
        println!(
            "  {}: {:.1} mm², {held:.4e} MPa, {:.2} times, {:.2}",
            shape.label(),
            v.largest_warping,
            held / shear,
            solid / held
        );
        assert!(solid / held > 0.6 && solid / held < 1.08);
        // Length and sign.
        let without = v.held_warping_stress(-1.0, &steel, None);
        assert!(without >= held && held > 0.98 * without);
        let short = v.held_warping_stress(1.0, &steel, Some(1.0));
        near(
            "very short: E ω T/(E C_w) L",
            short,
            v.largest_warping / v.warping_constant,
            1e-2,
        );
        assert_eq!(v.held_warping_stress(0.0, &steel, None), 0.0);

        // The ceiling: with no other stress it is σ_w itself, where ω is largest.
        let top = v.highest_with_held_warping(&NONE, held);
        near("ceiling, warping alone", top.von_mises(), held, 1e-12);
        for f in mixes(&v, 20) {
            let ceiling = v.highest_with_held_warping(&f, held).von_mises();
            let (s, t) = (v.highest_von_mises(&f), v.highest_shear(&f).shear_size());
            let bending = (v.stresses(&f).iter()).fold(0.0_f64, |m, s| m.max(s.along.abs()));
            assert!(ceiling >= s.von_mises() && ceiling >= held * (1.0 - 1e-12));
            assert!(ceiling <= (bending + held).hypot(3.0_f64.sqrt() * t) * (1.0 + 1e-12));
            assert_eq!(v.highest_with_held_warping(&f, 0.0), s);
        }
    }
    // The example of the module notes: 500 N along the web, through the centre of the area.
    let v = values(channel(100.0, 50.0, 6.0, 8.5), 0.3);
    let f = Forces {
        shear_y: 500.0,
        moment_z: 500.0 * 700.0,
        ..NONE
    };
    let held = v.held_warping_stress(v.torque_at_shear_centre(&f), &steel, Some(700.0));
    let bending = 500.0 * 700.0 * 50.0 / v.second_moment_z;
    near("held warping of the channel (MPa)", held, 11.45, 1e-3);
    near("its bending stress (MPa)", bending, 8.45, 1e-3);
    let ceiling = v.highest_with_held_warping(&f, held);
    println!(
        "  ceiling {:.1} MPa at {:?}",
        ceiling.von_mises(),
        ceiling.at
    );
    // Below the sum: at the tips of the flanges σ is largest on the outside face, σ_w on the
    // inside one.
    assert!(ceiling.von_mises() > 0.9 * (held + bending));
    assert!(ceiling.von_mises() < held + bending);
    let round = values(
        RoundTube {
            diameter: 40.0,
            wall: 3.0,
        },
        0.3,
    );
    assert_eq!(round.held_warping_stress(1e6, &steel, None), 0.0);
    assert_eq!(round.largest_warping, 0.0);
}

/// Highest shear stress at a rounded inside corner against the one we report, by
/// rounding/wall: the largest of all shapes and forces compared (see the function).
#[test]
fn inside_corner_factor_is_above_every_comparison() {
    for (share, highest) in [
        (0.05, 3.02),
        (0.1, 2.39),
        (0.25, 1.77),
        (0.5, 1.52),
        (1.0, 1.55),
    ] {
        let factor = inside_corner_factor(share * 6.0, 6.0).unwrap();
        println!("rounding/wall {share}: {factor:.2}, compared {highest}");
        assert!(factor >= highest && factor < 1.1 * highest);
    }
    for bad in [0.0, 0.04, 1.01, -1.0, f64::NAN] {
        assert_eq!(inside_corner_factor(bad, 1.0), None);
    }
}

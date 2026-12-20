//! Loads whose size changes with position (file format 7, issue #300): a pressure or a
//! force per area given by an equation of x, y, z and r, and the centrifugal load of a
//! spinning part.
//!
//! - **Equation loads** are integrated at the quadrature points of the loaded faces
//!   (3D) or edges (2D) as consistent nodal loads, f_i = ∫ N_i t(x) dA (Zienkiewicz &
//!   Taylor, 7th ed., ch. 2, "equivalent nodal forces"), the same formula as a uniform
//!   pressure, with the traction evaluated at each point. Because t(x) adds to the
//!   degree of the integrand, the rules are one step higher than for a uniform pressure:
//!   faces use [`tri_rule_degree6`] (16 points, exact to degree 6: a linear equation on a
//!   curved Tri6 face, N_i (2) · area vector (2) · t (2), and a quadratic one on a flat
//!   Tri6 face are integrated exactly), edges use 5-point Gauss–Legendre (degree 9: a
//!   quadratic equation on a curved axisymmetric Tri6 edge, N_i (2) · n ds (1) · r (2) ·
//!   t (4), is exact).
//! - **Centrifugal load** (d'Alembert's principle: in the frame turning with the part
//!   the inertia of each bit of material acts as a load, −ρ a): with ω the speed
//!   (rad/s, ω = rpm · 2π / 60), α the angular acceleration (rad/s², right-handed about
//!   the axis direction a) and r⊥ the offset of the point from the axis (square to it),
//!   the acceleration of a point turning with the part is a = −ω² r⊥ + α a × r⊥, so the
//!   body force per volume is b = ρ (ω² r⊥ − α a × r⊥) (Meriam & Kraige, *Engineering
//!   Mechanics: Dynamics*, rotation of a rigid body about a fixed axis, normal and
//!   tangential acceleration ω² r and α r — chapter to be checked). It is integrated at
//!   the element quadrature points with the element's density (never lumped at nodes):
//!   [`tet_rule_degree5`] for tetrahedra (exact on straight Tet4 and Tet10, where
//!   N_i b is of degree 2 and 3), [`tri_rule_degree6`] for 2D sections.

use crate::SolveError;
use simplesim_core::coords::Frame;
use simplesim_core::expr::Expr;
use simplesim_core::{
    AreaDirection, CompiledMagnitude, CoordinateSystem, Face, Magnitude, SpinAxis, Vec3,
};

/// Gauss–Legendre nodes and weights on [−1, 1], n = 4: ±0.3399810435848563,
/// ±0.8611363115940526 with weights 0.6521451548625461 and 0.3478548451374539
/// (Abramowitz & Stegun, *Handbook of Mathematical Functions*, table 25.4; the same
/// values as `loads::add_body_force`). Checked by integrating monomials in the tests.
pub(crate) const GAUSS_4: [(f64, f64); 4] = [
    (-0.861_136_311_594_052_6, 0.347_854_845_137_453_9),
    (-0.339_981_043_584_856_3, 0.652_145_154_862_546_1),
    (0.339_981_043_584_856_3, 0.652_145_154_862_546_1),
    (0.861_136_311_594_052_6, 0.347_854_845_137_453_9),
];

/// Gauss–Legendre n = 5 on [−1, 1] (degree 9), from the closed forms
/// x = 0, ±(1/3) √(5 ∓ 2 √(10/7)) with weights 128/225 and (322 ± 13 √70) / 900
/// (Abramowitz & Stegun, table 25.4, n = 5; closed forms e.g. Wikipedia, "Gaussian
/// quadrature", table of Gauss–Legendre rules — to be checked). The tests check that the
/// rule integrates every monomial up to degree 9 exactly.
pub(crate) fn gauss_5() -> [(f64, f64); 5] {
    let a = (5.0 - 2.0 * (10.0_f64 / 7.0).sqrt()).sqrt() / 3.0;
    let b = (5.0 + 2.0 * (10.0_f64 / 7.0).sqrt()).sqrt() / 3.0;
    let wa = (322.0 + 13.0 * 70.0_f64.sqrt()) / 900.0;
    let wb = (322.0 - 13.0 * 70.0_f64.sqrt()) / 900.0;
    [(-b, wb), (-a, wa), (0.0, 128.0 / 225.0), (a, wa), (b, wb)]
}

/// A 16-point rule on the reference triangle (area 1/2): points in area coordinates
/// (L0, L1, L2), weights summing to 1/2. The conical product of 4-point Gauss–Legendre
/// rules on the collapsed square, s = u, t = v (1 − u), dA = (1 − u) du dv (Stroud,
/// *Approximate Calculation of Multiple Integrals*, 1971, conical product rules): exact
/// for polynomials of degree 6 in (s, t) (degree 7 in u with the collapse's (1 − u)).
pub(crate) fn tri_rule_degree6() -> Vec<([f64; 3], f64)> {
    let mut out = Vec::with_capacity(16);
    for (gu, wu) in GAUSS_4 {
        let u = 0.5 * (gu + 1.0);
        for (gv, wv) in GAUSS_4 {
            let v = 0.5 * (gv + 1.0);
            let (s, t) = (u, v * (1.0 - u));
            out.push(([1.0 - s - t, s, t], 0.25 * wu * wv * (1.0 - u)));
        }
    }
    out
}

/// A 64-point rule on the reference tetrahedron (volume 1/6): points in volume
/// coordinates, weights summing to 1/6. Conical product of 4-point Gauss–Legendre rules on
/// the collapsed cube, x = u, y = v (1 − u), z = w (1 − u)(1 − v), dV = (1 − u)² (1 − v)
/// du dv dw (Stroud, 1971): exact for polynomials of degree 5 (the same rule as
/// `loads::add_body_force` uses for Tet10).
pub(crate) fn tet_rule_degree5() -> Vec<([f64; 4], f64)> {
    let mut rule = Vec::with_capacity(64);
    for (gu, wu) in GAUSS_4 {
        let u = 0.5 * (gu + 1.0);
        for (gv, wv) in GAUSS_4 {
            let v = 0.5 * (gv + 1.0);
            for (gw, ww) in GAUSS_4 {
                let w = 0.5 * (gw + 1.0);
                let (x, y, z) = (u, v * (1.0 - u), w * (1.0 - u) * (1.0 - v));
                rule.push((
                    [1.0 - x - y - z, x, y, z],
                    0.125 * wu * wv * ww * (1.0 - u) * (1.0 - u) * (1.0 - v),
                ));
            }
        }
    }
    rule
}

/// The frame of `system` among the study's coordinate systems (`None` = global axes).
pub(crate) fn frame_of(
    systems: &[CoordinateSystem],
    system: Option<simplesim_core::CsId>,
    what: &str,
) -> Result<Frame, SolveError> {
    match system {
        None => Ok(Frame::GLOBAL),
        Some(id) => systems
            .iter()
            .find(|c| c.id == id)
            .map(|c| c.frame)
            .ok_or_else(|| {
                SolveError::NotSupported(format!(
                    "'{what}' uses a coordinate system that does not exist. Pick another one."
                ))
            }),
    }
}

/// A pressure or force per area ready to evaluate at points. An equation that uses no
/// position (e.g. `0.5` typed in the box, or `2*pi`) is evaluated once and becomes a
/// plain value, so it is solved exactly like the number.
pub(crate) fn compile_magnitude(
    value: &Magnitude,
    systems: &[CoordinateSystem],
    what: &str,
) -> Result<CompiledMagnitude, SolveError> {
    let compiled = match value {
        Magnitude::Value(v) => CompiledMagnitude::Value(*v),
        Magnitude::Equation { text, system } => {
            let expr = Expr::parse(text).map_err(|e| {
                SolveError::NotSupported(format!("'{what}': the equation is not right. {e}"))
            })?;
            let frame = frame_of(systems, *system, what)?;
            if expr.is_constant() {
                CompiledMagnitude::Value(expr.eval(&frame.vars_at(Vec3::new(0.0, 0.0, 0.0))))
            } else {
                CompiledMagnitude::Equation { expr, frame }
            }
        }
    };
    if let CompiledMagnitude::Value(v) = compiled
        && !v.is_finite()
    {
        return Err(SolveError::NotSupported(format!(
            "'{what}': the value is not a number."
        )));
    }
    Ok(compiled)
}

/// The value of `m` at the global point `x`, refused in plain English when the equation
/// has no value there (a division by zero, the root of a negative number, ...).
pub(crate) fn value_at(m: &CompiledMagnitude, x: [f64; 3]) -> Result<f64, SolveError> {
    let v = m.at(Vec3::new(x[0], x[1], x[2]));
    if v.is_finite() {
        Ok(v)
    } else {
        Err(SolveError::NotSupported(format!(
            "the equation has no value at ({:.3}, {:.3}, {:.3}) mm (for example a division \
             by zero there). Change the equation so it has a value everywhere on the load.",
            x[0], x[1], x[2]
        )))
    }
}

/// Prefixes a plain message from [`value_at`] with the load's name.
pub(crate) fn named(what: &str) -> impl Fn(SolveError) -> SolveError + '_ {
    move |e| match e {
        SolveError::NotSupported(m) => SolveError::NotSupported(format!("'{what}': {m}")),
        other => other,
    }
}

/// The unit direction (global) of a force per area, or `None` along the face normal.
pub(crate) fn area_direction(
    direction: &AreaDirection,
    systems: &[CoordinateSystem],
    what: &str,
) -> Result<Option<[f64; 3]>, SolveError> {
    match direction {
        AreaDirection::Normal => Ok(None),
        AreaDirection::Vector { direction, system } => {
            let frame = frame_of(systems, *system, what)?;
            frame
                .vector_to_global(*direction)
                .normalized()
                .filter(|d| d.to_array().iter().all(|c| c.is_finite()))
                .map(|d| Some(d.to_array()))
                .ok_or_else(|| {
                    SolveError::NotSupported(format!(
                        "'{what}': the force per area needs a direction (it is zero)."
                    ))
                })
        }
    }
}

/// A spin axis: a point on it and its unit direction (global).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct SpinLine {
    /// A point on the axis (mm).
    pub origin: [f64; 3],
    /// Unit direction.
    pub direction: [f64; 3],
}

/// The axis of a centrifugal load. A study run (`run_study`) resolves face and edge picks
/// to [`SpinAxis::Line`] from the project before solving; here a face pick is also read
/// from the part's faces, so a direct call of the solver works with face picks too.
pub(crate) fn spin_line(
    axis: &SpinAxis,
    part_faces: &[Face],
    systems: &[CoordinateSystem],
    what: &str,
) -> Result<SpinLine, SolveError> {
    let refuse = |why: String| SolveError::NotSupported(format!("'{what}': {why}"));
    let line = match axis {
        SpinAxis::Global { axis } => simplesim_core::Axis {
            origin: Vec3::new(0.0, 0.0, 0.0),
            direction: axis.unit(),
        },
        SpinAxis::Line { axis } => *axis,
        SpinAxis::System { system } => frame_of(systems, Some(*system), what)?.z_axis(),
        SpinAxis::Face { face, .. } => {
            let f = part_faces.iter().find(|f| f.id == *face).ok_or_else(|| {
                refuse("its spin axis face is not on the part. Pick the axis again.".into())
            })?;
            simplesim_core::coords::face_axis(f).map_err(refuse)?
        }
        SpinAxis::Edge { .. } => {
            return Err(refuse(
                "the axis of a round edge is read when the study is run. Run the study \
                 from the app or pick a round face."
                    .into(),
            ));
        }
    };
    let direction = line
        .direction
        .normalized()
        .ok_or_else(|| refuse("the spin axis needs a direction (it is zero).".into()))?;
    let origin = line.origin.to_array();
    let direction = direction.to_array();
    if !origin.iter().chain(&direction).all(|c| c.is_finite()) {
        return Err(refuse("the spin axis is not a number.".into()));
    }
    Ok(SpinLine { origin, direction })
}

/// The speed (rad/s) and angular acceleration of a centrifugal load, checked, and the
/// density it needs.
pub(crate) fn spin_values(
    rpm: f64,
    angular_acceleration: f64,
    density: f64,
    what: &str,
) -> Result<(f64, f64), SolveError> {
    if !(rpm.is_finite() && angular_acceleration.is_finite()) {
        return Err(SolveError::NotSupported(format!(
            "'{what}': the speed and the angular acceleration must be numbers."
        )));
    }
    if !(density > 0.0 && density.is_finite()) {
        return Err(SolveError::NotSupported(format!(
            "'{what}': the material has no density, so a spinning part has no weight to \
             throw outwards. Enter a density for the material."
        )));
    }
    Ok((
        simplesim_core::coords::rpm_to_rad_per_s(rpm),
        angular_acceleration,
    ))
}

/// The centrifugal body force per volume (N/mm³) at the global point `x`:
/// b = ρ (ω² r⊥ − α a × r⊥), see the module notes.
pub(crate) fn centrifugal_force(
    line: &SpinLine,
    rho: f64,
    omega: f64,
    alpha: f64,
    x: [f64; 3],
) -> [f64; 3] {
    let a = line.direction;
    let d: [f64; 3] = std::array::from_fn(|k| x[k] - line.origin[k]);
    let along = d[0] * a[0] + d[1] * a[1] + d[2] * a[2];
    let r: [f64; 3] = std::array::from_fn(|k| d[k] - along * a[k]);
    let axr = [
        a[1] * r[2] - a[2] * r[1],
        a[2] * r[0] - a[0] * r[2],
        a[0] * r[1] - a[1] * r[0],
    ];
    std::array::from_fn(|k| rho * (omega * omega * r[k] - alpha * axr[k]))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn factorial(n: usize) -> f64 {
        (1..=n).map(|i| i as f64).product()
    }

    /// Gauss–Legendre: ∫_{−1}^{1} x^p dx = 2/(p + 1) for even p, 0 for odd p, to 1e-14,
    /// for p up to 2n − 1.
    #[test]
    fn gauss_legendre_rules_integrate_monomials() {
        let rules: [(Vec<(f64, f64)>, usize); 2] = [(GAUSS_4.to_vec(), 7), (gauss_5().to_vec(), 9)];
        for (rule, degree) in rules {
            for p in 0..=degree {
                let got: f64 = rule.iter().map(|(x, w)| w * x.powi(p as i32)).sum();
                let want = if p % 2 == 0 {
                    2.0 / (p as f64 + 1.0)
                } else {
                    0.0
                };
                assert!((got - want).abs() < 1e-14, "n {} p {p}: {got}", rule.len());
            }
        }
    }

    /// ∫ L0^a L1^b L2^c dA over the reference triangle = a! b! c! / (a + b + c + 2)!
    /// (twice the area, 1, times the formula of Eisenberg & Malvern, IJNME 7, 1973), for
    /// every a + b + c ≤ 6, to 1e-15.
    #[test]
    fn triangle_rule_is_exact_to_degree_six() {
        let rule = tri_rule_degree6();
        for a in 0..=6 {
            for b in 0..=(6 - a) {
                for c in 0..=(6 - a - b) {
                    let got: f64 = rule
                        .iter()
                        .map(|(l, w)| {
                            w * l[0].powi(a as i32) * l[1].powi(b as i32) * l[2].powi(c as i32)
                        })
                        .sum();
                    let want =
                        factorial(a) * factorial(b) * factorial(c) / factorial(a + b + c + 2);
                    assert!((got - want).abs() < 1e-15, "{a} {b} {c}: {got} vs {want}");
                }
            }
        }
    }

    /// ∫ L0^a L1^b L2^c L3^d dV over the reference tetrahedron = a! b! c! d! /
    /// (a + b + c + d + 3)! (Eisenberg & Malvern, 1973), every total degree ≤ 5.
    #[test]
    fn tetrahedron_rule_is_exact_to_degree_five() {
        let rule = tet_rule_degree5();
        for a in 0..=5 {
            for b in 0..=(5 - a) {
                for c in 0..=(5 - a - b) {
                    for d in 0..=(5 - a - b - c) {
                        let got: f64 = rule
                            .iter()
                            .map(|(l, w)| {
                                w * l[0].powi(a as i32)
                                    * l[1].powi(b as i32)
                                    * l[2].powi(c as i32)
                                    * l[3].powi(d as i32)
                            })
                            .sum();
                        let want = factorial(a) * factorial(b) * factorial(c) * factorial(d)
                            / factorial(a + b + c + d + 3);
                        assert!((got - want).abs() < 1e-15, "{a} {b} {c} {d}");
                    }
                }
            }
        }
    }

    /// The body force points away from the axis with size ρ ω² r, and the angular
    /// acceleration adds −ρ α r along a × r (the inertia resists speeding up).
    #[test]
    fn centrifugal_force_points_outwards_and_resists_speeding_up() {
        let line = SpinLine {
            origin: [1.0, 2.0, 0.0],
            direction: [0.0, 0.0, 1.0],
        };
        let b = centrifugal_force(&line, 2.0, 3.0, 0.0, [4.0, 2.0, 7.0]);
        assert_eq!(b, [2.0 * 9.0 * 3.0, 0.0, 0.0]);
        // a × r = z × (3 x) = 3 y: the inertia load is −ρ α 3 along y.
        let b = centrifugal_force(&line, 2.0, 0.0, 5.0, [4.0, 2.0, -1.0]);
        assert_eq!(b, [0.0, -2.0 * 5.0 * 3.0, 0.0]);
    }

    /// A constant equation becomes a plain value; a missing system is refused.
    #[test]
    fn constant_equations_become_values() {
        let m = Magnitude::Equation {
            text: "2*pi".into(),
            system: None,
        };
        assert_eq!(
            compile_magnitude(&m, &[], "P").unwrap(),
            CompiledMagnitude::Value(2.0 * std::f64::consts::PI)
        );
        let m = Magnitude::Equation {
            text: "x".into(),
            system: Some(simplesim_core::CsId(9)),
        };
        assert!(compile_magnitude(&m, &[], "P").is_err());
        let m = Magnitude::Equation {
            text: "1/0".into(),
            system: None,
        };
        assert!(compile_magnitude(&m, &[], "P").is_err());
    }
}

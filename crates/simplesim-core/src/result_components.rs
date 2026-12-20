//! Displacement and stress components in a coordinate system (issue #301).
//!
//! A [`ResultComponent`] names a displacement or stress component along the axes of a
//! coordinate system (the global axes, or a local one), or in cylindrical form (radial,
//! hoop, axial) about the system's Z axis. [`component_in`] works out its value at every
//! node of a run, for the results plot, the report, MCP and the command line. Nothing here
//! changes the results: it only reads the stored world components in other directions.
//!
//! # Method
//! The results keep, at every node, the displacement vector u and the symmetric stress
//! tensor σ in world components (2D studies too: the in-plane state turned into world
//! axes, with the out-of-plane component along the section normal; see
//! [`RunResults::stress`]). A component along unit directions a and b is
//! - for a displacement, the projection u · a;
//! - for a stress, σ_ab = aᵀ σ b = Σᵢⱼ aᵢ σᵢⱼ bⱼ (a normal stress when a = b, a shear
//!   stress for two different axes).
//!
//! This is the tensor transformation rule σ' = Rᵀ σ R read one entry at a time, with the
//! columns of R the new unit axes (Timoshenko & Goodier, *Theory of Elasticity*, 3rd ed.,
//! §77 "Stress at a point"; also Cook, Malkus, Plesha & Witt, *Concepts and Applications
//! of Finite Element Analysis*, 4th ed., §1.6 — section numbers to be checked). It is
//! exact: the tests check it against hand-rotated tensors and the invariants.
//!
//! Directions (the conventions of [`crate::coords`]): X, Y and Z are the system's axes;
//! at a node p, radial is the unit vector from the system's Z axis to p (square to Z),
//! axial is Z and hoop = axial × radial. A node on the Z axis itself has no radial
//! direction: there the system's X and Y axes stand in for radial and hoop (on the axis
//! of a body of revolution σ_rr = σ_θθ, so the choice does not change the value there).

use crate::coords::{self, Frame};
use crate::geom::Vec3;
use crate::model::Project;
use crate::report::{Component, ComponentQuantity, ResultComponent};
use crate::run::{Point, RunResults};
use crate::units::Quantity;

fn v3(p: Point) -> Vec3 {
    Vec3::new(p[0], p[1], p[2])
}

/// The two unit directions (a, b) of `component` at the world point `p` in `frame`; a = b
/// for a normal component.
fn directions(frame: &Frame, component: Component, p: Point) -> (Vec3, Vec3) {
    let cyl = || {
        frame
            .cylindrical_at(v3(p))
            .unwrap_or([frame.x, frame.y, frame.z])
    };
    match component {
        Component::X => (frame.x, frame.x),
        Component::Y => (frame.y, frame.y),
        Component::Z => (frame.z, frame.z),
        Component::Xy => (frame.x, frame.y),
        Component::Yz => (frame.y, frame.z),
        Component::Zx => (frame.z, frame.x),
        Component::Radial => {
            let r = cyl()[0];
            (r, r)
        }
        Component::Hoop => {
            let h = cyl()[1];
            (h, h)
        }
        Component::Axial => (frame.z, frame.z),
    }
}

/// σ_ab = aᵀ σ b for a stress `s` in the order xx, yy, zz, xy, yz, zx (see the module
/// documentation).
pub fn tensor_component(s: &[f64; 6], a: Vec3, b: Vec3) -> f64 {
    let m = [[s[0], s[3], s[5]], [s[3], s[1], s[4]], [s[5], s[4], s[2]]];
    let (a, b) = (a.to_array(), b.to_array());
    let mut sum = 0.0;
    for i in 0..3 {
        for j in 0..3 {
            sum += a[i] * m[i][j] * b[j];
        }
    }
    sum
}

/// The value of `rc` at every node of `results` (mm for a displacement, MPa for a
/// stress), with `frame` the frame of `rc.system`; or the plain-English reason it cannot
/// be shown (a displacement has no shear component). See the module documentation.
pub fn component_in(
    results: &RunResults,
    rc: &ResultComponent,
    frame: &Frame,
) -> Result<Vec<f64>, String> {
    if let Some(why) = rc.problem() {
        return Err(format!("This component cannot be shown: {why}."));
    }
    let nodes = &results.mesh.nodes;
    Ok(match rc.quantity {
        ComponentQuantity::Displacement => nodes
            .iter()
            .zip(&results.displacement)
            .map(|(p, u)| directions(frame, rc.component, *p).0.dot(v3(*u)))
            .collect(),
        ComponentQuantity::Stress => nodes
            .iter()
            .zip(&results.stress)
            .map(|(p, s)| {
                let (a, b) = directions(frame, rc.component, *p);
                tensor_component(s, a, b)
            })
            .collect(),
    })
}

/// [`component_in`] with the frame of `rc.system` looked up in `project` (the global
/// axes for `None`). Refused in plain English when the coordinate system no longer
/// exists.
pub fn component_values(
    project: &Project,
    results: &RunResults,
    rc: &ResultComponent,
) -> Result<Vec<f64>, String> {
    let frame = coords::frame_of(project, rc.system).ok_or_else(|| {
        "The coordinate system of this result component no longer exists. Pick another one."
            .to_string()
    })?;
    component_in(results, rc, &frame)
}

/// The kind of number of `rc`, for unit conversion.
pub fn component_quantity(rc: &ResultComponent) -> Quantity {
    match rc.quantity {
        ComponentQuantity::Displacement => Quantity::Length,
        ComponentQuantity::Stress => Quantity::Stress,
    }
}

/// A plain-English name for `rc`, e.g. "Hoop stress" or "Displacement along X", with
/// "(in 'Bore')" added for a local coordinate system named `system_name`.
pub fn component_label(rc: &ResultComponent, system_name: Option<&str>) -> String {
    let base = match (rc.quantity, rc.component) {
        (ComponentQuantity::Displacement, Component::Radial) => "Radial displacement".into(),
        (ComponentQuantity::Displacement, Component::Hoop) => "Hoop displacement".into(),
        (ComponentQuantity::Displacement, Component::Axial) => "Axial displacement".into(),
        (ComponentQuantity::Displacement, c) => format!("Displacement along {}", c.label()),
        (ComponentQuantity::Stress, Component::Radial) => "Radial stress".into(),
        (ComponentQuantity::Stress, Component::Hoop) => "Hoop stress".into(),
        (ComponentQuantity::Stress, Component::Axial) => "Axial stress".into(),
        (ComponentQuantity::Stress, c) if c.is_shear() => {
            format!("Shear stress {}", &c.label()[..2])
        }
        (ComponentQuantity::Stress, c) => format!("Normal stress along {}", c.label()),
    };
    match system_name {
        Some(name) => format!("{base} (in '{name}')"),
        None => base,
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::model::Dimension;
    use crate::results_sampling::test_meshes::{box_mesh, results_with};

    fn rc(quantity: ComponentQuantity, component: Component) -> ResultComponent {
        ResultComponent {
            quantity,
            component,
            system: None,
        }
    }

    /// A frame turned 30° about global Z.
    fn turned() -> Frame {
        let (s, c) = 30.0_f64.to_radians().sin_cos();
        Frame {
            origin: Vec3::new(0.0, 0.0, 0.0),
            x: Vec3::new(c, s, 0.0),
            y: Vec3::new(-s, c, 0.0),
            z: Vec3::new(0.0, 0.0, 1.0),
        }
    }

    /// Uniaxial σxx = 100 turned by θ = 30° about Z: σx'x' = σ cos²θ = 75,
    /// σy'y' = σ sin²θ = 25, τx'y' = −σ sinθ cosθ = −43.30127… (Mohr's circle; Gere &
    /// Goodno, *Mechanics of Materials*, 8th ed., §7.2, eqs. 7-4 — to be checked; the
    /// values follow from the formula with exact trigonometry).
    #[test]
    fn rotated_uniaxial_stress() {
        let s = [100.0, 0.0, 0.0, 0.0, 0.0, 0.0];
        let f = turned();
        let (sn, cs) = 30.0_f64.to_radians().sin_cos();
        assert!((tensor_component(&s, f.x, f.x) - 100.0 * cs * cs).abs() < 1e-12);
        assert!((tensor_component(&s, f.y, f.y) - 100.0 * sn * sn).abs() < 1e-12);
        assert!((tensor_component(&s, f.x, f.y) + 100.0 * sn * cs).abs() < 1e-12);
        assert!((tensor_component(&s, f.x, f.x) - 75.0).abs() < 1e-12);
    }

    /// The trace (first invariant) and the sum of squares are the same in any axes.
    #[test]
    fn invariants_are_kept() {
        let s = [12.0, -3.0, 7.5, 4.0, -2.5, 1.25];
        let f = Frame {
            origin: Vec3::new(1.0, 2.0, 3.0),
            ..Frame::GLOBAL
        };
        let g = crate::coords::axes_from_angles([20.0, -35.0, 50.0]);
        let f = Frame {
            x: g[0],
            y: g[1],
            z: g[2],
            ..f
        };
        let n = |a, b| tensor_component(&s, a, b);
        let trace = n(f.x, f.x) + n(f.y, f.y) + n(f.z, f.z);
        assert!((trace - (12.0 - 3.0 + 7.5)).abs() < 1e-12);
        let sq = |t: [f64; 6]| {
            t[0] * t[0]
                + t[1] * t[1]
                + t[2] * t[2]
                + 2.0 * (t[3] * t[3] + t[4] * t[4] + t[5] * t[5])
        };
        let local = [
            n(f.x, f.x),
            n(f.y, f.y),
            n(f.z, f.z),
            n(f.x, f.y),
            n(f.y, f.z),
            n(f.z, f.x),
        ];
        assert!((sq(local) - sq(s)).abs() < 1e-10);
    }

    /// Cylindrical components: a node at (3, 4, 0) on global Z has radial (0.6, 0.8, 0)
    /// and hoop (−0.8, 0.6, 0). A plane stress state σxx = σyy = p, τxy = 0 has σ_rr =
    /// σ_θθ = p everywhere; a rigid turn u = ω ẑ × x has u_r = 0, u_θ = ω r.
    #[test]
    fn cylindrical_components_at_nodes() {
        let mesh = box_mesh([10.0, 10.0, 10.0], [2, 2, 2], false, 0.0);
        let n = mesh.nodes.len();
        let mut r = results_with(
            mesh,
            Dimension::Solid3d,
            vec![[5.0, 5.0, 0.0, 0.0, 0.0, 0.0]; n],
        );
        let w = 1e-3;
        r.displacement = r
            .mesh
            .nodes
            .iter()
            .map(|p| [-w * p[1], w * p[0], 0.0])
            .collect();
        let g = Frame::GLOBAL;
        let srr = component_in(&r, &rc(ComponentQuantity::Stress, Component::Radial), &g).unwrap();
        let stt = component_in(&r, &rc(ComponentQuantity::Stress, Component::Hoop), &g).unwrap();
        assert!(srr.iter().chain(&stt).all(|v| (v - 5.0).abs() < 1e-12));
        let ur = component_in(
            &r,
            &rc(ComponentQuantity::Displacement, Component::Radial),
            &g,
        )
        .unwrap();
        let ut = component_in(
            &r,
            &rc(ComponentQuantity::Displacement, Component::Hoop),
            &g,
        )
        .unwrap();
        for (i, p) in r.mesh.nodes.iter().enumerate() {
            let rad = p[0].hypot(p[1]);
            assert!(ur[i].abs() < 1e-15, "{}", ur[i]);
            assert!((ut[i] - w * rad).abs() < 1e-15, "{} vs {}", ut[i], w * rad);
        }
        // A displacement has no shear component.
        let e =
            component_in(&r, &rc(ComponentQuantity::Displacement, Component::Xy), &g).unwrap_err();
        assert!(e.contains("no shear"), "{e}");
    }

    #[test]
    fn labels_are_plain() {
        let l = |q, c, s| component_label(&rc(q, c), s);
        assert_eq!(
            l(ComponentQuantity::Stress, Component::Hoop, None),
            "Hoop stress"
        );
        assert_eq!(
            l(ComponentQuantity::Stress, Component::Yz, Some("Bore")),
            "Shear stress YZ (in 'Bore')"
        );
        assert_eq!(
            l(ComponentQuantity::Displacement, Component::X, None),
            "Displacement along X"
        );
        assert_eq!(
            l(ComponentQuantity::Stress, Component::Z, None),
            "Normal stress along Z"
        );
    }
}

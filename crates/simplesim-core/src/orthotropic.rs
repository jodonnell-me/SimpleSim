//! Orthotropic materials (stiffer in one direction: wood, 3D-printed parts) and the
//! material directions of a material cell.
//!
//! # Elastic constants
//! In its own directions 1, 2, 3 an orthotropic material has the compliance (strain =
//! S × stress, Voigt order 11, 22, 33, 23, 13, 12, engineering shear strain)
//!
//! ```text
//!       |  1/E1    -ν21/E2  -ν31/E3    0      0      0    |
//!       | -ν12/E1   1/E2    -ν32/E3    0      0      0    |
//!   S = | -ν13/E1  -ν23/E2   1/E3      0      0      0    |
//!       |   0        0        0      1/G23    0      0    |
//!       |   0        0        0        0    1/G13    0    |
//!       |   0        0        0        0      0    1/G12  |
//! ```
//!
//! with ν_ji / E_j = ν_ij / E_i (S is symmetric). Source: R. M. Jones, *Mechanics of
//! Composite Materials*, 2nd ed., Taylor & Francis, 1999, ch. 2 (orthotropic
//! compliance in engineering constants; section and equation number to be checked).
//!
//! The strain energy is positive for every stress only when S is positive definite
//! (Lempriere, "Poisson's ratio in orthotropic materials", AIAA Journal 6(11), 1968 —
//! reference to be checked). The shear part needs G12, G13, G23 > 0; the normal 3 × 3
//! part is checked with Sylvester's criterion (all leading principal minors positive)
//! after scaling rows and columns by √E_i, which does not change positive
//! definiteness:
//!
//! ```text
//!       |  1     a     b |      a = −ν12 √(E2/E1)
//!   T = |  a     1     c |      b = −ν13 √(E3/E1)
//!       |  b     c     1 |      c = −ν23 √(E3/E2)
//!
//!   minors: 1 > 0,   1 − a² > 0,   det T = 1 − a² − b² − c² + 2abc > 0.
//! ```
//!
//! (D S D with D = diag(√E1, √E2, √E3) gives T: e.g. √E1 · (−ν12/E1) · √E2 = a.)
//!
//! # Material directions
//! A material cell stores how its directions were chosen ([`OrientationSource`]) and the
//! resolved unit vectors ([`MaterialOrientation`]), both in the part's own axes. Every source gives one main
//! direction (direction 1 or 3) and a part axis for the other of the two; that axis is
//! made square to the main direction (Gram–Schmidt), and direction 2 = direction 3 ×
//! direction 1, so the three are at right angles and right-handed. The axis must be at
//! least [`PARALLEL_LIMIT_DEG`] away from the main direction.

use crate::design_table::number_text;
use crate::geom::Vec3;
use crate::model::{
    Material, MaterialOrientation, NormalIs, OrientationSource, Orthotropic, Part, PartAxis,
    Project,
};

/// Smallest angle (degrees) between the main direction and the part axis that gives the
/// other direction. Closer than this the second direction is not well defined.
pub const PARALLEL_LIMIT_DEG: f64 = 1.0;

/// The 6 × 6 compliance matrix S of an orthotropic material in its own directions
/// (MPa⁻¹; Voigt order 11, 22, 33, 23, 13, 12; engineering shear strain). See the module
/// documentation for the formula and its source.
pub fn compliance(o: &Orthotropic) -> [[f64; 6]; 6] {
    let mut s = [[0.0; 6]; 6];
    s[0][0] = 1.0 / o.e1;
    s[1][1] = 1.0 / o.e2;
    s[2][2] = 1.0 / o.e3;
    s[0][1] = -o.nu12 / o.e1;
    s[1][0] = s[0][1];
    s[0][2] = -o.nu13 / o.e1;
    s[2][0] = s[0][2];
    s[1][2] = -o.nu23 / o.e2;
    s[2][1] = s[1][2];
    s[3][3] = 1.0 / o.g23;
    s[4][4] = 1.0 / o.g13;
    s[5][5] = 1.0 / o.g12;
    s
}

/// The leading principal minors (2 × 2 and 3 × 3) of the scaled normal block T (see the
/// module documentation). Both must be above zero.
pub fn normal_block_minors(o: &Orthotropic) -> (f64, f64) {
    let a = -o.nu12 * (o.e2 / o.e1).sqrt();
    let b = -o.nu13 * (o.e3 / o.e1).sqrt();
    let c = -o.nu23 * (o.e3 / o.e2).sqrt();
    let m2 = 1.0 - a * a;
    let m3 = 1.0 - a * a - b * b - c * c + 2.0 * a * b * c;
    (m2, m3)
}

/// Plain-English problems with the orthotropic values of material `name` (empty = fine):
/// every modulus above zero, every ratio a number, and a positive definite compliance.
pub fn orthotropic_problems(name: &str, o: &Orthotropic) -> Vec<String> {
    let mut out = Vec::new();
    let moduli = [
        (o.e1, "the stiffness in direction 1 (E1)"),
        (o.e2, "the stiffness in direction 2 (E2)"),
        (o.e3, "the stiffness in direction 3 (E3)"),
        (o.g12, "the shear modulus in the 1-2 plane (G12)"),
        (o.g13, "the shear modulus in the 1-3 plane (G13)"),
        (o.g23, "the shear modulus in the 2-3 plane (G23)"),
    ];
    for (v, what) in moduli {
        if !(v.is_finite() && v > 0.0) {
            out.push(format!("Material '{name}': {what} must be above zero."));
        }
    }
    for (v, what) in [(o.nu12, "ν12"), (o.nu13, "ν13"), (o.nu23, "ν23")] {
        if !v.is_finite() {
            out.push(format!(
                "Material '{name}': Poisson's ratio {what} must be a number."
            ));
        }
    }
    if out.is_empty() {
        let (m2, m3) = normal_block_minors(o);
        if !(m2 > 0.0 && m3 > 0.0) {
            out.push(format!(
                "Material '{name}': these Poisson's ratios (ν12, ν13, ν23) are not possible \
                 with these stiffnesses (the material would give out energy when loaded). \
                 Check the values."
            ));
        }
    }
    out
}

/// Plain-English problems with a material's orthotropic values, including that
/// `youngs_modulus` and `poisson_ratio` equal E1 and ν12. Empty for a material that is
/// the same in every direction.
pub fn material_problems(m: &Material) -> Vec<String> {
    let Some(o) = &m.orthotropic else {
        return Vec::new();
    };
    let mut out = orthotropic_problems(&m.name, o);
    if m.youngs_modulus != o.e1 || m.poisson_ratio != o.nu12 {
        out.push(format!(
            "Material '{}': its Young's modulus and Poisson's ratio must equal E1 and ν12 \
             of its orthotropic values.",
            m.name
        ));
    }
    out
}

/// The three material directions from a main direction (`main`, which is direction 1 or
/// 3 as `main_is` says) and a part axis `other` for the other of the two (made square to
/// `main`). `Err` names the problem in plain English when `main` is zero or `other` is
/// within [`PARALLEL_LIMIT_DEG`] of it.
pub fn directions_from(
    main: Vec3,
    main_is: NormalIs,
    other: PartAxis,
) -> Result<[Vec3; 3], String> {
    let m = main
        .normalized()
        .ok_or_else(|| "The chosen direction has no length.".to_string())?;
    let h = other.unit();
    let along = h.dot(m);
    let square = Vec3::new(h.x - along * m.x, h.y - along * m.y, h.z - along * m.z);
    // |square| = sin(angle between m and the axis), as both are unit vectors.
    if square.length() < PARALLEL_LIMIT_DEG.to_radians().sin() {
        return Err(format!(
            "The chosen direction runs along {}, so {} cannot give the other direction. \
             Choose another axis.",
            other.label(),
            other.label()
        ));
    }
    let o = square
        .normalized()
        .ok_or_else(|| "The chosen direction has no length.".to_string())?;
    let (d1, d3) = match main_is {
        NormalIs::Direction1 => (m, o),
        NormalIs::Direction3 => (o, m),
    };
    let d2 = d3.cross(d1);
    Ok([d1, d2, d3])
}

/// Works out the material directions for `source` in `project`, in the part's own axes (a
/// picked face is looked up on its part as it is in the CAD file;
/// [`MaterialOrientation::on`] turns them with the part). `Err` in plain English when the source cannot give directions: the
/// same axis twice, a zero edge, a missing or curved face, or an axis along the main
/// direction.
pub fn resolve_orientation(
    project: &Project,
    source: &OrientationSource,
) -> Result<MaterialOrientation, String> {
    let [direction1, direction2, direction3] = match source {
        OrientationSource::PartAxes {
            direction1,
            stacked,
        } => {
            if direction1 == stacked {
                return Err(format!(
                    "Direction 1 and the layer direction are both {}. Choose two different axes.",
                    direction1.label()
                ));
            }
            directions_from(direction1.unit(), NormalIs::Direction1, *stacked)?
        }
        OrientationSource::Edge { direction, stacked } => {
            if direction.normalized().is_none() {
                return Err("The picked edge has no direction. Pick a straight edge.".into());
            }
            directions_from(*direction, NormalIs::Direction1, *stacked).map_err(|_| {
                format!(
                    "The picked edge runs along {}, the layer direction. Pick another edge \
                     or another layer direction.",
                    stacked.label()
                )
            })?
        }
        OrientationSource::Face {
            part,
            face,
            normal_is,
            other,
        } => {
            let p = project
                .part(*part)
                .ok_or_else(|| format!("There is no part with id {part}."))?;
            let face =
                face.ok_or_else(|| "Pick a flat face to set the material direction.".to_string())?;
            let f = p
                .file_faces()
                .iter()
                .find(|f| f.id == face)
                .ok_or_else(|| format!("There is no face {} on part '{}'.", face.0, p.name))?;
            let normal = f
                .normal
                .filter(|_| f.kind == crate::model::FaceKind::Plane)
                .ok_or_else(|| {
                    format!(
                        "Face {} of part '{}' is not flat. Pick a flat face.",
                        face.0, p.name
                    )
                })?;
            directions_from(normal, *normal_is, *other).map_err(|_| {
                format!(
                    "The picked face is square to {}, so {} cannot give the other direction. \
                     Choose another axis.",
                    other.label(),
                    other.label()
                )
            })?
        }
    };
    Ok(MaterialOrientation {
        source: source.clone(),
        direction1,
        direction2,
        direction3,
    })
}

/// Plain-English problems with the directions of material cell `cell` (named `cell`):
/// the vectors must be unit, at right angles and right-handed; for part axes and an
/// edge they must be the ones the source gives; a face source must name an existing
/// part, and a face on it when the part's faces are known.
pub(crate) fn orientation_problems(
    project: &Project,
    cell: &str,
    o: &MaterialOrientation,
) -> Vec<String> {
    let tol = crate::validate::DIRECTION_TOLERANCE;
    let mut out = Vec::new();
    let (d1, d2, d3) = (o.direction1, o.direction2, o.direction3);
    let unit = |v: Vec3| (v.length() - 1.0).abs() <= tol;
    let right_handed = d1.cross(d2).minus(d3).length() <= tol;
    if !(unit(d1) && unit(d2) && unit(d3))
        || d1.dot(d2).abs() > tol
        || d1.dot(d3).abs() > tol
        || d2.dot(d3).abs() > tol
        || !right_handed
    {
        out.push(format!(
            "Material cell '{cell}': its material directions must be 1 long, at right \
             angles and right-handed."
        ));
        return out;
    }
    match &o.source {
        OrientationSource::PartAxes { .. } | OrientationSource::Edge { .. } => {
            match resolve_orientation(project, &o.source) {
                Err(e) => out.push(format!("Material cell '{cell}': {e}")),
                Ok(r) => {
                    let close = |a: Vec3, b: Vec3| a.minus(b).length() <= tol;
                    if !(close(r.direction1, d1)
                        && close(r.direction2, d2)
                        && close(r.direction3, d3))
                    {
                        out.push(format!(
                            "Material cell '{cell}': its material directions do not match \
                             how they were chosen."
                        ));
                    }
                }
            }
        }
        OrientationSource::Face { part, face, .. } => match project.part(*part) {
            None => out.push(format!(
                "Material cell '{cell}' takes its material direction from part {part}, \
                 which does not exist."
            )),
            Some(p) => {
                if let Some(f) = face
                    && !p.faces.is_empty()
                    && p.find_face(*f).is_none()
                {
                    out.push(format!(
                        "Material cell '{cell}' takes its material direction from face {}, \
                         which is not on part '{}'.",
                        f.0, p.name
                    ));
                }
            }
        },
    }
    out
}

/// [`describe_orientation`] for a part where it stands: on a turned part it also says where
/// the directions point now.
pub fn describe_orientation_on(o: &MaterialOrientation, part: Option<&Part>) -> String {
    let text = describe_orientation(o);
    let Some(now) = part.map(|p| o.on(p)).filter(|now| {
        now.direction1.minus(o.direction1).length() > 1e-9
            || now.direction3.minus(o.direction3).length() > 1e-9
    }) else {
        return text;
    };
    format!(
        "{text} of the part, which is turned: direction 1 now points along {}, direction 3 \
         along {}",
        direction_text(now.direction1),
        direction_text(now.direction3)
    )
}

/// "X", "-Y" or "(0.5, 0.866, 0)".
fn direction_text(d: Vec3) -> String {
    for axis in [PartAxis::X, PartAxis::Y, PartAxis::Z] {
        let along = d.dot(axis.unit());
        if along > 1.0 - 1e-9 {
            return axis.label().into();
        }
        if along < -1.0 + 1e-9 {
            return format!("-{}", axis.label());
        }
    }
    let n = |v: f64| number_text((v * 1000.0).round() / 1000.0 + 0.0);
    format!("({}, {}, {})", n(d.x), n(d.y), n(d.z))
}

/// A short description of the material directions, e.g. "direction 1 along X, layers
/// stacked in Z", for the study manager.
pub fn describe_orientation(o: &MaterialOrientation) -> String {
    match &o.source {
        OrientationSource::PartAxes {
            direction1,
            stacked,
        } => format!(
            "direction 1 along {}, layers stacked in {}",
            direction1.label(),
            stacked.label()
        ),
        OrientationSource::Edge { .. } => "direction 1 along a picked edge".into(),
        OrientationSource::Face {
            face, normal_is, ..
        } => {
            let n = match normal_is {
                NormalIs::Direction1 => 1,
                NormalIs::Direction3 => 3,
            };
            if face.is_some() {
                format!("direction {n} square to a picked face")
            } else {
                format!("direction {n} kept from a face that is gone")
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    /// A typical softwood, used only as a valid example (values to be checked; not a
    /// reference).
    fn wood() -> Orthotropic {
        Orthotropic {
            e1: 11_000.0,
            e2: 900.0,
            e3: 900.0,
            g12: 700.0,
            g13: 700.0,
            g23: 700.0,
            nu12: 0.37,
            nu13: 0.42,
            nu23: 0.47,
        }
    }

    #[test]
    fn isotropic_values_give_the_isotropic_compliance() {
        // E = 200 000, ν = 0.3, G = E / (2 (1 + ν)): S must be the isotropic compliance
        // (Hooke's law), and symmetric.
        let (e, nu) = (200_000.0, 0.3);
        let g = e / (2.0 * (1.0 + nu));
        let o = Orthotropic {
            e1: e,
            e2: e,
            e3: e,
            g12: g,
            g13: g,
            g23: g,
            nu12: nu,
            nu13: nu,
            nu23: nu,
        };
        let s = compliance(&o);
        for i in 0..3 {
            assert_eq!(s[i][i], 1.0 / e);
            for j in 0..3 {
                if i != j {
                    assert_eq!(s[i][j], -nu / e);
                }
            }
            assert_eq!(s[i + 3][i + 3], 2.0 * (1.0 + nu) / e);
        }
        for (i, row) in s.iter().enumerate() {
            for (j, v) in row.iter().enumerate() {
                assert_eq!(*v, s[j][i]);
            }
        }
        // Isotropic: T has a = b = c = −ν, so the minors are 1 − ν² and
        // (1 + ν)² (1 − 2ν) — positive for ν = 0.3, zero at ν = 0.5.
        let (m2, m3) = normal_block_minors(&o);
        assert!((m2 - (1.0 - nu * nu)).abs() < 1e-15);
        assert!((m3 - (1.0 + nu).powi(2) * (1.0 - 2.0 * nu)).abs() < 1e-15);
        assert!(orthotropic_problems("Steel", &o).is_empty());
        let half = Orthotropic {
            nu12: 0.5,
            nu13: 0.5,
            nu23: 0.5,
            ..o
        };
        assert!(normal_block_minors(&half).1.abs() < 1e-15);
        assert_eq!(orthotropic_problems("Rubber", &half).len(), 1);
    }

    #[test]
    fn wood_is_accepted_and_bad_values_refused() {
        assert!(orthotropic_problems("Pine", &wood()).is_empty());
        let neg = Orthotropic {
            e2: -900.0,
            ..wood()
        };
        let p = orthotropic_problems("Pine", &neg);
        assert_eq!(p.len(), 1, "{p:?}");
        assert!(p[0].contains("direction 2 (E2)"), "{p:?}");
        // ν12 = 4: 1 − a² = 1 − 16 · 900/11 000 < 0.
        let big = Orthotropic {
            nu12: 4.0,
            ..wood()
        };
        let p = orthotropic_problems("Pine", &big);
        assert_eq!(p.len(), 1, "{p:?}");
        assert!(p[0].contains("not possible"), "{p:?}");
    }

    #[test]
    fn part_axes_give_right_handed_directions() {
        let p = Project::new("t");
        let d = resolve_orientation(
            &p,
            &OrientationSource::PartAxes {
                direction1: PartAxis::X,
                stacked: PartAxis::Z,
            },
        )
        .unwrap();
        assert_eq!(d, MaterialOrientation::default());
        let d = resolve_orientation(
            &p,
            &OrientationSource::PartAxes {
                direction1: PartAxis::Z,
                stacked: PartAxis::Y,
            },
        )
        .unwrap();
        assert_eq!(d.direction1, PartAxis::Z.unit());
        assert_eq!(d.direction3, PartAxis::Y.unit());
        // 2 = 3 × 1 = Y × Z = X.
        assert_eq!(d.direction2, PartAxis::X.unit());
        assert!(
            resolve_orientation(
                &p,
                &OrientationSource::PartAxes {
                    direction1: PartAxis::Y,
                    stacked: PartAxis::Y,
                },
            )
            .is_err()
        );
    }

    #[test]
    fn a_tilted_edge_gives_square_directions() {
        let p = Project::new("t");
        let s = OrientationSource::Edge {
            direction: Vec3::new(3.0, 0.0, 4.0),
            stacked: PartAxis::Z,
        };
        let d = resolve_orientation(&p, &s).unwrap();
        let close = |a: Vec3, b: Vec3| a.minus(b).length() < 1e-15;
        assert!(close(d.direction1, Vec3::new(0.6, 0.0, 0.8)));
        // Z made square to (0.6, 0, 0.8): (0, 0, 1) − 0.8 (0.6, 0, 0.8) = (−0.48, 0, 0.36),
        // unit: (−0.8, 0, 0.6).
        assert!(close(d.direction3, Vec3::new(-0.8, 0.0, 0.6)));
        assert!(close(d.direction2, Vec3::new(0.0, 1.0, 0.0)));
        assert!(orientation_problems(&p, "c", &d).is_empty());
        let along = OrientationSource::Edge {
            direction: Vec3::new(0.0, 0.0, -2.0),
            stacked: PartAxis::Z,
        };
        assert!(resolve_orientation(&p, &along).is_err());
        let zero = OrientationSource::Edge {
            direction: Vec3::default(),
            stacked: PartAxis::Z,
        };
        assert!(resolve_orientation(&p, &zero).is_err());
    }

    #[test]
    fn wrong_vectors_are_problems() {
        let p = Project::new("t");
        let o = MaterialOrientation {
            direction2: Vec3::new(0.0, -1.0, 0.0), // left-handed
            ..Default::default()
        };
        assert_eq!(orientation_problems(&p, "c", &o).len(), 1);
        let o = MaterialOrientation {
            source: OrientationSource::PartAxes {
                direction1: PartAxis::Y,
                stacked: PartAxis::Z,
            },
            ..Default::default()
        };
        let p2 = orientation_problems(&p, "c", &o);
        assert!(p2[0].contains("do not match"), "{p2:?}");
    }
}

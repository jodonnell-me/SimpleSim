//! A rough element count for the mesh-size slider's label.
//!
//! Plain tetrahedra of edge `h` have volume `c h^3` (`c` = 1 / (6 sqrt 2)), so a part of
//! volume `V` at the overall size `G` has about `V / (c G^3)` elements. A mesh control
//! of size `h` and growth `g` adds elements in two places:
//!
//! * **Inside a sphere or box** of volume `Vr`: `Vr (1 / (c h^3) - 1 / (c G^3))` more.
//! * **In the band** next to a face, a sphere or a box of area `A`, where the size grows
//!   as `h + (g - 1) d` until it reaches `G` at `D = (G - h) / (g - 1)`: the band holds
//!   `A / (c (g - 1)) (1 / (2 h^2) - 1 / (2 G^2))` elements instead of `A D / (c G^3)`.
//!
//! Controls are added up as if they did not overlap, so the number is a rough upper
//! guide (within a factor of about 2 in the tests), not a promise. The automatic size
//! used here is the plain rule ([`auto_size`] of the diagonal), without the thin-wall
//! rule. 3D parts only; a 2D section has no estimate yet.

use simplesim_core::{MeshRegion, MeshSettings, MeshSize, Part, Target};

use crate::MeshError;
use crate::fit::{norm, sub};
use crate::import::{TempFile, cad_extension, open_solid};
use crate::session::Session;
use crate::volume::auto_size;

/// Volume of a regular tetrahedron of edge 1.
const UNIT_TET_VOLUME: f64 = 0.117_851_130_197_757_92;

/// One control's contribution: its size and growth, the area of its region's boundary
/// (mm2) and the volume inside the region (mm3, 0 for faces).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Band {
    pub size: f64,
    pub growth: f64,
    pub area: f64,
    pub inside: f64,
}

/// The rough element count for a part of `volume` (mm3) at the overall `size` (mm) with
/// the given control `bands` (see the module notes).
pub(crate) fn estimate_tets(volume: f64, size: f64, bands: &[Band]) -> f64 {
    let c = UNIT_TET_VOLUME;
    let mut n = volume / (c * size.powi(3));
    for b in bands {
        if !(b.size > 0.0 && b.size < size && b.growth > 1.0) {
            continue;
        }
        let inside = b.inside.min(volume);
        n += inside * (1.0 / (c * b.size.powi(3)) - 1.0 / (c * size.powi(3)));
        let reach = (size - b.size) / (b.growth - 1.0);
        let band = b.area / (c * (b.growth - 1.0)) * (0.5 / b.size.powi(2) - 0.5 / size.powi(2))
            - b.area * reach / (c * size.powi(3));
        n += band.max(0.0);
    }
    n
}

/// A rough number of tetrahedra the mesh of `part` with `settings` will have, for the
/// label of the element-size control (see the module notes for how rough). It opens the
/// part in Gmsh to measure its volume and the faces of the controls, but does not mesh.
/// Controls on face groups are not looked up here: resolve them first with
/// `Project::resolve_mesh_settings`, or they are left out.
pub fn estimate_element_count(part: &Part, settings: &MeshSettings) -> Result<usize, MeshError> {
    let ext = cad_extension(&part.step.file_name, &part.step.bytes)?;
    let file = TempFile::write(&ext, &part.step.bytes)?;
    let mut s = Session::new()?;
    let result = (|| {
        let mut volumes = open_solid(&mut s, file.path(), false)?;
        if volumes.is_empty() {
            volumes = open_solid(&mut s, file.path(), true)?;
        }
        let [(_, volume)] = volumes.as_slice() else {
            return Err(MeshError::Input("Expected exactly one solid body.".into()));
        };
        let (lo, hi) = s.bounding_box(-1, -1)?;
        let diag = norm(sub(hi, lo));
        let size = match settings.size {
            MeshSize::Value { size } => size,
            MeshSize::Auto => auto_size(diag),
        };
        if !(size > 0.0 && size.is_finite()) {
            return Err(MeshError::Input(
                "The element size must be more than zero.".into(),
            ));
        }
        let vol = s.occ_mass(3, *volume)?;
        let mut bands = Vec::new();
        for c in &settings.controls {
            let (area, inside) = match &c.region {
                MeshRegion::Target {
                    target: Target::Faces { faces, .. },
                } => {
                    let mut a = 0.0;
                    for f in faces {
                        // The CAD file does not hold the pieces of split faces.
                        if part.division.is_some()
                            && let Some(face) = part.faces.iter().find(|x| x.id == *f)
                        {
                            a += face.area;
                            continue;
                        }
                        let tag = i32::try_from(f.0).unwrap_or(-1);
                        a += s.occ_mass(2, tag).map_err(|_| {
                            MeshError::Input(format!(
                                "Face {} of a mesh control could not be measured.",
                                f.0
                            ))
                        })?;
                    }
                    (a, 0.0)
                }
                MeshRegion::Target { .. } => continue,
                MeshRegion::Sphere { radius, .. } => (
                    4.0 * std::f64::consts::PI * radius * radius,
                    4.0 / 3.0 * std::f64::consts::PI * radius.powi(3),
                ),
                MeshRegion::Box { min, max } => {
                    let d = [max.x - min.x, max.y - min.y, max.z - min.z];
                    (
                        2.0 * (d[0] * d[1] + d[1] * d[2] + d[0] * d[2]),
                        d[0] * d[1] * d[2],
                    )
                }
            };
            bands.push(Band {
                size: c.size,
                growth: c.growth,
                area,
                inside,
            });
        }
        let n = estimate_tets(vol, size, &bands);
        Ok(if n.is_finite() && n > 0.0 {
            n.round() as usize
        } else {
            0
        })
    })();
    let _ = s.clear();
    if matches!(result, Err(MeshError::Gmsh(_))) {
        // A failed read can leave the STEP parser unusable for later files.
        let _ = s.reset();
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_controls_is_the_plain_count() {
        let n = estimate_tets(1000.0, 2.0, &[]);
        assert!((n - 1000.0 / (UNIT_TET_VOLUME * 8.0)).abs() < 1e-9);
    }

    #[test]
    fn a_finer_control_adds_elements_and_a_coarser_one_adds_none() {
        let band = |size, growth| Band {
            size,
            growth,
            area: 100.0,
            inside: 0.0,
        };
        let base = estimate_tets(1000.0, 4.0, &[]);
        let fine = estimate_tets(1000.0, 4.0, &[band(1.0, 1.3)]);
        let faster = estimate_tets(1000.0, 4.0, &[band(1.0, 2.0)]);
        assert!(fine > base && faster > base && fine > faster);
        assert_eq!(estimate_tets(1000.0, 4.0, &[band(5.0, 1.3)]), base);
    }
}

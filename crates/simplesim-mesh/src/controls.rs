//! Local mesh controls (`MeshSettings::controls`) as Gmsh size fields.
//!
//! Each control becomes one size field and the smallest of all of them (and of the 2D
//! automatic spots) is the background size:
//!
//! * **Faces (3D) or edges (2D):** a `Distance` field from the picked entities and a
//!   `Threshold` field on it: the control's size at the entity, growing linearly with the
//!   distance to the overall size.
//! * **Sphere (a circle on a 2D section) and box (a rectangle):** a `Ball` or `Box`
//!   field: the control's size inside, growing linearly outside. Coordinates are world
//!   coordinates in mm; on a 2D section the plane cuts the ball or box, so a ball is a
//!   circle and a box a rectangle there.
//!
//! Growth: the control's `growth` is the ratio of neighbouring element sizes. An element
//! of size `h` at distance `d` has a neighbour about `h` further out, so the size follows
//! `h(d) = size + (growth - 1) d` and reaches the overall size `G` at the distance
//! `(G - size) / (growth - 1)` (the Threshold's `DistMax`, the Ball and Box `Thickness`).
//! The size is linear in the distance, a first-order model of the growth rate, not an
//! exact guarantee on every element.
//!
//! Sizes are never silently changed: a control finer than the smallest allowed element
//! size is made as fine as that allows and a note says so; a control that is not finer
//! than the overall size has no effect and a note says so.

use simplesim_core::adaptive::SizeField;
use simplesim_core::{EdgeId, FaceId, MeshControl, MeshRegion, MeshSettings, PartId, Target};

use crate::MeshError;
use crate::session::Session;

/// A part and its faces' ids with their Gmsh surface tags.
pub(crate) type PartSurfaces = (PartId, Vec<(FaceId, Vec<i32>)>);

/// What the controls may refer to.
pub(crate) enum Scope {
    /// A 3D part: its id and its faces' ids with their Gmsh surface tags (one tag each,
    /// except for a piece of a split round face).
    Volume {
        part: PartId,
        surfaces: Vec<(FaceId, Vec<i32>)>,
    },
    /// The parts of a study with several: each part's id and faces, as in `Volume`.
    Volumes(Vec<PartSurfaces>),
    /// A 2D section: its id and its edges' ids with their Gmsh curve tags.
    Section {
        section: simplesim_core::SectionId,
        edges: Vec<(EdgeId, i32)>,
    },
}

/// The smallest element size (mm) to give Gmsh: the user's `min_size`, or by default a
/// tenth of the overall `size`, lowered to the finest control so that a control is never
/// silently held back by the default. With an explicit `min_size`, a finer control is
/// kept to it and a note says so ([`add_fields`]).
pub(crate) fn effective_min_size(settings: &MeshSettings, size: f64) -> f64 {
    let base = settings.min_size.unwrap_or(size / 10.0).min(size);
    if settings.min_size.is_some() {
        return base;
    }
    settings
        .controls
        .iter()
        .map(|c| c.size)
        .filter(|s| *s > 0.0 && s.is_finite())
        .fold(base, f64::min)
}

/// The overall size limits of a mesh with an adaptive size field (or without: `size` and
/// `min_size` unchanged): the largest size is `size` times the field's `coarsest`, and the
/// smallest is lowered to the field's own smallest size, so the default limit (a tenth of
/// the overall size) never holds the refinement back. A `min_size` typed by the user is
/// kept.
pub(crate) fn sizes_with_field(
    settings: &MeshSettings,
    size: f64,
    field: Option<&SizeField>,
) -> (f64, f64) {
    let min_size = effective_min_size(settings, size);
    let Some(f) = field else {
        return (size, min_size);
    };
    let largest = size * f.coarsest.max(1.0);
    if settings.min_size.is_some() {
        return (largest, min_size);
    }
    let corners = f
        .mesh
        .tets
        .iter()
        .flatten()
        .chain(f.mesh.tris.iter().flatten());
    let smallest = corners
        .filter_map(|&n| f.node_size.get(n).copied())
        .filter(|h| *h > 0.0 && h.is_finite())
        .fold(min_size, f64::min);
    (largest, smallest)
}

/// The adaptive sizes as a Gmsh field: a view of the mesh of the pass before with the
/// wanted size at its corner nodes, read by a `PostView` field (linear inside each
/// element; a point just outside the straight-sided elements, on a curved surface, takes
/// the closest node's value).
pub(crate) fn add_size_field(s: &mut Session, field: &SizeField) -> Result<f64, MeshError> {
    let mesh = &field.mesh;
    let wrong = || MeshError::Gmsh("the element sizes do not belong to their mesh".into());
    if field.node_size.len() != mesh.nodes.len() {
        return Err(wrong());
    }
    let (corners, count) = if mesh.is_2d() {
        (3, mesh.tris.len())
    } else {
        (4, mesh.tets.len())
    };
    let mut data = Vec::with_capacity(count * corners * 4);
    let mut add = |ids: &[usize]| -> Result<(), MeshError> {
        for axis in 0..3 {
            for &n in ids {
                data.push(mesh.nodes.get(n).ok_or_else(wrong)?[axis]);
            }
        }
        for &n in ids {
            let h = *field.node_size.get(n).ok_or_else(wrong)?;
            if !(h > 0.0 && h.is_finite()) {
                return Err(wrong());
            }
            data.push(h);
        }
        Ok(())
    };
    if corners == 3 {
        mesh.tris.iter().try_for_each(|t| add(t))?;
    } else {
        mesh.tets.iter().try_for_each(|t| add(t))?;
    }
    let view = s.view_of_simplices("adaptive sizes", corners, count, &data)?;
    let f = s.field_add("PostView")?;
    s.field_set_number(f, "ViewTag", f64::from(view))?;
    s.field_set_number(f, "UseClosest", 1.0)?;
    Ok(f64::from(f))
}

/// Add one size field per control and return their tags (for [`set_background`]).
/// `size` is the overall element size and `min_size` the smallest allowed (see
/// [`effective_min_size`]); notes about controls that had to be adjusted or have no
/// effect go to `notes`.
pub(crate) fn add_fields(
    s: &mut Session,
    scope: &Scope,
    controls: &[MeshControl],
    size: f64,
    min_size: f64,
    notes: &mut Vec<String>,
) -> Result<Vec<f64>, MeshError> {
    let mut fields = Vec::new();
    for (i, c) in controls.iter().enumerate() {
        let label = format!("Mesh control {}", i + 1);
        if !(c.size > 0.0 && c.size.is_finite() && c.growth > 1.0 && c.growth.is_finite()) {
            return Err(MeshError::Input(format!(
                "{label} needs an element size above zero and a growth rate above 1."
            )));
        }
        let mut inner = c.size;
        if inner < min_size {
            notes.push(format!(
                "{label} asks for {} mm elements, but the smallest allowed element size is {} mm, so it uses that.",
                c.size, min_size
            ));
            inner = min_size;
        }
        if inner >= size {
            notes.push(format!(
                "{label} asks for {} mm elements, which is not finer than the overall size of {} mm, so it has no effect.",
                c.size, size
            ));
            continue;
        }
        let reach = (size - inner) / (c.growth - 1.0);
        let field = match &c.region {
            MeshRegion::Target { target } => {
                let (dim, tags) = entity_tags(scope, target, &label)?;
                distance_threshold(s, dim, &tags, inner, size, reach)?
            }
            MeshRegion::Sphere { centre, radius } => {
                let f = s.field_add("Ball")?;
                s.field_set_number(f, "Radius", *radius)?;
                s.field_set_number(f, "Thickness", reach)?;
                s.field_set_number(f, "VIn", inner)?;
                s.field_set_number(f, "VOut", size)?;
                s.field_set_number(f, "XCenter", centre.x)?;
                s.field_set_number(f, "YCenter", centre.y)?;
                s.field_set_number(f, "ZCenter", centre.z)?;
                f
            }
            MeshRegion::Box { min, max } => {
                let f = s.field_add("Box")?;
                s.field_set_number(f, "Thickness", reach)?;
                s.field_set_number(f, "VIn", inner)?;
                s.field_set_number(f, "VOut", size)?;
                s.field_set_number(f, "XMin", min.x)?;
                s.field_set_number(f, "XMax", max.x)?;
                s.field_set_number(f, "YMin", min.y)?;
                s.field_set_number(f, "YMax", max.y)?;
                s.field_set_number(f, "ZMin", min.z)?;
                s.field_set_number(f, "ZMax", max.z)?;
                f
            }
        };
        fields.push(f64::from(field));
    }
    Ok(fields)
}

/// The places in the settings of the controls that [`controls_on`] kept.
pub(crate) struct Kept(Vec<usize>);

impl Kept {
    /// A message about a control with the number it has in the user's settings.
    pub(crate) fn old(&self, message: &str) -> String {
        let numbered = split_number(message).and_then(|(number, rest)| {
            let place = self.0.get(number.checked_sub(1)?)?;
            Some(format!("Mesh control {}{rest}", place + 1))
        });
        numbered.unwrap_or_else(|| message.to_owned())
    }
}

/// The number of the control that a message is about, and what comes after it.
fn split_number(message: &str) -> Option<(usize, &str)> {
    let rest = message.strip_prefix("Mesh control ")?;
    let digits = rest
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(rest.len());
    let (number, rest) = rest.split_at(digits);
    Some((number.parse().ok()?, rest))
}

/// The number of the control that a message is about, from 1.
pub(crate) fn control_number(message: &str) -> Option<usize> {
    split_number(message).map(|x| x.0)
}

/// The settings for some parts of a study: without the controls on faces of other parts.
pub(crate) fn controls_on(
    settings: &MeshSettings,
    is_own: impl Fn(PartId) -> bool,
) -> (MeshSettings, Kept) {
    let concerns = |c: &MeshControl| match &c.region {
        MeshRegion::Target {
            target: Target::Faces { part, .. },
        } => is_own(*part),
        _ => true,
    };
    let kept: Vec<usize> = (0..settings.controls.len())
        .filter(|i| concerns(&settings.controls[*i]))
        .collect();
    let mut own = settings.clone();
    own.controls.retain(concerns);
    (own, Kept(kept))
}

/// [`Kept::old`] for an error.
pub(crate) fn old_numbers(e: MeshError, kept: &Kept) -> MeshError {
    match e {
        MeshError::Input(m) => MeshError::Input(kept.old(&m)),
        other => other,
    }
}

/// How fast sizes grow away from a fine line on a shell: size per distance, that of the adaptive passes.
pub(crate) const GROWTH: f64 = 0.3;

/// A field with the size `inner` at some curves, given with their lengths, and sizes that grow from there
/// to `outer`.
pub(crate) fn add_growing(
    s: &mut Session,
    curves: &[(i32, f64)],
    inner: f64,
    outer: f64,
) -> Result<f64, MeshError> {
    let far = s.field_add("Distance")?;
    let tags: Vec<f64> = curves.iter().map(|c| f64::from(c.0)).collect();
    s.field_set_numbers(far, "CurvesList", &tags)?;
    // Places closer together than the elements.
    let longest = curves.iter().map(|c| c.1).fold(0.0, f64::max);
    let sampling = (3.0 * longest / inner).ceil().clamp(20.0, 20_000.0);
    s.field_set_number(far, "Sampling", sampling)?;
    add_threshold(s, far, inner, outer)
}

/// The sizes of [`add_growing`] by the distance that the field `far` gives.
pub(crate) fn add_threshold(
    s: &mut Session,
    far: i32,
    inner: f64,
    outer: f64,
) -> Result<f64, MeshError> {
    let f = s.field_add("Threshold")?;
    s.field_set_number(f, "InField", f64::from(far))?;
    s.field_set_number(f, "SizeMin", inner)?;
    s.field_set_number(f, "SizeMax", outer)?;
    s.field_set_number(f, "DistMin", 0.0)?;
    s.field_set_number(f, "DistMax", (outer - inner).max(0.0) / GROWTH)?;
    Ok(f64::from(f))
}

/// A field with the size `inner` on a surface (`dim` 2) or curve (1) and its border, and `outer`
/// everywhere else. The mesh grows from there by itself.
pub(crate) fn add_constant(
    s: &mut Session,
    dim: i32,
    tag: i32,
    inner: f64,
    outer: f64,
) -> Result<f64, MeshError> {
    let f = s.field_add("Constant")?;
    let list = if dim == 2 {
        "SurfacesList"
    } else {
        "CurvesList"
    };
    s.field_set_numbers(f, list, &[f64::from(tag)])?;
    s.field_set_number(f, "IncludeBoundary", 1.0)?;
    s.field_set_number(f, "VIn", inner)?;
    s.field_set_number(f, "VOut", outer)?;
    Ok(f64::from(f))
}

/// Make the smallest of `fields` Gmsh's background size. Nothing is set without fields.
pub(crate) fn set_background(s: &mut Session, fields: &[f64]) -> Result<(), MeshError> {
    if fields.is_empty() {
        return Ok(());
    }
    let min = s.field_add("Min")?;
    s.field_set_numbers(min, "FieldsList", fields)?;
    s.field_set_as_background(min)
}

/// The entity dimension and Gmsh tags a target stands for, checked against the scope.
fn entity_tags(scope: &Scope, target: &Target, label: &str) -> Result<(i32, Vec<i32>), MeshError> {
    // The faces of the part the target is on.
    let surfaces = match (scope, target) {
        (Scope::Volume { part, surfaces }, Target::Faces { part: p, .. }) if p == part => {
            Some(surfaces)
        }
        (Scope::Volumes(parts), Target::Faces { part: p, .. }) => {
            parts.iter().find(|(id, _)| id == p).map(|(_, f)| f)
        }
        _ => None,
    };
    match (scope, target) {
        (Scope::Volume { .. } | Scope::Volumes(_), Target::Faces { faces, .. }) => {
            let Some(surfaces) = surfaces else {
                return Err(MeshError::Input(format!(
                    "{label} is on faces of another part."
                )));
            };
            if faces.is_empty() {
                return Err(MeshError::Input(format!(
                    "{label} has no faces. Pick the faces to refine."
                )));
            }
            let mut tags = Vec::with_capacity(faces.len());
            for f in faces {
                let Some((_, list)) = surfaces.iter().find(|(id, _)| id == f) else {
                    return Err(MeshError::Input(format!(
                        "{label} uses face {}, which is not on this part.",
                        f.0
                    )));
                };
                tags.extend(list);
            }
            Ok((2, tags))
        }
        (
            Scope::Section { section, edges },
            Target::Edges {
                section: sec,
                edges: ids,
            },
        ) => {
            if sec != section {
                return Err(MeshError::Input(format!(
                    "{label} is on edges of another 2D shape."
                )));
            }
            if ids.is_empty() {
                return Err(MeshError::Input(format!(
                    "{label} has no edges. Pick the edges to refine."
                )));
            }
            let mut tags = Vec::with_capacity(ids.len());
            for id in ids {
                match edges.iter().find(|(e, _)| e == id) {
                    Some((_, tag)) => tags.push(*tag),
                    None => {
                        return Err(MeshError::Input(format!(
                            "{label} uses edge {}, which is not on this 2D shape.",
                            id.0,
                        )));
                    }
                }
            }
            Ok((1, tags))
        }
        (_, Target::PartEdges { .. }) => Err(MeshError::Input(format!(
            "{label} is on edges of the part. A mesh control goes on faces, a sphere or a box."
        ))),
        (_, Target::Beams { .. } | Target::BeamPoints { .. }) => Err(MeshError::Input(format!(
            "{label} is on beams. A mesh control goes on faces, a sphere or a box."
        ))),
        (
            Scope::Volume { .. } | Scope::Volumes(_),
            Target::Edges { .. } | Target::EdgeGroup { .. },
        ) => Err(MeshError::Input(format!(
            "{label} is on edges, but a 3D study refines faces."
        ))),
        (Scope::Section { .. }, Target::Faces { .. } | Target::FaceGroup { .. }) => {
            Err(MeshError::Input(format!(
                "{label} is on faces, but a 2D study refines edges."
            )))
        }
        (_, Target::FaceGroup { .. } | Target::EdgeGroup { .. }) => Err(MeshError::Input(format!(
            "{label} is on a group; look the group up first (Project::resolve_mesh_settings)."
        ))),
        (_, Target::Body) => Err(MeshError::Input(format!(
            "{label} needs faces or edges, a sphere or a box."
        ))),
    }
}

/// A Distance field from the entities and a Threshold on it: `inner` at the entity,
/// `outer` from `reach` mm away.
fn distance_threshold(
    s: &mut Session,
    dim: i32,
    tags: &[i32],
    inner: f64,
    outer: f64,
    reach: f64,
) -> Result<i32, MeshError> {
    // Enough sample points that the distance to the nearest one is a small fraction of
    // the element size.
    let mut longest: f64 = 0.0;
    for &t in tags {
        let (lo, hi) = s.bounding_box(dim, t)?;
        let d = [hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]];
        longest = longest.max((d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt());
    }
    let cap = if dim == 2 { 400.0 } else { 4000.0 };
    let sampling = (2.0 * longest * 1.6 / inner).ceil().clamp(20.0, cap);
    let dist = s.field_add("Distance")?;
    let list = tags.iter().map(|t| f64::from(*t)).collect::<Vec<_>>();
    s.field_set_numbers(
        dist,
        if dim == 2 {
            "SurfacesList"
        } else {
            "CurvesList"
        },
        &list,
    )?;
    s.field_set_number(dist, "Sampling", sampling)?;
    let th = s.field_add("Threshold")?;
    s.field_set_number(th, "InField", f64::from(dist))?;
    s.field_set_number(th, "SizeMin", inner)?;
    s.field_set_number(th, "SizeMax", outer)?;
    s.field_set_number(th, "DistMin", 0.0)?;
    s.field_set_number(th, "DistMax", reach)?;
    Ok(th)
}

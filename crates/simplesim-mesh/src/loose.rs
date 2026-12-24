//! Surfaces and lines of a CAD file that belong to no solid (0.9.6, issue #363).
//!
//! # Surfaces
//! In many files, and always in IGES, surfaces that touch have edges of their own, so a mesh
//! would have a slit between them. They are therefore **sewn**: edges that lie on each other
//! within [`touching`] become one. Surfaces that meet inside each other (a wall standing in
//! the middle of a plate) are not joined by this; that is what joints are for.
//!
//! The faces of the shell are numbered 1, 2, … in the order of the file, and its edges
//! likewise after the sewing. Reading the same file always gives the same numbers, and
//! [`check_surfaces`] compares them with what the project stores.

use std::collections::BTreeSet;
use std::path::Path;

use simplesim_core::{FaceId, Part, PartEdgeId};

use crate::MeshError;
use crate::fit::{V, norm, sub};
use crate::import::{TempFile, open_solid};
use crate::session::Session;

/// Largest distance (mm) between edges, or ends of lines, that count as touching: this, or
/// [`TOUCHING_SHARE`] of the size of what is read when that is less.
pub const TOUCHING_LINES: f64 = 0.01;
/// See [`TOUCHING_LINES`].
pub const TOUCHING_SHARE: f64 = 1e-4;

/// Gmsh's own value of `Geometry.Tolerance`.
const GMSH_TOLERANCE: f64 = 1e-8;

/// The distance that counts as touching for shapes in a box with this diagonal (mm).
pub(crate) fn touching(diagonal: f64) -> f64 {
    TOUCHING_LINES.min(TOUCHING_SHARE * diagonal)
}

/// The surfaces that bound no solid, and the curves that bound no surface, in the open model.
pub(crate) fn loose(s: &mut Session) -> Result<(Vec<i32>, Vec<i32>), MeshError> {
    let mut on_solids = BTreeSet::new();
    for (_, v) in s.entities(3)? {
        on_solids.extend(s.boundary(3, v, false)?.iter().map(|(_, t)| t.abs()));
    }
    let all: Vec<i32> = s.entities(2)?.into_iter().map(|(_, t)| t).collect();
    let mut on_faces = BTreeSet::new();
    for f in &all {
        on_faces.extend(s.boundary(2, *f, false)?.iter().map(|(_, t)| t.abs()));
    }
    let surfaces = all.into_iter().filter(|t| !on_solids.contains(t)).collect();
    let curves = (s.entities(1)?.into_iter())
        .map(|(_, t)| t)
        .filter(|t| !on_faces.contains(t))
        .collect();
    Ok((surfaces, curves))
}

/// Takes the loose lines and points out of the open model, so that they do not count in the size of the solids beside
/// them (owner decision 2026-12-23). A model without them is not touched.
pub(crate) fn without_lines(s: &mut Session) -> Result<(), MeshError> {
    let (_, curves) = loose(s)?;
    if !curves.is_empty() {
        let curves: Vec<(i32, i32)> = curves.into_iter().map(|t| (1, t)).collect();
        s.occ_remove(&curves, true)?;
        s.occ_synchronize()?;
    }
    let mut points: BTreeSet<(i32, i32)> = s.entities(0)?.into_iter().collect();
    for (_, c) in s.entities(1)? {
        for (_, p) in s.boundary(1, c, false)? {
            points.remove(&(0, p.abs()));
        }
    }
    if points.is_empty() {
        return Ok(());
    }
    s.occ_remove(&Vec::from_iter(points), false)?;
    s.occ_synchronize()
}

/// The box around entities of one dimension.
pub(crate) fn box_of(s: &mut Session, dim: i32, tags: &[i32]) -> Result<(V, V), MeshError> {
    let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for t in tags {
        let (a, b) = s.bounding_box(dim, *t)?;
        for k in 0..3 {
            lo[k] = lo[k].min(a[k]);
            hi[k] = hi[k].max(b[k]);
        }
    }
    Ok((lo, hi))
}

/// The surfaces of a shell in the open model, each with its number.
pub(crate) struct Surfaces {
    pub faces: Vec<(FaceId, i32)>,
    pub edges: Vec<(PartEdgeId, i32)>,
    /// Diagonal of the box around them (mm).
    pub diagonal: f64,
}

/// Area and centre of a surface.
fn place(s: &mut Session, tag: i32) -> Result<(f64, V), MeshError> {
    Ok((s.occ_mass(2, tag)?, s.occ_center_of_mass(2, tag)?))
}

/// Opens a file with the faces sewn together at their edges. This takes solids apart.
fn open_sewn(s: &mut Session, path: &Path, tolerance: f64) -> Result<(), MeshError> {
    s.clear()?;
    s.set_number("Geometry.OCCSewFaces", 1.0)?;
    s.set_number("Geometry.OCCMakeSolids", 0.0)?;
    s.set_number("Geometry.Tolerance", tolerance)?;
    let opened = s.open(path);
    // Options stay set: put back Gmsh's own value, also after an error.
    s.set_number("Geometry.Tolerance", GMSH_TOLERANCE)?;
    s.set_number("Geometry.OCCSewFaces", 0.0)?;
    opened
}

/// Finds the surfaces with these areas and centres in the open model, in that order; `None`
/// when one is missing.
fn find(
    s: &mut Session,
    wanted: &[(f64, V)],
    diagonal: f64,
) -> Result<Option<Vec<i32>>, MeshError> {
    let mut all = Vec::new();
    for (_, t) in s.entities(2)? {
        all.push((t, place(s, t)?));
    }
    let tiny = 1e-3 * diagonal;
    let mut tags = Vec::with_capacity(wanted.len());
    for (area, centre) in wanted {
        let same = |(t, (a, c)): &(i32, (f64, V))| {
            let near = norm(sub(*c, *centre)) <= tiny;
            let as_large = (a - area).abs() <= 1e-3 * area + touching(diagonal) * diagonal;
            (near && as_large && !tags.contains(t)).then_some(*t)
        };
        let Some(t) = all.iter().find_map(same) else {
            return Ok(None);
        };
        tags.push(t);
    }
    Ok(Some(tags))
}

/// Whether surfaces come to a point somewhere: a "curve" without length on their border.
fn have_tips(s: &mut Session, surfaces: &[i32], diagonal: f64) -> Result<bool, MeshError> {
    for f in surfaces {
        for (_, c) in s.boundary(2, *f, false)? {
            if s.occ_mass(1, c.abs())? <= 1e-9 * diagonal {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

/// Whether two curves on the border of the surfaces lie on each other: they have the same
/// length and centre.
fn have_twins(s: &mut Session, surfaces: &[i32], diagonal: f64) -> Result<bool, MeshError> {
    let mut curves = BTreeSet::new();
    for f in surfaces {
        curves.extend(s.boundary(2, *f, false)?.iter().map(|(_, c)| c.abs()));
    }
    let near = 2.0 * touching(diagonal);
    let mut seen: Vec<(f64, V)> = Vec::new();
    for c in curves {
        let (length, centre) = (s.occ_mass(1, c)?, s.occ_center_of_mass(1, c)?);
        let same = |(l, q): &(f64, V)| (l - length).abs() <= near && norm(sub(*q, centre)) <= near;
        if seen.iter().any(same) {
            return Ok(true);
        }
        seen.push((length, centre));
    }
    Ok(false)
}

/// Opens a file and leaves only its loose surfaces in the model, joined at their edges.
/// `None` when it has none.
///
/// Sewing does that, but it has two gaps. It loses the edge without length that the kernel
/// needs at the tip of a cone and the pole of a ball, and it joins only two of three surfaces
/// that share an edge. In these cases the sewn surfaces are written to a STEP file and read
/// again, which makes the tips anew, and then cut by each other, which joins all edges.
pub(crate) fn open_surfaces(s: &mut Session, path: &Path) -> Result<Option<Surfaces>, MeshError> {
    open_solid(s, path, false)?;
    let (before, _) = loose(s)?;
    if before.is_empty() {
        return Ok(None);
    }
    let (lo, hi) = box_of(s, 2, &before)?;
    let diagonal = norm(sub(hi, lo));
    if !(diagonal > 0.0 && diagonal.is_finite()) {
        return Err(MeshError::Input(
            "The surfaces in this file have no size.".into(),
        ));
    }
    let mut wanted = Vec::with_capacity(before.len());
    for t in &before {
        wanted.push(place(s, *t)?);
    }
    let tips = have_tips(s, &before, diagonal)?;

    // The faces of solids are sewn too and removed afterwards.
    open_sewn(s, path, touching(diagonal))?;
    let tags = find(s, &wanted, diagonal)?.ok_or_else(|| {
        MeshError::Gmsh("the surfaces of the file could not be joined at their edges".into())
    })?;
    keep_only(s, &tags)?;
    if !tips && !have_twins(s, &tags, diagonal)? {
        return numbered(s, tags, diagonal).map(Some);
    }

    let again = TempFile::write("step", b"")?;
    s.write(again.path())?;
    open_solid(s, again.path(), false)?;
    let all = s.entities(2)?;
    if let Some((first, rest)) = all.split_first()
        && !rest.is_empty()
    {
        s.set_number("Geometry.ToleranceBoolean", touching(diagonal))?;
        let cut = s.occ_fragment(&[*first], rest);
        s.set_number("Geometry.ToleranceBoolean", 0.0)?;
        cut?;
        s.occ_synchronize()?;
    }
    let whole = s.entities(2)?.len() == all.len();
    let tags = find(s, &wanted, diagonal)?.filter(|_| whole);
    let tags = tags.ok_or_else(|| {
        MeshError::Input(
            "Some surfaces in this file run into the middle of another surface, together with \
             surfaces that come to a point or edges that three surfaces share. SimpleSim cannot \
             read that. Divide the surfaces where they meet, or save them in separate files."
                .into(),
        )
    })?;
    numbered(s, tags, diagonal).map(Some)
}

/// Removes everything that is not one of these surfaces or on their border.
fn keep_only(s: &mut Session, surfaces: &[i32]) -> Result<(), MeshError> {
    let volumes = s.entities(3)?;
    if !volumes.is_empty() {
        s.occ_remove(&volumes, false)?;
        s.occ_synchronize()?;
    }
    let mut others = s.entities(2)?;
    others.retain(|(_, t)| !surfaces.contains(t));
    if !others.is_empty() {
        s.occ_remove(&others, true)?;
        s.occ_synchronize()?;
    }
    let (_, curves) = loose(s)?;
    if !curves.is_empty() {
        let curves: Vec<(i32, i32)> = curves.into_iter().map(|t| (1, t)).collect();
        s.occ_remove(&curves, true)?;
        s.occ_synchronize()?;
    }
    Ok(())
}

fn numbered(s: &mut Session, tags: Vec<i32>, diagonal: f64) -> Result<Surfaces, MeshError> {
    let mut curves = BTreeSet::new();
    for t in &tags {
        curves.extend(s.boundary(2, *t, false)?.iter().map(|(_, c)| c.abs()));
    }
    Ok(Surfaces {
        faces: (1..).map(FaceId).zip(tags).collect(),
        edges: (1..).map(PartEdgeId).zip(curves).collect(),
        diagonal,
    })
}

/// Opens the surfaces of a part made from a file with surfaces only, at its place in the
/// project.
pub(crate) fn open_surface_part(
    s: &mut Session,
    path: &Path,
    part: &Part,
) -> Result<Surfaces, MeshError> {
    let none = || {
        MeshError::Input(format!(
            "There are no surfaces in the CAD file of part '{}'.",
            part.name
        ))
    };
    let mut found = open_surfaces(s, path)?.ok_or_else(none)?;
    if let Some(place) = part.placement {
        let all: Vec<(i32, i32)> = found.faces.iter().map(|(_, t)| (2, *t)).collect();
        if let Some((axis, angle)) = place.axis_angle() {
            s.occ_rotate(&all, axis.to_array(), angle)?;
        }
        s.occ_translate(&all, place.offset.to_array())?;
        s.occ_synchronize()?;
        // Moving keeps the tags of the surfaces and gives their edges new ones, in order.
        let tags = found.faces.iter().map(|(_, t)| *t).collect();
        found = numbered(s, tags, found.diagonal)?;
    }
    check_surfaces(s, part, &found)?;
    Ok(found)
}

/// Compares the open surfaces with what the project stores of the part.
fn check_surfaces(s: &mut Session, part: &Part, found: &Surfaces) -> Result<(), MeshError> {
    let changed = || {
        MeshError::Input(format!(
            "The faces of part '{}' do not match its CAD file. Replace the CAD file.",
            part.name
        ))
    };
    if part.faces.is_empty() {
        return Ok(());
    }
    if part.faces.len() != found.faces.len()
        || !(part.edges.is_empty() || part.edges.len() == found.edges.len())
    {
        return Err(changed());
    }
    let tiny = 1e-5 * found.diagonal;
    for f in part.faces.iter() {
        let tag = found.faces.iter().find(|(id, _)| *id == f.id);
        let (area, centre) = place(s, tag.ok_or_else(changed)?.1)?;
        let near = norm(sub(centre, f.centroid.to_array())) <= tiny;
        let as_large = (area - f.area).abs() <= (tiny * f.area.sqrt()).max(1e-6 * f.area);
        if !(near && as_large) {
            return Err(changed());
        }
    }
    for e in part.edges.iter() {
        let tag = found.edges.iter().find(|(id, _)| *id == e.id);
        let length = s.occ_mass(1, tag.ok_or_else(changed)?.1)?;
        if (length - e.length).abs() > tiny.max(1e-6 * e.length) {
            return Err(changed());
        }
    }
    Ok(())
}

//! Automatic tetrahedral volume mesh of a part: Tet4 (draft) or Tet10 (high quality).
//!
//! Ported from FEASolver's `fea-gmsh` (`mesh_file`, `auto_size`), with the output
//! converted to SimpleSim's [`FeMesh`]. Gmsh cannot be interrupted while it generates a
//! mesh, so Cancel is checked between the steps (before and after reading the file,
//! meshing and collecting the elements); a very large mesh therefore finishes its
//! current step before the run stops.
//!
//! Mesh controls (`MeshSettings::controls`) become Gmsh size fields (see the controls
//! module).

use std::collections::{BTreeMap, HashMap};

use simplesim_core::adaptive::SizeField;
use simplesim_core::run::{FeMesh, Point, RunControl, Stage, tet_volume};
use simplesim_core::timing;
use simplesim_core::{ElementOrder, FaceId, MeshSettings, MeshSize, Part, PartEdgeId};

use crate::MeshError;
use crate::controls;
use crate::fit::{norm, sub};
use crate::import::{TempFile, cad_extension, open_part_file, open_solid};
use crate::session::Session;
use crate::tet10_mids_from_gmsh;
use crate::thickness;

/// Share of the whole run that meshing accounts for (progress fraction 0 to this).
pub(crate) const MESHING_SHARE: f64 = 0.3;
/// Elements per full circle on curved edges when the settings give no value.
pub(crate) const DEFAULT_CURVATURE: u32 = 12;
/// Gmsh element type numbers (gmsh.model.mesh.getElementsByType).
const GMSH_LINE2: i32 = 1;
const GMSH_LINE3: i32 = 8;
const GMSH_TRI3: i32 = 2;
const GMSH_TET4: i32 = 4;
const GMSH_TRI6: i32 = 9;
const GMSH_TET10: i32 = 11;

/// The automatic global element size (mm) for a part whose bounding box has diagonal
/// `diagonal` (mm): about 25 elements along the diagonal, rounded to two significant
/// figures (FEASolver's `auto_size`). Curved parts are refined further by the curvature
/// setting. Returns `diagonal` unchanged when it is not a positive finite number.
pub fn auto_size(diagonal: f64) -> f64 {
    round2(diagonal / 25.0)
}

/// Elements the automatic size should put through the thinnest wall (about 2.5, so at
/// least two whole elements fit).
pub(crate) const ELEMENTS_THROUGH_WALL: f64 = 2.5;
/// Most elements the thin-wall rule may ask for (about 36 000 Tet10 nodes). Keeps a
/// default run of a thin plate to seconds; ask for a smaller size by hand to go further.
const MAX_AUTO_ELEMENTS: f64 = 2.5e4;
/// Volume of a regular tetrahedron of edge 1 (1 / (6 sqrt 2)); used to estimate counts.
const UNIT_TET_VOLUME: f64 = 0.117_851_130_197_757_92;

/// The automatic element size (mm) for a part: [`auto_size`] of the diagonal, made finer
/// where a thin wall of `thickness` mm needs it so that 2 to 3 elements fit through it.
/// `volume` (mm3) limits the result: the size is raised again when the estimated element
/// count would pass about 25 000 (about 36 000 Tet10 nodes), but never above the plain
/// [`auto_size`]. Without a `thickness` the result is [`auto_size`].
pub fn auto_size_for_wall(diagonal: f64, thickness: Option<f64>, volume: Option<f64>) -> f64 {
    auto_size_detail(diagonal, thickness, volume).0
}

/// Plain-English note shown when the element-count guard keeps the automatic mesh
/// coarser than the thin-wall rule wants.
pub const COARSE_NOTE: &str = "The automatic mesh is coarser than this part's thin walls need \u{2014} pick a smaller element size for better accuracy.";
/// Note for when the wall thickness could not be measured.
pub const UNMEASURED_NOTE: &str =
    "The automatic mesh could not measure wall thickness, so it used the standard size.";

/// [`auto_size_for_wall`] plus whether the guard kept the size coarser than the wall rule
/// wanted (the caller then adds [`COARSE_NOTE`]).
fn auto_size_detail(diagonal: f64, thickness: Option<f64>, volume: Option<f64>) -> (f64, bool) {
    let base = auto_size(diagonal);
    let Some(t) = thickness.filter(|t| *t > 0.0 && t.is_finite()) else {
        return (base, false);
    };
    let wanted = round2(t / ELEMENTS_THROUGH_WALL);
    if wanted >= base {
        return (base, false);
    }
    let mut size = wanted;
    if let Some(v) = volume.filter(|v| *v > 0.0 && v.is_finite()) {
        let floor = (v / (UNIT_TET_VOLUME * MAX_AUTO_ELEMENTS)).cbrt();
        size = size.max(round2(floor)).min(base);
    }
    (size, size > wanted * 1.0001)
}

pub(crate) fn round2(v: f64) -> f64 {
    if v <= 0.0 || !v.is_finite() {
        return v;
    }
    let p = 10f64.powf(v.log10().floor() - 1.0);
    (v / p).round() * p
}

/// The thinnest wall (mm) of the single solid in a STEP/IGES file, as the automatic mesh
/// measures it, or `None` when no wall can be measured (see the thickness module notes:
/// parallel planes and coaxial cylinders only).
pub fn thinnest_wall(file_name: &str, bytes: &[u8]) -> Result<Option<f64>, MeshError> {
    let ext = cad_extension(file_name, bytes)?;
    let file = TempFile::write(&ext, bytes)?;
    let mut s = Session::new()?;
    let result = (|| {
        let mut volumes = open_solid(&mut s, file.path(), false)?;
        if volumes.is_empty() {
            volumes = open_solid(&mut s, file.path(), true)?;
        }
        let [(_, volume)] = volumes.as_slice() else {
            return Err(MeshError::Input("Expected exactly one solid body.".into()));
        };
        crate::loose::without_lines(&mut s)?;
        let (lo, hi) = s.bounding_box(-1, -1)?;
        thickness::min_wall_thickness(&mut s, *volume, norm(sub(hi, lo)))
    })();
    let _ = s.clear();
    result
}

pub(crate) fn check_cancel(control: &RunControl) -> Result<(), MeshError> {
    if control.is_cancelled() {
        Err(MeshError::Cancelled)
    } else {
        Ok(())
    }
}

pub(crate) fn set_progress(control: &RunControl, fraction: f64) {
    control.update(|p| {
        p.stage = Stage::Meshing;
        p.fraction = fraction * MESHING_SHARE;
    });
}

/// Refuse element sizes that are not positive numbers, in plain English.
pub(crate) fn check_settings(settings: &MeshSettings) -> Result<(), MeshError> {
    if let MeshSize::Value { size } = settings.size
        && !(size > 0.0 && size.is_finite())
    {
        return Err(MeshError::Input(format!(
            "The element size must be more than zero, not {size} mm."
        )));
    }
    if let Some(m) = settings.min_size
        && !(m > 0.0 && m.is_finite())
    {
        return Err(MeshError::Input(format!(
            "The smallest element size must be more than zero, not {m} mm."
        )));
    }
    Ok(())
}

/// Make the volume mesh of `part` with `settings`.
///
/// * The part's embedded STEP/IGES bytes are loaded into Gmsh (lengths in mm).
/// * [`ElementOrder::Linear`] gives Tet4; [`ElementOrder::Quadratic`] gives Tet10 whose
///   mid-edge nodes lie on the CAD geometry (curved edges), stored in
///   [`simplesim_core::run::TET_EDGES`] order (Gmsh's last two edges are swapped, see
///   [`tet10_mids_from_gmsh`]).
/// * Size: [`MeshSize::Auto`] uses [`auto_size`]; `Value { size }` is the largest
///   element size (mm). `min_size` is the smallest size curvature refinement may reach
///   (default a tenth of the size). `curvature` is the number of elements per full
///   circle (default 12; 0 turns curvature refinement off).
/// * Every tetrahedron has positive volume, and `face_tris` holds the boundary triangles
///   of each CAD face ([`FaceId`] = Gmsh surface tag, as in
///   [`import_cad`](crate::import_cad)) wound counter-clockwise seen from outside.
/// * `edge_lines` holds the mesh segments (corner nodes) along each CAD edge
///   ([`PartEdgeId`] = Gmsh curve tag, as in `import_cad`'s edges). They are edges of
///   the tetrahedra, so a Tet10 segment's mid-node (Gmsh's 3-node line, which lies on
///   the curve) is the tetrahedron's mid-edge node there.
/// * Progress: `Stage::Meshing`, fraction 0 to 0.3 of the whole run, with `nodes` and
///   `elements` set when done. A cancelled `control` gives [`MeshError::Cancelled`].
///
/// The returned mesh has passed [`FeMesh::validate`].
pub fn mesh_part(
    part: &Part,
    settings: &MeshSettings,
    control: &RunControl,
) -> Result<FeMesh, MeshError> {
    mesh_part_sized(part, settings, None, control)
}

/// [`mesh_part`] with the element sizes of an adaptive pass on top: the size at a point is
/// the smallest of `sizes`, the local sizes in `settings`, the curvature rule and the
/// overall size (which may be `sizes.coarsest` times larger than without). With `None`
/// this is exactly [`mesh_part`].
pub fn mesh_part_sized(
    part: &Part,
    settings: &MeshSettings,
    sizes: Option<&SizeField>,
    control: &RunControl,
) -> Result<FeMesh, MeshError> {
    // Never the solid of a part that is to be calculated as a shell.
    if part.shell.is_some() {
        return crate::mesh_shell(part, settings, sizes, control);
    }
    check_cancel(control)?;
    set_progress(control, 0.0);
    let ext = cad_extension(&part.step.file_name, &part.step.bytes)?;
    check_settings(settings)?;
    let file = TempFile::write(&ext, &part.step.bytes)?;
    let mut s = Session::new()?;
    s.logger_start()?;
    let result = mesh_in_session(&mut s, file.path(), part, settings, sizes, control);
    let log = s.logger_take();
    if timing::is_on() {
        for (stage, seconds) in gmsh_log_stages(&log) {
            timing::add(stage, seconds);
        }
    }
    let _ = timing::time("mesh: clear Gmsh", || s.clear());
    if matches!(result, Err(MeshError::Gmsh(_))) {
        // A failed read can leave the STEP parser unusable for later files.
        let _ = s.reset();
    }
    let mesh = result.map_err(|e| match e {
        MeshError::Gmsh(msg) => {
            let errors: Vec<&str> = log
                .iter()
                .filter(|l| l.starts_with("Error"))
                .map(String::as_str)
                .collect();
            if errors.is_empty() {
                MeshError::Gmsh(msg)
            } else {
                MeshError::Gmsh(errors.join("; "))
            }
        }
        other => other,
    })?;
    check_cancel(control)?;
    timing::time("mesh: check the mesh", || mesh.validate()).map_err(MeshError::Gmsh)?;
    control.update(|p| {
        p.stage = Stage::Meshing;
        p.fraction = MESHING_SHARE;
        p.nodes = Some(mesh.nodes.len());
        p.elements = Some(mesh.tets.len());
    });
    Ok(mesh)
}

fn mesh_in_session(
    s: &mut Session,
    path: &std::path::Path,
    part: &Part,
    settings: &MeshSettings,
    sizes: Option<&SizeField>,
    control: &RunControl,
) -> Result<FeMesh, MeshError> {
    let quadratic = settings.element == ElementOrder::Quadratic;
    let mut notes: Vec<String> = Vec::new();
    let read = timing::Stage::begin("mesh: read the STEP file");
    let volumes = open_part_file(s, path, part)?;
    read.end();
    check_cancel(control)?;
    set_progress(control, 0.1);
    let volume = match volumes.as_slice() {
        [] => {
            return Err(MeshError::Input(
                "SimpleSim could not find a solid body in this part.".into(),
            ));
        }
        [(_, tag)] => *tag,
        many => {
            return Err(MeshError::Input(format!(
                "This part has {} solid bodies. SimpleSim 0.1 handles one body per part.",
                many.len()
            )));
        }
    };
    let (lo, hi) = s.bounding_box(-1, -1)?;
    let diag = norm(sub(hi, lo));
    if !(diag > 0.0 && diag.is_finite()) {
        return Err(MeshError::Input("The part has no size.".into()));
    }
    let size = match settings.size {
        MeshSize::Auto => timing::time("mesh: automatic size (wall thickness)", || {
            automatic_size_in(s, volume, diag, &mut notes)
        })?,
        MeshSize::Value { size } => size,
    };
    if sizes.is_some() {
        // The adaptive sizes make the mesh finer where it matters.
        notes.retain(|n| n != COARSE_NOTE);
    }
    let (size, min_size) = controls::sizes_with_field(settings, size, sizes);
    let curvature = settings.curvature.unwrap_or(DEFAULT_CURVATURE);
    // The size above belongs to the whole part; split lines do not change it.
    let split = timing::time("mesh: split faces", || {
        crate::split::divide_opened(s, part, volume)
    })?;
    let (volume, surfaces, curves) = match split {
        None => {
            let faces = s.entities(2)?;
            let one = |(_, t): (i32, i32)| (FaceId(t as u32), vec![t]);
            (volume, faces.into_iter().map(one).collect(), None)
        }
        Some(t) => {
            let faces: Vec<(FaceId, Vec<i32>)> = t.faces.into_iter().collect();
            (t.volume, faces, Some(t.edges))
        }
    };
    let scope = controls::Scope::Volume {
        part: part.id,
        surfaces: surfaces.clone(),
    };
    let mut fields =
        controls::add_fields(s, &scope, &settings.controls, size, min_size, &mut notes)?;
    if let Some(f) = sizes {
        fields.push(controls::add_size_field(s, f)?);
    }
    controls::set_background(s, &fields)?;

    set_options(s, size, min_size, curvature, quadratic)?;
    check_cancel(control)?;
    timing::time("mesh: Gmsh generate", || s.generate(3, &mut notes))?;
    check_cancel(control)?;
    set_progress(control, 0.8);

    let fetch = timing::Stage::begin("mesh: read nodes and elements from Gmsh");
    let (tags, coords) = s.nodes()?;
    let xyz: HashMap<usize, Point> = tags.into_iter().zip(coords).collect();
    // Only the curves of the solid: a STEP file may hold free curves too (see
    // `solid_curves`), whose line elements share no node with the tetrahedra.
    let curves: Vec<(PartEdgeId, i32)> = match curves {
        Some(ids) => ids.into_iter().collect(),
        None => {
            let tags = crate::import::solid_curves(s, volume)?;
            tags.into_iter()
                .map(|t| (PartEdgeId(t as u32), t))
                .collect()
        }
    };
    let raw = read_elements(s, volume, &surfaces, &curves, quadratic, control)?;
    fetch.end();
    check_cancel(control)?;
    let convert = timing::Stage::begin("mesh: convert to our mesh");
    let mut mesh = raw.build(&xyz)?;
    convert.end();
    mesh.edge_lines = timing::time("mesh: edge lines", || raw.edge_lines(&mesh));
    if settings.adaptive.is_some() {
        let (angles, unread) = timing::time("mesh: CAD angles at the edges", || {
            crate::angles::of_solid(s, &mesh, &surfaces, &curves)
        })?;
        mesh.cad_angles = angles;
        if unread {
            notes.push(crate::angles::UNREAD_NOTE.to_owned());
        }
    }
    mesh.notes = notes;
    Ok(mesh)
}

/// Sets every Gmsh option a volume mesh relies on; they persist between runs.
pub(crate) fn set_options(
    s: &mut Session,
    size: f64,
    min_size: f64,
    curvature: u32,
    quadratic: bool,
) -> Result<(), MeshError> {
    s.set_number("Mesh.MeshSizeMax", size)?;
    s.set_number("Mesh.MeshSizeMin", min_size)?;
    s.set_number("Mesh.MeshSizeFactor", 1.0)?;
    s.set_number("Mesh.MeshSizeFromCurvature", f64::from(curvature))?;
    s.set_number("Mesh.MeshSizeExtendFromBoundary", 1.0)?;
    s.set_number("Mesh.ElementOrder", if quadratic { 2.0 } else { 1.0 })?;
    // Mid nodes follow the CAD geometry, not the straight chords.
    s.set_number("Mesh.SecondOrderLinear", 0.0)?;
    // Smooth only the bad curved elements (1: optimisation of elements with poor or negative
    // Jacobians), not every curved node by the elastic analogy (2, used up to 0.8.x). Owner
    // decision 2026-12-20 (docs/OPEN_QUESTIONS.md item 12): about 9 times faster Tet10
    // meshing (475 000-unknown bracket: 41 s to 4.6 s); the mesh changes, so results move a
    // little, all inside their benchmark bands.
    s.set_number("Mesh.HighOrderOptimize", if quadratic { 1.0 } else { 0.0 })?;
    s.set_number("Mesh.Optimize", 1.0)?;
    s.set_number("Mesh.SaveAll", 0.0)
}

/// Gmsh's elements of one solid, by node tag.
pub(crate) struct RawMesh {
    pub tets: Vec<usize>,
    pub tris: Vec<(FaceId, Vec<usize>)>,
    pub lines: Vec<(PartEdgeId, Vec<usize>)>,
    quadratic: bool,
}

impl RawMesh {
    /// Nodes of each triangle in `tris`.
    pub(crate) fn triangle_nodes(&self) -> usize {
        if self.quadratic { 6 } else { 3 }
    }

    /// The mesh, without `edge_lines`.
    pub(crate) fn build(&self, xyz: &HashMap<usize, Point>) -> Result<FeMesh, MeshError> {
        let tet_n = if self.quadratic { 10 } else { 4 };
        build_mesh(
            xyz,
            &self.tets,
            tet_n,
            &self.tris,
            self.triangle_nodes(),
            self.quadratic,
        )
    }

    /// The `edge_lines` of the mesh [`RawMesh::build`] gave.
    pub(crate) fn edge_lines(&self, mesh: &FeMesh) -> BTreeMap<PartEdgeId, Vec<[usize; 2]>> {
        let line_n = if self.quadratic { 3 } else { 2 };
        edge_lines(mesh, &self.lines, line_n, &node_index(&self.tets))
    }
}

/// Reads the elements of the solid `volume`, of its faces and of its edges.
pub(crate) fn read_elements(
    s: &mut Session,
    volume: i32,
    surfaces: &[(FaceId, Vec<i32>)],
    curves: &[(PartEdgeId, i32)],
    quadratic: bool,
    control: &RunControl,
) -> Result<RawMesh, MeshError> {
    let (tet_type, tri_type, line_type) = if quadratic {
        (GMSH_TET10, GMSH_TRI6, GMSH_LINE3)
    } else {
        (GMSH_TET4, GMSH_TRI3, GMSH_LINE2)
    };
    let tets = s.element_nodes(tet_type, volume)?;
    check_cancel(control)?;
    let mut tris: Vec<(FaceId, Vec<usize>)> = Vec::with_capacity(surfaces.len());
    for (id, tags) in surfaces {
        let mut nodes = Vec::new();
        for &tag in tags {
            nodes.append(&mut s.element_nodes(tri_type, tag)?);
        }
        tris.push((*id, nodes));
    }
    let mut lines: Vec<(PartEdgeId, Vec<usize>)> = Vec::with_capacity(curves.len());
    for &(id, tag) in curves {
        lines.push((id, s.element_nodes(line_type, tag)?));
    }
    Ok(RawMesh {
        tets,
        tris,
        lines,
        quadratic,
    })
}

/// The steps inside Gmsh's `generate`, from the wall times Gmsh writes in its log
/// ("Info: Done meshing 3D (Wall 2.18s, CPU 2.13s)"), as stage timings: 1D, 2D and 3D
/// meshing, the second-order nodes, and each optimisation pass (named by the "Optimizing
/// mesh (Method)..." line before it). For measuring only.
pub(crate) fn gmsh_log_stages(log: &[String]) -> Vec<(&'static str, f64)> {
    let mut out = Vec::new();
    let mut method: &'static str = "Gmsh: optimise the tetrahedra";
    for line in log {
        let Some(text) = line.strip_prefix("Info: ") else {
            continue;
        };
        if let Some(rest) = text.strip_prefix("Optimizing mesh (") {
            method = match rest.split(')').next() {
                Some("HighOrderElastic") => {
                    "Gmsh: curved nodes, elastic analogy (HighOrderElastic)"
                }
                Some("HighOrder") => "Gmsh: curved nodes, optimisation (HighOrder)",
                Some("Netgen") => "Gmsh: optimise the tetrahedra (Netgen)",
                _ => "Gmsh: optimise (other)",
            };
            continue;
        }
        let Some(done) = text.strip_prefix("Done ") else {
            continue;
        };
        let Some((what, rest)) = done.split_once(" (Wall ") else {
            continue;
        };
        let Some(seconds) = rest
            .split('s')
            .next()
            .and_then(|v| v.trim().parse::<f64>().ok())
        else {
            continue;
        };
        let stage = match what {
            "meshing 1D" => "Gmsh: 1D (curves)",
            "meshing 2D" => "Gmsh: 2D (surfaces)",
            "meshing 3D" => "Gmsh: 3D (volume)",
            "meshing order 2" => "Gmsh: second-order (mid-edge) nodes",
            "optimizing mesh" => {
                let m = method;
                method = "Gmsh: optimise the tetrahedra";
                m
            }
            _ => continue,
        };
        out.push((stage, seconds));
    }
    out
}

/// The automatic element size (mm) of the solid `volume` with bounding-box diagonal
/// `diag`: the plain rule, made finer for thin walls (see [`auto_size_for_wall`]). Notes
/// about walls that could not be measured go to `notes`.
pub(crate) fn automatic_size_in(
    s: &mut Session,
    volume: i32,
    diag: f64,
    notes: &mut Vec<String>,
) -> Result<f64, MeshError> {
    // Thin walls need a finer size than the whole-part rule gives. When they
    // cannot be measured the plain size is used, and the user is told.
    Ok(match thickness::min_wall_thickness(s, volume, diag) {
        Ok(None) => auto_size(diag),
        Ok(Some(wall)) => match s.occ_mass(3, volume) {
            Ok(vol) => {
                let (size, capped) = auto_size_detail(diag, Some(wall), Some(vol));
                if capped {
                    notes.push(COARSE_NOTE.to_owned());
                }
                size
            }
            Err(_) => {
                notes.push(UNMEASURED_NOTE.to_owned());
                auto_size(diag)
            }
        },
        Err(MeshError::Cancelled) => return Err(MeshError::Cancelled),
        Err(_) => {
            notes.push(UNMEASURED_NOTE.to_owned());
            auto_size(diag)
        }
    })
}

/// The element size (mm) the automatic setting gives for `part`, as the mesher would
/// choose it (thin walls included), without meshing. For the label of the size slider.
pub fn automatic_element_size(part: &Part) -> Result<f64, MeshError> {
    let ext = cad_extension(&part.step.file_name, &part.step.bytes)?;
    let file = TempFile::write(&ext, &part.step.bytes)?;
    let mut s = Session::new()?;
    let result = (|| {
        let volumes = open_part_file(&mut s, file.path(), part)?;
        let [(_, volume)] = volumes.as_slice() else {
            return Err(MeshError::Input("Expected exactly one solid body.".into()));
        };
        let (lo, hi) = s.bounding_box(-1, -1)?;
        let diag = norm(sub(hi, lo));
        if !(diag > 0.0 && diag.is_finite()) {
            return Err(MeshError::Input("The part has no size.".into()));
        }
        automatic_size_in(&mut s, *volume, diag, &mut Vec::new())
    })();
    let _ = s.clear();
    if matches!(result, Err(MeshError::Gmsh(_))) {
        // A failed read can leave the STEP parser unusable for later files.
        let _ = s.reset();
    }
    result
}

/// Gmsh node tag -> compact node number: the tags some tetrahedron uses, numbered in
/// tag order (the numbering of [`build_mesh`]).
pub(crate) fn node_index(raw_tets: &[usize]) -> HashMap<usize, usize> {
    let mut used: Vec<usize> = raw_tets.to_vec();
    used.sort_unstable();
    used.dedup();
    used.into_iter().enumerate().map(|(i, t)| (t, i)).collect()
}

/// The mesh segments along each CAD curve: corner nodes of Gmsh's line elements
/// (`line_n` nodes each: 2, or 3 for second order), in compact node numbers.
///
/// Lenient on purpose: a curve whose line elements use a node that no tetrahedron has,
/// or a segment that is not an edge of a tetrahedron, is left out (no entry) instead of
/// failing the mesh. Most curves are never used by a support; a support on a curve that
/// is left out is refused by the solver in plain words, naming the edge, so a used edge
/// is never dropped silently.
fn edge_lines(
    mesh: &FeMesh,
    raw_lines: &[(PartEdgeId, Vec<usize>)],
    line_n: usize,
    index: &HashMap<usize, usize>,
) -> BTreeMap<PartEdgeId, Vec<[usize; 2]>> {
    let mut tet_edges: std::collections::HashSet<(usize, usize)> = std::collections::HashSet::new();
    for t in &mesh.tets {
        for [a, b] in simplesim_core::run::TET_EDGES {
            tet_edges.insert((t[a].min(t[b]), t[a].max(t[b])));
        }
    }
    let mut out = BTreeMap::new();
    for (id, flat) in raw_lines {
        let list: Option<Vec<[usize; 2]>> = flat
            .chunks_exact(line_n)
            .map(|c| {
                let (a, b) = (*index.get(&c[0])?, *index.get(&c[1])?);
                tet_edges.contains(&(a.min(b), a.max(b))).then_some([a, b])
            })
            .collect();
        if let Some(list) = list.filter(|l| !l.is_empty()) {
            out.insert(*id, list);
        }
    }
    out
}

/// Convert Gmsh's node tags and element lists into an [`FeMesh`]: compact node numbers
/// (in tag order, so the result is deterministic), mid nodes in [`simplesim_core::run::TET_EDGES`] order,
/// positive tetrahedra, and boundary triangles wound outward.
fn build_mesh(
    xyz: &HashMap<usize, Point>,
    raw_tets: &[usize],
    tet_n: usize,
    raw_tris: &[(FaceId, Vec<usize>)],
    tri_n: usize,
    quadratic: bool,
) -> Result<FeMesh, MeshError> {
    // Only nodes some tetrahedron uses are kept.
    let index = node_index(raw_tets);
    let mut nodes: Vec<Point> = vec![[0.0; 3]; index.len()];
    for (tag, &i) in &index {
        nodes[i] = *xyz
            .get(tag)
            .ok_or_else(|| MeshError::Gmsh(format!("Gmsh gave no position for node {tag}")))?;
    }
    let node = |tag: usize| -> Result<usize, MeshError> {
        index
            .get(&tag)
            .copied()
            .ok_or_else(|| MeshError::Gmsh(format!("a face uses node {tag}, which no element has")))
    };

    let mut tets: Vec<[usize; 4]> = Vec::with_capacity(raw_tets.len() / tet_n.max(1));
    let mut mid: Vec<[usize; 6]> = Vec::new();
    for c in raw_tets.chunks_exact(tet_n) {
        let mut t = [node(c[0])?, node(c[1])?, node(c[2])?, node(c[3])?];
        let mut m = if quadratic {
            let g = [
                node(c[4])?,
                node(c[5])?,
                node(c[6])?,
                node(c[7])?,
                node(c[8])?,
                node(c[9])?,
            ];
            tet10_mids_from_gmsh(g)
        } else {
            [0; 6]
        };
        if tet_volume(&nodes, &t) < 0.0 {
            // Swapping corners 1 and 2 flips the orientation; the edges 0-1 and 0-2,
            // and 1-3 and 2-3, trade places.
            t.swap(1, 2);
            m = [m[2], m[1], m[0], m[3], m[5], m[4]];
        }
        tets.push(t);
        if quadratic {
            mid.push(m);
        }
    }

    // Opposite corner of every triangle of a tetrahedron, to orient boundary triangles.
    let mut opposite: HashMap<[usize; 3], usize> = HashMap::new();
    for t in &tets {
        for k in 0..4 {
            let mut f = [t[(k + 1) % 4], t[(k + 2) % 4], t[(k + 3) % 4]];
            f.sort_unstable();
            opposite.insert(f, t[k]);
        }
    }
    let mut face_tris: BTreeMap<FaceId, Vec<[usize; 3]>> = BTreeMap::new();
    for (id, flat) in raw_tris {
        let mut list = Vec::with_capacity(flat.len() / tri_n.max(1));
        for c in flat.chunks_exact(tri_n) {
            let mut tri = [node(c[0])?, node(c[1])?, node(c[2])?];
            let mut key = tri;
            key.sort_unstable();
            let Some(&apex) = opposite.get(&key) else {
                return Err(MeshError::Gmsh(
                    "a surface triangle does not belong to any element".into(),
                ));
            };
            // Outward: the tetrahedron's fourth corner is on the inner side.
            let (a, b, c3, d) = (nodes[tri[0]], nodes[tri[1]], nodes[tri[2]], nodes[apex]);
            let n = crate::fit::cross(sub(b, a), sub(c3, a));
            if crate::fit::dot(n, sub(d, a)) > 0.0 {
                tri.swap(1, 2);
            }
            list.push(tri);
        }
        face_tris.insert(*id, list);
    }
    Ok(FeMesh {
        nodes,
        tets,
        mid,
        face_tris,
        notes: Vec::new(),
        ..Default::default()
    })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    /// One tetrahedron with Gmsh node tags 10, 11, 12, 13.
    fn one_tet() -> (FeMesh, HashMap<usize, usize>) {
        let raw = [10, 11, 12, 13];
        let index = node_index(&raw);
        let mesh = FeMesh {
            nodes: vec![[0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
            tets: vec![[0, 1, 2, 3]],
            ..FeMesh::default()
        };
        (mesh, index)
    }

    #[test]
    fn gmsh_log_steps_become_stages() {
        let log: Vec<String> = [
            "Info: Meshing 1D...",
            "Info: Done meshing 1D (Wall 0.0126682s, CPU 0.012672s)",
            "Info: Done meshing 2D (Wall 0.308816s, CPU 0.308796s)",
            "Info: Done tetrahedrizing 10711 nodes (Wall 0.118708s, CPU 0.118482s)",
            "Info: Done meshing 3D (Wall 2.18067s, CPU 2.1319s)",
            "Info: Optimizing mesh...",
            "Info: Done optimizing mesh (Wall 0.35751s, CPU 0.341099s)",
            "Info: Done meshing order 2 (Wall 1.70487s, CPU 1.7009s)",
            "Info: Optimizing mesh (HighOrderElastic)...",
            "Info: Done applying elastic analogy to high-order mesh (33.3551 s)",
            "Info: Done optimizing mesh (Wall 38.9783s, CPU 33.3856s)",
            "Info: Optimizing mesh (HighOrder)...",
            "Info: Done optimizing mesh (0.298203 s)",
            "Info: Done optimizing mesh (Wall 0.332132s, CPU 0.331539s)",
            "Progress: Meshing order 2 (curvilinear on)...",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        let stages = gmsh_log_stages(&log);
        assert_eq!(
            stages,
            vec![
                ("Gmsh: 1D (curves)", 0.0126682),
                ("Gmsh: 2D (surfaces)", 0.308816),
                ("Gmsh: 3D (volume)", 2.18067),
                ("Gmsh: optimise the tetrahedra", 0.35751),
                ("Gmsh: second-order (mid-edge) nodes", 1.70487),
                (
                    "Gmsh: curved nodes, elastic analogy (HighOrderElastic)",
                    38.9783
                ),
                ("Gmsh: curved nodes, optimisation (HighOrder)", 0.332132),
            ]
        );
    }

    #[test]
    fn edge_lines_keep_good_curves_and_leave_out_odd_ones_without_failing() {
        let (mesh, index) = one_tet();
        let raw = vec![
            (PartEdgeId(1), vec![10, 11]),         // a tetrahedron edge
            (PartEdgeId(2), vec![10, 11, 11, 99]), // node 99 is in no element
            (PartEdgeId(3), Vec::new()),           // no segments at all
        ];
        let lines = edge_lines(&mesh, &raw, 2, &index);
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[&PartEdgeId(1)], vec![[0, 1]]);
        // Second order lines: corners first, the mid node is ignored here.
        let lines = edge_lines(&mesh, &[(PartEdgeId(4), vec![12, 13, 77])], 3, &index);
        assert_eq!(lines[&PartEdgeId(4)], vec![[2, 3]]);
    }
}

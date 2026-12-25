//! The mesh of a part calculated as a shell: triangles on its CAD faces (0.9.6, issue #363).
//!
//! # Where the nodes are
//! On the CAD faces, for picked faces of a solid too. The element is told that this is the top
//! of the sheet and puts its middle half the thickness below. Moving the nodes to the middle
//! instead would tear the faces apart at a sharp fold, where each moves its own way.
//!
//! At a bend the middle has another radius than the face: R + t/2 when the face is on the
//! inside, R − t/2 when it is on the outside. The first is always a good shape, however tight
//! the bend. The second is not when the sheet is thicker than the radius: its far side would
//! fold over itself. That is refused (`folds_over`). It cannot happen with the measured
//! thickness of a solid, but it can with a typed one.
//!
//! # Normals and sides
//! Every element has the exact normals of its own CAD face at its nodes, so a fold keeps both.
//! The corners run anticlockwise seen from the top. The top is the outside of a solid; for
//! surfaces see the `sides` module.
//!
//! # Nodes on the edges of the elements
//! They must lie halfway along the arc: 1 % off costs a thin curved sheet 4.5 % in stress.
//! Gmsh puts them there on round faces, but not on others, and its optimisation moves them.
//! So that is off for shells, and [`halfway`] puts every one on the CAD face (or the CAD
//! curve, at an edge) at the same distance from both corners, to [`SLIP`] of the edge.
//!
//! # Element size
//! The automatic size is that of a solid without thin walls ([`auto_size`]); on curved faces
//! and round edges there are [`SHELL_CURVATURE`] elements in a full circle. A tight bend in a
//! large sheet would need very many. Two rules keep that down. An element along a bend is not
//! smaller than [`LEAST_ON_BENDS`] of the thickness: a bend that asks for less is not a thin
//! sheet, and [`TIGHT_BENDS_NOTE`] says so. The middle of the sheet keeps its shape there, as it
//! comes from the exact normals. And with the automatic size there are at most about
//! [`MOST_ELEMENTS`], with [`COARSE_BENDS_NOTE`]. The user's mesh controls come on top of that:
//! they do not count in it, and do not make the bends finer. A very large mesh gets a note.
//!
//! Where a curved sheet is held at an edge, or meets another one, the automatic size is much finer: see the
//! `held` module.
//!
//! The sizes of an adaptive pass are one more such control (`shell_adaptive`). They can make every
//! place finer, and flat places a little coarser.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use simplesim_core::adaptive::{HeldSheet, SizeField};
use simplesim_core::run::{
    FeMesh, Point, RunControl, ShellFaceMesh, ShellMesh, ShellPartMesh, Stage,
};
use simplesim_core::shell::{ShellFace, SurfacePosition};
use simplesim_core::{FaceId, MeshSettings, MeshSize, Part, PartEdgeId, Shell, ShellSource};

use crate::MeshError;
use crate::controls;
use crate::fit::{V, add, cross, dot, norm, scale, sub, unit};
use crate::held;
use crate::import::{TempFile, cad_extension, open_part_file, read_logged};
use crate::loose::{box_of, open_surface_part};
use crate::session::Session;
use crate::sheet::{normals_at, outward_sign};
use crate::sides::consistent;
use crate::volume::{
    MESHING_SHARE, auto_size, check_cancel, check_settings, set_options, set_progress,
};

/// Elements in a full circle when the settings give no value: 4 in 90°.
pub const SHELL_CURVATURE: u32 = 16;
/// About the most elements that the automatic size makes to follow tight bends.
pub const MOST_ELEMENTS: f64 = 40_000.0;
/// The smallest element along a bend, as a share of the thickness of the sheet. In a bend that
/// needs smaller ones, the sheet is not thin any more, and they would not make it more exact.
pub const LEAST_ON_BENDS: f64 = 0.25;
/// How far a node on an edge may be from halfway, as a share of the length of the edge.
pub const SLIP: f64 = 1e-6;
/// The rise of a flat element over the curved sheet, as a share of the thickness, above
/// which the note about draft elements is given (see the solver's `shell` module).
const MOST_RISE: f64 = 0.03;
/// An edge shorter than this (mm) is a point: the tip of a cone or the pole of a ball.
const NO_LENGTH: f64 = 1e-7;
/// Largest angle (degrees) between the normals in one element without a note. Four elements
/// in 90° give up to about 40°.
const MOST_TURN: f64 = 45.0;

/// The note when tight bends got fewer elements than the rule asks for.
pub const COARSE_BENDS_NOTE: &str = "The mesh is coarse at the tightest bends of this shell, so \
     the stress there is less exact. Add a mesh control on those faces for better accuracy.";
/// The note on elements with 3 nodes on curved sheets.
pub const FLAT_ELEMENTS_NOTE: &str = "Draft elements are flat, which is not exact enough for the \
     curved faces of this thin sheet: movement and stress there can be far off. Use high-quality \
     elements.";
/// The note when a sheet cannot have one side on top.
pub const ONE_SIDED_NOTE: &str = "The surfaces of this shell run into each other with their top \
     and bottom swapped, so the top changes sides somewhere. Use the higher value of the two \
     sides.";

/// The note on the tip of a cone.
pub const TIP_NOTE: &str = "The sheet comes to a point, where it is not a thin sheet any more. The \
     stress within about one thickness of the tip is not exact.";

/// The note when three or more sheets meet at an edge and none runs on into another.
pub const UNCLEAR_SIDES_NOTE: &str = "Three or more surfaces of this shell meet at an edge and none \
     runs straight on into another. Top and bottom can therefore be different sides on each of them. \
     Use the higher value of the two sides.";
/// The note when a bend is tighter than a shell can follow.
pub const TIGHT_BENDS_NOTE: &str = "The inside radius of a bend is less than half the thickness of \
     the sheet. A shell does not give the real stress inside such a bend; movement and the stress \
     away from it are right. Use a solid if the stress in the bend matters.";

/// The note about a very large mesh.
/// Added to the notes when Gmsh cannot make elements as small as wanted.
pub const LONG_AND_THIN_NOTE: &str = "A face of this shell is so long that it cannot get elements \
     as small as asked for all along it. The smallest elements are larger now.";

fn large_mesh_note(elements: usize) -> String {
    format!(
        "The mesh of this shell has {elements} elements, many more than a shell usually needs, so the \
         run takes long. If the size or a mesh control is finer than you need, make it larger."
    )
}

/// How fast Gmsh lets elements grow away from a fine edge: size per distance, measured on the
/// flat sides beside a bend.
const GROWTH: f64 = 0.15;

/// Gmsh element types: lines and triangles with 2 / 3 and 3 / 6 nodes.
const LINE: [i32; 2] = [1, 8];
const TRIANGLE: [i32; 2] = [2, 9];

/// Meshes a part calculated as a shell. Progress, Cancel, element sizes, `curvature` and mesh
/// controls work as in [`crate::mesh_part`]; [`MeshSettings::draft_shells`] says whether the
/// triangles have 3 nodes instead of 6. The part's faces and edges are in `face_tris` and
/// `edge_lines` too, for loads and fixtures.
pub fn mesh_shell(
    part: &Part,
    settings: &MeshSettings,
    sizes: Option<&SizeField>,
    control: &RunControl,
) -> Result<FeMesh, MeshError> {
    mesh_held_shell(part, settings, &[], sizes, control)
}

/// [`mesh_shell`] with the edges that something in the study holds (those of other parts are left out):
/// see the `held` module.
pub(crate) fn mesh_held_shell(
    part: &Part,
    settings: &MeshSettings,
    held: &[HeldSheet],
    sizes: Option<&SizeField>,
    control: &RunControl,
) -> Result<FeMesh, MeshError> {
    let held: Vec<HeldSheet> = held.iter().filter(|h| h.part == part.id).cloned().collect();
    check_cancel(control)?;
    set_progress(control, 0.0);
    check_settings(settings)?;
    let Some(shell) = &part.shell else {
        return Err(MeshError::Input(format!(
            "Part '{}' is not calculated as a shell.",
            part.name
        )));
    };
    if let Some(why) = simplesim_core::shell::problems(part).into_iter().next() {
        return Err(MeshError::Input(why));
    }
    let ext = cad_extension(&part.step.file_name, &part.step.bytes)?;
    let file = TempFile::write(&ext, &part.step.bytes)?;
    let attempt = |along: Option<f64>| {
        read_logged(|s| {
            let opened = open_shell(s, file.path(), part, shell)?;
            check_cancel(control)?;
            set_progress(control, 0.1);
            let floor = match along {
                Some(n) => Some(longest_curve(s)? / n),
                None => None,
            };
            let extra = (&held[..], sizes, floor);
            mesh_opened(s, part, shell, opened, settings, extra, control)
        })
    };
    // An error leaves Gmsh locked; `read_logged` then starts it afresh.
    let mut made = attempt(None);
    for along in MOST_ALONG {
        if !matches!(&made, Err(MeshError::Gmsh(m)) if m.contains("Identical points")) {
            break;
        }
        made = attempt(Some(along));
    }
    let mesh = made?;
    check_cancel(control)?;
    mesh.validate().map_err(MeshError::Gmsh)?;
    control.update(|p| {
        p.stage = Stage::Meshing;
        p.fraction = MESHING_SHARE;
        p.nodes = Some(mesh.nodes.len());
        p.elements = Some(mesh.element_count());
    });
    Ok(mesh)
}

/// How many elements to allow along the longest curve when Gmsh cannot mesh a face. While it finds
/// the triangles it moves the points a little at random, so that no two are at the same place. On
/// Windows the random numbers have only 32 768 steps, too few for a tube with more than about 4 000
/// elements along it, whatever `Mesh.RandomFactor` and `Mesh.RandomSeed` are ("Identical points").
/// Linux has 2^31 steps and does not come here.
const MOST_ALONG: [f64; 3] = [4000.0, 2500.0, 1500.0];

fn longest_curve(s: &mut Session) -> Result<f64, MeshError> {
    let mut longest = 0.0_f64;
    for (dim, tag) in s.entities(1)? {
        longest = longest.max(s.occ_mass(dim, tag)?);
    }
    Ok(longest)
}

/// The faces of a shell in the open model.
struct Opened {
    /// Every face in the model with its tag, in order of the face numbers. Of a surface file
    /// also those left out of the shell, as they have a say in which side is the top.
    faces: Vec<(FaceId, i32)>,
    /// The curves on the border of the shell's faces.
    edges: Vec<(PartEdgeId, i32)>,
    /// +1 or −1 for each face: whether Gmsh's normals point out of the solid. `None` for
    /// surfaces.
    outward: Option<Vec<f64>>,
}

fn open_shell(
    s: &mut Session,
    path: &std::path::Path,
    part: &Part,
    shell: &Shell,
) -> Result<Opened, MeshError> {
    let border = |s: &mut Session, faces: &[(FaceId, i32)]| -> Result<BTreeSet<i32>, MeshError> {
        let mut out = BTreeSet::new();
        for (id, t) in faces {
            if shell.face(*id).is_some() {
                out.extend(s.boundary(2, *t, false)?.iter().map(|(_, c)| c.abs()));
            }
        }
        Ok(out)
    };
    let (faces, all_edges, outward) = match shell.source {
        ShellSource::SurfaceFile => {
            let found = open_surface_part(s, path, part)?;
            (found.faces, Some(found.edges), None)
        }
        ShellSource::SolidFaces => {
            let volumes = open_part_file(s, path, part)?;
            let [(_, volume)] = volumes.as_slice() else {
                return Err(MeshError::Input(format!(
                    "Part '{}' is not one solid body. Replace the CAD file.",
                    part.name
                )));
            };
            let on_solid: BTreeSet<i32> = (s.boundary(3, *volume, false)?.iter())
                .map(|(_, t)| t.abs())
                .collect();
            let (lo, hi) = s.bounding_box(3, *volume)?;
            let diagonal = norm(sub(hi, lo));
            let mut faces = Vec::new();
            let mut outward = Vec::new();
            for f in &shell.faces {
                let tag = f.face.0 as i32;
                if !on_solid.contains(&tag) {
                    return Err(MeshError::Input(format!(
                        "Part '{}' has no face {} in its CAD file. Replace the CAD file.",
                        part.name, f.face.0
                    )));
                }
                faces.push((f.face, tag));
                outward.push(outward_sign(s, *volume, tag, diagonal)?);
            }
            // The rest of the solid would only cost time.
            let rest: Vec<(i32, i32)> = (s.entities(2)?.into_iter())
                .filter(|(_, t)| !faces.iter().any(|(_, x)| x == t))
                .collect();
            let solids = s.entities(3)?;
            s.occ_remove(&solids, false)?;
            if !rest.is_empty() {
                s.occ_remove(&rest, true)?;
            }
            s.occ_synchronize()?;
            (faces, None, Some(outward))
        }
    };
    let on_border = border(s, &faces)?;
    let edges = match all_edges {
        Some(edges) => (edges.into_iter())
            .filter(|(_, t)| on_border.contains(t))
            .collect(),
        None => (on_border.into_iter())
            .map(|t| (PartEdgeId(t as u32), t))
            .collect(),
    };
    Ok(Opened {
        faces,
        edges,
        outward,
    })
}

/// The smallest radius (mm) at places all over a face, with the area that each stands for,
/// from how fast the normals turn over a grid; nothing for a flat face. And whether the face
/// turns by more than about 100°, like a tube.
fn radii(s: &mut Session, tag: i32) -> Result<(Vec<(f64, f64)>, bool), MeshError> {
    if s.entity_type(2, tag)? == "Plane" {
        return Ok((Vec::new(), false));
    }
    const N: usize = 12;
    let (lo, hi) = s.parametrization_bounds(tag)?;
    let at = |k: usize, i: usize| lo[k] + (hi[k] - lo[k]) * (i as f64 + 0.5) / N as f64;
    let uv: Vec<[f64; 2]> = (0..N * N).map(|c| [at(0, c / N), at(1, c % N)]).collect();
    let points = s.surface_points(tag, &uv)?;
    let normals = s.normals(tag, &uv)?;
    let stretch = s.surface_stretch(tag, &uv)?;
    let area = s.occ_mass(2, tag)?;
    let all: f64 = stretch.iter().sum();
    let mut out = Vec::with_capacity(N * N);
    for c in 0..N * N {
        let mut most = 0.0_f64;
        for next in [(c % N + 1 < N).then_some(c + 1), Some(c + N)] {
            if let Some(d) = next.filter(|d| *d < N * N)
                && let (Some(m), Some(n)) = (unit(normals[c]), unit(normals[d]))
            {
                let far = norm(sub(points[d], points[c]));
                if far > 0.0 {
                    most = most.max(norm(sub(n, m)) / far);
                }
            }
        }
        out.push((area * stretch[c] / all, 1.0 / most));
    }
    let normals: Vec<V> = normals.into_iter().filter_map(unit).collect();
    let far = |n: &V| normals.iter().any(|m| dot(*m, *n) < -0.17);
    let round = normals.iter().any(far);
    Ok((out, round))
}

/// The smallest radius (mm) with which an edge turns within a face, like that of a hole;
/// infinite for a straight edge, and for one that only follows the bend of its face.
fn radius_in_face(s: &mut Session, face: i32, curve: i32) -> Result<f64, MeshError> {
    const N: usize = 48;
    if s.entity_type(1, curve)? == "Line" || s.occ_mass(1, curve)? <= NO_LENGTH {
        return Ok(f64::INFINITY);
    }
    let (a, b) = s.curve_bounds(curve)?;
    let t: Vec<f64> = (0..=N).map(|i| a + (b - a) * i as f64 / N as f64).collect();
    let points = s.curve_points(curve, &t)?;
    let along = s.curve_directions(curve, &t)?;
    let normals = normals_at(s, face, &points)?;
    let mut most = 0.0_f64;
    for i in 0..N {
        let far = norm(sub(points[i + 1], points[i]));
        if let (Some(m), Some(n), Some(up), true) =
            (unit(along[i]), unit(along[i + 1]), normals[i], far > 0.0)
        {
            most = most.max(dot(cross(m, n), up).abs() / far);
        }
    }
    // Only round-off from an edge along the bend.
    let slight = 1e-3 / s.occ_mass(1, curve)?;
    Ok(if most > slight {
        1.0 / most
    } else {
        f64::INFINITY
    })
}

/// The element sizes of a shell (mm).
struct Sizes {
    largest: f64,
    least: f64,
    /// Tight bends get less than asked.
    coarse: bool,
    /// The most elements, when the size is automatic.
    most: Option<f64>,
    /// The smallest size never gets larger than this: a tube needs some elements round it.
    round: f64,
    /// The sizes that the curves ask for: the dimension, the entity and the size.
    wanted: Vec<(i32, i32, f64)>,
}

impl Sizes {
    /// A larger smallest size, for fewer elements; `None` when it cannot be larger.
    fn coarser(&self, least: f64, by: f64) -> Option<f64> {
        let next = (least * by).min(self.largest).min(self.round);
        (next > least).then_some(next)
    }
}

/// The radius that no more than a tenth of a face is below; `None` for a flat face.
fn usual_radius(cells: &[(f64, f64)]) -> Option<f64> {
    let mut sorted = cells.to_vec();
    sorted.sort_by(|a, b| a.1.total_cmp(&b.1));
    let tenth = sorted.iter().map(|x| x.0).sum::<f64>() / 10.0;
    let mut below = 0.0;
    let at = sorted.iter().find(|x| {
        below += x.0;
        below >= tenth
    })?;
    at.1.is_finite().then_some(at.1)
}

/// The element sizes without the user's controls: those have sizes of their own.
fn element_sizes(
    s: &mut Session,
    settings: &MeshSettings,
    shell: &Shell,
    opened: &Opened,
    curvature: u32,
) -> Result<Sizes, MeshError> {
    let tags: Vec<i32> = opened.faces.iter().map(|(_, t)| *t).collect();
    let (lo, hi) = box_of(s, 2, &tags)?;
    let diagonal = norm(sub(hi, lo));
    if !(diagonal > 0.0 && diagonal.is_finite()) {
        return Err(MeshError::Input("The shell has no size.".into()));
    }
    let size = match settings.size {
        MeshSize::Auto => auto_size(diagonal),
        MeshSize::Value { size } => size,
    };
    if settings.min_size.is_some() {
        return Ok(Sizes {
            largest: size,
            least: controls::effective_min_size(settings, size),
            coarse: false,
            most: None,
            round: f64::INFINITY,
            wanted: Vec::new(),
        });
    }
    // As fine as the curves ask for, unless that takes too many elements. Not finer: at the
    // tip of a cone Gmsh would go on for ever.
    let mut least = size;
    let mut round = f64::INFINITY;
    let mut asked = Vec::new();
    let mut curved = Vec::new();
    // Lengths along which the mesh gets coarser from this size on.
    let mut graded = Vec::new();
    if curvature > 0 {
        let wanted = |radius: f64| std::f64::consts::TAU * radius / f64::from(curvature);
        for (id, t) in &opened.faces {
            let thickness = shell.face(*id).and_then(ShellFace::thickness);
            let floor = LEAST_ON_BENDS * thickness.unwrap_or(0.0);
            let mut finest = size;
            let (cells, is_round) = radii(s, *t)?;
            if is_round {
                let radius = cells.iter().map(|x| x.1).fold(f64::INFINITY, f64::min);
                round = round.min(radius);
            }
            if let Some(h) = usual_radius(&cells).map(wanted) {
                asked.push((2, *t, h.max(floor)));
            }
            for (area, radius) in cells {
                let h = wanted(radius).max(floor).min(size);
                least = least.min((0.5 * h).max(floor));
                finest = finest.min(h);
                curved.push((area, h));
            }
            for (_, c) in s.boundary(2, *t, false)? {
                let c = c.abs();
                let length = s.occ_mass(1, c)?;
                let h = wanted(radius_in_face(s, *t, c)?);
                if h < size {
                    asked.push((1, c, h));
                }
                least = least.min(0.5 * h);
                if finest < size {
                    graded.push((length, finest));
                }
            }
        }
    }
    least = least.max(1e-3 * size);
    // An equilateral triangle with side h has the area √3/4 h². Beside a line of length L with
    // the size h, growing by GROWTH times the distance, there are L / (√3/4 GROWTH h).
    let count = |least: f64| -> f64 {
        let on = |(area, h): &(f64, f64)| area / (0.433 * h.max(least).powi(2));
        let beside = |(length, h): &(f64, f64)| length / (0.433 * GROWTH * h.max(least));
        curved.iter().map(on).sum::<f64>() + graded.iter().map(beside).sum::<f64>()
    };
    let mut coarse = false;
    let mut limit = None;
    if settings.size == MeshSize::Auto {
        let most = MOST_ELEMENTS.max(2.0 * count(size));
        limit = Some(most);
        if count(least) > most {
            coarse = true;
            let (mut a, mut b) = (least, size);
            for _ in 0..40 {
                let m = (a * b).sqrt();
                if count(m) > most {
                    a = m;
                } else {
                    b = m;
                }
            }
            least = b;
        }
    }
    Ok(Sizes {
        largest: size,
        least: least.min(round),
        coarse,
        most: limit,
        round,
        wanted: asked,
    })
}

fn mesh_opened(
    s: &mut Session,
    part: &Part,
    shell: &Shell,
    opened: Opened,
    settings: &MeshSettings,
    (held, adaptive, floor): (&[HeldSheet], Option<&SizeField>, Option<f64>),
    control: &RunControl,
) -> Result<FeMesh, MeshError> {
    let six = !settings.draft_shells;
    let mut notes: Vec<String> = Vec::new();
    let curvature = settings.curvature.unwrap_or(SHELL_CURVATURE);
    let sizes = element_sizes(s, settings, shell, &opened, curvature)?;
    // The smallest size that Gmsh can do, after it failed with smaller ones.
    let floor = floor.unwrap_or(0.0);
    let (size, mut coarse) = (sizes.largest.max(floor), sizes.coarse);
    let mut min_size = sizes.least.max(floor);
    let per = if six { 6 } else { 3 };
    let element = TRIANGLE[usize::from(six)];
    let count = |s: &mut Session| -> Result<f64, MeshError> {
        let mut nodes = 0;
        for t in &opened.faces {
            nodes += s.element_nodes(element, t.1)?.len();
        }
        Ok((nodes / per) as f64)
    };
    set_options(s, size, min_size, curvature, six)?;
    // `halfway` puts the nodes on the edges where they belong.
    s.set_number("Mesh.HighOrderOptimize", 0.0)?;
    check_cancel(control)?;
    let has_controls = !settings.controls.is_empty();
    let (bands, in_bands) =
        held::add_bands(s, shell, &opened.faces, &opened.edges, held, settings, size)?;
    let has_fields = has_controls || adaptive.is_some() || !bands.is_empty();
    // With controls, a mesh without them shows how fine the bends can be: the limit is for what
    // the user did not ask for. The same with the sizes of an adaptive pass, so that the bends stay as
    // they are in the first one.
    if !has_fields || sizes.most.is_some() {
        s.generate(2, &mut notes)?;
    }
    if let Some(most) = sizes.most {
        // The count before was an estimate.
        for _ in 0..4 {
            check_cancel(control)?;
            let more = count(s)? / most;
            if more <= 1.1 {
                break;
            }
            let Some(next) = sizes.coarser(min_size, more.max(1.3)) else {
                break;
            };
            coarse = true;
            min_size = next.max(floor);
            s.set_number("Mesh.MeshSizeMin", min_size)?;
            s.generate(1, &mut notes)?;
            s.generate(2, &mut notes)?;
        }
    }
    if has_fields {
        // Where little happens the elements of a pass may be a little larger than in the first.
        let size = adaptive.map_or(size, |f| size * f.coarsest.max(1.0));
        s.set_number("Mesh.MeshSizeMax", size)?;
        let mut fields = bands;
        let mut asked = in_bands;
        if let Some(sizes) = adaptive {
            let own = crate::shell_adaptive::add_sizes(s, sizes, part.id)?;
            let (field, smallest) = own.ok_or_else(|| {
                MeshError::Gmsh("the element sizes do not belong to this shell".into())
            })?;
            fields.push(field);
            asked = asked.min(smallest);
        }
        let surfaces: Vec<(FaceId, Vec<i32>)> = (opened.faces.iter())
            .map(|(id, t)| (*id, vec![*t]))
            .collect();
        let scope = controls::Scope::Volume {
            part: part.id,
            surfaces,
        };
        let finest = (settings.controls.iter().map(|c| c.size))
            .filter(|x| *x > 0.0)
            .fold(min_size.min(asked), f64::min);
        let least = if settings.min_size.is_some() {
            min_size
        } else {
            finest
        };
        fields.extend(controls::add_fields(
            s,
            &scope,
            &settings.controls,
            size,
            least,
            &mut notes,
        )?);
        if least < min_size {
            // Gmsh has one smallest size for all. So that the bends do not get the size of a finer
            // control, their sizes are given one by one here.
            s.set_number("Mesh.MeshSizeFromCurvature", 0.0)?;
            s.set_number("Mesh.MeshSizeMin", least.max(floor))?;
            for (dim, tag, h) in &sizes.wanted {
                fields.push(controls::add_constant(
                    s,
                    *dim,
                    *tag,
                    h.max(min_size),
                    size,
                )?);
            }
        }
        // The distance to a face is worked out from points on it, which are far apart on a long
        // narrow one. So the face itself gets the size directly too.
        for c in settings.controls.iter().filter(|c| c.size < size) {
            let simplesim_core::MeshRegion::Target {
                target: simplesim_core::Target::Faces { faces, .. },
            } = &c.region
            else {
                continue;
            };
            for (_, t) in opened.faces.iter().filter(|(id, _)| faces.contains(id)) {
                fields.push(controls::add_constant(s, 2, *t, c.size.max(least), size)?);
            }
        }
        // Gmsh takes the sizes on the border of a face all the way across it. Fine edges would then make
        // the whole face fine. With fields the sizes grow away from fine lines, as fast as elsewhere.
        fields.extend(grow_from_curves(s, &sizes.wanted, min_size, size)?);
        s.set_number("Mesh.MeshSizeExtendFromBoundary", 0.0)?;
        controls::set_background(s, &fields)?;
        check_cancel(control)?;
        s.generate(1, &mut notes)?;
        s.generate(2, &mut notes)?;
    }
    let elements = count(s)?;
    // The user does not choose the size of an adaptive pass.
    if elements > 2.0 * MOST_ELEMENTS && adaptive.is_none() {
        notes.push(large_mesh_note(elements as usize));
    }
    if floor > 0.0 {
        match notes.last_mut().filter(|_| elements > 2.0 * MOST_ELEMENTS) {
            Some(note) => {
                note.push(' ');
                note.push_str(LONG_AND_THIN_NOTE);
            }
            None => notes.push(LONG_AND_THIN_NOTE.into()),
        }
    }
    check_cancel(control)?;
    set_progress(control, 0.7);

    let (node_tags, coords) = s.nodes()?;
    let mut xyz: HashMap<usize, Point> = node_tags.into_iter().zip(coords).collect();
    let mut raw: Vec<Vec<Vec<usize>>> = Vec::with_capacity(opened.faces.len());
    for (id, tag) in &opened.faces {
        let nodes = s.element_nodes(element, *tag)?;
        if nodes.is_empty() {
            return Err(MeshError::Gmsh(format!("face {} got no elements", id.0)));
        }
        raw.push(nodes.chunks_exact(per).map(<[usize]>::to_vec).collect());
    }
    let mut lines: Vec<(PartEdgeId, i32, Vec<Vec<usize>>)> = Vec::new();
    for (id, tag) in &opened.edges {
        let nodes = s.element_nodes(LINE[usize::from(six)], *tag)?;
        let n = if six { 3 } else { 2 };
        lines.push((
            *id,
            *tag,
            nodes.chunks_exact(n).map(<[usize]>::to_vec).collect(),
        ));
    }
    if six {
        halfway(s, &opened.faces, &raw, &lines, &mut xyz)?;
    }
    let (one_sided, unclear) = turn_over(s, &opened, &mut raw, &xyz)?;
    if one_sided || unclear {
        let note = if one_sided {
            ONE_SIDED_NOTE
        } else {
            UNCLEAR_SIDES_NOTE
        };
        // Then the middle of the sheet would jump from one side of the surface to the other.
        if (shell.faces.iter()).any(|f| shell.position(f) != SurfacePosition::Middle) {
            return Err(MeshError::Input(format!(
                "Part '{}': the top or bottom of a sheet cannot be told here, so its surfaces must \
                 be the middle of the sheet. {note}",
                part.name
            )));
        }
        notes.push(note.to_owned());
    }
    let mut mesh = build(s, part, shell, &opened.faces, &raw, &lines, &xyz)?;
    // Where the limit made bends coarse, clearly more than the usual turn counts.
    let turn = if coarse && curvature > 0 {
        (1.8 * 360.0 / f64::from(curvature)).min(MOST_TURN)
    } else {
        MOST_TURN
    };
    check_shape(&mesh, part, turn, &mut notes)?;
    if settings.adaptive.is_some() {
        let (angles, unread) = crate::shell_adaptive::angles(s, &mesh, &opened.edges);
        mesh.cad_angles = angles;
        if unread {
            notes.push(crate::angles::UNREAD_NOTE.to_owned());
        }
    }
    mesh.notes = notes;
    Ok(mesh)
}

/// Fields with sizes that grow away from the curves in `wanted` and the borders of its faces.
fn grow_from_curves(
    s: &mut Session,
    wanted: &[(i32, i32, f64)],
    least: f64,
    size: f64,
) -> Result<Vec<f64>, MeshError> {
    let mut at: BTreeMap<i32, f64> = BTreeMap::new();
    for (dim, tag, h) in wanted {
        let h = h.max(least);
        if h >= size {
            continue;
        }
        let curves = match dim {
            1 => vec![*tag],
            _ => (s.boundary(2, *tag, false)?.iter())
                .map(|c| c.1.abs())
                .collect(),
        };
        for c in curves {
            let to = at.entry(c).or_insert(h);
            *to = to.min(h);
        }
    }
    // One field for all with about the same size.
    let mut alike: BTreeMap<i64, (f64, Vec<(i32, f64)>)> = BTreeMap::new();
    for (c, h) in at {
        let length = s.occ_mass(1, c)?;
        let to = alike.entry((h.ln() / 1.1_f64.ln()).floor() as i64);
        let to = to.or_insert((h, Vec::new()));
        to.0 = to.0.min(h);
        to.1.push((c, length));
    }
    (alike.values())
        .map(|(h, curves)| controls::add_growing(s, curves, *h, size))
        .collect()
}

/// Swaps two corners of a triangle, with the nodes on its edges.
fn swap_corners(t: &mut [usize]) {
    t.swap(1, 2);
    if t.len() == 6 {
        t.swap(3, 5);
    }
}

/// Turns the triangles so that their corners run anticlockwise seen from the top. Says
/// whether a sheet has no one top side, and whether sides are unclear where sheets meet.
fn turn_over(
    s: &mut Session,
    opened: &Opened,
    raw: &mut [Vec<Vec<usize>>],
    xyz: &HashMap<usize, Point>,
) -> Result<(bool, bool), MeshError> {
    let at = |n: usize| xyz.get(&n).copied().unwrap_or_default();
    let Some(outward) = &opened.outward else {
        let corners: Vec<Vec<[usize; 3]>> = (raw.iter())
            .map(|tris| tris.iter().map(|t| [t[0], t[1], t[2]]).collect())
            .collect();
        let sides = consistent(&corners, at);
        for (tris, _) in raw.iter_mut().zip(&sides.turn).filter(|(_, turn)| **turn) {
            tris.iter_mut().for_each(|t| swap_corners(t));
        }
        return Ok((sides.one_sided, sides.unclear));
    };
    for (((_, tag), sign), tris) in opened.faces.iter().zip(outward).zip(raw) {
        if normal_sign(s, *tag, tris, xyz)? != *sign {
            tris.iter_mut().for_each(|t| swap_corners(t));
        }
    }
    Ok((false, false))
}

/// +1 when Gmsh's normals of a face point to the side from which its triangles run
/// anticlockwise, −1 when they point to the other one.
fn normal_sign(
    s: &mut Session,
    tag: i32,
    tris: &[Vec<usize>],
    xyz: &HashMap<usize, Point>,
) -> Result<f64, MeshError> {
    let at = |n: usize| xyz.get(&n).copied().unwrap_or_default();
    let step = (tris.len() / 50).max(1);
    let some: Vec<[V; 3]> = (tris.iter().step_by(step))
        .map(|t| [at(t[0]), at(t[1]), at(t[2])])
        .collect();
    let middles: Vec<V> = (some.iter())
        .map(|[a, b, c]| scale(add(add(*a, *b), *c), 1.0 / 3.0))
        .collect();
    let on = s.closest_on_surface(tag, &middles)?;
    let normals = normals_at(s, tag, &on)?;
    let sum: f64 = (some.iter().zip(normals))
        .filter_map(|([a, b, c], n)| {
            let facet = unit(cross(sub(*b, *a), sub(*c, *a)))?;
            Some(dot(facet, n?))
        })
        .sum();
    Ok(if sum < 0.0 { -1.0 } else { 1.0 })
}

/// Where a point between two corners goes: on the CAD shape, as far from one as from the
/// other. `nearest` gives the nearest points on the shape.
fn even_out(
    ends: &[(V, V)],
    mut nearest: impl FnMut(&[V]) -> Result<Vec<V>, MeshError>,
) -> Result<Vec<V>, MeshError> {
    let mut at: Vec<V> = (ends.iter())
        .map(|(a, b)| scale(add(*a, *b), 0.5))
        .collect();
    let mut on = nearest(&at)?;
    // Each round moves the start along the chord by how far the found point is off. The error
    // gets smaller by about the square of the angle that the edge spans each time.
    for _ in 0..20 {
        let mut worst = 0.0_f64;
        for (((a, b), at), on) in ends.iter().zip(&mut at).zip(&on) {
            let chord = sub(*b, *a);
            let length = norm(chord);
            if length > 0.0 {
                let off = slip(*a, *b, *on);
                worst = worst.max(off.abs());
                *at = sub(*at, scale(chord, off));
            }
        }
        if worst <= 0.01 * SLIP {
            break;
        }
        on = nearest(&at)?;
    }
    Ok(on)
}

/// How far a point between `a` and `b` is from halfway, towards `b`, as a share of the
/// distance of `a` and `b`: half the difference of its distances to both.
fn slip(a: V, b: V, p: V) -> f64 {
    let length = norm(sub(b, a));
    (norm(sub(p, a)) - norm(sub(p, b))) / (2.0 * length)
}

/// Puts every node between two corners halfway along the arc between them.
fn halfway(
    s: &mut Session,
    faces: &[(FaceId, i32)],
    raw: &[Vec<Vec<usize>>],
    lines: &[(PartEdgeId, i32, Vec<Vec<usize>>)],
    xyz: &mut HashMap<usize, Point>,
) -> Result<(), MeshError> {
    let mut done: BTreeSet<usize> = BTreeSet::new();
    let missing = || MeshError::Gmsh("Gmsh gave no position for a node".into());
    let mut put = |s: &mut Session,
                   xyz: &mut HashMap<usize, Point>,
                   list: Vec<[usize; 3]>,
                   dim: i32,
                   tag: i32|
     -> Result<(), MeshError> {
        let list: Vec<[usize; 3]> = list
            .into_iter()
            .filter(|[_, _, m]| done.insert(*m))
            .collect();
        if list.is_empty() {
            return Ok(());
        }
        let ends = (list.iter())
            .map(|[a, b, _]| Some((*xyz.get(a)?, *xyz.get(b)?)))
            .collect::<Option<Vec<(V, V)>>>()
            .ok_or_else(missing)?;
        let straight = if dim == 1 { "Line" } else { "Plane" };
        let found = if s.entity_type(dim, tag)? == straight {
            (ends.iter())
                .map(|(a, b)| scale(add(*a, *b), 0.5))
                .collect()
        } else {
            even_out(&ends, |p| {
                if dim == 1 {
                    let on = s.closest_on_curve(tag, p)?;
                    Ok(on.into_iter().map(|(_, x)| x).collect())
                } else {
                    s.closest_on_surface(tag, p)
                }
            })?
        };
        for (([_, _, m], (a, b)), p) in list.iter().zip(&ends).zip(found) {
            // A point that is not between its corners was not found on the right piece.
            let length = norm(sub(*b, *a));
            if !(slip(*a, *b, p).abs() <= SLIP && norm(sub(p, *a)) < length) {
                return Err(MeshError::Gmsh(
                    "a node of the shell could not be put on its CAD face".into(),
                ));
            }
            xyz.insert(*m, p);
        }
        Ok(())
    };
    // The CAD edges first: the faces on both sides share those nodes.
    for (_, tag, segments) in lines {
        let list = segments.iter().map(|l| [l[0], l[1], l[2]]).collect();
        put(s, xyz, list, 1, *tag)?;
    }
    for ((_, tag), tris) in faces.iter().zip(raw) {
        let edges = |t: &Vec<usize>| [[t[0], t[1], t[3]], [t[1], t[2], t[4]], [t[2], t[0], t[5]]];
        put(s, xyz, tris.iter().flat_map(edges).collect(), 2, *tag)?;
    }
    Ok(())
}

/// The points on the border of a face where an edge has no length: the tip of a cone, the pole
/// of a ball.
fn tips_of(s: &mut Session, tag: i32) -> Result<Vec<V>, MeshError> {
    let mut out = Vec::new();
    for (_, c) in s.boundary(2, tag, false)? {
        if s.occ_mass(1, c.abs())? <= NO_LENGTH {
            let (lo, hi) = s.bounding_box(1, c.abs())?;
            out.push(scale(add(lo, hi), 0.5));
        }
    }
    Ok(out)
}

/// The normals of a face at the nodes of its elements, on the side of its triangles. Where
/// the face has none (the tip of a cone, the pole of a ball), or a node is just outside it
/// (on the edge of a neighbour that was sewn to it over a gap), that a little way towards the
/// middle of the element.
fn element_normals(
    s: &mut Session,
    tag: i32,
    tris: &[Vec<usize>],
    xyz: &HashMap<usize, Point>,
) -> Result<Vec<Vec<V>>, MeshError> {
    let sign = normal_sign(s, tag, tris, xyz)?;
    let nodes: BTreeSet<usize> = tris.iter().flatten().copied().collect();
    let points: Vec<V> = (nodes.iter())
        .map(|n| xyz.get(n).copied().unwrap_or_default())
        .collect();
    let at: BTreeMap<usize, Option<V>> = (nodes.iter().copied())
        .zip(normals_at(s, tag, &points)?)
        .collect();
    let tips = tips_of(s, tag)?;
    let size = points.iter().flatten().fold(0.0_f64, |a, x| a.max(x.abs()));
    let at_tip = |p: V| (tips.iter()).any(|q| norm(sub(p, *q)) <= 1e-6 * (1.0 + size));
    let mut out = Vec::with_capacity(tris.len());
    for t in tris {
        let p = |i: usize| xyz.get(&t[i]).copied().unwrap_or_default();
        let facet = unit(cross(sub(p(1), p(0)), sub(p(2), p(0))));
        let middle = scale(add(add(p(0), p(1)), p(2)), 1.0 / 3.0);
        let mut own = Vec::with_capacity(t.len());
        for (i, node) in t.iter().enumerate() {
            let mut n = at.get(node).copied().flatten().map(|n| scale(n, sign));
            // At a tip the kernel may give one direction for all elements instead of none.
            let own_way = n.filter(|_| at_tip(p(i)));
            if own_way.is_some() {
                n = None;
            }
            for step in [1e-5, 1e-3, 1e-2] {
                if n.is_some_and(|n| facet.is_none_or(|f| dot(n, f) >= 0.3)) {
                    break;
                }
                let near = add(scale(p(i), 1.0 - step), scale(middle, step));
                let on = s.closest_on_surface(tag, &[near])?;
                let found = normals_at(s, tag, &on)?;
                n = found.first().copied().flatten().map(|n| scale(n, sign));
            }
            // The pole of a ball is no tip: the direction there is the same for all.
            if let (Some(a), Some(b)) = (own_way, n)
                && norm(sub(a, b)) < 1e-4
            {
                n = Some(a);
            }
            own.push(n.ok_or_else(|| {
                MeshError::Gmsh("the direction of a curved face could not be read".into())
            })?);
        }
        out.push(own);
    }
    Ok(out)
}

fn build(
    s: &mut Session,
    part: &Part,
    shell: &Shell,
    faces: &[(FaceId, i32)],
    raw: &[Vec<Vec<usize>>],
    lines: &[(PartEdgeId, i32, Vec<Vec<usize>>)],
    xyz: &HashMap<usize, Point>,
) -> Result<FeMesh, MeshError> {
    let chosen: Vec<usize> = (0..faces.len())
        .filter(|i| shell.face(faces[*i].0).is_some())
        .collect();
    // Numbered in the order of Gmsh's tags, so the result is always the same.
    let used: BTreeSet<usize> = (chosen.iter())
        .flat_map(|i| raw[*i].iter().flatten().copied())
        .collect();
    let index: HashMap<usize, usize> = used.iter().enumerate().map(|(i, t)| (*t, i)).collect();
    let mut mesh = FeMesh::default();
    for t in &used {
        let p = xyz.get(t).copied();
        let none = || MeshError::Gmsh(format!("Gmsh gave no position for node {t}"));
        mesh.nodes.push(p.ok_or_else(none)?);
    }
    let node = |t: usize| index.get(&t).copied().unwrap_or(usize::MAX);
    let mut out = ShellMesh::default();
    for i in chosen {
        let (id, tag) = faces[i];
        let Some(face) = shell.face(id) else { continue };
        let thickness = face.thickness().ok_or_else(|| {
            MeshError::Input(format!(
                "Face {} of part '{}' has no thickness.",
                id.0, part.name
            ))
        })?;
        let first = out.tris.len();
        let normals = element_normals(s, tag, &raw[i], xyz)?;
        for (t, n) in raw[i].iter().zip(normals) {
            out.tris.push([node(t[0]), node(t[1]), node(t[2])]);
            out.normals.push([n[0], n[1], n[2]]);
            if t.len() == 6 {
                out.tri_mid.push([node(t[3]), node(t[4]), node(t[5])]);
                out.mid_normals.push([n[3], n[4], n[5]]);
            }
        }
        mesh.face_tris.insert(id, out.tris[first..].to_vec());
        out.faces.push(ShellFaceMesh {
            face: id,
            elements: first..out.tris.len(),
            thickness,
            position: shell.position(face),
        });
    }
    for (id, _, segments) in lines {
        let list: Vec<[usize; 2]> = segments.iter().map(|l| [node(l[0]), node(l[1])]).collect();
        if !list.is_empty() {
            mesh.edge_lines.insert(*id, list);
        }
    }
    out.parts.push(ShellPartMesh {
        part: part.id,
        nodes: 0..mesh.nodes.len(),
        elements: 0..out.tris.len(),
    });
    mesh.shells = out;
    Ok(mesh)
}

/// Refuses sheets that fold over themselves and adds the notes about elements that are too
/// coarse for a curved sheet.
fn check_shape(
    mesh: &FeMesh,
    part: &Part,
    most_turn: f64,
    notes: &mut Vec<String>,
) -> Result<(), MeshError> {
    let shells = &mesh.shells;
    let mut flat = false;
    let mut coarse = false;
    let mut tip = false;
    let mut tight = false;
    for face in &shells.faces {
        let t = face.thickness;
        let middle = face.position.middle_offset(t);
        let mut folded = 0.0;
        let (mut face_tight, mut face_coarse) = (false, false);
        let tips = tip_nodes(shells, face.elements.clone());
        for e in face.elements.clone() {
            let nodes: Vec<V> = shells.nodes_of(e).iter().map(|n| mesh.nodes[*n]).collect();
            let normals = shells.normals_of(e);
            if folds_over(&nodes, &normals, [middle - t / 2.0, middle + t / 2.0]) {
                let (u, v) = (sub(nodes[1], nodes[0]), sub(nodes[2], nodes[0]));
                folded += norm(cross(u, v)) / 2.0;
            }
            let at_tip = shells.tris[e].iter().any(|n| tips.contains(n));
            for (i, j) in [(0, 1), (1, 2), (2, 0)] {
                let (m, n) = (normals[i], normals[j]);
                let turn = norm(cross(m, n)).atan2(dot(m, n));
                let along = sub(nodes[j], nodes[i]);
                let bend = dot(sub(n, m), along) / dot(along, along);
                // The radius of the middle of the sheet; the inside of the bend has half the
                // thickness less.
                let radius = (1.0 / bend + middle).abs();
                if tips.is_empty() && turn > 0.01 && radius < 0.999 * t {
                    face_tight = true;
                }
                face_coarse |= turn.to_degrees() > most_turn && !at_tip;
                // The rise of an arc over its chord: L²/8R, with R = L / angle.
                let rise = norm(sub(nodes[j], nodes[i])) * turn / 8.0;
                flat |= shells.tri_mid.is_empty() && rise > MOST_RISE * t;
            }
        }
        // At the tip of a cone the inside always folds over, on a spot as large as the sheet is
        // thick. Along a bend it is a whole strip.
        let spot = if tips.is_empty() {
            0.0
        } else {
            std::f64::consts::PI * t * t
        };
        if folded > spot {
            return Err(MeshError::Input(format!(
                "The sheet of face {} of part '{}' is thicker than the radius of its bend, so it \
                 would fold over itself. Type a smaller thickness, or keep the part a solid.",
                face.face.0, part.name
            )));
        }
        tip |= folded > 0.0;
        // Finer elements would not help in a bend that is no thin sheet.
        tight |= face_tight;
        coarse |= face_coarse && !face_tight;
    }
    if tight {
        notes.push(TIGHT_BENDS_NOTE.to_owned());
    }
    if tip {
        notes.push(TIP_NOTE.to_owned());
    }
    if flat {
        notes.push(FLAT_ELEMENTS_NOTE.to_owned());
    } else if coarse {
        notes.push(COARSE_BENDS_NOTE.to_owned());
    }
    Ok(())
}

/// The corners of the elements at the tip of a face: they have different normals there. The
/// sheet turns all the way round at that point, however small the elements are.
fn tip_nodes(shells: &ShellMesh, elements: std::ops::Range<usize>) -> BTreeSet<usize> {
    let mut first: HashMap<usize, V> = HashMap::new();
    let mut tips = BTreeSet::new();
    for e in elements.clone() {
        for (node, n) in shells.tris[e].iter().zip(&shells.normals[e]) {
            if norm(sub(*first.entry(*node).or_insert(*n), *n)) > 0.01 {
                tips.insert(*node);
            }
        }
    }
    (elements.map(|e| shells.tris[e]))
        .filter(|t| t.iter().any(|n| tips.contains(n)))
        .flatten()
        .collect()
}

/// Whether one side of the sheet, at `sides` along the normals, runs the other way than the
/// nodes: between two nodes, moving out by z changes the distance by z times the change of the
/// normal, so 1 + z/R must stay above zero. (On an arc with exact normals this is exact.) A
/// side whose radius is just zero, the sharp inner edge of a round corner, is allowed.
fn folds_over(nodes: &[V], normals: &[V], sides: [f64; 2]) -> bool {
    [(0, 1), (1, 2), (2, 0)].into_iter().any(|(i, j)| {
        let along = sub(nodes[j], nodes[i]);
        let bend = dot(sub(normals[j], normals[i]), along) / dot(along, along);
        sides.iter().any(|z| 1.0 + z * bend < -0.01)
    })
}

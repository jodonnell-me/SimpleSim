//! The loads and fixtures of the full study that act in the area of a fine model
//! (issue #355; owner decisions 2026-12-23, `docs/UI.md`, 0.9.5, sections 2 and 5).
//!
//! What lies outside the area acts through the movement of the cut faces, which the full
//! run found. What lies inside acts with the same force per area as in the full study.
//!
//! # Rules for loads
//! | Load | In the fine model |
//! |---|---|
//! | Pressure, force per area (numbers or equations, any coordinate system) | unchanged, on the faces that are left |
//! | Gravity, spinning | unchanged, on the piece; the spin axis is that of the whole part |
//! | Force, total over its faces | times (area inside) / (area of all its faces) |
//! | Force on each face | each face's own force times its own (area inside) / (whole area) |
//! | Torque | times J inside / J of all its faces, see below |
//! | Bearing, remote | unchanged when all of its faces are wholly inside; refused by name when only some of them or some of a face is |
//!
//! Anything with no face inside is left out, and said so. A 3D study has no loads on edges
//! or points (`Project::validate`); one that arrives here is refused as the solver does.
//!
//! **A force** F is spread as the uniform traction F / A over all its triangles together
//! (`loads::add_face_load`), so the part A' of the area carries F A' / A. The areas are those
//! of the CAD shape, so that flat element sides on round faces do not matter.
//!
//! **A torque** T about an axis is the traction T (a × r) / J with J = ∫ r² dA over all its
//! faces, so the part inside carries T J' / J: also exactly known at each point. J and J' are
//! worked out face by face as (area of the CAD shape) × (mean r² of the mesh). On a cylinder
//! round the torque's own axis the mean r² is its radius squared, exactly. On other faces the
//! mesh of the full run gives it, and its flat sides make it too small on faces with curved
//! borders: for a disc of N sides both the area and the mean r² are short by
//! δ = (2/3)(π/N)² (from the polygon's own area and polar moment, worked out by hand). So the
//! missing area tells the error, and a face whose mesh misses more than [`AREA_MISMATCH`] of
//! its area is refused: run the full study with a better mesh.
//!
//! # Rules for fixtures
//! Every kind is unchanged on what is left of its faces and edges: fixed, roller, hinge, set
//! movement and cylindrical fixtures say how each point moves, and an elastic support has a
//! stiffness **per area** (there is no total stiffness). A fixture reaches the fine model
//! only through faces and edges in it.
//!
//! # What must come from the whole part
//! * The axis of hinges, cylindrical fixtures and bearing loads, and a spin axis picked on a
//!   face or edge: from the CAD faces of the whole part (`SolveInput::part_faces`), never from
//!   the mesh. Face lists are left as they are, also with faces outside the area: the
//!   *first* face of a cylindrical fixture says which way its axis points, and so which way a
//!   given turn goes.
//! * The areas and J of a load's faces, above.
//! * The centre of mass of inertia relief, below.
//! * Material directions picked on a face, and coordinate systems, are stored as directions in
//!   the project, so the piece cannot change them.
//!
//! The normal of a roller is that of the piece's own triangles: the face is flat, so it is
//! the same.
//!
//! # A full run of a part without enough fixtures
//! **Inertia relief** adds the body force b = −ρ (a + α × (x − c)) (see `free_parts`). It is a
//! gravity of −a and a spin-up α about the line through the centre of mass c of the whole
//! part along α, with no speed: both are added here as ordinary loads, so it is exact. The
//! three hold points of such a run take next to no force; when they take more than their
//! limit, the fine model is refused.
//!
//! **Soft springs** pull on every node of the full run's mesh: forces that the fine model does
//! not have. Refused.

use crate::free_parts::mass_and_centre_3d;
use crate::loads::{EdgeMap, tri_nodes, tri_rule, tri_shape};
use crate::solve::{SolveError, SolveInput, connectivity, dot3, target_faces};
use simplesim_core::coords::{face_axis, same_line};
use simplesim_core::fine_results::{AreaItem, BoxSide, ItemId, ItemInArea};
use simplesim_core::run::{FeMesh, FreePartsUsed, INERTIA_SUPPORT_LIMIT, Point, bounds_of};
use simplesim_core::{
    Axis, Face, FaceId, FaceKind, Fixture, FixtureKind, ForceDirection, ForceDistribution, Load,
    LoadId, LoadKind, PartEdgeId, PartId, SpinAxis, Target, Vec3,
};
use std::collections::{BTreeMap, BTreeSet};

/// The largest relative difference between the area of a face in the CAD shape and in a mesh
/// with which a share of a torque is worked out (see the module notes): 0.25 %. The share is
/// then good to about 1 %.
pub const AREA_MISMATCH: f64 = 0.0025;

/// The id of the loads that stand for inertia relief: they are not loads of the project, whose
/// ids start at 1.
const INERTIA: LoadId = LoadId(0);

/// How much of a face of the part is in the piece.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FaceInArea {
    /// All of it.
    Whole,
    /// Some of it.
    Partly,
    /// Nothing: the fine mesh has no triangles for it.
    Outside,
}

/// A face of the part and its share in the piece.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FaceShare {
    /// Whole, partly or outside.
    pub place: FaceInArea,
    /// Its area inside (mm², from the CAD shape).
    pub area: f64,
    /// The area of the whole face (mm², likewise).
    pub whole_area: f64,
}

/// A face that the box cut through the part.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CutFace {
    /// Its id in the fine mesh's `face_tris`; not one of the part's.
    pub id: FaceId,
    /// The side of the box it lies on.
    pub side: BoxSide,
}

/// The piece of the part inside the box, meshed finely: what the solver needs of it.
#[derive(Debug, Clone, Copy)]
pub struct FinePiece<'a> {
    /// The mesh, of one 3D part. `face_tris` and `edge_lines` have the part's own ids for
    /// all that is left of the part, and the ids of `cut_faces`.
    pub mesh: &'a FeMesh,
    /// Every face the box cut through the part.
    pub cut_faces: &'a [CutFace],
    /// Every face of the part, also those outside.
    pub faces: &'a BTreeMap<FaceId, FaceShare>,
    /// The corner of the box with the lowest coordinates (mm), as it was used for the mesh.
    pub low: Point,
    /// Its opposite corner.
    pub high: Point,
}

/// The loads and fixtures of a fine model ([`loads_in_area`]).
#[derive(Debug, Clone, PartialEq)]
pub struct AreaSetup {
    /// The fixtures to solve with.
    pub fixtures: Vec<Fixture>,
    /// The loads to solve with. One load of the study can give several.
    pub loads: Vec<Load>,
    /// What became of every fixture and load that is switched on, fixtures first.
    pub items: Vec<AreaItem>,
    /// Everything that was changed, left out or added, in plain sentences.
    pub notes: Vec<String>,
}

fn refuse(text: String) -> SolveError {
    SolveError::NotSupported(text)
}

/// How many of a set of faces are in the piece.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Reach {
    All,
    Some,
    None,
}

impl FinePiece<'_> {
    /// The share of a face, checked against the mesh.
    fn share(&self, face: FaceId, name: &str) -> Result<FaceShare, SolveError> {
        let s = self.faces.get(&face).ok_or_else(|| {
            refuse(format!(
                "'{name}' is on face {}, which the part does not have. Pick its faces again.",
                face.0
            ))
        })?;
        let meshed = self
            .mesh
            .face_tris
            .get(&face)
            .is_some_and(|t| !t.is_empty());
        let sound = s.area.is_finite()
            && s.area >= 0.0
            && s.whole_area.is_finite()
            && s.whole_area > 0.0
            && s.area <= 1.01 * s.whole_area
            && meshed == (s.place != FaceInArea::Outside);
        if !sound {
            return Err(SolveError::Numerical(format!(
                "the fine mesh and the shape do not agree about face {}.",
                face.0
            )));
        }
        Ok(FaceShare {
            place: s.place,
            area: match s.place {
                FaceInArea::Whole => s.whole_area,
                FaceInArea::Partly => s.area.min(s.whole_area),
                FaceInArea::Outside => 0.0,
            },
            whole_area: s.whole_area,
        })
    }
}

fn reach(shares: &[(FaceId, FaceShare)]) -> Reach {
    let all = |p: FaceInArea| shares.iter().all(|(_, s)| s.place == p);
    if all(FaceInArea::Outside) {
        Reach::None
    } else if all(FaceInArea::Whole) {
        Reach::All
    } else {
        Reach::Some
    }
}

/// Works out the loads and fixtures that act on `piece`. `full` is the input of the full run:
/// its mesh, **all** the study's fixtures and loads (spin axes picked on edges already turned
/// into lines, as `run_study` does), the CAD faces of the **whole** part. `free_parts` says
/// how a part without enough fixtures was held in the full run (`SolveChecks::free_parts`).
///
/// Refused in plain English, all problems at once: see the module notes.
pub fn loads_in_area(
    full: &SolveInput,
    free_parts: Option<&FreePartsUsed>,
    piece: &FinePiece,
) -> Result<AreaSetup, SolveError> {
    let mut out = AreaSetup {
        fixtures: Vec::new(),
        loads: Vec::new(),
        items: Vec::new(),
        notes: Vec::new(),
    };
    let mut problems: Vec<String> = Vec::new();
    let mut keep = |r: Result<(), SolveError>| match r {
        Err(SolveError::NotSupported(why)) => {
            problems.push(why);
            Ok(())
        }
        other => other,
    };
    keep(add_inertia(full, free_parts, &mut out))?;
    for fx in full.fixtures.iter().filter(|f| !f.suppressed) {
        keep(add_fixture(full, piece, fx, &mut out))?;
    }
    for load in full.loads.iter().filter(|l| !l.suppressed) {
        keep(add_load(full, piece, load, &mut out))?;
    }
    if problems.is_empty() {
        Ok(out)
    } else {
        Err(refuse(problems.join(" ")))
    }
}

impl AreaSetup {
    fn tell(&mut self, id: ItemId, name: &str, what: ItemInArea, note: Option<String>) {
        self.notes.extend(note.clone());
        self.items.push(AreaItem {
            id,
            name: name.to_string(),
            what,
            note,
        });
    }
}

fn outside(what: &str, name: &str) -> String {
    format!(
        "{what} '{name}' is outside the area. It acts only through the movement of the cut faces."
    )
}

fn add_fixture(
    full: &SolveInput,
    piece: &FinePiece,
    fx: &Fixture,
    out: &mut AreaSetup,
) -> Result<(), SolveError> {
    // Whether the number of the fixture is one per area or per point, so that it holds
    // for a part of its faces too. A new kind must decide here.
    match &fx.kind {
        // Movements of each point.
        FixtureKind::Fixed
        | FixtureKind::Roller
        | FixtureKind::Hinge
        | FixtureKind::Displacement { .. }
        | FixtureKind::Cylindrical { .. } => {}
        // A stiffness per area (N/mm³).
        FixtureKind::Elastic {
            stiffness_per_area: _,
        } => {}
    }
    let mut fixture = fx.clone();
    let reach = match &fx.target {
        Target::Faces { .. } | Target::FaceGroup { .. } => {
            // The list keeps the faces outside (see the module notes); the solver skips
            // faces that its mesh does not have.
            let shares = shares_of(full, piece, &fx.target, &fx.name)?;
            reach(&shares)
        }
        Target::PartEdges { part, edges } => {
            let (kept, reach) = edges_in(full.mesh, piece.mesh, edges, &fx.name)?;
            // A support on an edge that the mesh lacks is an error in the solver.
            fixture.target = Target::PartEdges {
                part: *part,
                edges: kept,
            };
            reach
        }
        Target::Body | Target::Edges { .. } | Target::EdgeGroup { .. } => {
            return Err(refuse(format!(
                "'{}' is not set on faces or edges of a 3D part, so a fine model cannot use it.",
                fx.name
            )));
        }
    };
    let id = ItemId::Fixture(fx.id);
    match reach {
        Reach::None => out.tell(
            id,
            &fx.name,
            ItemInArea::Outside,
            Some(outside("Fixture", &fx.name)),
        ),
        Reach::All => {
            out.tell(id, &fx.name, ItemInArea::Whole, None);
            out.fixtures.push(fixture);
        }
        Reach::Some => {
            let note = format!(
                "Fixture '{}' is partly in the area. It holds the part of it that is inside, in \
                 the same way as in the full study.",
                fx.name
            );
            out.tell(id, &fx.name, ItemInArea::PartInArea, Some(note));
            out.fixtures.push(fixture);
        }
    }
    Ok(())
}

/// The faces of a target, each once, with their shares.
fn shares_of(
    full: &SolveInput,
    piece: &FinePiece,
    target: &Target,
    name: &str,
) -> Result<Vec<(FaceId, FaceShare)>, SolveError> {
    let faces: BTreeSet<FaceId> = target_faces(target, full.face_groups, name)?
        .into_iter()
        .collect();
    if faces.is_empty() {
        return Err(SolveError::EmptyTarget(name.to_string()));
    }
    faces
        .into_iter()
        .map(|f| Ok((f, piece.share(f, name)?)))
        .collect()
}

/// The edges that the fine mesh has, and how much of all of them that is. An edge is whole
/// when it ends at the same points in both meshes (a closed one: nowhere).
fn edges_in(
    full: &FeMesh,
    fine: &FeMesh,
    edges: &[PartEdgeId],
    name: &str,
) -> Result<(Vec<PartEdgeId>, Reach), SolveError> {
    let size = bounds_of(&full.nodes).map_or(1.0, |(lo, hi)| {
        (0..3).map(|k| hi[k] - lo[k]).fold(0.0, f64::max)
    });
    let ends = |mesh: &FeMesh, id: &PartEdgeId| -> Option<Vec<Point>> {
        let segments = mesh.edge_lines.get(id).filter(|l| !l.is_empty())?;
        let mut count: BTreeMap<usize, usize> = BTreeMap::new();
        for n in segments.iter().flatten() {
            *count.entry(*n).or_default() += 1;
        }
        let once = count.into_iter().filter(|(_, c)| *c == 1);
        Some(once.map(|(n, _)| mesh.nodes[n]).collect())
    };
    let near = |a: &Point, b: &Point| (0..3).all(|k| (a[k] - b[k]).abs() <= 1e-6 * size);
    let mut kept = Vec::new();
    let mut whole = 0;
    for id in edges {
        let before = ends(full, id).ok_or_else(|| {
            refuse(format!(
                "'{name}' is on edge {}, which the part does not have. Pick its edges again.",
                id.0
            ))
        })?;
        let Some(now) = ends(fine, id) else {
            continue;
        };
        kept.push(*id);
        let same =
            before.len() == now.len() && now.iter().all(|p| before.iter().any(|q| near(p, q)));
        whole += usize::from(same);
    }
    let reach = if kept.is_empty() {
        Reach::None
    } else if whole == edges.len() {
        Reach::All
    } else {
        Reach::Some
    };
    Ok((kept, reach))
}

fn add_load(
    full: &SolveInput,
    piece: &FinePiece,
    load: &Load,
    out: &mut AreaSetup,
) -> Result<(), SolveError> {
    let id = ItemId::Load(load.id);
    let name = &load.name;
    // Loads on the whole body need no faces.
    match &load.kind {
        LoadKind::Gravity { .. } | LoadKind::Centrifugal { .. } => {
            out.tell(id, name, ItemInArea::Whole, None);
            out.loads.push(load.clone());
            return Ok(());
        }
        LoadKind::Force { .. }
        | LoadKind::Pressure { .. }
        | LoadKind::ForcePerArea { .. }
        | LoadKind::Torque { .. }
        | LoadKind::Bearing { .. }
        | LoadKind::Remote { .. } => {}
    }
    let shares = shares_of(full, piece, &load.target, name)?;
    match reach(&shares) {
        Reach::None => {
            out.tell(id, name, ItemInArea::Outside, Some(outside("Load", name)));
            return Ok(());
        }
        Reach::All => {
            out.tell(id, name, ItemInArea::Whole, None);
            out.loads.push(load.clone());
            return Ok(());
        }
        Reach::Some => {}
    }
    match &load.kind {
        // A force per area: what is left of the faces carries the same.
        LoadKind::Pressure { .. } | LoadKind::ForcePerArea { .. } => {
            let note = format!(
                "Load '{name}' is partly in the area. It acts on the part of its faces that is \
                 inside, with the same pressure or force per area."
            );
            out.tell(id, name, ItemInArea::PartInArea, Some(note));
            out.loads.push(load.clone());
        }
        LoadKind::Force {
            direction,
            distribution,
        } => match distribution {
            ForceDistribution::Total => {
                let sum =
                    |of: fn(&FaceShare) -> f64| shares.iter().map(|(_, s)| of(s)).sum::<f64>();
                let share = sum(|s| s.area) / sum(|s| s.whole_area);
                let mut scaled = load.clone();
                scaled.kind = scaled_force(direction, *distribution, share);
                out.loads.push(scaled);
                let note = format!(
                    "Load '{name}': {} of the area of its faces is in the fine model, so {} of \
                     its force acts there (the same force per area).",
                    percent(share),
                    percent(share)
                );
                out.tell(id, name, ItemInArea::Scaled(share), Some(note));
            }
            ForceDistribution::PerFace => {
                // One load per face that is left: each has its own share.
                let part = part_of(full, &load.target);
                for (face, s) in shares
                    .iter()
                    .filter(|(_, s)| s.place != FaceInArea::Outside)
                {
                    let mut one = load.clone();
                    one.target = Target::Faces {
                        part,
                        faces: vec![*face],
                    };
                    one.kind = scaled_force(direction, *distribution, s.area / s.whole_area);
                    out.loads.push(one);
                }
                let share = shares
                    .iter()
                    .map(|(_, s)| s.area / s.whole_area)
                    .sum::<f64>()
                    / shares.len() as f64;
                let note = format!(
                    "Load '{name}' puts its force on each face. Each face carries the share of it \
                     that its area in the fine model has ({} of the force over all faces).",
                    percent(share)
                );
                out.tell(id, name, ItemInArea::Scaled(share), Some(note));
            }
        },
        LoadKind::Torque { value, axis } => {
            let share = torque_share(full, piece, name, &shares, axis)?;
            let mut scaled = load.clone();
            scaled.kind = LoadKind::Torque {
                value: value * share,
                axis: *axis,
            };
            out.loads.push(scaled);
            let note = format!(
                "Load '{name}': {} of its torque acts in the fine model, which is the share of \
                 the parts of its faces that are inside (the same force per area).",
                percent(share)
            );
            out.tell(id, name, ItemInArea::Scaled(share), Some(note));
        }
        LoadKind::Bearing { .. } => return Err(no_simple_force(name, "a bearing load")),
        LoadKind::Remote { .. } => return Err(no_simple_force(name, "a remote load")),
        LoadKind::Gravity { .. } | LoadKind::Centrifugal { .. } => {}
    }
    Ok(())
}

fn no_simple_force(name: &str, what: &str) -> SolveError {
    refuse(format!(
        "'{name}' is {what} with only a part of its faces in the area. Its force per area is \
         not known there. Make the area larger so that it holds all of these faces, or smaller \
         so that it holds none."
    ))
}

fn percent(share: f64) -> String {
    format!("{:.1} %", 100.0 * share)
}

fn part_of(full: &SolveInput, target: &Target) -> PartId {
    match target {
        Target::Faces { part, .. } | Target::PartEdges { part, .. } => *part,
        Target::FaceGroup { group } => (full.face_groups.iter())
            .find(|g| g.id == *group)
            .map_or(PartId(0), |g| g.part),
        Target::Body | Target::Edges { .. } | Target::EdgeGroup { .. } => PartId(0),
    }
}

fn scaled_force(direction: &ForceDirection, distribution: ForceDistribution, by: f64) -> LoadKind {
    LoadKind::Force {
        direction: match direction {
            ForceDirection::Vector { force, system } => ForceDirection::Vector {
                force: Vec3::new(by * force.x, by * force.y, by * force.z),
                system: *system,
            },
            ForceDirection::Normal { magnitude } => ForceDirection::Normal {
                magnitude: by * magnitude,
            },
        },
        distribution,
    }
}

/// J' / J of a torque (see the module notes).
fn torque_share(
    full: &SolveInput,
    piece: &FinePiece,
    name: &str,
    shares: &[(FaceId, FaceShare)],
    axis: &Axis,
) -> Result<f64, SolveError> {
    let direction = (axis.direction.normalized())
        .ok_or_else(|| refuse(format!("'{name}': the torque axis has no direction.")))?;
    let line = Axis {
        origin: axis.origin,
        direction,
    };
    let size = bounds_of(&full.mesh.nodes).map_or(1.0, |(lo, hi)| {
        (0..3).map(|k| hi[k] - lo[k]).fold(0.0, f64::max)
    });
    let (_, full_edges) = connectivity(full.mesh);
    let (_, fine_edges) = connectivity(piece.mesh);
    // The mean of r² over a face.
    let mean = |mesh: &FeMesh, edges: Option<&EdgeMap>, face: FaceId, area: f64, whose: &str| {
        let round = full.part_faces.iter().find(|f| f.id == face);
        if let Some(r) = round.and_then(|f| radius_about(f, &line, size)) {
            return Ok(r * r);
        }
        let tris = mesh.face_tris.get(&face).map_or(&[][..], Vec::as_slice);
        let (meshed, j) = polar_moment(&mesh.nodes, tris, edges, &line)?;
        let off = (meshed / area - 1.0).abs();
        if off.is_nan() || off > AREA_MISMATCH {
            return Err(refuse(format!(
                "'{name}': the cut goes through the faces of this torque, and the mesh of the \
                 {whose} is too coarse to tell which share of it is in the area. Give the \
                 {whose} a finer or high-quality mesh, or make the area larger so that it holds \
                 all of these faces."
            )));
        }
        Ok(j / meshed)
    };
    let (mut inside, mut all) = (0.0, 0.0);
    for (face, s) in shares {
        let whole = mean(
            full.mesh,
            full_edges.as_ref(),
            *face,
            s.whole_area,
            "full study",
        )?;
        all += s.whole_area * whole;
        inside += match s.place {
            FaceInArea::Whole => s.whole_area * whole,
            FaceInArea::Outside => 0.0,
            FaceInArea::Partly => {
                s.area * mean(piece.mesh, fine_edges.as_ref(), *face, s.area, "fine model")?
            }
        };
    }
    let share = inside / all;
    if share > 0.0 && share.is_finite() {
        Ok(share)
    } else {
        Err(refuse(format!(
            "'{name}': a torque needs faces that are away from its axis."
        )))
    }
}

/// The radius of a cylinder whose axis is `line`.
fn radius_about(face: &Face, line: &Axis, size: f64) -> Option<f64> {
    if face.kind != FaceKind::Cylinder {
        return None;
    }
    let own = face_axis(face).ok()?;
    let r = face.radius.filter(|r| *r > 0.0 && r.is_finite())?;
    same_line(&own, line, size).then_some(r)
}

/// ∫ dA and ∫ r² dA over triangles, r the distance from the line (unit direction), with the
/// quadrature and shape functions of the face loads (`loads`).
fn polar_moment(
    nodes: &[Point],
    tris: &[[usize; 3]],
    edges: Option<&EdgeMap>,
    line: &Axis,
) -> Result<(f64, f64), SolveError> {
    let (o, a) = (line.origin.to_array(), line.direction.to_array());
    let (mut area, mut j) = (0.0, 0.0);
    for tri in tris {
        let ids = tri_nodes(tri, edges)?;
        for (l, w) in tri_rule() {
            let (da, x) = area_element(nodes, &ids, &l);
            let d: Point = std::array::from_fn(|k| x[k] - o[k]);
            let along = dot3(d, a);
            area += w * da;
            j += w * da * (dot3(d, d) - along * along);
        }
    }
    Ok((area, j))
}

/// |∂x/∂s × ∂x/∂t| and the position at the area coordinates `l` of a Tri3 or Tri6.
pub(crate) fn area_element(nodes: &[Point], ids: &[usize], l: &[f64; 3]) -> (f64, Point) {
    let (n, d) = tri_shape(ids.len(), l);
    let (mut x, mut s, mut t) = ([0.0; 3], [0.0; 3], [0.0; 3]);
    for (i, &id) in ids.iter().enumerate() {
        for k in 0..3 {
            x[k] += n[i] * nodes[id][k];
            s[k] += d[i][0] * nodes[id][k];
            t[k] += d[i][1] * nodes[id][k];
        }
    }
    let c = crate::coupling::cross(s, t);
    (dot3(c, c).sqrt(), x)
}

/// The body force of inertia relief as loads, or the refusal of soft springs.
fn add_inertia(
    full: &SolveInput,
    free_parts: Option<&FreePartsUsed>,
    out: &mut AreaSetup,
) -> Result<(), SolveError> {
    let (acceleration, angular) = match free_parts {
        None => return Ok(()),
        Some(FreePartsUsed::SoftSprings { .. }) => {
            return Err(refuse(
                "The full study is held by soft springs, which pull on the whole part. A fine \
                 model cannot include them yet. Hold the part with fixtures and set \"Parts \
                 without enough fixtures\" to Stop, or use inertia relief."
                    .into(),
            ));
        }
        Some(FreePartsUsed::InertiaRelief {
            support_share,
            acceleration,
            angular_acceleration,
        }) => {
            if support_share.is_nan() || *support_share > INERTIA_SUPPORT_LIMIT {
                return Err(refuse(
                    "The inertia relief of the full study did not balance its loads (see the \
                     checks of its run), so a fine model of it cannot be right."
                        .into(),
                ));
            }
            (*acceleration, *angular_acceleration)
        }
    };
    let (conn, _) = connectivity(full.mesh);
    let nn = if full.mesh.is_quadratic() { 10 } else { 4 };
    let rho = full.material.density;
    let (_, c) = mass_and_centre_3d(&full.mesh.nodes, &[(&conn, rho)], nn)?;
    let vec = |v: Point| Vec3::new(v[0], v[1], v[2]);
    let mut add = |name: &str, kind: LoadKind| {
        out.loads.push(Load {
            id: INERTIA,
            name: name.into(),
            suppressed: false,
            target: Target::Body,
            kind,
        });
    };
    if acceleration != [0.0; 3] {
        add(
            "Inertia of the full study",
            LoadKind::Gravity {
                acceleration: vec(acceleration.map(|v| -v)),
            },
        );
    }
    let size = dot3(angular, angular).sqrt();
    if size > 0.0 {
        add(
            "Turning inertia of the full study",
            LoadKind::Centrifugal {
                rpm: 0.0,
                axis: SpinAxis::Line {
                    axis: Axis {
                        origin: vec(c),
                        direction: vec(angular),
                    },
                },
                angular_acceleration: size,
            },
        );
    }
    out.notes.push(
        "The full study balances its loads with the part's own inertia (inertia relief). The \
         same inertia forces act on the fine model."
            .into(),
    );
    Ok(())
}

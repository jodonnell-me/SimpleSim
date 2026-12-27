//! Solving a study with several parts or with connectors (0.9.4, issues #340 to #343).
//!
//! # Equations
//! Every part has nodes of its own (`FeMesh::parts`) and its own material. On top of the
//! one-part method (`solve`):
//!
//! * **Bonded joint, one mesh across it:** the two nodes at each place become one node of the
//!   equations. That is exactly the shared mesh of one solid.
//! * **Any other joint that holds:** tied by calculation, see `ties`.
//! * **Rigid link:** the nodes of its places follow one point, like a rigid remote load
//!   without a load (`coupling`). Where a fixture holds some of those nodes, that restricts
//!   the movement of the point ([`hold_couplings`]).
//! * **Springs, pins and bolts:** see `connectors`. They are not in K; their forces are found
//!   from a small system of equations, with one factorisation of K for everything.
//!
//! A part that only connectors hold has no support in K. It gets six stiff springs at three
//! of its nodes, and the small system then takes their forces away again, exactly.
//!
//! # Stress
//! Averaged at the nodes of each part alone, and across a Bonded joint with one mesh when
//! both parts have the same elasticity: there the result is that of one solid. Never across
//! different materials, a Sliding joint or a joint of two meshes, where the stress may jump.
//!
//! # Refinement
//! A study with shells or beams is solved again for what is left out of balance, up to [`REFINE`]
//! times, when that is more than [`ENOUGH`] of the loads (iterative refinement: J. H. Wilkinson;
//! G. H. Golub and C. F. Van Loan, *Matrix Computations*, 4th ed., sec. 3.5.3 — to be checked).
//! Two things make it work where a sheet 0.01 thick or a line of 1000 beams moves by 1e10 times what
//! it stretches. What is left is worked out from the forces of the elements, as for the results, and
//! not with K, whose entries are rounded: K times a large rigid movement is not zero any more.
//! And the solution is kept as x + d, with d the digits that do not fit into x. The accuracy that
//! the checks show is this rest of the forces. Not done with connectors, whose forces come from the
//! first solution; and never for solids alone, whose results stay as they are to the last bit.
//!
//! # Forces at joints
//! A joint of two meshes: the sum of its force per area. With one mesh: what is left over at
//! each node of a part from its elements, loads and supports is what the other parts put on
//! it. Where several joints meet at a node the leftover is shared between them in the only
//! way that balances, or, when they form a ring, in the smallest way that does.

use crate::checks;
use crate::connectors::{self, Connected};
use crate::constraints::NodeFrame;
use crate::coupling::{RefFrame, RigidCoupling, cross};
use crate::element::{self, MAX_ND, MAX_NN};
use crate::free_parts::{self, FreePartsUsed};
use crate::loads::{EdgeMap, tri_nodes};
use crate::rigid::Movements;
use crate::solve::{
    self, Body, LinearSystem, MoreStiffness, Opening, SolveError, SolveInput, SolvedFields,
    TakeMatrix, check_cancel, dot3, set_stage,
};
use crate::springs::{self, Spring};
use crate::surface::{Surface, sub};
use crate::thin::estimate::Stresses;
use crate::thin::{self, Holding, SheetTie, Sheets, Solution, Thin};
use crate::ties::{Side, Tie, TieMesh};
use simplesim_core::assembly::{Connector, Joint, JointKind, default_gap_limit};
use simplesim_core::run::{FeMesh, MomentBalance, Point, RunControl, Stage, bounds_of, von_mises};
use simplesim_core::thin_results::ThinResults;
use simplesim_core::{
    ConnectorKind, Face, Fixture, FreeParts, Load, LoadKind, Material, MaterialOrientation,
    Project, Study, Target,
};
use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::ops::Range;

const AXES: [Point; 3] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];

/// A joint that holds, as it is solved.
pub(crate) struct SolvedJoint<'a> {
    pub joint: &'a Joint,
    /// The places of its sides' parts in `FeMesh::parts`.
    pub parts: [usize; 2],
    pub tie: Option<Tie>,
    /// Force per area on side a at every point of the tie (MPa).
    pub tractions: Vec<Point>,
    /// Force on side a (N).
    pub force: Point,
    /// Its moment about `point` (N·mm).
    pub moment: Point,
    pub point: Point,
    /// Joined area (mm²).
    pub area: f64,
}

/// A joint with a sheet or beams on a side, as it is solved.
pub(crate) struct SheetJoint<'a> {
    pub joint: &'a Joint,
    pub tie: SheetTie,
    /// Force on side a (N).
    pub force: Point,
    /// Its moment about `tie.centre` (N·mm).
    pub moment: Point,
    /// See [`SheetTie::loads`].
    pub loads: Vec<Vec<f64>>,
}

/// A rigid link: its parts, and the nodes of its two places.
type Link<'a> = (&'a Connector, [usize; 2], [Vec<usize>; 2]);

/// A rigid link, solved.
pub(crate) struct SolvedLink<'a> {
    pub connector: &'a Connector,
    pub point: Point,
    /// For both places: the part, the force on it and the moment about `point`.
    pub ends: [(usize, Point, Point); 2],
    /// The nodes of both places.
    pub nodes: Vec<usize>,
}

/// A solved study with several parts or connectors.
pub(crate) struct Solved<'a> {
    pub fields: SolvedFields,
    pub joints: Vec<SolvedJoint<'a>>,
    /// The joints of sheets and beams.
    pub sheet_joints: Vec<SheetJoint<'a>>,
    pub links: Vec<SolvedLink<'a>>,
    /// Springs, pins and bolts.
    pub connected: Vec<Connected<'a>>,
    /// For every node its place in the equations.
    pub place: Vec<usize>,
    /// For every part the first part with the same elasticity.
    pub same_material: Vec<usize>,
    /// Shells and frames of beams, if the study has any.
    pub thin: Option<ThinResults>,
    /// The stresses inside the shell elements, for the error estimate.
    pub inside: Option<Stresses>,
    /// The beam elements of every frame, and the work that they do.
    pub frame_work: Vec<(Range<usize>, f64)>,
    /// For every shell element the first one of its smooth sheet.
    pub region: Vec<usize>,
}

/// The ties, shells and beams with the nodes numbered as in the equations.
struct Ties<'a> {
    tm: TieMesh<'a>,
    ties: Vec<&'a Tie>,
    sheet_ties: &'a [SheetJoint<'a>],
    place: &'a [usize],
    thin: &'a Thin<'a>,
    control: &'a RunControl,
}

impl MoreStiffness for Ties<'_> {
    fn groups(&self) -> Vec<Vec<usize>> {
        self.ties
            .iter()
            .flat_map(|t| t.groups(&self.tm))
            .chain(self.sheet_ties.iter().flat_map(|j| j.tie.groups()))
            .chain(self.thin.groups())
            .map(|g| g.into_iter().map(|n| self.place[n]).collect())
            .collect()
    }

    fn openings(&self) -> Vec<Opening<'_>> {
        let all = self.sheet_ties.iter().flat_map(|j| j.tie.openings());
        all.map(|mut o| {
            o.nodes.iter_mut().for_each(|n| *n = self.place[*n]);
            o
        })
        .collect()
    }

    fn matrices(&self, each: TakeMatrix) -> Result<(), SolveError> {
        for t in &self.ties {
            t.matrices(&self.tm, &mut |nodes, k| {
                let nodes: Vec<usize> = nodes.iter().map(|n| self.place[*n]).collect();
                each(&nodes, k)
            })?;
        }
        for j in self.sheet_ties {
            j.tie.matrices(&mut |nodes, k| {
                let nodes: Vec<usize> = nodes.iter().map(|n| self.place[*n]).collect();
                each(&nodes, k)
            })?;
        }
        // The solids, if there are any, have moved the progress to 0.50 already.
        let progress = if self.tm.mesh.tets.is_empty() {
            (0.30, 0.20)
        } else {
            (0.50, 0.0)
        };
        (self.thin).matrices(self.control, progress, &mut |nodes, k| {
            let nodes: Vec<usize> = nodes.iter().map(|n| self.place[*n]).collect();
            each(&nodes, k)
        })
    }
}

/// The target with the keys of the mesh instead of ids (`FeMesh::face_key`).
fn keyed(project: &Project, mesh: &FeMesh, t: &Target) -> Target {
    match t {
        Target::Faces { .. } | Target::FaceGroup { .. } => {
            let Some(part) = project.target_part(t) else {
                return t.clone();
            };
            let faces = project.target_faces(t);
            Target::Faces {
                part,
                faces: (faces.iter())
                    .filter_map(|f| mesh.face_key(part, f.id))
                    .collect(),
            }
        }
        Target::PartEdges { part, edges } => Target::PartEdges {
            part: *part,
            edges: (edges.iter())
                .filter_map(|e| mesh.edge_key(*part, *e))
                .collect(),
        },
        _ => t.clone(),
    }
}

/// The triangles of the faces of a target, and their surfaces.
pub(crate) fn triangles(
    project: &Project,
    mesh: &FeMesh,
    t: &Target,
) -> Vec<([usize; 3], Option<Surface>)> {
    let mut out = Vec::new();
    let Some(part) = project.target_part(t) else {
        return out;
    };
    for face in project.target_faces(t) {
        let tris = mesh
            .face_key(part, face.id)
            .and_then(|k| mesh.face_tris.get(&k))
            .map_or(&[][..], Vec::as_slice);
        let mut nodes: Vec<usize> = tris.iter().flatten().copied().collect();
        nodes.sort_unstable();
        nodes.dedup();
        let points: Vec<Point> = nodes.iter().map(|n| mesh.nodes[*n]).collect();
        let surface = Surface::of(face, &points);
        out.extend(tris.iter().map(|t| (*t, surface)));
    }
    out
}

/// Every node of some triangles (mid-edge nodes too), each once, sorted.
pub(crate) fn nodes_of(
    tris: impl Iterator<Item = [usize; 3]>,
    edges: Option<&EdgeMap>,
) -> Result<Vec<usize>, SolveError> {
    let mut out = Vec::new();
    for t in tris {
        out.extend(tri_nodes(&t, edges)?);
    }
    out.sort_unstable();
    out.dedup();
    Ok(out)
}

/// The place of the part of a target in the mesh.
pub(crate) fn part_place(project: &Project, mesh: &FeMesh, t: &Target) -> Option<usize> {
    let part = project.target_part(t)?;
    mesh.parts.iter().position(|p| p.keys.part == part)
}

/// Solves the study on `mesh`, which holds its parts in order (`FeMesh::parts`). `loads`
/// have their spin axes found already. Everything the core refuses
/// (`simplesim_core::assembly::run_problems`) must have been refused before.
pub(crate) fn solve<'a>(
    project: &'a Project,
    study: &'a Study,
    mesh: &'a FeMesh,
    fixtures: &[Fixture],
    loads: &[Load],
    control: &RunControl,
) -> Result<Solved<'a>, SolveError> {
    check_cancel(control)?;
    if let Some(why) = simplesim_core::run::not_solved_yet(fixtures, loads) {
        return Err(SolveError::NotSupported(why));
    }
    mesh.validate().map_err(SolveError::Numerical)?;
    let free = study.solver_settings.free_parts;
    let nn = if mesh.is_quadratic() { 10 } else { 4 };
    let n_nodes = mesh.nodes.len();
    control.update(|p| {
        p.nodes = Some(n_nodes);
        p.elements = Some(mesh.element_count());
        p.equations = Some(mesh.equation_count());
    });
    set_stage(control, Stage::Assembling, 0.30);

    // The parts.
    let missing = || SolveError::Numerical("a part of the study is not in the mesh.".into());
    let mut bodies: Vec<Body> = Vec::new();
    let mut names: Vec<String> = Vec::new();
    let mut faces: Vec<Face> = Vec::new();
    let mut first_material: Option<(&Material, MaterialOrientation)> = None;
    for p in &mesh.parts {
        let part = project.part(p.keys.part).ok_or_else(missing)?;
        let (material, stored) = project.part_material(study, part.id).ok_or_else(|| {
            SolveError::NotSupported(format!("Part '{}' has no material.", part.name))
        })?;
        let orientation = stored.on(part);
        let d = crate::orthotropic::elasticity_3d(material, Some(&orientation)).map_err(
            |e| match e {
                SolveError::NotSupported(why) => {
                    SolveError::NotSupported(format!("Part '{}': {why}", part.name))
                }
                e => e,
            },
        )?;
        first_material.get_or_insert((material, orientation));
        bodies.push(Body {
            elements: p.elements.clone(),
            material,
            d,
            part: Some(&part.name),
        });
        names.push(part.name.clone());
        faces.extend(part.faces.iter().map(|f| {
            let mut f = f.clone();
            f.id = p.keys.face(f.id);
            f
        }));
    }
    // Frames only: their material, which nothing below uses.
    let of_frame = || {
        let first = study.frames().first()?;
        let material = project.frame_material(study, *first)?;
        Some((material, MaterialOrientation::default()))
    };
    let (material, orientation) = first_material.or_else(of_frame).ok_or_else(missing)?;
    let same_material: Vec<usize> = (0..bodies.len())
        .map(|i| (0..i).find(|&j| bodies[j].d == bodies[i].d).unwrap_or(i))
        .collect();
    let mut part_of = vec![0usize; n_nodes];
    for (i, p) in mesh.parts.iter().enumerate() {
        part_of[p.nodes.clone()].fill(i);
    }
    // Shells and beams: their turning nodes come behind all nodes of the mesh (see `thin`).
    let mut thin = Thin::new(project, study, mesh)?;
    let n_all = n_nodes + thin.turning.len();
    let mut nodes = Cow::Borrowed(&mesh.nodes);
    let mut first_frame = usize::MAX;
    if !thin.is_empty() {
        part_of = std::mem::take(&mut thin.pieces.of);
        part_of.extend(thin.turning.iter().map(|n| part_of[*n]).collect::<Vec<_>>());
        names.clone_from(&thin.pieces.names);
        first_frame = thin.pieces.first_frame;
        let mut all = thin.points.clone();
        all.extend(thin.turning.iter().map(|n| thin.points[*n]));
        nodes = Cow::Owned(all);
    }
    let (conn, edges) = solve::connectivity(mesh);
    let edges = edges.as_ref();

    // Fixtures and loads, as for one part.
    let key = |t: &Target| keyed(project, mesh, t);
    let fixtures: Vec<Fixture> = (fixtures.iter().cloned())
        .map(|mut f| {
            f.target = key(&f.target);
            f
        })
        .collect();
    let loads: Vec<Load> = (loads.iter().cloned())
        .map(|mut l| {
            l.target = key(&l.target);
            l
        })
        .collect();
    // Those on shells and beams are `thin`'s.
    let on_thin = |t: &Target| !thin.is_empty() && thin.has(project, t);
    let mut solid_fixtures = fixtures.clone();
    let mut thin_fixtures = Vec::new();
    for (i, f) in solid_fixtures.iter_mut().enumerate() {
        if !f.suppressed && on_thin(&f.target) {
            f.suppressed = true;
            thin_fixtures.push(i);
        }
    }
    let mut solid_loads = loads.clone();
    let mut thin_loads = Vec::new();
    for (i, l) in solid_loads
        .iter_mut()
        .enumerate()
        .filter(|(_, l)| !l.suppressed)
    {
        if on_thin(&l.target) {
            l.suppressed = true;
            thin_loads.push(i);
        } else if !thin.is_empty() && matches!(l.target, Target::Body) {
            thin_loads.push(i);
        }
    }
    let input = SolveInput {
        mesh,
        material,
        material_orientation: Some(&orientation),
        fixtures: &solid_fixtures,
        loads: &solid_loads,
        face_groups: &[],
        dimension: study.dimension,
        edge_groups: &[],
        part_faces: &faces,
        coordinate_systems: &project.coordinate_systems,
    };
    let bounds = bounds_of(&mesh.nodes).unwrap_or(([0.0; 3], [1.0; 3]));
    let size = (0..3)
        .map(|k| bounds.1[k] - bounds.0[k])
        .fold(0.0_f64, f64::max);
    let mut supports = solve::supports(&input, edges, size)?;
    let mut springs = supports.springs;
    supports.cons.grow(n_all);
    for i in &thin_fixtures {
        let (cons, cylinders) = (&mut supports.cons, &mut supports.cylinders);
        thin.add_fixture(
            project,
            &fixtures[*i],
            *i,
            size,
            cons,
            &mut springs,
            cylinders,
        )?;
    }
    // Joints of sheets and beams. Before the turns that nothing holds are looked for: a joint can.
    let tm = TieMesh {
        mesh,
        conn: &conn,
        nn,
        edges,
    };
    let mut sheet_joints = Vec::new();
    let holding: Vec<(&Joint, f64)> = (study.active_joints().filter(|j| j.holds()))
        .map(|j| (j, gap_limit(study, j, mesh)))
        .collect();
    let mut others = Holding::new(holding.clone());
    for (joint, limit) in holding {
        if thin.is_empty() || !thin.joins(project, joint) {
            continue;
        }
        let young = |id| {
            let material = project.part_material(study, id);
            material.map_or(f64::INFINITY, |(m, _)| m.youngs_modulus)
        };
        sheet_joints.push(SheetJoint {
            joint,
            tie: thin.sheet_tie(project, joint, limit, young, &tm, &mut others)?,
            force: [0.0; 3],
            moment: [0.0; 3],
            loads: Vec::new(),
        });
    }
    let ties_of = |j: &SheetJoint| j.tie.pieces(&part_of);
    let joined = sheet_joints.iter().flat_map(ties_of).collect();
    let own_ties: Vec<&SheetTie> = sheet_joints.iter().map(|j| &j.tie).collect();
    thin.look(project, &part_of, joined, &own_ties)?;
    thin.hold_idle_turns(&mut supports.cons)?;
    let active = || study.assembly.connectors.iter().filter(|c| !c.suppressed);
    let grounded = active().any(|c| c.kind.is_grounded());
    let held = supports.any || !thin_fixtures.is_empty() || grounded;
    if !held && free.is_stop() {
        return Err(SolveError::NoFixtures);
    }
    if free == FreeParts::InertiaRelief {
        let of_frames = study.frames().iter();
        let of_frames = of_frames.filter_map(|id| project.frame_material(study, *id));
        let materials: Vec<&Material> =
            bodies.iter().map(|b| b.material).chain(of_frames).collect();
        refuse_inertia_relief(&input, &materials, held)?;
    }
    let solve::Loads {
        mut f,
        mut couplings,
        mut coupling_names,
    } = solve::nodal_loads(&input, &bodies, &conn, nn, edges, size)?;
    f.resize(3 * n_all, 0.0);
    let gravity = (loads.iter().filter(|l| !l.suppressed)).fold([0.0; 3], |g, l| match &l.kind {
        LoadKind::Gravity { acceleration } => {
            let a = acceleration.to_array();
            std::array::from_fn(|k| g[k] + a[k])
        }
        _ => g,
    });
    let mut thin_couplings = Vec::new();
    for i in &thin_loads {
        thin.add_load(
            project,
            &loads[*i],
            gravity,
            size,
            &mut f,
            &mut thin_couplings,
        )?;
    }
    for (name, rc) in thin_couplings {
        couplings.push(rc);
        coupling_names.push(name);
    }
    let remote = couplings.len();
    let mut applied_total = [0.0; 3];
    for v in f[..3 * n_nodes]
        .chunks(3)
        .chain(couplings.iter().map(|c| &c.force[..]))
    {
        (0..3).for_each(|k| applied_total[k] += v[k]);
    }

    // Joints: nodes that become one, and ties.
    let mut joints = tie_joints(project, study, &tm, &bodies)?;
    let mut merge = Merge::new(n_all);
    // Per joint with one mesh: its pairs of nodes.
    let mut pairs: Vec<Vec<[usize; 2]>> = Vec::with_capacity(joints.len());
    for j in &joints {
        let mut list = BTreeSet::new();
        if j.tie.is_none() {
            for [a, b] in matched(mesh, j.joint) {
                let (a, b) = (tri_nodes(a, edges)?, tri_nodes(b, edges)?);
                list.extend(a.into_iter().zip(b).map(|(a, b)| [a, b]));
            }
            list.iter().for_each(|[a, b]| merge.join(*a, *b));
        }
        pairs.push(list.into_iter().collect());
    }
    let (place, n_places) = merge.places();
    let mut positions = vec![[0.0; 3]; n_places];
    for (n, p) in place.iter().enumerate() {
        positions[*p] = nodes[n];
    }
    // The places of turning nodes: they are the last ones, as nothing is merged with them.
    let first_turn = place.get(n_nodes).copied().unwrap_or(n_places);

    // Rigid links.
    let mut links: Vec<Link> = Vec::new();
    for c in active() {
        let ConnectorKind::RigidLink(link) = &c.kind else {
            continue;
        };
        let mut nodes = [Vec::new(), Vec::new()];
        let mut parts = [0; 2];
        let mut area = 0.0;
        let mut middle = [0.0; 3];
        for (k, t) in [&link.a, &link.b].into_iter().enumerate() {
            let tris = triangles(project, mesh, t);
            parts[k] = part_place(project, mesh, t)
                .filter(|_| !tris.is_empty())
                .ok_or_else(|| SolveError::EmptyTarget(c.name.clone()))?;
            for (t, _) in &tris {
                let [p, q, r] = t.map(|n| mesh.nodes[n]);
                let a = crate::surface::norm(cross(sub(q, p), sub(r, p))) / 2.0;
                area += a;
                (0..3).for_each(|k| middle[k] += a * (p[k] + q[k] + r[k]) / 3.0);
            }
            nodes[k] = if !thin.is_empty() && thin.has(project, t) {
                thin.stiff_nodes(project, t, &c.name)?
            } else {
                nodes_of(tris.iter().map(|t| t.0), edges)?
            };
        }
        couplings.push(RigidCoupling {
            point: middle.map(|v| v / area),
            force: [0.0; 3],
            moment: [0.0; 3],
            nodes: nodes.concat(),
        });
        coupling_names.push(c.name.clone());
        links.push((c, parts, nodes));
    }
    // What rigid loads and links hold, for the error estimate of sheets.
    let stiff: BTreeSet<usize> = (couplings.iter())
        .filter(|_| !thin.is_empty())
        .flat_map(|c| c.nodes.iter().copied())
        .collect();
    for c in &mut couplings {
        c.nodes = c.nodes.iter().map(|n| place[*n]).collect();
        c.nodes.sort_unstable();
        c.nodes.dedup();
    }
    let slave_of = slaves(&couplings, &coupling_names, n_places)?;
    for j in &mut sheet_joints {
        let follows = |n: usize| slave_of[place[n]].is_some();
        j.tie.divide(&part_of, follows);
    }

    // Springs, pins and bolts.
    let mut connected = connectors::build(project, study, &tm, &thin, &part_of)?;

    // Parts without enough fixtures.
    let applied = f.clone();
    let mut cons = supports.cons;
    let mut relief = None;
    let soft_slot = fixtures.len();
    match free {
        FreeParts::Stop => {}
        FreeParts::InertiaRelief => {
            if let Some(name) = coupling_names[..remote].first() {
                return Err(SolveError::NotSupported(format!(
                    "'{name}': inertia relief cannot be used with a rigid remote load yet. \
                     Make the remote load flexible, or add fixtures."
                )));
            }
            let list: Vec<(&[usize], f64)> = (bodies.iter())
                .map(|b| (b.conn(&conn, nn), b.material.density))
                .collect();
            let r = if thin.is_empty() {
                free_parts::inertia_relief_3d(&mesh.nodes, &list, nn, &f)?
            } else {
                thin.inertia_relief(study, &f)?
            };
            f.iter_mut().zip(&r.loads).for_each(|(v, add)| *v += add);
            for &(node, dir) in &r.holds {
                cons.add(node, dir, 0.0, None)?;
            }
            relief = Some(r);
        }
        FreeParts::SoftSprings => {
            // The softest part sets the scale, so the springs stay soft for all.
            let e = (bodies.iter())
                .map(|b| b.material.youngs_modulus)
                .fold(f64::INFINITY, f64::min);
            let scale = thin.soft_scale(size).map_or(e * size, |s| s.min(e * size));
            let k = free_parts::soft_spring_stiffness(scale, n_nodes);
            springs.extend(free_parts::soft_springs(n_nodes, &AXES, k, soft_slot));
            springs.extend(thin.soft_turns(k, size, soft_slot));
        }
    }
    let frames = cons.merged(&place, n_places)?.into_frames();
    let held = hold_couplings(&couplings, &coupling_names, &frames, &positions)?;

    // What holds the parts, without and with the connectors.
    let mut moves = Movements::new(names.len(), &mesh.nodes);
    let mut part_at = vec![usize::MAX; n_places];
    for (n, p) in place.iter().enumerate() {
        part_at[*p] = part_at[*p].min(part_of[n]);
    }
    for (p, fr) in frames.iter().enumerate() {
        if let Some(fr) = fr {
            if p < first_turn {
                moves.hold_point(part_at[p], positions[p], &fr.t[fr.n_free..3]);
                continue;
            }
            for &dir in &fr.t[fr.n_free..3] {
                let turn = crate::rigid::Measure {
                    part: part_at[p],
                    point: positions[p],
                    dir,
                    turn: true,
                };
                moves.hold(&[(1.0, turn)], 1.0);
            }
        }
    }
    for s in springs.iter().filter(|s| s.owner != soft_slot) {
        for (node, k) in springs::restraint_blocks(std::slice::from_ref(s), n_nodes) {
            let at = |dir| crate::rigid::Measure {
                part: part_of[node],
                point: mesh.nodes[node],
                dir,
                turn: false,
            };
            moves.spring(&AXES.map(at), k.as_flattened());
        }
    }
    for (j, pairs) in joints.iter().zip(&pairs) {
        let [a, b] = j.parts;
        for [n, _] in pairs {
            moves.join(a, b, mesh.nodes[*n], &AXES, 1.0);
        }
        if let Some(t) = &j.tie {
            let n = t.points.len() as f64;
            for p in &t.points {
                let dirs = p.along.map_or(AXES.to_vec(), |n| vec![n]);
                moves.join(a, b, p.x, &dirs, p.area / t.area() * n);
            }
        }
    }
    for (nodes_of, row) in sheet_joints.iter().flat_map(|j| j.tie.conditions()) {
        moves.condition((nodes_of.iter().zip(row.chunks(3))).map(|(n, r)| {
            let numbers = [r[0], r[1], r[2]];
            (part_of[*n], nodes[*n], numbers, *n >= n_nodes)
        }));
    }
    for (_, _, sides) in &links {
        // Of a solid the one part; of a sheet all its pieces on the faces.
        let pieces = |k: usize| -> BTreeSet<usize> {
            let nodes: &Vec<usize> = &sides[k];
            nodes.iter().map(|n| part_of[*n]).collect()
        };
        let (on_a, on_b) = (pieces(0), pieces(1));
        for n in sides.iter().flatten().filter(|n| **n < n_nodes) {
            for (a, b) in on_a.iter().flat_map(|a| on_b.iter().map(move |b| (*a, *b))) {
                moves.join(a, b, nodes[*n], &AXES, 1.0);
            }
        }
    }
    let loose = moves.moving(&moves.free()?);
    connectors::check_tightening(&connected, &moves)?;
    for c in &connected {
        c.hold(&mut moves)?;
    }
    if free.is_stop()
        && let Some(message) = moves.message(&moves.free()?, &names, first_frame)
    {
        return Err(SolveError::FreeMotion(message));
    }
    if free == FreeParts::InertiaRelief && !thin.is_empty() && !moves.free()?.is_empty() {
        return Err(SolveError::NotSupported(format!(
            "Inertia relief needs one connected thing, and the parts and beams of study '{}' are not \
             all joined to each other. Join them, add fixtures, or put each in a study of its own.",
            study.name
        )));
    }
    if free != FreeParts::SoftSprings {
        let by_node: Vec<Option<NodeFrame>> = match thin.is_empty() {
            true => Vec::new(),
            false => (place.iter().enumerate())
                .map(|(n, p)| thin.held_by_joint(n).or_else(|| frames[*p].clone()))
                .collect(),
        };
        thin.check_mechanisms(&by_node, control)?;
    }
    // Helper springs for parts and sheets that only connectors hold.
    let mut helpers: Vec<connectors::Helper> = Vec::new();
    if !connected.is_empty() {
        let solid = |p: &&usize| bodies.get(**p).is_some_and(|b| !b.elements.is_empty());
        for &p in loose.iter().filter(solid) {
            let own = bodies[p].conn(&conn, nn);
            let nodes = &mesh.nodes[mesh.parts[p].nodes.clone()];
            let n = nodes.len() as f64;
            let c = std::array::from_fn(|k| nodes.iter().map(|x| x[k]).sum::<f64>() / n);
            let (lo, hi) = bounds_of(nodes).unwrap_or(bounds);
            let own_size = crate::surface::norm(sub(hi, lo));
            for (node, dir) in free_parts::hold_points_3d(&mesh.nodes, own.iter().copied(), c)? {
                helpers.push(connectors::Helper {
                    node,
                    dir,
                    stiffness: bodies[p].d[0][0] * own_size,
                });
            }
        }
        if !thin.is_empty() {
            for &p in loose.iter().filter(|p| !solid(p)) {
                helpers.extend(thin.helpers(p, &part_of)?);
            }
        }
    }

    // Sheets that are too thick and beams that are too short.
    let mut sheets = Sheets::new(&thin);
    let joined: Vec<(usize, usize)> = (sheet_joints
        .iter()
        .flat_map(|j| j.tie.edges.iter().copied()))
    .collect();
    let mut limits = thin.limits(project, &sheets, &joined)?;

    // The equations.
    let merged = |v: &[f64]| {
        let mut out = vec![0.0; 3 * n_places];
        for (n, p) in place.iter().enumerate() {
            (0..3).for_each(|k| out[3 * p + k] += v[3 * n + k]);
        }
        out
    };
    let mut all_springs: Vec<Spring> = (springs.iter().cloned())
        .map(|mut s| {
            s.nodes.iter_mut().for_each(|n| *n = place[*n]);
            s
        })
        .collect();
    all_springs.extend(helpers.iter().map(|h| h.spring(&place)));
    let place_conn: Vec<usize> = conn.iter().map(|n| place[*n]).collect();
    let f_places = merged(&f);
    let ties = Ties {
        tm,
        ties: joints.iter().filter_map(|j| j.tie.as_ref()).collect(),
        sheet_ties: &sheet_joints,
        place: &place,
        thin: &thin,
        control,
    };
    let body_of: Vec<usize> = (mesh.parts.iter().enumerate())
        .flat_map(|(i, p)| p.elements.clone().map(move |_| i))
        .collect();
    let coords = |e: usize| tm.coords(e);
    let sys = LinearSystem {
        conn: &place_conn,
        nn,
        positions: &positions,
        frames: &frames,
        f: &f_places,
        element_count: mesh.tets.len(),
        springs: &all_springs,
        couplings: &couplings,
        slave_of: &slave_of,
        ties: Some(&ties),
        held: &held,
        turning_from: if thin.is_empty() {
            usize::MAX
        } else {
            first_turn
        },
    };
    let system = solve::assemble(
        &sys,
        |e, _, ke| {
            element::stiffness(nn, &coords(e), &bodies[body_of[e]].d, ke).ok_or_else(|| {
                SolveError::Numerical(format!("Element {e} is inverted or has no volume."))
            })
        },
        control,
    )?;
    check_cancel(control)?;
    let factor = system.factor(&sys)?;
    check_cancel(control)?;
    let mut rhs = system.rhs.clone();
    let mut x = rhs.clone();
    factor.solve(&mut x, 1)?;
    let mut u_places = system.displacements(&sys, &x);
    // The forces of the connectors on the parts (N, 3 per node).
    let mut pushed = vec![0.0; 3 * n_all];
    if !connected.is_empty() {
        let forces = connectors::solve(
            &mut connected,
            &helpers,
            &connectors::Whole {
                sys: &sys,
                system: &system,
                factor: &factor,
                place: &place,
                control,
            },
            &u_places,
        )?;
        pushed = forces.on_parts;
        let mut all = pushed.clone();
        all.iter_mut()
            .zip(&forces.helpers)
            .for_each(|(a, b)| *a += b);
        system.add_nodal(&sys, &merged(&all), &mut rhs);
        x.copy_from_slice(&rhs);
        factor.solve(&mut x, 1)?;
        u_places = system.displacements(&sys, &x);
        connectors::check(&connected, &u_places, &place)?;
    }
    let mut below = Vec::new();
    let residual = if thin.is_empty() {
        system.residual(&x, &rhs)
    } else if !connected.is_empty() {
        let size = system.size_with_turns(first_turn, thin.residual_scale());
        system.residual_in(size, &x, &rhs)
    } else {
        let to_nodes = |v: &[f64]| -> Vec<f64> {
            (place.iter())
                .flat_map(|p| [v[3 * p], v[3 * p + 1], v[3 * p + 2]])
                .collect()
        };
        // What the elements, ties and springs need in each equation, from their own forces.
        let needed = |u: &[f64], below: &[f64]| -> Result<Vec<f64>, SolveError> {
            let mut v = vec![0.0; 3 * n_all];
            for (e, nodes) in conn.chunks(nn).enumerate() {
                let mut ue = [0.0; MAX_ND];
                for a in 0..3 * nn {
                    ue[a] = u[3 * nodes[a / 3] + a % 3];
                }
                let fe = element::internal_force(nn, &coords(e), &bodies[body_of[e]].d, &ue);
                let fe = fe.ok_or(SolveError::FreeToMove)?;
                for a in 0..3 * nn {
                    v[3 * nodes[a / 3] + a % 3] += fe[a];
                }
            }
            thin.forces(u, below, &mut v, control, |_, _, _, _, _| {})?;
            for t in &ties.ties {
                t.matrices(&tm, &mut |nodes, k| {
                    add_product(nodes, k, u, &mut v);
                    Ok(())
                })?;
            }
            for j in ties.sheet_ties {
                j.tie.forces(&thin, u, below, &mut v);
            }
            let (by_springs, _) = springs::spring_forces(&springs, u, 3 * n_all, 0);
            v.iter_mut().zip(&by_springs).for_each(|(v, s)| *v += s);
            let mut out = vec![0.0; rhs.len()];
            system.add_nodal(&sys, &merged(&v), &mut out);
            Ok(out)
        };
        // Prescribed movements are in `rhs` as the forces they need. `needed` works the openings of the
        // joints out from the movements, prescribed ones too, so their equations hold by themselves, and what
        // they have in `rhs` belongs to the nodes.
        let known = system.displacements(&sys, &vec![0.0; x.len()]);
        let whole_rhs = system.without_openings(&rhs);
        let mut wanted = whole_rhs.clone();
        if known.iter().any(|v| *v != 0.0) {
            let theirs = needed(&to_nodes(&known), &[])?;
            wanted.iter_mut().zip(&theirs).for_each(|(w, t)| *w += t);
        }
        let size = system.size_with_turns(first_turn, thin.residual_scale());
        let rest_of = |u: &[f64], below: &[f64]| -> Result<Vec<f64>, SolveError> {
            let theirs = needed(&to_nodes(u), &to_nodes(below))?;
            Ok(wanted.iter().zip(&theirs).map(|(w, t)| w - t).collect())
        };
        // Refinement, see the module notes.
        let mut d = vec![0.0; x.len()];
        let mut d_places = vec![0.0; u_places.len()];
        let mut rest = rest_of(&u_places, &d_places)?;
        let whole = size(&whole_rhs);
        let mut left = size(&rest);
        for _ in 0..REFINE {
            if left <= ENOUGH * whole || !left.is_finite() {
                break;
            }
            factor.solve(&mut rest, 1)?;
            let (mut next, mut next_d) = (x.clone(), d.clone());
            for ((x, d), more) in next.iter_mut().zip(&mut next_d).zip(&rest) {
                // x + (d + more), again as a number and what does not fit into it.
                let add = *d + more;
                let sum = *x + add;
                *d = add - (sum - *x);
                *x = sum;
            }
            let u = system.displacements(&sys, &next);
            let fine = system.displacements(&sys, &next_d);
            let fine: Vec<f64> = fine.iter().zip(&known).map(|(a, b)| a - b).collect();
            rest = rest_of(&u, &fine)?;
            let now = size(&rest);
            if now.is_nan() || now >= left {
                break;
            }
            (x, d, u_places, d_places, left) = (next, next_d, u, fine, now);
        }
        below = to_nodes(&d_places);
        checks::relative_residual(left, whole)
    };
    drop(factor);
    drop(system);
    let (moved, turned) = u_places.split_at(3 * first_turn);
    let absurd = solve::check_movements(&positions[..first_turn], moved);
    absurd
        .and_then(|()| thin.check_turns(turned))
        .map_err(|e| match (e, free) {
            (SolveError::FreeToMove, FreeParts::SoftSprings) => {
                free_parts::soft_springs_cannot_hold()
            }
            (e, _) => e,
        })?;
    let mut u = vec![0.0; 3 * n_all];
    for (n, p) in place.iter().enumerate() {
        u[3 * n..3 * n + 3].copy_from_slice(&u_places[3 * p..3 * p + 3]);
    }
    thin.below = below;
    check_cancel(control)?;
    set_stage(control, Stage::Stresses, 0.85);

    // Stress and strain, averaged at each place over the elements of one elasticity.
    let mut slot: HashMap<(usize, usize), usize> = HashMap::new();
    let slot_of: Vec<usize> = (0..n_nodes)
        .map(|n| {
            let next = slot.len();
            *slot
                .entry((
                    place[n],
                    *same_material.get(part_of[n]).unwrap_or(&part_of[n]),
                ))
                .or_insert(next)
        })
        .collect();
    let mut sum = vec![([0.0; 6], [0.0; 6], 0u32); slot.len()];
    // What each part's elements need at its nodes, K u.
    let mut internal = vec![0.0; 3 * n_all];
    for (e, nodes) in conn.chunks(nn).enumerate() {
        if e % solve::CANCEL_STRIDE == 0 {
            check_cancel(control)?;
        }
        let (x, d): ([Point; MAX_NN], _) = (coords(e), &bodies[body_of[e]].d);
        let mut ue = [0.0; MAX_ND];
        for a in 0..3 * nn {
            ue[a] = u[3 * nodes[a / 3] + a % 3];
        }
        let inverted = || SolveError::Numerical(format!("Element {e} is inverted."));
        let eps = element::nodal_strain(nn, &x, &ue).ok_or_else(inverted)?;
        for (n, ei) in nodes.iter().zip(&eps) {
            let s = element::stress_from_strain(d, ei);
            let to = &mut sum[slot_of[*n]];
            for c in 0..6 {
                to.0[c] += s[c];
                to.1[c] += ei[c];
            }
            to.2 += 1;
        }
        let fe = element::internal_force(nn, &x, d, &ue).ok_or_else(inverted)?;
        for a in 0..3 * nn {
            internal[3 * nodes[a / 3] + a % 3] += fe[a];
        }
    }
    // For the error estimate; without it the results are as good.
    let mut inside = Ok(Stresses::of(&thin));
    thin.forces(
        &u,
        &thin.below,
        &mut internal,
        control,
        |e, shell, state, part, results| {
            sheets.add(e, shell, state, &results);
            if let Ok(own) = &mut inside
                && let Err(why) = own.add(shell, state, part)
            {
                inside = Err(why);
            }
        },
    )?;
    if let Ok(own) = &mut inside {
        let joined: BTreeSet<usize> = (sheet_joints.iter())
            .flat_map(|j| j.tie.shells.iter().copied())
            .collect();
        own.rims = thin.rims(&sheets, &joined, &stiff);
    }
    sheets.add_pushes(&thin, &u);
    let mean = |v: &[f64; 6], n: u32| v.map(|x| x / f64::from(n.max(1)));
    let stress: Vec<[f64; 6]> = slot_of
        .iter()
        .map(|s| mean(&sum[*s].0, sum[*s].2))
        .collect();
    let strain: Vec<[f64; 6]> = slot_of
        .iter()
        .map(|s| mean(&sum[*s].1, sum[*s].2))
        .collect();
    let vm = stress.iter().map(von_mises).collect();

    // Joints of two meshes: their force per area, and what they do to each node.
    let mut left = internal;
    for j in &mut joints {
        let Some(t) = &j.tie else { continue };
        let sign = if t.swapped { -1.0 } else { 1.0 };
        j.tractions = (t.tractions(&tm, &u)?.into_iter())
            .map(|v| v.map(|c| sign * c))
            .collect();
        for (p, v) in t.points.iter().zip(&j.tractions) {
            let m = cross(sub(p.x, j.point), *v);
            for k in 0..3 {
                j.force[k] += p.area * v[k];
                j.moment[k] += p.area * m[k];
            }
        }
        t.matrices(&tm, &mut |nodes, k| {
            add_product(nodes, k, &u, &mut left);
            Ok(())
        })?;
    }

    for j in &mut sheet_joints {
        (j.force, j.moment) = j.tie.forces(&thin, &u, &thin.below, &mut left);
        j.loads = j.tie.loads(&thin, &u, &thin.below);
    }

    // What is left at each node: the force on it that is not from its own elements, a tie,
    // a load or a connector. It comes from fixtures, rigid couplings and the other nodes at
    // its place.
    let (spring_force, _) = springs::spring_forces(&springs, &u, 3 * n_all, 0);
    for i in 0..3 * n_all {
        left[i] += spring_force[i] - f[i] - pushed[i];
    }
    thin.check_idle_turns(&u, &left)?;
    let mut support: Vec<Support> = Vec::new();
    for s in &springs {
        let nd = 3 * s.nodes.len();
        for (i, &node) in s.nodes.iter().enumerate() {
            let force = std::array::from_fn(|p| {
                let row = &s.k[(3 * i + p) * nd..(3 * i + p + 1) * nd];
                let push = row.iter().enumerate();
                -push
                    .map(|(b, k)| k * u[3 * s.nodes[b / 3] + b % 3])
                    .sum::<f64>()
            });
            support.push(Support {
                owner: Some(s.owner),
                node,
                force,
            });
        }
    }
    let mut copies: Vec<Vec<usize>> = vec![Vec::new(); n_places];
    for (n, p) in place.iter().enumerate() {
        copies[*p].push(n);
    }
    let owner_part = |o: Option<usize>| {
        let t = &fixtures.get(o?)?.target;
        part_place(project, mesh, t).or_else(|| match t {
            Target::PartEdges { part, .. } => mesh.parts.iter().position(|p| p.keys.part == *part),
            _ => None,
        })
    };
    let owner_parts: Vec<Option<usize>> =
        (0..fixtures.len()).map(|i| owner_part(Some(i))).collect();
    // The copy of a place that belongs to a part (else the first).
    let copy_in = |p: usize, part: Option<usize>| -> usize {
        let list = &copies[p];
        (list.iter().copied())
            .find(|n| Some(part_of[*n]) == part)
            .unwrap_or(list[0])
    };
    let at = |v: &[f64], n: usize| -> Point { [v[3 * n], v[3 * n + 1], v[3 * n + 2]] };
    let left_at = |left: &[f64], p: usize| {
        let mut out = [0.0; 3];
        for &n in &copies[p] {
            let v = at(left, n);
            (0..3).for_each(|k| out[k] += v[k]);
        }
        out
    };
    let mut frame_support: Vec<Support> = Vec::new();
    for (p, fr) in frames.iter().enumerate() {
        let Some(fr) = fr.as_ref().filter(|_| slave_of[p].is_none()) else {
            continue;
        };
        let r = left_at(&left, p);
        for kk in fr.n_free..3 {
            let c = dot3(fr.t[kk], r);
            let part = fr.owner[kk].and_then(|o| owner_parts.get(o).copied().flatten());
            frame_support.push(Support {
                owner: fr.owner[kk],
                node: copy_in(p, part),
                force: fr.t[kk].map(|t| c * t),
            });
        }
    }
    for (c, rc) in couplings.iter().enumerate() {
        for (p, owner, force) in held_reactions(rc, &frames, &positions, |p| left_at(&left, p)) {
            let part = owner.and_then(|o| owner_parts.get(o).copied().flatten());
            let list = links.iter().position(|_| c >= remote).map(|_| c - remote);
            let part = part.or(list.map(|l| links[l].1[0]));
            frame_support.push(Support {
                owner,
                node: copy_in(p, part),
                force,
            });
        }
    }
    for s in &frame_support {
        (0..3).for_each(|k| left[3 * s.node + k] -= s.force[k]);
    }

    // Rigid links: what is left at their nodes.
    let nodes_at = &nodes;
    let mut solved_links = Vec::with_capacity(links.len());
    for (i, (connector, parts, sides)) in links.into_iter().enumerate() {
        let on_a: BTreeSet<usize> = sides[0].iter().copied().collect();
        let nodes = sides.concat();
        let rc = &couplings[remote + i];
        let mut ends = parts.map(|p| (p, [0.0; 3], [0.0; 3]));
        for &p in &rc.nodes {
            let own: Vec<usize> = (copies[p].iter().copied())
                .filter(|n| nodes.contains(n))
                .collect();
            let v = left_at(&left, p).map(|x| x / own.len().max(1) as f64);
            for n in own {
                let end = usize::from(!on_a.contains(&n));
                if n >= n_nodes {
                    // A turning node: a moment.
                    for k in 0..3 {
                        ends[end].2[k] += v[k];
                        left[3 * n + k] -= v[k];
                    }
                    continue;
                }
                let m = cross(sub(nodes_at[n], rc.point), v);
                for k in 0..3 {
                    ends[end].1[k] += v[k];
                    ends[end].2[k] += m[k];
                    left[3 * n + k] -= v[k];
                }
            }
        }
        solved_links.push(SolvedLink {
            connector,
            point: rc.point,
            ends,
            nodes: nodes.into_iter().filter(|n| *n < n_nodes).collect(),
        });
    }
    // A rigid remote load pushes on the first copy.
    for rc in &couplings[..remote] {
        for &p in &rc.nodes {
            let v = left_at(&left, p);
            (0..3).for_each(|k| left[3 * copies[p][0] + k] -= v[k]);
        }
    }
    share_out(&mut joints, &pairs, &place, &copies, &left, &mesh.nodes)?;

    // Reactions.
    support.extend(frame_support);
    let mut support_reactions = vec![[0.0; 3]; fixtures.len()];
    let mut support_moments = vec![[0.0; 3]; fixtures.len()];
    let mut reaction_total = [0.0; 3];
    let mut reaction_moment = [0.0; 3];
    let centre = checks::box_centre(&mesh.nodes);
    let mut balance = MomentBalance {
        reference: centre,
        applied: [0.0; 3],
        reaction: [0.0; 3],
        scale: 0.0,
    };
    let len = crate::surface::norm;
    let mut force_scale = 0.0;
    let add = |to: &mut Point, v: Point| (0..3).for_each(|k| to[k] += v[k]);
    for s in &support {
        if s.node >= n_nodes {
            // What a fixture puts on a turning node is a moment.
            if let Some(o) = s.owner.filter(|o| *o < fixtures.len()) {
                add(&mut support_moments[o], s.force);
            }
            add(&mut reaction_moment, s.force);
            add(&mut balance.reaction, s.force);
            balance.scale += len(s.force);
            force_scale += len(s.force) / size;
            continue;
        }
        let x = nodes[s.node];
        let m = cross(x, s.force);
        if let Some(o) = s.owner.filter(|o| *o < fixtures.len()) {
            add(&mut support_reactions[o], s.force);
            add(&mut support_moments[o], m);
        }
        add(&mut reaction_total, s.force);
        add(&mut reaction_moment, m);
        let m = cross(sub(x, centre), s.force);
        add(&mut balance.reaction, m);
        balance.scale += len(m);
        force_scale += len(s.force);
    }
    // Springs to the ground hold like fixtures.
    for (point, force, moment) in connected.iter().filter_map(Connected::ground_on_part) {
        add(&mut reaction_total, force);
        let m = cross(point, force);
        add(
            &mut reaction_moment,
            std::array::from_fn(|k| m[k] + moment[k]),
        );
        let m = cross(sub(point, centre), force);
        let m = std::array::from_fn(|k| m[k] + moment[k]);
        add(&mut balance.reaction, m);
        balance.scale += len(m);
        force_scale += len(force);
    }
    let mut applied_moment = [0.0; 3];
    for (n, x) in nodes.iter().enumerate() {
        let v = at(&applied, n);
        if n >= n_nodes {
            // Moments.
            add(&mut applied_moment, v);
            add(&mut balance.applied, v);
            let inertia = sub(at(&f, n), v);
            add(&mut balance.reaction, inertia);
            balance.scale += len(v) + len(inertia);
            force_scale += len(v) / size;
            continue;
        }
        if v != [0.0; 3] {
            add(&mut applied_moment, cross(*x, v));
            let m = cross(sub(*x, centre), v);
            add(&mut balance.applied, m);
            balance.scale += len(m);
            force_scale += len(v);
        }
        let inertia = sub(at(&f, n), v);
        if inertia != [0.0; 3] {
            // Inertia loads count with the reactions.
            add(&mut reaction_total, inertia);
            let m = cross(sub(*x, centre), inertia);
            add(&mut balance.reaction, m);
            balance.scale += len(m);
        }
    }
    for rc in &couplings[..remote] {
        let m = cross(rc.point, rc.force);
        add(
            &mut applied_moment,
            std::array::from_fn(|k| m[k] + rc.moment[k]),
        );
        let m = cross(sub(rc.point, centre), rc.force);
        add(
            &mut balance.applied,
            std::array::from_fn(|k| m[k] + rc.moment[k]),
        );
        balance.scale += len(m) + len(rc.moment);
        force_scale += len(rc.force);
    }
    if !thin.is_empty() {
        // A bar that is pulled along itself has no moments, and one that is only twisted no
        // forces: round-off is judged against what they would be on an arm of half the model
        // (and moments above against forces on one of its size).
        balance.scale = balance.scale.max(0.5 * size * force_scale);
    }
    let free_used = match (&relief, free) {
        (Some(r), _) => {
            // Moments count as forces on an arm of the size of the model.
            let arm = |n: usize| if n < n_nodes { 1.0 } else { 1.0 / size };
            let force = applied.chunks(3).map(|c| len([c[0], c[1], c[2]]));
            let load: f64 = force.enumerate().map(|(n, v)| arm(n) * v).sum();
            let hold: f64 = support.iter().map(|s| arm(s.node) * len(s.force)).sum();
            Some(FreePartsUsed::InertiaRelief {
                support_share: if load > 0.0 { hold / load } else { 0.0 },
                acceleration: r.acceleration,
                angular_acceleration: r.angular,
            })
        }
        (None, FreeParts::SoftSprings) => {
            let mut fs = vec![0.0; 3 * n_all];
            for s in support.iter().filter(|s| s.owner == Some(soft_slot)) {
                (0..3).for_each(|k| fs[3 * s.node + k] += s.force[k]);
            }
            let (rigid_motion, elastic_motion) = free_parts::rigid_split_3d(&nodes[..n_nodes], &u);
            Some(FreePartsUsed::SoftSprings {
                spring_share: free_parts::spring_share(&fs[..3 * n_nodes], &applied[..3 * n_nodes]),
                rigid_motion,
                elastic_motion,
            })
        }
        _ => None,
    };
    let mut support_own =
        solve::own_axes_reactions(&fixtures, &project.coordinate_systems, &support_reactions);
    for (fi, axis) in &supports.cylinders {
        if let Some(slot) = support_own.get_mut(*fi) {
            let own = support
                .iter()
                .filter(|s| s.owner == Some(*fi) && s.node < n_nodes);
            *slot = Some(axis.reaction(own.map(|s| (nodes[s.node], s.force))));
        }
    }
    let mut checks = checks::make_checks(
        residual,
        checks::force_balance(applied_total, reaction_total, force_scale),
    );
    checks.free_parts = free_used;
    checks.moment_balance = Some(balance);
    let mut fields = SolvedFields {
        displacement: (u[..3 * n_nodes].chunks(3))
            .map(|c| [c[0], c[1], c[2]])
            .collect(),
        stress,
        von_mises: vm,
        strain,
        reaction_total,
        applied_total,
        applied_moment,
        reaction_moment,
        support_reactions,
        support_moments,
        support_own,
        checks,
    };
    if !thin.is_empty() {
        thin.add_members(project, &mut limits, &u)?;
    }
    let frame_work = thin.frame_work(&u);
    let thin = (!thin.is_empty()).then(|| {
        let ties: Vec<&SheetTie> = sheet_joints.iter().map(|j| &j.tie).collect();
        // What the joints along beams need at the nodes.
        let mut along = vec![0.0; u.len()];
        for tie in (ties.iter()).filter(|t| t.length > 0.0 && !t.rods.is_empty()) {
            tie.forces(&thin, &u, &thin.below, &mut along);
        }
        let solved = Solution {
            u: &u,
            along: &along,
            ties: &ties,
        };
        thin::report(project, study, &thin, &sheets, &limits, solved, &mut fields)
    });
    Ok(Solved {
        fields,
        joints,
        sheet_joints,
        links: solved_links,
        connected,
        place,
        same_material,
        thin,
        inside: inside.ok(),
        frame_work,
        region: sheets.region,
    })
}

/// Rounds of refinement.
const REFINE: usize = 3;
/// Forces that are out of balance by less than this share of the loads are not refined.
const ENOUGH: f64 = 1e-8;

/// Adds the product of a matrix on some nodes (by rows, 3 unknowns a node) with `u`.
fn add_product(nodes: &[usize], k: &[f64], u: &[f64], to: &mut [f64]) {
    let nd = 3 * nodes.len();
    for r in 0..nd {
        let v: f64 = (0..nd)
            .map(|c| k[r * nd + c] * u[3 * nodes[c / 3] + c % 3])
            .sum();
        to[3 * nodes[r / 3] + r % 3] += v;
    }
}

/// A force of a fixture on a node.
struct Support {
    owner: Option<usize>,
    node: usize,
    force: Point,
}

fn refuse_inertia_relief(
    input: &SolveInput,
    materials: &[&Material],
    held: bool,
) -> Result<(), SolveError> {
    for material in materials {
        let input = SolveInput { material, ..*input };
        if let Some(refusal) = free_parts::inertia_relief_refusal(&input, held) {
            return Err(refusal);
        }
    }
    Ok(())
}

/// The matched triangles of a joint (none when it has two meshes).
fn matched<'m>(mesh: &'m FeMesh, joint: &Joint) -> impl Iterator<Item = &'m [[usize; 3]; 2]> {
    let id = joint.id;
    (mesh.matched.iter())
        .filter(move |m| m.joint == id)
        .flat_map(|m| &m.triangles)
}

/// The gap that counts as touching for a joint (mm).
fn gap_limit(study: &Study, joint: &Joint, mesh: &FeMesh) -> f64 {
    let search = study.assembly.search.as_ref().map(|s| s.gap_limit);
    (joint.gap_limit.or(study.assembly.gap_limit).or(search)).unwrap_or_else(|| {
        let bounds = bounds_of(&mesh.nodes).unwrap_or(([0.0; 3], [1.0; 3]));
        default_gap_limit(crate::surface::norm(sub(bounds.1, bounds.0)))
    })
}

/// The joints that hold: with one mesh and Bonded as they are, all others tied.
fn tie_joints<'a>(
    project: &'a Project,
    study: &'a Study,
    tm: &TieMesh,
    bodies: &[Body],
) -> Result<Vec<SolvedJoint<'a>>, SolveError> {
    let mesh = tm.mesh;
    let mut out = Vec::new();
    for joint in study.active_joints().filter(|j| j.holds()) {
        // Those of sheets and beams are `thin`'s.
        let of_solid = |t: &Target| project.target_part(t).is_some_and(|p| !project.is_shell(p));
        if !(of_solid(&joint.a) && of_solid(&joint.b)) {
            continue;
        }
        let empty = || SolveError::EmptyTarget(joint.name.clone());
        let parts = [
            part_place(project, mesh, &joint.a).ok_or_else(empty)?,
            part_place(project, mesh, &joint.b).ok_or_else(empty)?,
        ];
        let sliding = joint.kind == JointKind::Sliding;
        let one_mesh = matched(mesh, joint).next().is_some();
        let mut j = SolvedJoint {
            joint,
            parts,
            tie: None,
            tractions: Vec::new(),
            force: [0.0; 3],
            moment: [0.0; 3],
            point: [0.0; 3],
            area: 0.0,
        };
        if one_mesh && !sliding {
            let mut middle = [0.0; 3];
            for [t, _] in matched(mesh, joint) {
                let [p, q, r] = t.map(|n| mesh.nodes[n]);
                let a = crate::surface::norm(cross(sub(q, p), sub(r, p))) / 2.0;
                j.area += a;
                (0..3).for_each(|k| middle[k] += a * (p[k] + q[k] + r[k]) / 3.0);
            }
            j.point = middle.map(|v| v / j.area);
            out.push(j);
            continue;
        }
        let mut sides = [&joint.a, &joint.b].map(|t| triangles(project, mesh, t));
        if one_mesh {
            // Only the triangles that lie on each other, in pairs.
            sides = [0, 1].map(|k| {
                let surface: HashMap<[usize; 3], Option<Surface>> =
                    sides[k].iter().map(|(t, s)| (sorted(*t), *s)).collect();
                matched(mesh, joint)
                    .map(|m| (m[k], surface.get(&sorted(m[k])).copied().flatten()))
                    .collect()
            });
        }
        let [a, b] = sides;
        let limit = gap_limit(study, joint, mesh);
        let side = |triangles, k: usize| Side {
            triangles,
            d: &bodies[parts[k]].d,
        };
        let tie = Tie::new(tm, &side(a, 0), &side(b, 1), one_mesh, sliding, limit)?;
        if tie.points.is_empty() {
            return Err(SolveError::NotSupported(format!(
                "Joint '{}': the meshes of its two faces do not meet anywhere. Use a smaller \
                 element size, or type a larger gap for this joint.",
                joint.name
            )));
        }
        j.point = tie.centre();
        j.area = tie.area();
        j.tie = Some(tie);
        out.push(j);
    }
    Ok(out)
}

pub(crate) fn sorted(mut t: [usize; 3]) -> [usize; 3] {
    t.sort_unstable();
    t
}

/// Nodes that become one node of the equations.
struct Merge(Vec<usize>);

impl Merge {
    fn new(n: usize) -> Self {
        Self((0..n).collect())
    }

    fn root(&mut self, mut n: usize) -> usize {
        while self.0[n] != n {
            self.0[n] = self.0[self.0[n]];
            n = self.0[n];
        }
        n
    }

    fn join(&mut self, a: usize, b: usize) {
        let (a, b) = (self.root(a), self.root(b));
        self.0[a.max(b)] = a.min(b);
    }

    /// The number of every node in the equations, in the order of the nodes, and how many.
    fn places(mut self) -> (Vec<usize>, usize) {
        let mut next = 0;
        let mut out = vec![0; self.0.len()];
        for n in 0..out.len() {
            let r = self.root(n);
            if r == n {
                out[n] = next;
                next += 1;
            } else {
                out[n] = out[r]; // r < n
            }
        }
        (out, next)
    }
}

/// Which coupling every place follows. A place in two is refused.
fn slaves(
    couplings: &[RigidCoupling],
    names: &[String],
    n: usize,
) -> Result<Vec<Option<usize>>, SolveError> {
    let mut of: Vec<Option<usize>> = vec![None; n];
    for (c, rc) in couplings.iter().enumerate() {
        for &p in &rc.nodes {
            if let Some(other) = of[p] {
                return Err(SolveError::NotSupported(format!(
                    "'{}' and '{}' hold the same points of the parts stiffly. Give each its own \
                     faces that do not touch, or make a remote load flexible.",
                    names.get(other).map_or("", String::as_str),
                    names.get(c).map_or("", String::as_str)
                )));
            }
            of[p] = Some(c);
        }
    }
    Ok(of)
}

/// The conditions that the supports of the nodes of `rc` put on its six unknowns, turns
/// measured in lengths of `size`: the place, the direction in the frame, the row, the value.
fn conditions<'a>(
    rc: &'a RigidCoupling,
    frames: &'a [Option<NodeFrame>],
    positions: &'a [Point],
    size: f64,
) -> impl Iterator<Item = (usize, usize, [f64; 6], f64)> + 'a {
    rc.nodes.iter().flat_map(move |&p| {
        let r = sub(positions[p], rc.point);
        frames[p].iter().flat_map(move |fr| {
            (fr.n_free..3).map(move |kk| {
                let t = fr.t[kk];
                let m = cross(r, t);
                let row = [t[0], t[1], t[2], m[0] / size, m[1] / size, m[2] / size];
                (p, kk, row, fr.g[kk])
            })
        })
    })
}

fn reach(rc: &RigidCoupling, positions: &[Point]) -> f64 {
    let far = |p: &usize| crate::surface::norm(sub(positions[*p], rc.point));
    rc.nodes.iter().map(far).fold(0.0, f64::max).max(1e-9)
}

/// Where fixtures hold nodes that follow a rigid coupling: what is left free of each
/// coupling's six unknowns. Every condition t · u = g of a node becomes one on the unknowns,
/// because u = A q; they are made orthonormal like the conditions at a node (`constraints`).
fn hold_couplings(
    couplings: &[RigidCoupling],
    names: &[String],
    frames: &[Option<NodeFrame>],
    positions: &[Point],
) -> Result<Vec<RefFrame>, SolveError> {
    let mut out = Vec::with_capacity(couplings.len());
    for (c, rc) in couplings.iter().enumerate() {
        let size = reach(rc, positions);
        let mut dirs: Vec<([f64; 6], f64)> = Vec::new();
        for (_, _, row, g) in conditions(rc, frames, positions, size) {
            let (v, value) = reduced(&dirs, row, g);
            let len = v.iter().map(|x| x * x).sum::<f64>().sqrt();
            if len < 1e-6 {
                if value.abs() > 1e-9 * (1.0 + g.abs()) {
                    return Err(SolveError::NotSupported(format!(
                        "'{}' keeps its faces stiff, but a fixture on some of the same points \
                         asks them to change shape. Pick other faces for one of them.",
                        names.get(c).map_or("", String::as_str)
                    )));
                }
                continue;
            }
            dirs.push((v.map(|x| x / len), value / len));
        }
        // Complete to six directions; the free ones first.
        let mut all = dirs.clone();
        while all.len() < 6 {
            let mut best = ([0.0; 6], 0.0);
            for k in 0..6 {
                let mut e = [0.0; 6];
                e[k] = 1.0;
                let v = reduced(&all, e, 0.0).0;
                let len = v.iter().map(|x| x * x).sum::<f64>().sqrt();
                if len > best.1 {
                    best = (v.map(|x| x / len), len);
                }
            }
            all.push((best.0, 0.0));
        }
        let n_free = 6 - dirs.len();
        all.rotate_left(dirs.len());
        let turned = |v: [f64; 6]| -> [f64; 6] {
            std::array::from_fn(|i| if i < 3 { v[i] } else { v[i] / size })
        };
        let mut known = [0.0; 6];
        for (d, g) in &dirs {
            (0..6).for_each(|i| known[i] += g * d[i]);
        }
        out.push(RefFrame {
            t: std::array::from_fn(|k| turned(all[k].0)),
            n_free,
            known: turned(known),
        });
    }
    Ok(out)
}

/// A condition less what the orthonormal ones `dirs` already say.
fn reduced(dirs: &[([f64; 6], f64)], row: [f64; 6], g: f64) -> ([f64; 6], f64) {
    let (mut v, mut value) = (row, g);
    for (d, gd) in dirs {
        let c: f64 = (0..6).map(|i| d[i] * v[i]).sum();
        (0..6).for_each(|i| v[i] -= c * d[i]);
        value -= c * gd;
    }
    (v, value)
}

/// The forces of the fixtures on nodes that follow a rigid coupling. `left` gives the force
/// that fixtures and coupling together put on a place. The coupling itself is in balance
/// (but for its own load), so the fixtures carry the whole of Σ Aᵀ left − load; it is shared
/// over their conditions in the smallest way that adds up to it: with C the rows of
/// [`conditions`], λ = C (Cᵀ C)⁺ (Σ Aᵀ left − load).
fn held_reactions(
    rc: &RigidCoupling,
    frames: &[Option<NodeFrame>],
    positions: &[Point],
    left: impl Fn(usize) -> Point,
) -> Vec<(usize, Option<usize>, Point)> {
    let size = reach(rc, positions);
    let rows: Vec<_> = conditions(rc, frames, positions, size).collect();
    if rows.is_empty() {
        return Vec::new();
    }
    let mut g = [0.0; 6];
    for &p in &rc.nodes {
        let v = left(p);
        let m = cross(sub(positions[p], rc.point), v);
        for k in 0..3 {
            g[k] += v[k];
            g[3 + k] += m[k] / size;
        }
    }
    for k in 0..3 {
        g[k] -= rc.force[k];
        g[3 + k] -= rc.moment[k] / size;
    }
    let mut c = [[0.0; 6]; 6];
    for (_, _, r, _) in &rows {
        for i in 0..6 {
            for j in 0..6 {
                c[i][j] += r[i] * r[j];
            }
        }
    }
    let (values, vectors) = checks::jacobi_eigen(c);
    let max = values.iter().copied().fold(0.0, f64::max);
    let mut y = [0.0; 6];
    for k in (0..6).filter(|&k| values[k] > 1e-12 * max) {
        let s: f64 = (0..6).map(|i| vectors[i][k] * g[i]).sum::<f64>() / values[k];
        (0..6).for_each(|i| y[i] += s * vectors[i][k]);
    }
    rows.iter()
        .filter_map(|(p, kk, r, _)| {
            let fr = frames[*p].as_ref()?;
            let l: f64 = (0..6).map(|i| r[i] * y[i]).sum();
            Some((*p, fr.owner[*kk], fr.t[*kk].map(|t| l * t)))
        })
        .collect()
}

/// The forces of the joints with one mesh, from what is `left` at the nodes: at every place
/// the leftovers of the copies are the sums of the forces of the joints between them.
fn share_out(
    joints: &mut [SolvedJoint],
    pairs: &[Vec<[usize; 2]>],
    place: &[usize],
    copies: &[Vec<usize>],
    left: &[f64],
    nodes: &[Point],
) -> Result<(), SolveError> {
    let mut at: BTreeMap<usize, Vec<(usize, [usize; 2])>> = BTreeMap::new();
    for (j, list) in pairs.iter().enumerate() {
        for ab in list {
            at.entry(place[ab[0]]).or_default().push((j, *ab));
        }
    }
    for (p, links) in at {
        let copies = &copies[p];
        let n = copies.len();
        let index = |node: usize| copies.iter().position(|c| *c == node).unwrap_or(0);
        // With forces F = φ_a − φ_b along every joint the balance of the copies is the graph
        // Laplacian L φ = left; this is the solution with the smallest forces. L has the
        // null space (1, …, 1), which the added 1/n fills.
        let mut l = vec![1.0 / n as f64; n * n];
        for (_, [a, b]) in &links {
            let (a, b) = (index(*a), index(*b));
            l[a * n + a] += 1.0;
            l[b * n + b] += 1.0;
            l[a * n + b] -= 1.0;
            l[b * n + a] -= 1.0;
        }
        let mut rhs: Vec<f64> = (copies.iter())
            .flat_map(|c| left[3 * c..3 * c + 3].iter().copied())
            .collect();
        connectors::small_solve(&mut l, n, &mut rhs, 3).ok_or_else(|| {
            SolveError::Numerical("the forces where joints meet could not be found.".into())
        })?;
        for (j, [a, b]) in links {
            let (ia, ib) = (index(a), index(b));
            let force: Point = std::array::from_fn(|k| rhs[3 * ia + k] - rhs[3 * ib + k]);
            let joint = &mut joints[j];
            let m = cross(sub(nodes[a], joint.point), force);
            for k in 0..3 {
                joint.force[k] += force[k];
                joint.moment[k] += m[k];
            }
        }
    }
    Ok(())
}

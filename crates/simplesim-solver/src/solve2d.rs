//! The 2D solve: plane stress, plane strain and axisymmetric studies on a Tri3 / Tri6
//! mesh of a section (`FeMesh::plane` is set).
//!
//! The mesh nodes are in world coordinates on the section plane; the solve works in the
//! section's own axes (u, v) from [`PlaneFrame::to_local`] (axisymmetric: u = r, v = a).
//! To share the equation numbering, assembly, Cholesky solve and reactions with 3D, every
//! node keeps three unknowns (u, v, n) and the out-of-plane one is fixed at every node,
//! so it never becomes an equation: two equations per free node, as the element maths
//! in `element2d` has. Results are turned back into world axes at the end: displacement
//! u·U + v·V, stress through [`PlaneFrame::stress_to_world`] (the out-of-plane component
//! is σzz in plane strain, the hoop stress σθθ in axisymmetric, 0 in plane stress).
//!
//! Axisymmetric notes:
//! - Nodes on the axis (r = 0) get u_r = 0 automatically. The exact stiffness of a
//!   radial movement there is infinite (the hoop strain u_r / r), so the exact solution
//!   has u_r = 0; the quadrature (no point on r = 0) would leave a small spurious value.
//!   This support belongs to no fixture, so it adds to no fixture's reaction.
//! - Forces are totals round the full circle. A radial force component (from a force
//!   vector with a radial part, a normal force or a pressure on a sloping or vertical
//!   edge) is a self-balancing ring load: it pushes outwards (or inwards) all round, so
//!   its total round the circle is zero and the hoops carry it. It is applied in full,
//!   but it is not counted in the totals: applied and reaction totals, and each
//!   fixture's reaction, are the axial part only, and the force balance check is axial.
//! - Gravity acts along the axis only (validation refuses any other direction).

use crate::checks;
use crate::constraints::{Constraints, NodeFrame};
use crate::element2d::{
    Elem2dError, Kind2d, MAX_ND2, MAX_NN2, Mat4, Pt2, body_field_2d, body_load_2d,
    internal_force_2d, nodal_strain_2d, stiffness_2d, stress_from_strain_2d,
};
use crate::field_loads::{self, SpinLine};
use crate::free_parts::{self, FreePartsUsed};
use crate::loads2d::{
    EdgeLoad, Seg, add_edge_field_load, add_edge_load, node_normals, orient_segments,
};
use crate::solve::{
    CANCEL_STRIDE, LinearSystem, SolveError, SolveInput, SolvedFields, check_cancel,
    reactions_with_springs, set_stage, solve_linear,
};
use crate::springs::{self, Spring};
use simplesim_core::run::{FeMesh, MomentBalance, PlaneFrame, Point, RunControl, Stage, von_mises};
use simplesim_core::validate::DIRECTION_TOLERANCE;
use simplesim_core::{
    CompiledMagnitude, EdgeGroup, EdgeId, FixtureKind, ForceDirection, ForceDistribution,
    FreeParts, LoadKind, Target,
};
use std::collections::BTreeSet;

/// A node closer to the axis than this fraction of the section size counts as on it.
const ON_AXIS: f64 = 1e-9;

/// The section edges a 2D target stands for.
fn target_edges(
    target: &Target,
    groups: &[EdgeGroup],
    what: &str,
) -> Result<Vec<EdgeId>, SolveError> {
    match target {
        Target::Edges { edges, .. } => Ok(edges.clone()),
        Target::EdgeGroup { group } => groups
            .iter()
            .find(|g| g.id == *group)
            .map(|g| g.edges.clone())
            .ok_or_else(|| SolveError::EmptyTarget(what.to_string())),
        _ => Err(SolveError::NotSupported(format!(
            "'{what}' is set on faces of the 3D part. In a 2D study, pick edges of the 2D shape."
        ))),
    }
}

/// The oriented boundary segments of `edges` (each edge's list, in order).
fn edge_segments(mesh: &FeMesh, edges: &[EdgeId]) -> Result<Vec<Vec<Seg>>, SolveError> {
    let unique: BTreeSet<EdgeId> = edges.iter().copied().collect();
    unique
        .into_iter()
        .map(|id| {
            let segs = mesh.edge_segs.get(&id).map(Vec::as_slice).unwrap_or(&[]);
            orient_segments(&mesh.tris, &mesh.tri_mid, segs).map_err(|e| {
                SolveError::Numerical(format!(
                    "an edge of the 2D mesh (nodes {} and {}) is not a side of any triangle.",
                    e.corners[0], e.corners[1]
                ))
            })
        })
        .collect()
}

/// A world vector in section axes (u, v), refusing a part off the plane (or, for
/// axisymmetric `axial_only`, off the axis) larger than [`DIRECTION_TOLERANCE`] of its
/// length; `message` gives the plain-English refusal.
fn in_plane(
    w: [f64; 3],
    frame: &PlaneFrame,
    axial_only: bool,
    message: impl FnOnce() -> String,
) -> Result<Pt2, SolveError> {
    if !w.iter().all(|x| x.is_finite()) {
        return Err(SolveError::NotSupported(message()));
    }
    let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let (a, b) = (dot(w, frame.u), dot(w, frame.v));
    let len = dot(w, w).sqrt();
    let kept = if axial_only { b.abs() } else { a.hypot(b) };
    if len - kept > DIRECTION_TOLERANCE * len {
        return Err(SolveError::NotSupported(message()));
    }
    Ok(if axial_only { [0.0, b] } else { [a, b] })
}

/// The centrifugal body force (N/mm³) at a section point (u, v), in section axes, for a
/// spin about `line` (see `field_loads`: b = ρ (ω² r⊥ − α a × r⊥)).
///
/// - Plane stress and plane strain: the axis must be square to the plane (a part
///   spinning about an axis in its plane would bend out of it). With c the point where
///   the axis meets the plane and s = ±1 the side the axis points to (a = s n,
///   n = u × v), r⊥ = x − c and a × r⊥ = s (−r_v, r_u) in section axes, since n × u = v
///   and n × v = −u.
/// - Axisymmetric: the axis must be the axis of symmetry, and b = (ρ ω² r, 0). Speeding
///   up would twist the part round the axis, which the section (radial and axial
///   movement only) cannot show, so a non-zero α is refused.
fn spin_in_section(
    line: &SpinLine,
    frame: &PlaneFrame,
    axi: bool,
    omega: f64,
    alpha: f64,
    rho: f64,
    local: &[Pt2],
) -> Result<Box<dyn Fn(Pt2) -> Pt2>, SolveError> {
    let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let d = line.direction;
    let w2 = omega * omega;
    let size = local
        .iter()
        .flat_map(|p| [p[0].abs(), p[1].abs()])
        .fold(1.0, f64::max);
    if axi {
        // Same line as the axis of symmetry (origin, along v): direction and offset.
        let along = dot(d, frame.v);
        let off: [f64; 3] = std::array::from_fn(|k| frame.origin[k] - line.origin[k]);
        let off_along = dot(off, d);
        let perp: [f64; 3] = std::array::from_fn(|k| off[k] - off_along * d[k]);
        let same =
            1.0 - along.abs() <= DIRECTION_TOLERANCE && dot(perp, perp).sqrt() <= 1e-6 * size;
        if !same {
            return Err(SolveError::NotSupported(
                "in an axisymmetric study the part can only spin about its axis of symmetry. \
                 Pick that axis."
                    .into(),
            ));
        }
        if alpha != 0.0 {
            return Err(SolveError::NotSupported(
                "in an axisymmetric study the spin cannot speed up or slow down (that would \
                 twist the part round its axis, which a 2D section cannot show). Set the \
                 angular acceleration to 0, or use a 3D study."
                    .into(),
            ));
        }
        return Ok(Box::new(move |x: Pt2| [rho * w2 * x[0], 0.0]) as Box<dyn Fn(Pt2) -> Pt2>);
    }
    let n = frame.normal();
    let s_dot = dot(d, n);
    if 1.0 - s_dot.abs() > DIRECTION_TOLERANCE {
        return Err(SolveError::NotSupported(
            "in a 2D study the spin axis must be square to the plane of the 2D shape. Pick an \
             axis at right angles to it."
                .into(),
        ));
    }
    let s = s_dot.signum();
    // Where the axis meets the plane through frame.origin with normal n.
    let t = dot(std::array::from_fn(|k| frame.origin[k] - line.origin[k]), n) / s_dot;
    let c = frame.to_local(std::array::from_fn(|k| line.origin[k] + t * d[k]));
    Ok(Box::new(move |x: Pt2| {
        let r = [x[0] - c[0], x[1] - c[1]];
        // ω² r − α s (−r_v, r_u)
        [
            rho * (w2 * r[0] + alpha * s * r[1]),
            rho * (w2 * r[1] - alpha * s * r[0]),
        ]
    }) as Box<dyn Fn(Pt2) -> Pt2>)
}

fn elem_error(e: usize, err: Elem2dError) -> SolveError {
    match err {
        Elem2dError::Inverted => {
            SolveError::Numerical(format!("Element {e} is inverted or has no area."))
        }
        Elem2dError::CrossesAxis => SolveError::NotSupported(
            "The 2D shape reaches across the axis of symmetry. Pick another axis or shape.".into(),
        ),
    }
}

/// Solves a 2D study. Called by [`crate::solve`] when the mesh has a section plane.
pub(crate) fn solve_2d(
    input: &SolveInput,
    frame: &PlaneFrame,
    extra: &[(usize, usize)],
    free: FreeParts,
    control: &RunControl,
) -> Result<SolvedFields, SolveError> {
    let setup = simplesim_core::timing::Stage::begin("solve 2D: supports and loads");
    let mesh = input.mesh;
    let kind = Kind2d::from_dimension(input.dimension).ok_or_else(|| {
        SolveError::NotSupported(
            "This 3D study was given a 2D mesh. Run it again to make a 3D mesh.".into(),
        )
    })?;
    if let Kind2d::PlaneStress(t) = kind
        && !(t > 0.0 && t.is_finite())
    {
        return Err(SolveError::NotSupported(
            "The plate needs a thickness above zero.".into(),
        ));
    }
    let axi = kind.is_axisymmetric();
    let quadratic = mesh.is_quadratic();
    let nn = if quadratic { 6 } else { 3 };
    let n_nodes = mesh.nodes.len();
    let n_dof = 3 * n_nodes;
    control.update(|p| {
        p.nodes = Some(n_nodes);
        p.elements = Some(mesh.element_count());
        p.equations = Some(mesh.equation_count());
    });
    set_stage(control, Stage::Assembling, 0.30);

    let m = input.material;
    let d: Mat4 =
        crate::orthotropic::elasticity_for_2d(m, input.material_orientation, kind, frame)?;
    let nn_strain =
        crate::orthotropic::plane_stress_nn_strain(m, input.material_orientation, kind, frame)?;
    let local: Vec<Pt2> = mesh.nodes.iter().map(|p| frame.to_local(*p)).collect();

    let mut conn = Vec::with_capacity(mesh.tris.len() * nn);
    for (e, t) in mesh.tris.iter().enumerate() {
        conn.extend_from_slice(t);
        if quadratic {
            conn.extend_from_slice(&mesh.tri_mid[e]);
        }
    }
    let coords = |nodes: &[usize]| -> [Pt2; MAX_NN2] {
        let mut x = [[0.0; 2]; MAX_NN2];
        for (i, &n) in nodes.iter().enumerate() {
            x[i] = local[n];
        }
        x
    };

    // Supports, in section axes (u, v, n). The out-of-plane direction first, at every
    // node, so the later directions stay in the plane (Gram-Schmidt in `Constraints`).
    let mut cons = Constraints::new(n_nodes);
    for node in 0..n_nodes {
        cons.add(node, [0.0, 0.0, 1.0], 0.0, None)?;
    }
    if axi {
        let size = local
            .iter()
            .flat_map(|p| [p[0].abs(), p[1].abs()])
            .fold(0.0, f64::max);
        for (node, p) in local.iter().enumerate() {
            if p[0].abs() <= ON_AXIS * size {
                cons.add(node, [1.0, 0.0, 0.0], 0.0, None)?;
            }
        }
    }
    let mut springs: Vec<Spring> = Vec::new();
    let mut any_fixture = false;
    for (fi, fx) in input
        .fixtures
        .iter()
        .enumerate()
        .filter(|(_, f)| !f.suppressed)
    {
        let edges = target_edges(&fx.target, input.edge_groups, &fx.name)?;
        let per_edge: Vec<Vec<Seg>> = edge_segments(mesh, &edges)?;
        let segs: Vec<Seg> = per_edge.concat();
        if segs.is_empty() {
            return Err(SolveError::EmptyTarget(fx.name.clone()));
        }
        let mut nodes: Vec<usize> = segs
            .iter()
            .flat_map(|s| [Some(s.a), Some(s.b), s.mid])
            .flatten()
            .collect();
        nodes.sort_unstable();
        nodes.dedup();
        match &fx.kind {
            FixtureKind::Fixed => {
                for &node in &nodes {
                    cons.add(node, [1.0, 0.0, 0.0], 0.0, Some(fi))?;
                    cons.add(node, [0.0, 1.0, 0.0], 0.0, Some(fi))?;
                }
            }
            FixtureKind::Roller => {
                // No movement along the edge normal; on a curved edge, the normal at
                // each node. Edge by edge, so a corner between two picked edges is held
                // along both normals (as faces are in 3D).
                for edge_segs in &per_edge {
                    for (node, n) in node_normals(&local, edge_segs) {
                        cons.add(node, [n[0], n[1], 0.0], 0.0, Some(fi))?;
                    }
                }
            }
            FixtureKind::Displacement { x, y, z, system } => {
                // A component along axis e_k (world, or a local system's; see
                // `local_axes`) prescribed: e_k · (u U + v V) = g.
                let axes = crate::local_axes::frame_axes(&crate::local_axes::system_frame(
                    input.coordinate_systems,
                    *system,
                    &fx.name,
                )?);
                for (k, v) in [x, y, z].into_iter().enumerate() {
                    let Some(g) = v else { continue };
                    let e = axes[k];
                    let dot = |a: [f64; 3]| e[0] * a[0] + e[1] * a[1] + e[2] * a[2];
                    let dir = [dot(frame.u), dot(frame.v)];
                    let len = dir[0].hypot(dir[1]);
                    if len < DIRECTION_TOLERANCE {
                        if g.abs() > 0.0 {
                            return Err(SolveError::NotSupported(format!(
                                "'{}' moves the shape out of its plane, which a 2D study \
                                 cannot do. Set that direction to free or zero.",
                                fx.name
                            )));
                        }
                        continue;
                    }
                    for &node in &nodes {
                        cons.add(node, [dir[0] / len, dir[1] / len, 0.0], g / len, Some(fi))?;
                    }
                }
            }
            FixtureKind::Hinge => {
                return Err(SolveError::NotSupported(format!(
                    "'{}' is a hinge, which works in 3D studies only.",
                    fx.name
                )));
            }
            FixtureKind::Cylindrical { .. } => {
                return Err(SolveError::NotSupported(format!(
                    "'{}' is a cylindrical fixture, which works in 3D studies only.",
                    fx.name
                )));
            }
            FixtureKind::Elastic { stiffness_per_area } => {
                // Springs along the edge normal, in section axes (see `springs`).
                let k = *stiffness_per_area;
                if !(k > 0.0 && k.is_finite()) {
                    return Err(SolveError::NotSupported(format!(
                        "'{}': an elastic support needs a stiffness above zero.",
                        fx.name
                    )));
                }
                springs.extend(springs::edge_springs(&local, &segs, kind, k, fi));
            }
        }
        any_fixture = true;
    }
    for &(node, dir) in extra {
        if node >= n_nodes || dir > 1 {
            return Err(SolveError::Numerical("bad extra constraint".into()));
        }
        let mut e = [0.0; 3];
        e[dir] = 1.0;
        cons.add(node, e, 0.0, None)?;
        any_fixture = true;
    }
    if !any_fixture && free.is_stop() {
        return Err(SolveError::NoFixtures);
    }
    if free == FreeParts::InertiaRelief
        && let Some(refusal) = free_parts::inertia_relief_refusal(input, any_fixture)
    {
        return Err(refusal);
    }

    // Loads, 3 entries per node in section axes (the third stays zero).
    let mut f2 = vec![0.0; 2 * n_nodes];
    for load in input.loads.iter().filter(|l| !l.suppressed) {
        if let LoadKind::Gravity { acceleration } = &load.kind {
            if !matches!(load.target, Target::Body) {
                return Err(SolveError::NotSupported(format!(
                    "'{}': gravity acts on the whole 2D shape, not on edges.",
                    load.name
                )));
            }
            if !(m.density > 0.0 && m.density.is_finite()) {
                return Err(SolveError::NotSupported(format!(
                    "'{}': the material has no density, so gravity has no weight to apply. \
                     Enter a density for the material.",
                    load.name
                )));
            }
            let a = in_plane(acceleration.to_array(), frame, axi, || {
                if axi {
                    format!(
                        "'{}': in an axisymmetric study gravity must act along the axis.",
                        load.name
                    )
                } else {
                    format!(
                        "'{}': gravity must lie in the plane of the 2D shape.",
                        load.name
                    )
                }
            })?;
            for (e, nodes) in conn.chunks(nn).enumerate() {
                let mut fe = [0.0; MAX_ND2];
                body_load_2d(nn, kind, &coords(nodes), m.density, a, &mut fe)
                    .map_err(|err| elem_error(e, err))?;
                for (i, &node) in nodes.iter().enumerate() {
                    f2[2 * node] += fe[2 * i];
                    f2[2 * node + 1] += fe[2 * i + 1];
                }
            }
            continue;
        }
        if let LoadKind::Centrifugal {
            rpm,
            axis,
            angular_acceleration,
        } = &load.kind
        {
            if !matches!(load.target, Target::Body) {
                return Err(SolveError::NotSupported(format!(
                    "'{}': a centrifugal load acts on the whole 2D shape, not on edges.",
                    load.name
                )));
            }
            let (omega, alpha) =
                field_loads::spin_values(*rpm, *angular_acceleration, m.density, &load.name)?;
            let line = field_loads::spin_line(
                axis,
                input.part_faces,
                input.coordinate_systems,
                &load.name,
            )?;
            let b = spin_in_section(&line, frame, axi, omega, alpha, m.density, &local)
                .map_err(field_loads::named(&load.name))?;
            for (e, nodes) in conn.chunks(nn).enumerate() {
                let mut fe = [0.0; MAX_ND2];
                body_field_2d(nn, kind, &coords(nodes), &b, &mut fe)
                    .map_err(|err| elem_error(e, err))?;
                for (i, &node) in nodes.iter().enumerate() {
                    f2[2 * node] += fe[2 * i];
                    f2[2 * node + 1] += fe[2 * i + 1];
                }
            }
            continue;
        }
        if let LoadKind::Pressure { value } | LoadKind::ForcePerArea { value, .. } = &load.kind {
            let compiled =
                field_loads::compile_magnitude(value, input.coordinate_systems, &load.name)?;
            let direction = match &load.kind {
                LoadKind::ForcePerArea { direction, .. } => {
                    match field_loads::area_direction(
                        direction,
                        input.coordinate_systems,
                        &load.name,
                    )? {
                        None => None,
                        Some(d) => Some(in_plane(d, frame, axi, || {
                            if axi {
                                format!(
                                    "'{}': in an axisymmetric study a force per area in a \
                                     fixed direction must act along the axis (or use the \
                                     edge normal).",
                                    load.name
                                )
                            } else {
                                format!(
                                    "'{}': the force per area must lie in the plane of the \
                                     2D shape.",
                                    load.name
                                )
                            }
                        })?),
                    }
                }
                _ => None,
            };
            let edges = target_edges(&load.target, input.edge_groups, &load.name)?;
            let segs: Vec<Seg> = edge_segments(mesh, &edges)?.concat();
            if segs.is_empty() {
                return Err(SolveError::EmptyTarget(load.name.clone()));
            }
            match (&compiled, direction) {
                // A plain pressure (or an equation that uses no position) keeps the
                // uniform pressure's rule, so it is solved exactly as before.
                (CompiledMagnitude::Value(v), None) => {
                    add_edge_load(&local, &segs, kind, EdgeLoad::Pressure(*v), &mut f2);
                }
                (c, direction) => {
                    add_edge_field_load(&local, &segs, kind, c, direction, frame, &mut f2)
                        .map_err(field_loads::named(&load.name))?;
                }
            }
            continue;
        }
        let (edge_load, per_edge) = match &load.kind {
            LoadKind::Force {
                direction,
                distribution,
            } => {
                let l = match direction {
                    ForceDirection::Vector { force, system } => {
                        let local = crate::local_axes::system_frame(
                            input.coordinate_systems,
                            *system,
                            &load.name,
                        )?;
                        let world = crate::local_axes::to_world(&local, force.to_array());
                        EdgeLoad::Vector(in_plane(world, frame, false, || {
                            format!(
                                "'{}': the force must lie in the plane of the 2D shape.",
                                load.name
                            )
                        })?)
                    }
                    ForceDirection::Normal { magnitude } => EdgeLoad::Normal(*magnitude),
                };
                (l, *distribution == ForceDistribution::PerFace)
            }
            _ => {
                return Err(SolveError::NotSupported(format!(
                    "'{}': this kind of load cannot be used in a 2D study.",
                    load.name
                )));
            }
        };
        let edges = target_edges(&load.target, input.edge_groups, &load.name)?;
        let per: Vec<Vec<Seg>> = edge_segments(mesh, &edges)?;
        let groups: Vec<Vec<Seg>> = if per_edge { per } else { vec![per.concat()] };
        if groups.iter().all(Vec::is_empty) {
            return Err(SolveError::EmptyTarget(load.name.clone()));
        }
        for segs in groups.iter().filter(|g| !g.is_empty()) {
            add_edge_load(&local, segs, kind, edge_load, &mut f2);
        }
    }
    let mut f = vec![0.0; n_dof];
    for node in 0..n_nodes {
        f[3 * node] = f2[2 * node];
        f[3 * node + 1] = f2[2 * node + 1];
    }

    // Parts without enough fixtures (see `free_parts`), in section axes.
    let applied = f.clone();
    let mut relief = None;
    let soft_slot = input.fixtures.len();
    match free {
        FreeParts::Stop => {}
        FreeParts::InertiaRelief => {
            let r = free_parts::inertia_relief_2d(&local, &conn, nn, kind, m.density, &f2)?;
            for node in 0..n_nodes {
                f[3 * node] += r.loads[2 * node];
                f[3 * node + 1] += r.loads[2 * node + 1];
            }
            for &(node, dir) in &r.holds {
                cons.add(node, dir, 0.0, None)?;
            }
            relief = Some(r);
        }
        FreeParts::SoftSprings => {
            // Axisymmetric: E × the axial extent (the springs act along the axis).
            let (lo, hi) = local
                .iter()
                .map(|p| p[1])
                .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), v| {
                    (lo.min(v), hi.max(v))
                });
            let scale = match kind {
                Kind2d::PlaneStress(t) => m.youngs_modulus * t,
                Kind2d::PlaneStrain => m.youngs_modulus,
                Kind2d::Axisymmetric => m.youngs_modulus * (hi - lo),
            };
            let dirs: &[[f64; 3]] = if axi {
                &[[0.0, 1.0, 0.0]]
            } else {
                &[[1.0, 0.0, 0.0], [0.0, 1.0, 0.0]]
            };
            let k = free_parts::soft_spring_stiffness(scale, n_nodes);
            springs.extend(free_parts::soft_springs(n_nodes, dirs, k, soft_slot));
        }
    }
    let frames: Vec<Option<NodeFrame>> = cons.into_frames();
    if free.is_stop() {
        let spring_blocks = springs::restraint_blocks(&springs, n_nodes);
        if let Some(message) =
            checks::free_motion_message_2d(&local, &frames, &spring_blocks, axi, frame)
        {
            return Err(SolveError::FreeMotion(message));
        }
    }

    setup.end();
    // Element matrices: the 2D (u, v) matrix spread into the (u, v, n) layout.
    let (u, residual) = solve_linear(
        &LinearSystem {
            conn: &conn,
            nn,
            positions: &mesh.nodes,
            frames: &frames,
            f: &f,
            element_count: mesh.tris.len(),
            springs: &springs,
            couplings: &[],
            slave_of: &[],
            ties: None,
            held: &[],
            turning_from: usize::MAX,
        },
        |e, nodes, ke| {
            let mut k2 = [0.0; MAX_ND2 * MAX_ND2];
            stiffness_2d(nn, kind, &coords(nodes), &d, &mut k2)
                .map_err(|err| elem_error(e, err))?;
            let (n2, n3) = (2 * nn, 3 * nn);
            ke[..n3 * n3].fill(0.0);
            for a in 0..n2 {
                for b in 0..n2 {
                    ke[(3 * (a / 2) + a % 2) * n3 + 3 * (b / 2) + b % 2] = k2[a * n2 + b];
                }
            }
            Ok(())
        },
        control,
    )
    .map_err(|e| match (e, free) {
        (SolveError::FreeToMove, FreeParts::SoftSprings) => free_parts::soft_springs_cannot_hold(),
        (e, _) => e,
    })?;
    check_cancel(control)?;
    set_stage(control, Stage::Stresses, 0.85);

    // Stresses at nodes (averaged over the elements around each node) and K u.
    let _recover = simplesim_core::timing::Stage::begin("recover 2D: stresses and reactions");
    let mut sum = vec![[0.0; 4]; n_nodes];
    let mut strain_sum = vec![[0.0; 4]; n_nodes];
    let mut count = vec![0u32; n_nodes];
    let mut internal = vec![0.0; n_dof];
    for (e, nodes) in conn.chunks(nn).enumerate() {
        if e % CANCEL_STRIDE == 0 {
            check_cancel(control)?;
        }
        let x = coords(nodes);
        let mut ue = [0.0; MAX_ND2];
        for (i, &node) in nodes.iter().enumerate() {
            ue[2 * i] = u[3 * node];
            ue[2 * i + 1] = u[3 * node + 1];
        }
        // Strain once per node, stress from it (σ = D ε as `nodal_stress_2d`; the plane
        // stress ε_nn added by `nodal_strain_2d` meets D's zero nn column).
        let mut eps = nodal_strain_2d(nn, kind, &x, m.poisson_ratio, &ue)
            .map_err(|err| elem_error(e, err))?;
        if let Some(c) = nn_strain {
            // Orthotropic plane stress: the ε_nn that makes σ_nn = 0 for this material.
            for ei in eps.iter_mut() {
                ei[2] = c[0] * ei[0] + c[1] * ei[1] + c[2] * ei[3];
            }
        }
        let s: Vec<[f64; 4]> = eps.iter().map(|ei| stress_from_strain_2d(&d, ei)).collect();
        for (i, (si, ei)) in s.iter().zip(&eps).enumerate() {
            let node = nodes[i];
            for c in 0..4 {
                sum[node][c] += si[c];
                strain_sum[node][c] += ei[c];
            }
            count[node] += 1;
        }
        let fe = internal_force_2d(nn, kind, &x, &d, &ue).map_err(|err| elem_error(e, err))?;
        for (i, &node) in nodes.iter().enumerate() {
            internal[3 * node] += fe[2 * i];
            internal[3 * node + 1] += fe[2 * i + 1];
        }
    }
    let stress: Vec<[f64; 6]> = sum
        .iter()
        .zip(&count)
        .map(|(s, &c)| {
            let c = f64::from(c.max(1));
            frame.stress_to_world(s.map(|v| v / c))
        })
        .collect();
    let strain: Vec<[f64; 6]> = strain_sum
        .iter()
        .zip(&count)
        .map(|(s, &c)| {
            let c = f64::from(c.max(1));
            frame.strain_to_world(s.map(|v| v / c))
        })
        .collect();
    let vm = stress.iter().map(von_mises).collect();

    // Reactions and totals in section axes, then in world axes. Axisymmetric: axial part
    // only (see the module notes).
    let slots = input.fixtures.len() + usize::from(free == FreeParts::SoftSprings);
    let (mut r_local, mut supports_local, mut force_scale) =
        reactions_with_springs(&frames, &springs, &u, &mut internal, &f, slots);
    let mut free_used = None;
    let to_world_vec =
        |v: [f64; 2]| -> Point { std::array::from_fn(|i| v[0] * frame.u[i] + v[1] * frame.v[i]) };
    match (&relief, free) {
        (Some(r), _) => {
            // The inertia loads count with the reactions: applied + reactions + inertia = 0.
            for node in 0..n_nodes {
                r_local[0] += r.loads[2 * node];
                r_local[1] += r.loads[2 * node + 1];
            }
            let normal = frame.normal();
            free_used = Some(FreePartsUsed::InertiaRelief {
                support_share: free_parts::hold_share(&r.holds, &internal, &f, &applied),
                acceleration: to_world_vec(r.acceleration),
                angular_acceleration: normal.map(|c| c * r.angular),
            });
        }
        (None, FreeParts::SoftSprings) => {
            supports_local.truncate(input.fixtures.len());
            let soft: Vec<Spring> = springs
                .iter()
                .filter(|s| s.owner == soft_slot)
                .cloned()
                .collect();
            let (fs, _) = springs::spring_forces(&soft, &u, n_dof, 0);
            let (rigid_motion, elastic_motion) = free_parts::rigid_split_2d(&local, &u, axi);
            free_used = Some(FreePartsUsed::SoftSprings {
                spring_share: free_parts::spring_share(&fs, &applied),
                rigid_motion,
                elastic_motion,
            });
        }
        _ => {}
    }
    if axi {
        // Judge the axial balance against axial forces only (springs included).
        let (fs, _) = springs::spring_forces(&springs, &u, n_dof, 0);
        force_scale = (0..n_nodes)
            .map(|n| {
                f[3 * n + 1].abs()
                    + (internal[3 * n + 1] - f[3 * n + 1]).abs()
                    + fs[3 * n + 1].abs()
            })
            .sum();
    }
    let mut applied_local = [0.0; 3];
    for node in 0..n_nodes {
        applied_local[0] += applied[3 * node];
        applied_local[1] += applied[3 * node + 1];
    }
    let to_world = |v: Point| -> Point {
        let a = if axi { 0.0 } else { v[0] };
        std::array::from_fn(|i| a * frame.u[i] + v[1] * frame.v[i])
    };
    let reaction_total = to_world(r_local);
    let applied_total = to_world(applied_local);
    // Moments: about the section origin in section axes (positions (u, v, 0)), then
    // about the world origin: M = R m + o × F (R = [u v n]). Axisymmetric: the axial
    // resultant acts on the axis (the radial ring forces have no resultant and no
    // moment), so M = o × F with o on the axis.
    let local3: Vec<Point> = local.iter().map(|p| [p[0], p[1], 0.0]).collect();
    let moments_local = crate::reactions::fixture_moments(
        &frames,
        &springs,
        &u,
        &internal,
        &f,
        &local3,
        input.fixtures.len(),
    );
    let normal = frame.normal();
    let support_moments: Vec<Point> = supports_local
        .iter()
        .zip(&moments_local)
        .map(|(force, m)| {
            let fw = to_world(*force);
            let about_origin = crate::reactions::cross(frame.origin, fw);
            if axi {
                about_origin
            } else {
                std::array::from_fn(|i| {
                    m[0] * frame.u[i] + m[1] * frame.v[i] + m[2] * normal[i] + about_origin[i]
                })
            }
        })
        .collect();
    // Moment balance (plane studies): about the centre of the 2D mesh, the moment about
    // the section normal only, then in world axes (the point in world coordinates, the
    // moments along the normal). Axisymmetric: not checked (see
    // `simplesim_core::run::MomentBalance`: ring loads have no moment about the axis).
    let moment_balance = (!axi).then(|| {
        let centre = checks::box_centre(&local3);
        let m = checks::moment_balance(
            &checks::MomentTerms {
                positions: &local3,
                frames: &frames,
                springs: &springs,
                u: &u,
                internal: &internal,
                f: &f,
                applied: &applied,
                couplings: &[],
            },
            centre,
            true,
        );
        MomentBalance {
            reference: std::array::from_fn(|i| {
                frame.origin[i] + centre[0] * frame.u[i] + centre[1] * frame.v[i]
            }),
            applied: normal.map(|c| c * m.applied[2]),
            reaction: normal.map(|c| c * m.reaction[2]),
            scale: m.scale,
        }
    });
    let support_reactions: Vec<Point> = supports_local.into_iter().map(to_world).collect();
    let support_own = crate::solve::own_axes_reactions(
        input.fixtures,
        input.coordinate_systems,
        &support_reactions,
    );
    let displacement = (0..n_nodes)
        .map(|n| std::array::from_fn(|i| u[3 * n] * frame.u[i] + u[3 * n + 1] * frame.v[i]))
        .collect();
    Ok(SolvedFields {
        displacement,
        stress,
        von_mises: vm,
        strain,
        support_moments,
        reaction_total,
        applied_total,
        applied_moment: [0.0; 3],
        reaction_moment: [0.0; 3],
        support_reactions,
        support_own,
        checks: {
            let mut c = checks::make_checks(
                residual,
                checks::force_balance(applied_total, reaction_total, force_scale),
            );
            c.free_parts = free_used;
            c.moment_balance = moment_balance;
            c
        },
    })
}

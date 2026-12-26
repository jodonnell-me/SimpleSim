//! Shells in a study: their elements from the mesh, fixtures and loads.

use super::push::{Push, Takes};
use super::sides::Areas;
use super::{ShellPart, Thin, density, isotropic};
use crate::checks::jacobi_eigen;
use crate::constraints::{self, Constraints};
use crate::coupling::{self, RigidCoupling, cross};
use crate::element2d::{TRI_EDGES, tri_rule_degree4};
use crate::field_loads;
use crate::hinge;
use crate::loads::{EdgeMap, FaceLoad, perp_offset, tri_nodes};
use crate::local_axes::{self, CylAxis, CylMovements};
use crate::shell::{Elasticity, Shell, ShellError, Side};
use crate::solve::{SolveError, area_load, compiled_magnitude, point_conditions, remote_values};
use crate::springs::{self, Spring};
use crate::surface::{add_scaled, dot, norm, sub};
use simplesim_core::run::Point;
use simplesim_core::shell::SurfacePosition;
use simplesim_core::{
    Face, FaceId, Fixture, FixtureKind, Load, LoadKind, Movement, PartEdgeId, PartId, Project,
    Study, Target,
};
use std::collections::{BTreeSet, HashMap};

/// Below this share of the largest eigenvalue two sheets lie so nearly in one plane (20° or
/// less) that where their middles meet is not looked for: with different thicknesses that is far
/// away. See [`super::wedges`] for what is done there.
pub(super) const NEARLY_FLAT: f64 = 0.03;

/// Where the middles of the sheets round a node meet: `sheets` has the normal and the way from the
/// node `x` to the middle along it, of each. The nearest p to x with nᵢ·(p − x) = offsetᵢ, in the
/// least-squares sense: (Σ nᵢ nᵢᵀ)(p − x) = Σ offsetᵢ nᵢ, without the directions in which the
/// sheets hardly differ: those whose eigenvalue is below the share `flat` of the largest.
pub(super) fn middle_point(x: Point, sheets: &[(Point, f64)], flat: f64) -> Point {
    let (mut a, mut b) = ([[0.0; 3]; 3], [0.0; 3]);
    for (n, offset) in sheets {
        for i in 0..3 {
            b[i] += offset * n[i];
            (0..3).for_each(|j| a[i][j] += n[i] * n[j]);
        }
    }
    let (values, vectors) = jacobi_eigen(a);
    let largest = values.iter().copied().fold(0.0, f64::max);
    let mut p = x;
    for k in (0..3).filter(|k| values[*k] > flat * largest) {
        let v: Point = std::array::from_fn(|i| vectors[i][k]);
        p = add_scaled(p, dot(v, b) / values[k], v);
    }
    p
}

impl ShellPart<'_> {
    pub(super) fn named(&self, why: ShellError) -> SolveError {
        SolveError::NotSupported(format!("Part '{}': {why}", self.name))
    }
}

/// What a load on edges acts on: the elements with the local number of the edge, and the share
/// of the load each takes (a half where two elements share the edge).
type EdgePieces = Vec<(usize, usize, f64)>;

impl<'a> Thin<'a> {
    pub(super) fn add_shells(
        &mut self,
        project: &'a Project,
        study: &'a Study,
    ) -> Result<(), SolveError> {
        let shells = &self.mesh.shells;
        for p in &shells.parts {
            let missing =
                || SolveError::Numerical("a part of the mesh is not in the study.".into());
            let part = project.part(p.part).ok_or_else(missing)?;
            let who = format!("Part '{}'", part.name);
            let (material, _) = (project.part_material(study, part.id))
                .ok_or_else(|| SolveError::NotSupported(format!("{who} has no material.")))?;
            let material = isotropic(material, &who, "a shell")?;
            let elasticity = Elasticity::isotropic(material.youngs_modulus, material.poisson_ratio)
                .map_err(|why| SolveError::NotSupported(format!("{who}: {why}")))?;
            self.shells.push(ShellPart {
                id: part.id,
                name: &part.name,
                material,
                elasticity,
                elements: p.elements.clone(),
            });
        }
        // The sheets round every node, each once.
        let mut round: HashMap<usize, Vec<(Point, f64)>> = HashMap::new();
        for f in &shells.faces {
            let offset = f.position.middle_offset(f.thickness);
            for e in f.elements.clone() {
                for (n, v) in shells.nodes_of(e).into_iter().zip(shells.normals_of(e)) {
                    let list = round.entry(n).or_default();
                    let same = |(w, o): &(Point, f64)| {
                        norm(sub(*w, v)) < 1e-3 && (o - offset).abs() < 1e-9 * f.thickness
                    };
                    if !list.iter().any(same) {
                        list.push((v, offset));
                    }
                }
            }
        }
        for (&n, sheets) in &round {
            self.points[n] = middle_point(self.mesh.nodes[n], sheets, NEARLY_FLAT);
        }
        self.wedges = super::wedges::wedges(self, project, &round);
        for (n, p) in &self.wedges.points {
            self.points[*n] = *p;
        }
        self.middles = super::middles::middles(self.mesh, &round, &self.wedges.points);
        self.lower_middles();
        for (n, slide) in &self.middles.slides {
            self.points[*n] = add_scaled(self.points[*n], 1.0, *slide);
        }
        // Between the folds the nodes go with the middle.
        let mut gone = vec![false; self.mesh.nodes.len()];
        for (e, (places, _)) in &self.middles.moved {
            let below = shells.middle_of(*e, &self.mesh.nodes).unwrap_or_default();
            for ((n, to), from) in shells.nodes_of(*e).into_iter().zip(places).zip(below) {
                let flat = round
                    .get(&n)
                    .is_some_and(|r| r.iter().all(|(v, _)| norm(sub(*v, r[0].0)) < 1e-3));
                if flat && !std::mem::replace(&mut gone[n], true) {
                    self.points[n] = add_scaled(self.points[n], 1.0, sub(*to, from));
                }
            }
        }
        if !shells.tri_mid.is_empty() {
            let mut map = EdgeMap::new();
            for (t, mid) in shells.tris.iter().zip(&shells.tri_mid) {
                for (k, [a, b]) in TRI_EDGES.into_iter().enumerate() {
                    map.insert((t[a].min(t[b]), t[a].max(t[b])), mid[k]);
                }
            }
            self.edges = Some(map);
        }
        Ok(())
    }

    /// An element; without its stiffness it is good for loads only.
    pub(super) fn element(
        &self,
        part: &ShellPart,
        e: usize,
        stiff: bool,
    ) -> Result<Shell, SolveError> {
        let thickness = self.thickness_of(e).unwrap_or(0.0);
        self.made(part, e, self.middle_of(e), thickness, stiff)
    }

    /// The same for the loads on its CAD face: it goes on to the edge of the picked face, also where the
    /// middle of the sheet ends before it ([`super::middles`]).
    fn below_face(&self, part: &ShellPart, e: usize) -> Result<Shell, SolveError> {
        let shells = &self.mesh.shells;
        let middles = shells.middle_of(e, &self.mesh.nodes);
        let shape = middles.map(|m| (m, shells.normals_of(e)));
        let thickness = shells.face_of(e).map_or(0.0, |f| f.thickness);
        self.made(part, e, shape, thickness, false)
    }

    /// Where the middle of an element is at its nodes, and the normals there.
    pub(super) fn middle_of(&self, e: usize) -> Option<(Vec<Point>, Vec<Point>)> {
        let shells = &self.mesh.shells;
        match self.middles.moved.get(&e) {
            Some(known) => Some(known.clone()),
            None => Some((shells.middle_of(e, &self.mesh.nodes)?, shells.normals_of(e))),
        }
    }

    fn made(
        &self,
        part: &ShellPart,
        e: usize,
        shape: Option<(Vec<Point>, Vec<Point>)>,
        thickness: f64,
        stiff: bool,
    ) -> Result<Shell, SolveError> {
        let shells = &self.mesh.shells;
        let missing = || SolveError::Numerical("a shell element is on no face.".into());
        let (middles, normals) = shape.ok_or_else(missing)?;
        let nodes: Vec<Point> = shells.nodes_of(e).iter().map(|n| self.points[*n]).collect();
        let make = if stiff {
            Shell::held_by
        } else {
            Shell::for_loads
        };
        make(&nodes, &middles, &normals, thickness, &part.elasticity).map_err(|why| part.named(why))
    }

    fn shell_part(&self, id: PartId) -> Result<&ShellPart<'a>, SolveError> {
        (self.shells.iter().find(|s| s.id == id))
            .ok_or_else(|| SolveError::Numerical("a shell of the study is not in the mesh.".into()))
    }

    /// The nodes of some faces (keys), each once.
    pub(super) fn nodes_on(&self, faces: &[FaceId], name: &str) -> Result<Vec<usize>, SolveError> {
        let mut out = Vec::new();
        for t in faces
            .iter()
            .filter_map(|f| self.mesh.face_tris.get(f))
            .flatten()
        {
            out.extend(tri_nodes(t, self.edges.as_ref())?);
        }
        out.sort_unstable();
        out.dedup();
        if out.is_empty() {
            return Err(SolveError::EmptyTarget(name.to_string()));
        }
        Ok(out)
    }

    /// A fixture on faces or edges of a shell. A condition on a node holds the middle of the
    /// sheet there. Square to the sheet that is the same as holding the picked face; along it
    /// it leaves out the small arm of half the thickness.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn shell_fixture(
        &mut self,
        project: &Project,
        fx: &Fixture,
        fi: usize,
        size: f64,
        cons: &mut Constraints,
        all_springs: &mut Vec<Spring>,
        cylinders: &mut Vec<(usize, CylAxis)>,
    ) -> Result<(), SolveError> {
        let systems = &project.coordinate_systems;
        let each = point_conditions(&fx.kind, systems, &fx.name)?;
        let mut hold = |nodes: &[usize]| -> Result<(), SolveError> {
            for &n in nodes {
                for (e, v) in &each {
                    cons.add(n, *e, *v, Some(fi))?;
                }
            }
            Ok(())
        };
        let faces = match &fx.target {
            Target::PartEdges { edges, .. } => {
                if let Some(why) = simplesim_core::validate::edge_kind_problem(&fx.kind) {
                    return Err(SolveError::NotSupported(format!(
                        "'{}' is on edges, but {why}",
                        fx.name
                    )));
                }
                let nodes =
                    constraints::edge_nodes(self.mesh, &fx.name, edges, self.edges.as_ref())?;
                if nodes.is_empty() {
                    return Err(SolveError::EmptyTarget(fx.name.clone()));
                }
                hold(&nodes)?;
                if fx.kind == FixtureKind::Fixed {
                    self.stop_turning(&nodes, fi, cons)?;
                }
                return Ok(());
            }
            Target::Faces { faces, .. } => {
                let mut faces = faces.clone();
                faces.sort_unstable();
                faces.dedup();
                faces
            }
            _ => return Err(SolveError::EmptyTarget(fx.name.clone())),
        };
        let nodes = self.nodes_on(&faces, &fx.name)?;
        let takes = match &fx.kind {
            FixtureKind::Fixed | FixtureKind::Displacement { .. } => {
                Some(Takes::Along(each.iter().map(|x| x.0).collect()))
            }
            FixtureKind::Roller | FixtureKind::Hinge => Some(Takes::All),
            FixtureKind::Cylindrical { radial, .. } => {
                (*radial != Movement::Free).then_some(Takes::All)
            }
            FixtureKind::Elastic { stiffness_per_area } => {
                Some(Takes::Springs(*stiffness_per_area))
            }
        };
        if let Some(takes) = takes {
            let on = self.on_faces(&faces.iter().copied().collect());
            let on = on.concat().into_iter().map(|x| x.0).collect();
            self.face_supports.push((on, takes));
        }
        match &fx.kind {
            FixtureKind::Fixed => {
                hold(&nodes)?;
                self.stop_turning(&nodes, fi, cons)?;
            }
            FixtureKind::Displacement { .. } => hold(&nodes)?,
            FixtureKind::Roller => {
                for f in &faces {
                    let n = constraints::flat_face_normal(self.mesh, *f).ok_or_else(|| {
                        SolveError::NotSupported(format!(
                            "'{}': a roller needs flat faces.",
                            fx.name
                        ))
                    })?;
                    for node in self.nodes_on(&[*f], &fx.name)? {
                        cons.add(node, n, 0.0, Some(fi))?;
                    }
                }
            }
            FixtureKind::Hinge => {
                let cad = self.cad_faces(project, &fx.target);
                let axis = hinge::hinge_axis(&fx.name, &faces, &cad, size)?;
                hinge::add_hinge(cons, &self.points, &nodes, &axis, fi)?;
            }
            FixtureKind::Cylindrical {
                radial,
                tangential,
                axial,
            } => {
                let cad = self.cad_faces(project, &fx.target);
                let axis = local_axes::cylinder_axis(&fx.name, &faces, &cad, size)?;
                cylinders.push((fi, axis));
                let moves = CylMovements {
                    radial: *radial,
                    tangential: *tangential,
                    axial: *axial,
                };
                let points = &self.points;
                local_axes::add_cylindrical(cons, points, &nodes, &axis, moves, &fx.name, fi)?;
            }
            FixtureKind::Elastic { stiffness_per_area } => {
                let k = *stiffness_per_area;
                if !(k > 0.0 && k.is_finite()) {
                    return Err(SolveError::NotSupported(format!(
                        "'{}': an elastic support needs a stiffness above zero.",
                        fx.name
                    )));
                }
                for f in &faces {
                    let tris = self.mesh.face_tris.get(f).map_or(&[][..], Vec::as_slice);
                    let edges = self.edges.as_ref();
                    all_springs.extend(springs::face_springs(
                        &self.mesh.nodes,
                        tris,
                        edges,
                        k,
                        fi,
                    )?);
                }
            }
        }
        Ok(())
    }

    /// The CAD faces of the part of a target, numbered by the keys of the mesh.
    fn cad_faces(&self, project: &Project, t: &Target) -> Vec<Face> {
        let part = project.target_part(t).and_then(|id| project.part(id));
        (part.into_iter())
            .flat_map(|p| p.faces.iter().map(move |f| (p.id, f)))
            .filter_map(|(part, f)| {
                let mut f = f.clone();
                f.id = self.mesh.face_key(part, f.id)?;
                Some(f)
            })
            .collect()
    }

    /// The elements of each of some faces (keys), and the side of the sheet that the face is.
    fn on_faces(&self, faces: &BTreeSet<FaceId>) -> Vec<Vec<(usize, Side)>> {
        (self.mesh.shells.faces.iter())
            .filter(|f| faces.contains(&f.face))
            .map(|f| {
                let side = match f.position {
                    SurfacePosition::Top => Side::Top,
                    SurfacePosition::Middle => Side::Middle,
                    SurfacePosition::Bottom => Side::Bottom,
                };
                f.elements.clone().map(|e| (e, side)).collect()
            })
            .collect()
    }

    /// The elements at each of some edges (keys).
    pub(super) fn on_edges(
        &self,
        name: &str,
        edges: &[PartEdgeId],
    ) -> Result<Vec<EdgePieces>, SolveError> {
        let mut at: HashMap<(usize, usize), Vec<(usize, usize)>> = HashMap::new();
        for (e, t) in self.mesh.shells.tris.iter().enumerate() {
            for (k, [a, b]) in TRI_EDGES.into_iter().enumerate() {
                let key = (t[a].min(t[b]), t[a].max(t[b]));
                at.entry(key).or_default().push((e, k));
            }
        }
        let edges: BTreeSet<PartEdgeId> = edges.iter().copied().collect();
        let mut out = Vec::new();
        for id in edges {
            let mut pieces = EdgePieces::new();
            for [a, b] in self.mesh.edge_lines.get(&id).into_iter().flatten() {
                let there = at
                    .get(&(*a.min(b), *a.max(b)))
                    .map_or(&[][..], Vec::as_slice);
                let share = 1.0 / there.len().max(1) as f64;
                pieces.extend(there.iter().map(|(e, k)| (*e, *k, share)));
            }
            if pieces.is_empty() {
                return Err(SolveError::NotSupported(format!(
                    "'{name}' is on edge {}, which is not an edge of the shell. Pick its edges \
                     again.",
                    self.mesh.cad_edge(id).1.0
                )));
            }
            out.push(pieces);
        }
        if out.is_empty() {
            return Err(SolveError::EmptyTarget(name.to_string()));
        }
        Ok(out)
    }

    /// A load on faces or edges of a shell. Returns how it pushes on the sides of the sheets.
    pub(super) fn shell_load(
        &self,
        project: &Project,
        load: &Load,
        gravity: Point,
        size: f64,
        f: &mut [f64],
        couplings: &mut Vec<(String, RigidCoupling)>,
    ) -> Result<Vec<Push>, SolveError> {
        let systems = &project.coordinate_systems;
        let faces = match &load.target {
            Target::Faces { faces, .. } => faces,
            Target::PartEdges { part, edges } => {
                self.edge_load(project, load, *part, edges, f)?;
                return Ok(Vec::new());
            }
            _ => {
                return Err(SolveError::NotSupported(format!(
                    "'{}' is not on faces or edges of the shell.",
                    load.name
                )));
            }
        };
        let part = project.target_part(&load.target);
        let part =
            self.shell_part(part.ok_or_else(|| SolveError::EmptyTarget(load.name.clone()))?)?;
        let set: BTreeSet<FaceId> = faces.iter().copied().collect();
        let on = self.on_faces(&set);
        if on.iter().all(Vec::is_empty) {
            return Err(SolveError::EmptyTarget(load.name.clone()));
        }
        let tris = || -> Vec<[usize; 3]> {
            (set.iter().filter_map(|k| self.mesh.face_tris.get(k)))
                .flatten()
                .copied()
                .collect()
        };
        match &load.kind {
            LoadKind::Bearing { force } => {
                // The same forces as on a solid, on the nodes of the picked face.
                let cad = self.cad_faces(project, &load.target);
                let keys: Vec<FaceId> = set.iter().copied().collect();
                let (origin, axis) = crate::bearing::bearing_axis(&load.name, &keys, &cad, size)?;
                let force = crate::bearing::across(&load.name, force.to_array(), axis)?;
                let nodes = &self.mesh.nodes;
                let mut own = vec![0.0; 3 * nodes.len()];
                crate::bearing::add_bearing(
                    &load.name,
                    nodes,
                    &tris(),
                    self.edges.as_ref(),
                    origin,
                    axis,
                    force,
                    &mut own,
                )?;
                for (n, v) in own.chunks(3).enumerate().filter(|(_, v)| *v != [0.0; 3]) {
                    self.put_force(f, n, nodes[n], [v[0], v[1], v[2]]);
                }
                return Ok(Vec::new());
            }
            LoadKind::Remote { connection, .. } => {
                let (point, force, moment) = remote_values(load, gravity)?;
                if connection.is_rigid() {
                    let nodes = self.nodes_on(faces, &load.name)?;
                    if nodes.iter().any(|n| self.turns_held[*n]) {
                        return Err(coupling::touches_support(&load.name));
                    }
                    let nodes = self.group(&nodes);
                    let rc = RigidCoupling {
                        point,
                        force,
                        moment,
                        nodes,
                    };
                    couplings.push((load.name.clone(), rc));
                } else {
                    let n = 3 * self.mesh.nodes.len();
                    let edges = self.edges.as_ref();
                    let w = coupling::nodal_weights(&self.mesh.nodes, &tris(), edges)?;
                    let (name, x) = (&load.name, &self.points);
                    coupling::add_flexible(name, x, &w, point, force, moment, &mut f[..n])?;
                }
                return Ok(Vec::new());
            }
            _ => {}
        }
        let compiled = compiled_magnitude(load, systems)?;
        let (kind, per_face) = area_load(load, systems, compiled.as_ref())?;
        let groups = if per_face { on } else { vec![on.concat()] };
        let mut pushes = Vec::new();
        for g in groups.iter().filter(|g| !g.is_empty()) {
            self.area_load(part, load, g, &kind, f, &mut pushes)?;
        }
        Ok(pushes)
    }

    /// A load spread over the picked side of some elements.
    fn area_load(
        &self,
        part: &ShellPart,
        load: &Load,
        on: &[(usize, Side)],
        kind: &FaceLoad,
        f: &mut [f64],
        pushes: &mut Vec<Push>,
    ) -> Result<(), SolveError> {
        let sum = |of: &dyn Fn(Point) -> f64| -> Result<f64, SolveError> {
            let mut out = 0.0;
            for (e, side) in on {
                out += self.below_face(part, *e)?.over_area(*side, of);
            }
            Ok(out)
        };
        // The area, or for a torque ∫ r² dA about its axis.
        let whole = match kind {
            FaceLoad::Torque { origin, axis, .. } => sum(&|x| perp_offset(x, *origin, *axis).1)?,
            _ => sum(&|_| 1.0)?,
        };
        if !(whole > 0.0 && whole.is_finite()) {
            return Err(no_arm(kind));
        }
        let fine = field_loads::tri_rule_degree6();
        let rule = match kind {
            FaceLoad::Field { .. } => fine.as_slice(),
            _ => tri_rule_degree4(),
        };
        let per_area = matches!(kind, FaceLoad::Pressure(_) | FaceLoad::Field { .. });
        let way = match kind {
            FaceLoad::Field { direction, .. } => *direction,
            _ => None,
        };
        for (e, side) in on {
            let shell = self.below_face(part, *e)?;
            let force = |x: Point, normal: Point| traction(kind, whole, x, normal);
            if per_area && (!self.is_flat(*e) || self.is_covered(*e)) {
                let areas = self
                    .real_side_load(*e, &shell, *side, rule, way, &force, f)
                    .map_err(field_loads::named(&load.name))?;
                pushes.push(self.push(*e, areas, Some(way.is_some()), &force));
                continue;
            }
            let own = shell
                .side_load(*side, rule, force)
                .map_err(field_loads::named(&load.name))?;
            self.put(f, &self.mesh.shells.nodes_of(*e), &own);
            pushes.push(self.push(*e, (Areas::default(), 0.0), None, &force));
        }
        Ok(())
    }

    /// A load along edges: it acts in the middle of the sheet.
    fn edge_load(
        &self,
        project: &Project,
        load: &Load,
        part: PartId,
        edges: &[PartEdgeId],
        f: &mut [f64],
    ) -> Result<(), SolveError> {
        if let Some(why) =
            simplesim_core::validate::load_target_problem(project, &load.kind, &load.target)
        {
            return Err(SolveError::NotSupported(format!("'{}' {why}", load.name)));
        }
        let part = self.shell_part(part)?;
        let on = self.on_edges(&load.name, edges)?;
        let (kind, per_edge) = area_load(load, &project.coordinate_systems, None)?;
        let groups = if per_edge { on } else { vec![on.concat()] };
        for g in &groups {
            let mut whole = 0.0;
            for (e, k, share) in g {
                let shell = self.element(part, *e, false)?;
                whole += share
                    * shell.over_edge(*k, |x| match kind {
                        FaceLoad::Torque { origin, axis, .. } => perp_offset(x, origin, axis).1,
                        _ => 1.0,
                    });
            }
            if !(whole > 0.0 && whole.is_finite()) {
                return Err(no_arm(&kind));
            }
            for (e, k, share) in g {
                let shell = self.element(part, *e, false)?;
                let per_length = |x| {
                    // Only forces with a direction and torques come here; they need no normal.
                    let t = traction(&kind, whole, x, [0.0; 3]).unwrap_or([f64::NAN; 3]);
                    t.map(|c| share * c)
                };
                let own = shell
                    .edge_load(*k, per_length, |_| [0.0; 3])
                    .map_err(|why| part.named(why))?;
                self.put(f, &self.mesh.shells.nodes_of(*e), &own);
            }
        }
        Ok(())
    }

    /// Gravity and spinning, on every shell with its own density.
    pub(super) fn shell_body_load(
        &self,
        project: &Project,
        load: &Load,
        f: &mut [f64],
    ) -> Result<(), SolveError> {
        for s in &self.shells {
            let who = format!("part '{}'", s.name);
            let force: Box<dyn Fn(Point) -> Point> = match &load.kind {
                LoadKind::Gravity { acceleration } => {
                    let rho = density(s.material, &load.name, &who)?;
                    let b = acceleration.to_array().map(|a| rho * a);
                    Box::new(move |_| b)
                }
                LoadKind::Centrifugal {
                    rpm,
                    axis,
                    angular_acceleration,
                } => {
                    let systems = &project.coordinate_systems;
                    let line = field_loads::spin_line(axis, &[], systems, &load.name)?;
                    let rho = density(s.material, &load.name, &who)?;
                    let (w, a) =
                        field_loads::spin_values(*rpm, *angular_acceleration, rho, &load.name)?;
                    Box::new(move |x| field_loads::centrifugal_force(&line, rho, w, a, x))
                }
                _ => return Err(not_on_everything(load)),
            };
            for e in s.elements.clone() {
                let own = self.element(s, e, false)?.body_force(&force);
                self.put(f, &self.mesh.shells.nodes_of(e), &own);
            }
        }
        Ok(())
    }
}

pub(super) fn not_on_everything(load: &Load) -> SolveError {
    SolveError::NotSupported(format!(
        "'{}' has nothing to act on. Pick faces, edges, beams or points for it.",
        load.name
    ))
}

fn no_arm(kind: &FaceLoad) -> SolveError {
    SolveError::Numerical(
        match kind {
            FaceLoad::Torque { .. } => "A torque needs places that are away from its axis.",
            _ => "A loaded place has no size.",
        }
        .into(),
    )
}

/// The force per area (or per length) of a load at `x`, where the unit normal of the picked face
/// is `normal`. `whole`: the area (length), for a torque ∫ r² over it. The same formulas as for
/// solids ([`FaceLoad`]).
fn traction(kind: &FaceLoad, whole: f64, x: Point, normal: Point) -> Result<Point, SolveError> {
    Ok(match *kind {
        FaceLoad::Vector(v) => v.map(|c| c / whole),
        FaceLoad::Normal(m) => normal.map(|c| -m / whole * c),
        FaceLoad::Pressure(p) => normal.map(|c| -p * c),
        FaceLoad::Torque {
            origin,
            axis,
            value,
        } => cross(axis, perp_offset(x, origin, axis).0).map(|c| value / whole * c),
        FaceLoad::Field { value, direction } => {
            let q = field_loads::value_at(value, x)?;
            match direction {
                Some(d) => d.map(|c| q * c),
                None => normal.map(|c| -q * c),
            }
        }
    })
}

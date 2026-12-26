//! From a solved study with several parts or connectors (`assembly`) to what the user sees:
//! numbers per part, joint and connector, the areas where the stress is not reliable, the
//! notes, and the error estimate.

use crate::assembly::{Solved, SolvedJoint, sorted, triangles};
use crate::element;
use crate::solve::{SolveError, SolveInput, SolvedFields};
use crate::surface::{add_scaled, dot, norm, sub};
use crate::thin::{SheetTie, sheets_at};
use crate::ties::Grid;
use simplesim_core::assembly::{self, ConnectorKind, JointKind, StudyItem, Tightening};
use simplesim_core::assembly_results::{
    AreaCause, AssemblyResults, AtNode, ConnectorEnd, ConnectorResult, ConnectorType,
    FASTENER_LIMITS, JointMethod, JointPull, JointResult, PartResult, UnreliableArea,
};
use simplesim_core::error_estimate::ErrorEstimate;
use simplesim_core::run::{FeMesh, Point, RunControl, tet_volume};
use simplesim_core::stress::Strengths;
use simplesim_core::units::Quantity;
use simplesim_core::{Project, Study};
use std::collections::{BTreeMap, BTreeSet};

/// A sliding joint "pulls" where the pull is above this share of its largest force per area
/// square to the faces. Below it is the scatter of the mesh.
const PULLS: f64 = 0.01;
/// Below this share of the highest stress in the model a joint carries nothing worth a
/// warning.
const NOTHING: f64 = 1e-6;
/// Around a pin or bolt the stress is not reliable up to this many hole diameters from its
/// axis: half a hole and "about one hole diameter" from there (docs/UI.md).
const NEAR: f64 = 1.5;

/// The error estimate of the whole study: each group of parts of one elasticity on its own,
/// with the nodes at Bonded joints of one mesh taken together, so that it never smooths the
/// stress where the solution does not, and equals that of one solid where the parts are one.
/// Then the shells ([`crate::thin::estimate`]). Beams have none.
pub(crate) fn error_estimate(
    project: &Project,
    study: &Study,
    mesh: &FeMesh,
    solved: &Solved,
    control: &RunControl,
) -> Result<ErrorEstimate, SolveError> {
    let n = mesh.tets.len();
    let (mut error, mut energy, mut volume) = (vec![0.0; n], vec![0.0; n], vec![0.0; n]);
    let first: BTreeSet<usize> = solved.same_material.iter().copied().collect();
    for class in first {
        let parts: Vec<usize> = (0..mesh.parts.len())
            .filter(|p| solved.same_material[*p] == class)
            .collect();
        let mut number: BTreeMap<usize, usize> = BTreeMap::new();
        let mut own = FeMesh::default();
        let mut fields = SolvedFields {
            displacement: Vec::new(),
            stress: Vec::new(),
            von_mises: Vec::new(),
            strain: Vec::new(),
            reaction_total: [0.0; 3],
            applied_total: [0.0; 3],
            applied_moment: [0.0; 3],
            reaction_moment: [0.0; 3],
            support_reactions: Vec::new(),
            support_moments: Vec::new(),
            support_own: Vec::new(),
            checks: solved.fields.checks,
        };
        let mut elements = Vec::new();
        for p in &parts {
            for e in mesh.parts[*p].elements.clone() {
                let mut id = |node: usize| {
                    *number.entry(solved.place[node]).or_insert_with(|| {
                        own.nodes.push(mesh.nodes[node]);
                        fields.displacement.push(solved.fields.displacement[node]);
                        fields.stress.push(solved.fields.stress[node]);
                        own.nodes.len() - 1
                    })
                };
                let t = mesh.tets[e].map(&mut id);
                let mid = mesh.mid.get(e).map(|m| m.map(&mut id));
                own.tets.push(t);
                own.mid.extend(mid);
                elements.push(e);
            }
        }
        if elements.is_empty() {
            // Shells.
            continue;
        }
        let missing = || SolveError::Numerical("a part of the study is not in the mesh.".into());
        let part = mesh.parts[class].keys.part;
        let (material, _) = project.part_material(study, part).ok_or_else(missing)?;
        let orientation = project.part_directions(study, part).ok_or_else(missing)?;
        let input = SolveInput {
            mesh: &own,
            material,
            material_orientation: Some(&orientation),
            fixtures: &[],
            loads: &[],
            face_groups: &[],
            dimension: study.dimension,
            edge_groups: &[],
            part_faces: &[],
            coordinate_systems: &project.coordinate_systems,
        };
        let part = crate::error_estimate::error_estimate(&input, &fields)?;
        for (i, e) in elements.into_iter().enumerate() {
            error[e] = part.element_error_energy[i];
            energy[e] = part.element_energy[i];
            volume[e] = part.element_volume[i];
        }
    }
    let mut in_edge_layer = BTreeMap::new();
    if !mesh.shells.tris.is_empty() {
        let missing = || SolveError::Numerical("the shells have no results.".into());
        let (inside, thin) =
            (solved.inside.as_ref().zip(solved.thin.as_ref())).ok_or_else(missing)?;
        let shells = inside.estimate(mesh, &thin.shells, control)?;
        error.extend(shells.error);
        energy.extend(shells.energy);
        volume.extend(shells.volume);
        in_edge_layer = shells.in_edge_layer;
    }
    let mut out = ErrorEstimate::from_energies(error, energy, volume);
    out.in_edge_layer = (in_edge_layer.into_iter())
        .map(|(e, x)| (n + e, x))
        .collect();
    out.beams_left_out = mesh.beams.elements.len();
    out.draft_shells = !mesh.shells.tris.is_empty() && mesh.shells.tri_mid.is_empty();
    Ok(out)
}

/// The elements with a node in `marked`.
fn elements_at(mesh: &FeMesh, marked: impl Iterator<Item = usize>) -> Vec<usize> {
    let mut is = vec![false; mesh.nodes.len()];
    marked.for_each(|n| is[n] = true);
    (0..mesh.tets.len())
        .filter(|&e| {
            mesh.tets[e].iter().any(|n| is[*n])
                || mesh.mid.get(e).is_some_and(|m| m.iter().any(|n| is[*n]))
        })
        .collect()
}

/// The edges that only one of the triangles has.
fn outline(tris: impl Iterator<Item = [usize; 3]>) -> Vec<[usize; 2]> {
    let mut count: BTreeMap<[usize; 2], u32> = BTreeMap::new();
    for t in tris {
        for k in 0..3 {
            let (a, b) = (t[k], t[(k + 1) % 3]);
            *count.entry([a.min(b), a.max(b)]).or_default() += 1;
        }
    }
    let once = count.into_iter().filter(|(_, n)| *n == 1);
    once.map(|(e, _)| e).collect()
}

/// The edge of a joint, as pieces of the mesh.
fn joint_edge(project: &Project, mesh: &FeMesh, j: &SolvedJoint) -> Vec<[usize; 2]> {
    let mut out = Vec::new();
    let matched: Vec<[[usize; 3]; 2]> = (mesh.matched.iter())
        .filter(|m| m.joint == j.joint.id)
        .flat_map(|m| m.triangles.iter().copied())
        .collect();
    if !matched.is_empty() {
        for k in 0..2 {
            out.extend(outline(matched.iter().map(|t| t[k])));
        }
        return out;
    }
    // Two meshes: the edges of either face where it touches the other.
    let at_joint: BTreeSet<usize> = (j.tie.iter())
        .flat_map(|t| t.elements())
        .flat_map(|e| mesh.tets[e])
        .collect();
    for side in [&j.joint.a, &j.joint.b] {
        let tris = triangles(project, mesh, side);
        let edge = outline(tris.into_iter().map(|t| t.0));
        out.extend(
            edge.into_iter()
                .filter(|e| e.iter().all(|n| at_joint.contains(n))),
        );
    }
    out
}

/// The elements of solids and of shells near a joint with a sheet or beams.
fn near_joint(mesh: &FeMesh, tie: &SheetTie) -> (Vec<usize>, Vec<usize>) {
    if tie.solids.is_empty() {
        return (Vec::new(), tie.shells.iter().copied().collect());
    }
    // Every element at the joint, and all within the reach of what is not right there.
    let grown = |x: Point, by: f64| (x.map(|v| v - by), x.map(|v| v + by));
    let boxes: Vec<_> = tie.points.iter().map(|p| grown(*p, tie.reach)).collect();
    let grid = Grid::new(&boxes, tie.reach);
    let close = |n: &usize| {
        tie.reach > 0.0 && {
            let x = mesh.nodes[*n];
            let mut near = grid.near((x, x)).into_iter();
            near.any(|i| norm(sub(x, tie.points[i])) <= tie.reach)
        }
    };
    let parts = (mesh.parts.iter()).filter(|p| tie.solids.iter().any(|n| p.nodes.contains(n)));
    let around: Vec<usize> = parts.flat_map(|p| p.nodes.clone().filter(close)).collect();
    let marked = tie.solids.iter().copied().chain(around);
    let shells = tie.shells.iter().copied().collect();
    (elements_at(mesh, marked), shells)
}

fn unreliable(project: &Project, mesh: &FeMesh, solved: &Solved) -> Vec<UnreliableArea> {
    let mut out = Vec::new();
    for j in &solved.joints {
        let edge = joint_edge(project, mesh, j);
        let name = &j.joint.name;
        out.push(UnreliableArea {
            cause: AreaCause::JointEdge(j.joint.id),
            elements: elements_at(mesh, edge.iter().flatten().copied()),
            shells: Vec::new(),
            pieces: edge.iter().map(|e| e.map(|n| mesh.nodes[n])).collect(),
            text: format!("the edge of joint '{name}'"),
        });
        if let Some(t) = j.tie.as_ref().filter(|_| !one_mesh(mesh, j)) {
            out.push(UnreliableArea {
                cause: AreaCause::TiedJoint(j.joint.id),
                elements: t.elements(),
                shells: Vec::new(),
                pieces: Vec::new(),
                text: format!("joint '{name}', where two meshes are tied"),
            });
        }
    }
    for j in &solved.sheet_joints {
        let (elements, shells) = near_joint(mesh, &j.tie);
        out.push(UnreliableArea {
            cause: AreaCause::TiedJoint(j.joint.id),
            elements,
            shells,
            pieces: Vec::new(),
            text: format!("joint '{}'", j.joint.name),
        });
    }
    for l in &solved.links {
        out.push(UnreliableArea {
            cause: AreaCause::Connector(l.connector.id),
            elements: elements_at(mesh, l.nodes.iter().copied()),
            shells: sheets_at(mesh, l.nodes.iter().copied()),
            pieces: Vec::new(),
            text: format!("rigid link '{}'", l.connector.name),
        });
    }
    for c in &solved.connected {
        let (elements, shells) = match (c.line(), c.hole) {
            (Some([a, b]), Some(hole)) => {
                let length = norm(sub(b, a));
                let d = if length > 0.0 {
                    sub(b, a).map(|v| v / length)
                } else {
                    c.direction()
                };
                let near = |x: Point| {
                    let r = sub(x, a);
                    let z = dot(r, d);
                    (-hole..=length + hole).contains(&z)
                        && norm(add_scaled(r, -z, d)) <= NEAR * hole
                };
                let nodes = (0..mesh.nodes.len()).filter(|n| near(mesh.nodes[*n]));
                let nodes: Vec<usize> = nodes.chain(c.nodes()).collect();
                (
                    elements_at(mesh, nodes.iter().copied()),
                    sheets_at(mesh, nodes.into_iter()),
                )
            }
            // A spring pulls on the picked face evenly, like a load, and a load marks nothing. In
            // a sheet the elements below the face are all there is, so marking them would hide the
            // stress of the whole sheet.
            _ => (elements_at(mesh, c.nodes()), Vec::new()),
        };
        if elements.is_empty() && shells.is_empty() {
            continue;
        }
        out.push(UnreliableArea {
            cause: AreaCause::Connector(c.connector.id),
            elements,
            shells,
            pieces: Vec::new(),
            text: format!("{} '{}'", c.connector.kind.noun(), c.connector.name),
        });
    }
    out
}

fn one_mesh(mesh: &FeMesh, j: &SolvedJoint) -> bool {
    mesh.matched.iter().any(|m| m.joint == j.joint.id)
}

/// The faces of a joint of which no place is joined, as "face 5 of 'Lid'". Nothing of a
/// contact is lost silently: a face takes part or is named.
fn faces_left_out(project: &Project, mesh: &FeMesh, j: &SolvedJoint) -> Vec<String> {
    let matched: [BTreeSet<[usize; 3]>; 2] = std::array::from_fn(|k| {
        (mesh.matched.iter())
            .filter(|m| m.joint == j.joint.id)
            .flat_map(|m| m.triangles.iter().map(|t| sorted(t[k])))
            .collect()
    });
    let mut out = Vec::new();
    for (k, side) in [&j.joint.a, &j.joint.b].into_iter().enumerate() {
        let Some(part) = project.target_part(side).and_then(|id| project.part(id)) else {
            continue;
        };
        for face in project.target_faces(side) {
            let tris = (mesh.face_key(part.id, face.id))
                .and_then(|key| mesh.face_tris.get(&key))
                .map_or(&[][..], Vec::as_slice);
            let joined = tris.iter().any(|t| match &j.tie {
                Some(tie) => tie.joins(k, *t),
                None => matched[k].contains(&sorted(*t)),
            });
            if !joined {
                out.push(format!("face {} of '{}'", face.id.0, part.name));
            }
        }
    }
    out
}

/// Where a sliding joint pulls. `highest`: the highest stress in the model.
fn pulls(j: &SolvedJoint, highest: f64) -> Option<JointPull> {
    let t = (j.tie.as_ref()).filter(|_| j.joint.kind == JointKind::Sliding)?;
    let sign = if t.swapped { -1.0 } else { 1.0 };
    // Force per area out of each side; above zero where the sides pull on each other.
    let pull: Vec<f64> = (t.points.iter().zip(&j.tractions))
        .map(|(p, v)| sign * dot(p.along.unwrap_or([0.0; 3]), *v))
        .collect();
    let largest = pull.iter().fold(0.0_f64, |m, v| m.max(v.abs()));
    let limit = (PULLS * largest).max(NOTHING * highest);
    let mut out: Option<JointPull> = None;
    for (p, v) in t.points.iter().zip(&pull).filter(|(_, v)| **v > limit) {
        let to = out.get_or_insert(JointPull {
            area: 0.0,
            stress: 0.0,
            position: p.x,
        });
        to.area += p.area;
        if *v > to.stress {
            to.stress = *v;
            to.position = p.x;
        }
    }
    out
}

/// The node of `nodes` with the largest value.
pub(crate) fn highest(
    mesh: &FeMesh,
    nodes: impl Iterator<Item = usize>,
    value: impl Fn(usize) -> f64,
) -> Option<AtNode> {
    nodes
        .map(|node| AtNode {
            value: value(node),
            node,
            position: mesh.nodes[node],
        })
        .max_by(|a, b| a.value.total_cmp(&b.value))
}

/// Everything about the parts, joints and connectors of a solved study.
pub(crate) fn report(
    project: &Project,
    study: &Study,
    mesh: &FeMesh,
    solved: &Solved,
    estimate: Option<&ErrorEstimate>,
) -> AssemblyResults {
    let areas = unreliable(project, mesh, solved);
    let mut near = vec![false; mesh.nodes.len()];
    for e in areas.iter().flat_map(|a| &a.elements) {
        mesh.tets[*e].iter().for_each(|n| near[*n] = true);
        if let Some(m) = mesh.mid.get(*e) {
            m.iter().for_each(|n| near[*n] = true);
        }
    }
    for e in areas.iter().flat_map(|a| &a.shells) {
        (mesh.shells.nodes_of(*e).iter()).for_each(|n| near[*n] = true);
    }
    let vm = &solved.fields.von_mises;
    let stress = |n: usize| vm[n];
    let mut parts = Vec::new();
    for p in &mesh.parts {
        let Some((part, (material, _))) =
            (project.part(p.keys.part)).zip(project.part_material(study, p.keys.part))
        else {
            continue;
        };
        let own = (solved.thin.iter().flat_map(|t| &t.items))
            .find(|i| i.item == StudyItem::Part(part.id))
            .filter(|_| project.is_shell(part.id));
        let volume = match own {
            Some(sheet) => sheet.volume,
            None => p.elements.clone().map(|e| volume_of(mesh, e)).sum(),
        };
        let all = highest(mesh, p.nodes.clone(), stress);
        let elsewhere = highest(mesh, p.nodes.clone().filter(|n| !near[*n]), stress);
        let strengths = Strengths::of(material);
        // Yield strength / von Mises stress is lowest where the stress is highest.
        let lowest = |at: Option<AtNode>| {
            let at = at.filter(|a| a.value > 0.0)?;
            Some(AtNode {
                value: strengths.yield_strength? / at.value,
                ..at
            })
        };
        let error_percent = estimate.map(|e| {
            let sheet = (mesh.shells.parts.iter()).find(|s| s.part == part.id);
            let own = sheet.map_or(p.elements.clone(), |s| {
                mesh.shell_number(s.elements.start)..mesh.shell_number(s.elements.end)
            });
            let sum = |v: &[f64]| v[own.clone()].iter().sum::<f64>();
            let (error, energy) = (sum(&e.element_error_energy), sum(&e.element_energy));
            if error + energy > 0.0 {
                100.0 * (error / (error + energy)).sqrt()
            } else {
                0.0
            }
        });
        parts.push(PartResult {
            part: part.id,
            name: part.name.clone(),
            material: material.name.clone(),
            strengths,
            mass: volume * material.density,
            volume,
            nodes: p.nodes.clone(),
            elements: p.elements.clone(),
            highest_stress: all,
            highest_stress_elsewhere: elsewhere,
            lowest_factor_of_safety: lowest(all),
            lowest_factor_of_safety_elsewhere: lowest(elsewhere),
            largest_displacement: highest(mesh, p.nodes.clone(), |n| {
                norm(solved.fields.displacement[n])
            }),
            error_percent,
        });
    }
    let top = vm.iter().copied().fold(0.0, f64::max);
    let mut joints: Vec<JointResult> = (solved.joints.iter())
        .map(|j| JointResult {
            joint: j.joint.id,
            name: j.joint.name.clone(),
            kind: j.joint.kind,
            method: if one_mesh(mesh, j) {
                JointMethod::SharedMesh
            } else {
                JointMethod::Tied
            },
            items: j.parts.map(|p| StudyItem::Part(mesh.parts[p].keys.part)),
            names: j.parts.map(|p| project.part_name(mesh.parts[p].keys.part)),
            force: j.force,
            moment: j.moment,
            point: j.point,
            area: j.area,
            length: None,
            distance: None,
            gap: j.joint.facts.map_or(0.0, |f| f.gap),
            pulls: pulls(j, top),
        })
        .collect();
    let mut notes = Vec::new();
    for j in &solved.sheet_joints {
        let Some((a, b)) = (project.target_item(&j.joint.a)).zip(project.target_item(&j.joint.b))
        else {
            continue;
        };
        let result = JointResult {
            joint: j.joint.id,
            name: j.joint.name.clone(),
            kind: j.joint.kind,
            method: JointMethod::Tied,
            items: [a, b],
            names: [a, b].map(|i| project.item_name(i)),
            force: j.force,
            moment: j.moment,
            point: j.tie.centre,
            area: j.tie.area,
            length: Some(j.tie.length).filter(|l| *l > 0.0),
            distance: j.joint.facts.and_then(|f| f.distance),
            gap: j.joint.facts.map_or(0.0, |f| f.gap),
            pulls: j.tie.pulls(&j.loads, PULLS, NOTHING * top),
        };
        notes.extend(j.tie.notes.iter().cloned());
        if let Some(p) = result.pulls {
            notes.push(pull_note(project, &result, &p));
        }
        joints.push(result);
    }
    // In the study's order.
    let place = |id| study.active_joints().position(|j| j.id == id);
    joints.sort_by_key(|j| place(j.joint));
    let mut connectors = Vec::new();
    for c in study.assembly.connectors.iter().filter(|c| !c.suppressed) {
        let link = solved.links.iter().find(|l| l.connector.id == c.id);
        let other = solved.connected.iter().find(|o| o.connector.id == c.id);
        if let Some(l) = link {
            connectors.push(ConnectorResult {
                connector: c.id,
                name: c.name.clone(),
                kind: ConnectorType::RigidLink,
                ends: l
                    .ends
                    .iter()
                    .map(|(p, force, moment)| ConnectorEnd {
                        part: Some(mesh.parts[*p].keys.part),
                        point: l.point,
                        force: *force,
                        moment: *moment,
                    })
                    .collect(),
                pull: None,
                length_change: None,
                sections: Vec::new(),
                check: None,
                tightening: None,
            });
        }
        connectors.extend(other.map(|o| o.result(mesh)));
    }
    notes.extend(self::notes(
        project,
        study,
        mesh,
        solved,
        &joints,
        &connectors,
    ));
    AssemblyResults {
        units: Some(project.display_units),
        highest_stress_elsewhere: highest(mesh, (0..near.len()).filter(|n| !near[*n]), stress),
        parts,
        joints,
        connectors,
        unreliable: areas,
        unreliable_nodes: near,
        notes,
    }
}

pub(crate) fn volume_of(mesh: &FeMesh, e: usize) -> f64 {
    let Some(mid) = mesh.mid.get(e) else {
        return tet_volume(&mesh.nodes, &mesh.tets[e]);
    };
    let mut x = [[0.0; 3]; element::MAX_NN];
    for (x, n) in x.iter_mut().zip(mesh.tets[e].iter().chain(mid)) {
        *x = mesh.nodes[*n];
    }
    (element::quadrature(10).iter())
        .filter_map(|(l, w)| Some(w * element::gradients(10, &x, l)?.0))
        .sum()
}

fn pull_note(project: &Project, j: &JointResult, p: &JointPull) -> String {
    format!(
        "Sliding joint '{}' pulls on {:.0} % of its area (up to {}). Real \
         faces would open there, so the result is not right near it.",
        j.name,
        100.0 * p.area / j.area,
        (project.display_units).value_text(Quantity::Stress, p.stress)
    )
}

fn notes(
    project: &Project,
    study: &Study,
    mesh: &FeMesh,
    solved: &Solved,
    joints: &[JointResult],
    connectors: &[ConnectorResult],
) -> Vec<String> {
    let units = project.display_units;
    let mut out = Vec::new();
    for s in &solved.joints {
        let Some(j) = joints.iter().find(|j| j.joint == s.joint.id) else {
            continue;
        };
        let name = &j.name;
        if j.method == JointMethod::Tied {
            out.push(format!(
                "Joint '{name}': the two parts have separate meshes that are tied together by \
                 calculation (gap {}). The stress within one or two elements of the joint is less \
                 exact.",
                units.value_text(Quantity::Length, j.gap)
            ));
        }
        // The search measures round faces within a few percent, and coarse facets lose up to
        // 5 % of a round one; what is really left out is named below, however small it is.
        if let Some(f) = s.joint.facts.filter(|f| j.area < 0.9 * f.area) {
            out.push(format!(
                "Joint '{name}': only {:.0} % of its area could be connected. Use smaller \
                 elements there, or a larger gap for this joint.",
                100.0 * j.area / f.area
            ));
        }
        let left_out = faces_left_out(project, mesh, s);
        if !left_out.is_empty() {
            out.push(format!(
                "Joint '{name}' does not connect {}: no place there is close enough to the other \
                 part. Use smaller elements there, a larger gap for this joint, or take the face \
                 out of the joint.",
                left_out.join(", ")
            ));
        }
        if let Some(t) = s.tie.as_ref().filter(|t| t.lost > 0.0) {
            out.push(format!(
                "Joint '{name}': {} of its contact could not be connected. Use smaller elements \
                 there.",
                units.value_text(Quantity::Area, t.lost)
            ));
        }
        if s.tie.as_ref().is_some_and(|t| t.inexact_normal) {
            out.push(format!(
                "Sliding joint '{name}': its faces are not flat, round, conical or a ball, so \
                 they slide along the mesh and not along the exact shape. They can stick a \
                 little; smaller elements make it better."
            ));
        }
        if let Some(p) = j.pulls {
            out.push(pull_note(project, j, &p));
        }
    }
    if joints.iter().any(|j| j.kind == JointKind::Sliding) {
        out.push("Sliding joints have no friction.".into());
    }
    if study
        .active_joints()
        .any(|j| j.kind == JointKind::NotJoined)
    {
        out.push(
            "Parts that are not joined can move through each other: contact is not calculated."
                .into(),
        );
    }
    let mut fasteners = false;
    for (c, r) in (study.assembly.connectors.iter().filter(|c| !c.suppressed)).zip(connectors) {
        let name = &c.name;
        match &c.kind {
            ConnectorKind::RigidLink(_) => out.push(format!(
                "Rigid link '{name}' keeps its faces completely stiff, so the stress at them is \
                 not right."
            )),
            ConnectorKind::Spring(_) => {}
            ConnectorKind::Pin(_) => {
                fasteners = true;
                let solved = solved.connected.iter().find(|o| o.connector.id == c.id);
                for w in solved.iter().flat_map(|o| &o.short_walls) {
                    let (hole, share) = (w.hole, w.share);
                    if w.goes_on {
                        out.push(format!(
                            "Pin '{name}': only {:.0} % of the wall of hole {} is picked. The pin is joined to \
                             that part of the wall, pushing and pulling, and not to the rest. Pick the \
                             other faces or edges of the hole too.",
                            100.0 * share,
                            hole + 1
                        ));
                        continue;
                    }
                    out.push(format!(
                        "Pin '{name}': hole {} is only {:.0} % of a full circle. The pin is joined to \
                         that part of the wall, pushing and pulling, so it also holds where a real \
                         pin would come out of the opening. The result is right only if the load \
                         pushes the pin against the wall.",
                        hole + 1,
                        100.0 * share
                    ));
                }
            }
            ConnectorKind::Bolt(b) => {
                fasteners = true;
                if let Tightening::Torque { .. } = b.tightening {
                    out.push(format!(
                        "Bolt '{name}': the force from the tightening torque ({}) is only \
                         approximate, about \u{b1}25 to 30 %.",
                        units.value_text(Quantity::Force, b.preload())
                    ));
                }
                let solved = solved.connected.iter().find(|o| o.connector.id == c.id);
                for (what, share) in solved.iter().flat_map(|o| &o.short_rings) {
                    out.push(format!(
                        "Bolt '{name}': only {:.0} % of the area under its {what} is on the \
                         part; the rest hangs over an edge or a hole. All its force goes into \
                         what is there. Move the bolt, or use a smaller {what}.",
                        100.0 * share
                    ));
                }
                if let Some(p) = r.pull.filter(|p| *p < -1e-6 * peak_force(r)) {
                    out.push(format!(
                        "Bolt '{name}' is pushed together with {}. A real bolt cannot push: it \
                         would come loose. Tighten it more, or check the loads.",
                        units.value_text(Quantity::Force, -p)
                    ));
                }
            }
        }
        for id in assembly::bonded_joints_of(project, study.id, &c.kind) {
            if let Some(j) = study.joint(id).map(|j| &j.name)
                && matches!(c.kind, ConnectorKind::Pin(_) | ConnectorKind::Bolt(_))
            {
                out.push(format!(
                    "Joint '{j}' is Bonded, so it carries most of the load instead of '{name}'. \
                     Change it to Sliding to load the {}.",
                    c.kind.noun()
                ));
            }
        }
    }
    if fasteners {
        out.push(
            "Pins and bolts: contact is not calculated. The pressure on the wall of the hole, \
             plates that open and load carried by friction are not shown, and the stress within \
             about one hole diameter of a pin or bolt is not reliable."
                .into(),
        );
        out.push(format!(
            "Factor of safety of pins and bolts: {FASTENER_LIMITS}"
        ));
    }
    out
}

/// The largest force in a connector (N).
fn peak_force(r: &ConnectorResult) -> f64 {
    let ends = r.ends.iter().map(|e| norm(e.force));
    ends.chain(r.tightening).fold(0.0, f64::max)
}

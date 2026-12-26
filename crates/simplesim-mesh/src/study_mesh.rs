//! The mesh of a study with shells and frames of beams, with or without solids (0.9.6,
//! issue #363).
//!
//! Every item gets the mesh it would have alone; the solids are meshed together, as
//! [`crate::mesh_assembly`] does. The parts are then put into one [`FeMesh`]: the nodes of
//! the solids first, then those of the shells, then those of the frames. Every part and
//! frame has nodes of its own. What holds them together comes from the joints, by
//! calculation.
//!
//! A study with solids only takes exactly the path it always took.

use simplesim_core::adaptive::{AssemblyToMesh, SizeField, StudyToMesh};
use simplesim_core::run::{FeMesh, PartKeys, RunControl, Stage};
use simplesim_core::{MeshControl, MeshRegion, MeshSettings, Part};

use crate::MeshError;
use crate::beam_mesh::mesh_frames;
use crate::controls::{control_number, controls_on, old_numbers};
use crate::shell_mesh::mesh_held_shell;
use crate::volume::MESHING_SHARE;
use crate::{mesh_assembly, mesh_part_sized};

/// How fast the elements grow away from the end of a beam on a shell.
const FOOT_GROWTH: f64 = 1.3;

/// Meshes everything in a study; see the module notes and
/// [`simplesim_core::adaptive::StudyMesher::mesh_study`].
///
/// [`FeMesh::parts`] lists the solids and shells in the order of the study, unless one part
/// is all there is. [`FeMesh::beams`] lists the frames.
pub fn mesh_study(
    study: &StudyToMesh,
    settings: &MeshSettings,
    sizes: Option<&SizeField>,
    control: &RunControl,
) -> Result<FeMesh, MeshError> {
    let all = &study.assembly.parts;
    let (shells, solids): (Vec<&Part>, Vec<&Part>) = all.iter().partition(|p| p.shell.is_some());
    let mesh_solids = |settings: &MeshSettings| match solids.as_slice() {
        [one] => mesh_part_sized(one, settings, sizes, control),
        many => {
            let job = AssemblyToMesh {
                parts: many.to_vec(),
                joints: study.assembly.joints.clone(),
            };
            mesh_assembly(&job, settings, sizes, control)
        }
    };
    if shells.is_empty() && study.frames.is_empty() {
        return mesh_solids(settings);
    }
    let keys = PartKeys::of(all.iter().copied());
    let several = all.len() + study.frames.len() > 1;
    let mut mesh = FeMesh::default();
    // A control on a face concerns the mesh of that part only.
    let own_settings =
        |parts: &[&Part]| controls_on(settings, |id| parts.iter().any(|p| p.id == id));
    if !solids.is_empty() {
        let (own, kept) = own_settings(&solids);
        let mut solid = mesh_solids(&own).map_err(|e| old_numbers(e, &kept))?;
        solid.notes = (solid.notes.into_iter()).map(|n| kept.old(&n)).collect();
        if let [one] = solids.as_slice() {
            name_notes(&mut solid, one, several);
            solid.parts = vec![simplesim_core::run::MeshPart {
                keys: PartKeys {
                    part: one.id,
                    faces: 0,
                    edges: 0,
                },
                nodes: 0..solid.nodes.len(),
                elements: 0..solid.tets.len(),
            }];
        }
        append(&mut mesh, solid, &keys);
    }
    for part in &shells {
        let (mut own, kept) = own_settings(&[part]);
        let asked = own.controls.len();
        for f in study.feet.iter().filter(|f| f.part == part.id) {
            own.controls.push(MeshControl {
                region: MeshRegion::Sphere {
                    centre: f.at,
                    radius: f.radius,
                },
                size: f.size,
                growth: FOOT_GROWTH,
            });
        }
        let mut shell = mesh_held_shell(part, &own, &study.held, sizes, control)
            .map_err(|e| old_numbers(e, &kept))?;
        // The user did not ask for those at the ends of beams, so a note on them says nothing.
        (shell.notes).retain(|n| control_number(n).is_none_or(|i| i <= asked));
        shell.notes = (shell.notes.into_iter()).map(|n| kept.old(&n)).collect();
        name_notes(&mut shell, part, several);
        shell.parts = vec![simplesim_core::run::MeshPart {
            keys: PartKeys {
                part: part.id,
                faces: 0,
                edges: 0,
            },
            nodes: 0..shell.nodes.len(),
            elements: 0..0,
        }];
        append(&mut mesh, shell, &keys);
    }
    if !study.frames.is_empty() {
        append(
            &mut mesh,
            mesh_frames(&study.frames, &study.beam_elements)?,
            &keys,
        );
    }
    if several {
        let place =
            |p: &simplesim_core::run::MeshPart| all.iter().position(|x| x.id == p.keys.part);
        mesh.parts.sort_by_key(place);
    } else {
        mesh.parts.clear();
    }
    mesh.validate().map_err(MeshError::Gmsh)?;
    control.update(|p| {
        p.stage = Stage::Meshing;
        p.fraction = MESHING_SHARE;
        p.nodes = Some(mesh.nodes.len());
        p.elements = Some(mesh.element_count());
    });
    Ok(mesh)
}

/// Says which part a note is about, as with several solids.
fn name_notes(mesh: &mut FeMesh, part: &Part, several: bool) {
    if several {
        for n in &mut mesh.notes {
            *n = format!("Part '{}': {n}", part.name);
        }
    }
}

/// Adds a mesh behind another, with the numbers of the faces and edges changed to `keys`.
fn append(mesh: &mut FeMesh, own: FeMesh, keys: &[PartKeys]) {
    let first = mesh.nodes.len();
    let tets = mesh.tets.len();
    let tris = mesh.shells.tris.len();
    let beams = mesh.beams.elements.len();
    let by = |r: std::ops::Range<usize>, n: usize| r.start + n..r.end + n;

    // Old keys of the parts in `own`, and the new ones. The parts are in order of their keys,
    // so a key belongs to the last part that starts below it.
    let parts: Vec<(PartKeys, PartKeys)> = (own.parts.iter())
        .filter_map(|p| Some((p.keys, *keys.iter().find(|k| k.part == p.keys.part)?)))
        .collect();
    let new_face = |id: simplesim_core::FaceId| {
        let of = parts.iter().rev().find(|(old, _)| old.faces < id.0);
        of.map_or(id, |(old, new)| {
            new.face(simplesim_core::FaceId(id.0 - old.faces))
        })
    };
    let new_edge = |id: simplesim_core::PartEdgeId| {
        let of = parts.iter().rev().find(|(old, _)| old.edges < id.0);
        of.map_or(id, |(old, new)| {
            new.edge(simplesim_core::PartEdgeId(id.0 - old.edges))
        })
    };

    mesh.nodes.extend(own.nodes);
    mesh.tets
        .extend(own.tets.iter().map(|t| t.map(|n| n + first)));
    mesh.mid
        .extend(own.mid.iter().map(|t| t.map(|n| n + first)));
    for (id, list) in own.face_tris {
        let list = list.into_iter().map(|t| t.map(|n| n + first)).collect();
        mesh.face_tris.insert(new_face(id), list);
    }
    for (id, list) in own.edge_lines {
        let list = list.into_iter().map(|t| t.map(|n| n + first)).collect();
        mesh.edge_lines.insert(new_edge(id), list);
    }
    for (id, angles) in own.cad_angles.lines {
        mesh.cad_angles.lines.insert(new_edge(id), angles);
    }
    let corners = own.cad_angles.corners.into_iter();
    (mesh.cad_angles.corners).extend(corners.map(|(n, angle)| (n + first, angle)));
    for ((n, face), angle) in own.cad_angles.of_faces {
        (mesh.cad_angles.of_faces).insert((n + first, new_face(face)), angle);
    }
    mesh.notes.extend(own.notes);
    for mut m in own.matched {
        for sides in &mut m.triangles {
            *sides = sides.map(|t| t.map(|n| n + first));
        }
        mesh.matched.push(m);
    }
    for mut p in own.parts {
        if let Some(k) = keys.iter().find(|k| k.part == p.keys.part) {
            p.keys = *k;
        }
        p.nodes = by(p.nodes, first);
        p.elements = by(p.elements, tets);
        mesh.parts.push(p);
    }

    let to = &mut mesh.shells;
    to.tris
        .extend(own.shells.tris.iter().map(|t| t.map(|n| n + first)));
    to.tri_mid
        .extend(own.shells.tri_mid.iter().map(|t| t.map(|n| n + first)));
    to.normals.extend(own.shells.normals);
    to.mid_normals.extend(own.shells.mid_normals);
    for mut f in own.shells.faces {
        f.face = new_face(f.face);
        f.elements = by(f.elements, tris);
        to.faces.push(f);
    }
    for mut p in own.shells.parts {
        p.nodes = by(p.nodes, first);
        p.elements = by(p.elements, tris);
        to.parts.push(p);
    }

    let to = &mut mesh.beams;
    to.elements
        .extend(own.beams.elements.iter().map(|t| t.map(|n| n + first)));
    for mut b in own.beams.beams {
        b.elements = by(b.elements, beams);
        to.beams.push(b);
    }
    for mut f in own.beams.frames {
        f.nodes = by(f.nodes, first);
        f.points.values_mut().for_each(|n| *n += first);
        f.elements = by(f.elements, beams);
        to.frames.push(f);
    }
}

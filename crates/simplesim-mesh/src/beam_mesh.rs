//! The mesh of frames of beams (0.9.6, issue #363). No CAD kernel is needed: beams are
//! straight, and the solver's element is exact between two nodes. So a beam is one element
//! unless more are asked for.

use std::collections::{BTreeMap, BTreeSet};

use simplesim_core::run::{BeamMesh, FeMesh, MeshBeam, MeshFrame, Point};
use simplesim_core::{BeamFrame, BeamId, BeamPointId, FrameId};

use crate::MeshError;

/// Meshes frames of beams. Each frame has nodes of its own, one at every point where a beam
/// ends, so beams that share a point share its node. `elements` says how many equal elements a
/// beam gets; one for a beam that is not in it.
pub fn mesh_frames(
    frames: &[&BeamFrame],
    elements: &BTreeMap<(FrameId, BeamId), usize>,
) -> Result<FeMesh, MeshError> {
    let mut mesh = FeMesh::default();
    for f in frames {
        add_frame(&mut mesh, f, elements)?;
    }
    if !frames.is_empty() {
        mesh.validate().map_err(MeshError::Input)?;
    }
    Ok(mesh)
}

fn add_frame(
    mesh: &mut FeMesh,
    frame: &BeamFrame,
    elements: &BTreeMap<(FrameId, BeamId), usize>,
) -> Result<(), MeshError> {
    if frame.beams.is_empty() {
        return Err(MeshError::Input(format!(
            "Beams '{}' have no lines. Draw a beam between two points.",
            frame.name
        )));
    }
    let (first_node, first) = (mesh.nodes.len(), mesh.beams.elements.len());
    let used: BTreeSet<BeamPointId> = frame.beams.iter().flat_map(|b| [b.a, b.b]).collect();
    let mut points: BTreeMap<BeamPointId, usize> = BTreeMap::new();
    for id in used {
        let p = frame.point(id).ok_or_else(|| {
            MeshError::Input(format!(
                "Beams '{}' have no point {}, where a beam ends.",
                frame.name, id.0
            ))
        })?;
        points.insert(id, mesh.nodes.len());
        mesh.nodes.push(p.position.to_array());
    }
    let BeamMesh {
        elements: all,
        beams,
        ..
    } = &mut mesh.beams;
    for b in &frame.beams {
        let start = all.len();
        let (a, z) = (points[&b.a], points[&b.b]);
        let pieces = elements.get(&(frame.id, b.id)).copied().unwrap_or(1).max(1);
        let (from, to): (Point, Point) = (mesh.nodes[a], mesh.nodes[z]);
        let mut last = a;
        for i in 1..pieces {
            let t = i as f64 / pieces as f64;
            let next = mesh.nodes.len();
            mesh.nodes
                .push(std::array::from_fn(|k| from[k] + t * (to[k] - from[k])));
            all.push([last, next]);
            last = next;
        }
        all.push([last, z]);
        beams.push(MeshBeam {
            frame: frame.id,
            beam: b.id,
            elements: start..all.len(),
        });
    }
    mesh.beams.frames.push(MeshFrame {
        frame: frame.id,
        nodes: first_node..mesh.nodes.len(),
        points,
        elements: first..mesh.beams.elements.len(),
    });
    Ok(())
}

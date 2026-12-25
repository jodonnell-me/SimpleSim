//! SimpleSim meshing: STEP/IGES import and tetrahedral meshing through the Gmsh C API,
//! loaded at run time.
//!
//! The Gmsh shared library is loaded when first needed, so SimpleSim builds and runs
//! without it; only CAD import needs it. See [`session`](crate) for where it is searched
//! for (`SIMPLESIM_GMSH`, next to the program, `third_party/gmsh/lib`, the system path).
//!
//! Gmsh keeps global state and is not thread-safe, so every call goes through one
//! process-wide lock.

mod angles;
mod assembly;
pub mod background;
mod beam_mesh;
pub mod bodies;
mod build;
mod cad_file;
mod controls;
mod estimate;
mod ffi;
mod fine;
mod fit;
mod held;
mod import;
pub mod joints;
mod lines;
mod loose;
mod measure;
mod newer;
mod open_parts;
mod quality;
mod reimport;
mod section;
mod section_size;
mod session;
mod sheet;
mod sheet_joints;
mod shell_adaptive;
mod shell_mesh;
mod sides;
mod skin;
pub mod split;
mod split_points;
mod stdio;
mod study_mesh;
mod study_mesher;
mod thickness;
mod volume;

#[doc(hidden)]
pub mod testing;

pub use assembly::mesh_assembly;
pub use beam_mesh::mesh_frames;
pub use bodies::{BodiesUpdate, CadBody, new_bodies, parts_of_file, read_bodies, replace_file};
pub use build::{Solid, build_step, build_step_bodies};
pub use cad_file::{CadFile, CadItem, CadItemKind, CadSurfaces, draw_lines, read_cad};
pub use estimate::estimate_element_count;
pub use fine::{
    BoxSide, CUT_FACES_FROM, CutFace, FaceInBox, FaceShare, FineArea, FineAreaMesh, LIMITED_NOTE,
    mesh_fine_area,
};
pub use import::{ImportedPart, import_cad};
pub use joints::{JointUpdate, apply_with_joints, find_joints, joints_for_row, with_joints};
pub use lines::{CadLines, MOST_TURN_DEG, SHORTEST_BEAM};
pub use loose::{TOUCHING_LINES, TOUCHING_SHARE};
pub use measure::{
    CadEdge, CadTopology, CadVertex, Circle, EdgeKind, ItemFacts, Measurement, PairFacts,
    PartFacts, Pick, Row, Section, cad_reads, face_kind_words, measure, solid_topology, topology,
    with_unit,
};
pub use newer::{
    NewPartFile, NewerFile, measure_shell, read_newer_file, read_newer_lines, unmeasured_shell,
};
pub use quality::{
    MeshQuality, count_worse_than, mesh_quality, tet_aspect_ratio, tet10_scaled_jacobian,
    tri_aspect_ratio, tri6_scaled_jacobian,
};
pub use reimport::{SectionUpdates, reimport_sections};
pub use section::{
    CROSSES_AXIS, NOT_SYMMETRIC_NOTE, SectionShape, mesh_section, mesh_section_sized,
    plane_from_axis, section_shape, suggest_axes,
};
pub use section_size::COARSE_NOTE_2D;
pub use session::{
    FOLDED_ELEMENTS, POOR_SHAPES_NOTE, is_available, library_path, shutdown, wait_idle,
};
pub use sheet::{
    COVERED, FaceThickness, NARROW, PickedShell, SAME_THICKNESS, SAMPLES, SAMPLES_CURVED,
    SheetThickness, WallBehind, measure_thickness, pick_shell,
};
pub use shell_mesh::{
    COARSE_BENDS_NOTE, FLAT_ELEMENTS_NOTE, LEAST_ON_BENDS, LONG_AND_THIN_NOTE, MOST_ELEMENTS,
    ONE_SIDED_NOTE, SHELL_CURVATURE, SLIP, TIGHT_BENDS_NOTE, TIP_NOTE, UNCLEAR_SIDES_NOTE,
    mesh_shell,
};
pub use stdio::reserve_stdout;
pub use study_mesh::mesh_study;
pub use study_mesher::GmshMesher;
pub use volume::{
    COARSE_NOTE, UNMEASURED_NOTE, auto_size, auto_size_for_wall, automatic_element_size, mesh_part,
    mesh_part_sized, thinnest_wall,
};

/// Crate version, from Cargo.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Why a mesh or CAD operation failed. Messages are written for the user.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum MeshError {
    /// The Gmsh library (needed to read CAD files) could not be loaded.
    #[error(
        "SimpleSim could not find the Gmsh library it needs to read CAD files. Reinstall \
         SimpleSim or run scripts/fetch-gmsh. Tried: {0}"
    )]
    NotFound(String),
    /// Gmsh reported a problem.
    #[error("The CAD reader reported a problem: {0}")]
    Gmsh(String),
    /// The input (file, name or settings) cannot be used.
    #[error("{0}")]
    Input(String),
    /// The user cancelled the operation.
    #[error("Cancelled.")]
    Cancelled,
}

/// Gmsh's version string, e.g. "4.13.1".
pub fn version() -> Result<String, MeshError> {
    session::Session::new()?.option_string("General.Version")
}

/// Convert the six mid-edge nodes of a Gmsh 10-node tetrahedron (Gmsh nodes 4 to 9, edge
/// order 0-1, 1-2, 2-0, 0-3, 2-3, 3-1) into SimpleSim's order
/// ([`simplesim_core::run::TET_EDGES`]: 0-1, 1-2, 0-2, 0-3, 1-3, 2-3).
///
/// Source: Gmsh reference manual, "Node ordering" (second-order tetrahedron); the two
/// last Gmsh edges are the other way round compared with VTK.
pub fn tet10_mids_from_gmsh<T: Copy>(g: [T; 6]) -> [T; 6] {
    [g[0], g[1], g[2], g[3], g[5], g[4]]
}

#[cfg(test)]
mod tests {
    #[test]
    fn version_is_set() {
        assert!(!super::VERSION.is_empty());
    }

    #[test]
    fn tet10_edge_order_is_converted() {
        use simplesim_core::run::TET_EDGES;
        // Gmsh edges by node pair, in Gmsh order.
        let gmsh_edges = [[0, 1], [1, 2], [2, 0], [0, 3], [2, 3], [3, 1]];
        let ours = super::tet10_mids_from_gmsh(gmsh_edges);
        for (o, e) in ours.iter().zip(TET_EDGES) {
            let (mut a, mut b) = (*o, e);
            a.sort();
            b.sort();
            assert_eq!(a, b);
        }
    }
}

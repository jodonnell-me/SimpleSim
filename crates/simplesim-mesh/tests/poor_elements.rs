//! When Gmsh's optimiser of curved elements stays below its limit. It raises an exception inside a parallel loop then, which
//! ended the whole program. The limit is an option of Gmsh for the whole process, so these tests have a program of their own
//! and take turns.

use std::sync::{Arc, Mutex, MutexGuard};

use simplesim_core::run::{FeMesh, RunControl};
use simplesim_core::{
    ElementOrder, InPlaneAxes, MeshSettings, MeshSize, Part, PartId, Section, SectionId,
    SectionSource, StepFile, Vec3,
};
use simplesim_mesh::testing::{cad_of_script, set_gmsh_option};
use simplesim_mesh::{MeshError, import_cad, mesh_part, mesh_section};

static TURN: Mutex<()> = Mutex::new(());

fn ready() -> Option<MutexGuard<'static, ()>> {
    if simplesim_mesh::is_available() {
        return Some(TURN.lock().unwrap_or_else(|p| p.into_inner()));
    }
    assert!(
        std::env::var("SIMPLESIM_REQUIRE_GMSH").is_err(),
        "Gmsh is required but was not found"
    );
    eprintln!("skipped: Gmsh is not available");
    None
}

fn part(script: &str) -> Part {
    let bytes = cad_of_script(script, "step").expect("a STEP file");
    let imported = import_cad("part.step", &bytes).expect("import");
    Part {
        body: None,
        placement: None,
        file_geometry: None,
        shell: None,
        id: PartId(1),
        name: "Part".into(),
        step: StepFile {
            file_name: "part.step".into(),
            sha256: String::new(),
            size_bytes: bytes.len() as u64,
            bytes: Arc::new(bytes),
        },
        faces: Arc::new(imported.faces),
        edges: Arc::new(imported.edges),
        division: None,
        split_lines: Vec::new(),
    }
}

fn settings(size: f64, curvature: u32) -> MeshSettings {
    MeshSettings {
        element: ElementOrder::Quadratic,
        size: MeshSize::Value { size },
        curvature: Some(curvature),
        ..Default::default()
    }
}

fn mesh(part: &Part, size: f64, curvature: u32) -> Result<FeMesh, MeshError> {
    mesh_part(part, &settings(size, curvature), &RunControl::new())
}

const RING: &str = "Torus(1) = {0,0,0, 10, 4};";

/// The options that force the failure, and what Gmsh starts with.
const FORCED: [(&str, f64, f64); 4] = [
    ("Mesh.HighOrderThresholdMin", 0.98, 0.1),
    ("Mesh.HighOrderThresholdMax", 0.99, 2.0),
    ("Mesh.HighOrderIterMax", 1.0, 100.0),
    ("Mesh.HighOrderPassMax", 1.0, 25.0),
];

fn force(on: bool) {
    for (name, forced, usual) in FORCED {
        set_gmsh_option(name, if on { forced } else { usual }).expect(name);
    }
}

/// The program stays alive, the user is told what to do, and the next mesh is the same as before, with one thread of
/// Gmsh and with several.
#[test]
fn a_failure_of_the_optimiser_is_an_error() {
    let Some(_turn) = ready() else {
        return;
    };
    let ring = part(RING);
    let before = mesh(&ring, 5.0, 12).expect("a mesh");
    for threads in [1.0, 4.0] {
        set_gmsh_option("General.NumThreads", threads).expect("threads");
        force(true);
        let forced = mesh(&ring, 9.0, 0);
        force(false);
        println!("{threads} threads: {forced:?}");
        let Err(MeshError::Input(why)) = forced else {
            panic!("not refused with {threads} threads");
        };
        assert_eq!(why, simplesim_mesh::FOLDED_ELEMENTS);
        set_gmsh_option("General.NumThreads", 1.0).expect("threads");
        let after = mesh(&ring, 5.0, 12).expect("the next mesh");
        assert!(after.nodes == before.nodes && after.tets == before.tets);
        assert!(after.mid == before.mid && after.notes == before.notes);
    }
}

/// The same for the triangles of a 2D shape: a ring 0.2 wide with few elements round it.
#[test]
fn a_failure_in_a_2d_shape() {
    let Some(_turn) = ready() else {
        return;
    };
    let tube = part(
        "Cylinder(1) = {0,0,0, 0,0,20, 10}; Cylinder(2) = {0,0,-1, 0,0,22, 9.8};
BooleanDifference{ Volume{1}; Delete; }{ Volume{2}; Delete; }",
    );
    let top = (tube.faces.iter())
        .find(|f| f.normal.is_some_and(|n| n.z > 0.5))
        .expect("the top");
    let section = Section {
        id: SectionId(1),
        name: "Section".into(),
        part: tube.id,
        source: SectionSource::FlatFace { face: top.id },
        axes: InPlaneAxes {
            u: Vec3::new(1.0, 0.0, 0.0),
            v: Vec3::new(0.0, 1.0, 0.0),
        },
        axis: None,
        edges: Arc::new(Vec::new()),
        division: None,
        split_points: Vec::new(),
    };
    let run = |curvature: u32| {
        let size = if curvature > 5 { 1.0 } else { 9.0 };
        let settings = settings(size, curvature);
        mesh_section(&tube, &section, &settings, &RunControl::new())
    };
    let before = run(90).expect("a mesh");
    force(true);
    let forced = run(5);
    force(false);
    assert_eq!(
        forced.expect_err("refused"),
        MeshError::Input(simplesim_mesh::FOLDED_ELEMENTS.into())
    );
    let after = run(90).expect("the next mesh");
    assert!(after.nodes == before.nodes && after.tris == before.tris);
}

/// Other errors keep their text, and the next mesh is right after them too: a wall of 0.1 mm with four elements round it goes
/// through itself.
#[test]
fn another_error_keeps_its_text() {
    let Some(_turn) = ready() else {
        return;
    };
    let tube = part(
        "Cylinder(1) = {0,0,0, 0,0,20, 10}; Cylinder(2) = {0,0,0, 0,0,20, 9.9};
BooleanDifference{ Volume{1}; Delete; }{ Volume{2}; Delete; }",
    );
    let ring = part(RING);
    let before = mesh(&ring, 5.0, 12).expect("a mesh");
    let why = mesh(&tube, 8.0, 4).expect_err("no mesh");
    // One line of Gmsh's log ("Error: PLC Error:  A segment and a facet intersect at point"), and nothing of what may
    // follow it.
    let MeshError::Gmsh(why) = why else {
        panic!("{why:?}");
    };
    assert!(why.starts_with("Error: ") && !why.contains("; "), "{why}");
    let after = mesh(&ring, 5.0, 12).expect("the next mesh");
    assert!(after.nodes == before.nodes && after.tets == before.tets);
}

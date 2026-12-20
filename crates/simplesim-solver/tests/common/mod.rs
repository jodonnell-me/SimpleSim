//! Test meshes built in code: a box split into tetrahedra (no Gmsh needed), as in
//! FEASolver's `fea-mesh` crate. Not every test file uses every helper.
#![allow(dead_code, clippy::unwrap_used, clippy::expect_used)]

use simplesim_core::run::{FeMesh, TET_EDGES, tet_volume};
use simplesim_core::*;
use std::collections::{BTreeMap, HashMap};

/// Face ids of the box: 1 x=0, 2 x=L, 3 y=0, 4 y=W, 5 z=0, 6 z=H.
pub const X0: FaceId = FaceId(1);
pub const X1: FaceId = FaceId(2);

pub fn steel() -> Material {
    Material {
        orthotropic: None,
        id: MaterialId(0),
        name: "Test steel".into(),
        youngs_modulus: 200_000.0,
        poisson_ratio: 0.3,
        density: 7.85e-9,
        yield_strength: Some(250.0),
        ultimate_strength: None,
        compressive_strength: None,
        notes: String::new(),
        source: MaterialSource::User,
    }
}

/// A small deterministic pseudo-random number in [-1, 1) (LCG), for distorting meshes.
fn rnd(state: &mut u64) -> f64 {
    *state = state
        .wrapping_mul(6364136223846793005)
        .wrapping_add(1442695040888963407);
    ((*state >> 11) as f64 / (1u64 << 53) as f64) * 2.0 - 1.0
}

/// A box [0,lx]x[0,ly]x[0,lz] cut into nx*ny*nz cells, each split into 6 tetrahedra
/// (Kuhn split: conforming between cells). `distort` moves interior corner nodes by up
/// to that fraction of the cell size (boundary nodes stay on the box faces).
pub fn box_mesh(size: [f64; 3], cells: [usize; 3], quadratic: bool, distort: f64) -> FeMesh {
    let [nx, ny, nz] = cells;
    let idx = move |i: usize, j: usize, k: usize| (k * (ny + 1) + j) * (nx + 1) + i;
    let h = [
        size[0] / nx as f64,
        size[1] / ny as f64,
        size[2] / nz as f64,
    ];
    let mut nodes = Vec::new();
    let mut seed = 12345u64;
    for k in 0..=nz {
        for j in 0..=ny {
            for i in 0..=nx {
                let mut p = [i as f64 * h[0], j as f64 * h[1], k as f64 * h[2]];
                let interior = i > 0 && i < nx && j > 0 && j < ny && k > 0 && k < nz;
                if interior && distort > 0.0 {
                    for d in 0..3 {
                        p[d] += distort * h[d] * rnd(&mut seed);
                    }
                }
                nodes.push(p);
            }
        }
    }
    let perms = [
        [0, 1, 2],
        [0, 2, 1],
        [1, 0, 2],
        [1, 2, 0],
        [2, 0, 1],
        [2, 1, 0],
    ];
    let mut tets: Vec<[usize; 4]> = Vec::new();
    for k in 0..nz {
        for j in 0..ny {
            for i in 0..nx {
                for perm in perms {
                    let mut c = [i, j, k];
                    let mut t = [idx(c[0], c[1], c[2]), 0, 0, 0];
                    for (s, &axis) in perm.iter().enumerate() {
                        c[axis] += 1;
                        t[s + 1] = idx(c[0], c[1], c[2]);
                    }
                    if tet_volume(&nodes, &t) < 0.0 {
                        t.swap(0, 1);
                    }
                    tets.push(t);
                }
            }
        }
    }
    // Boundary triangles: faces used by exactly one tet, oriented outward.
    let mut count: HashMap<[usize; 3], (u32, [usize; 3])> = HashMap::new();
    let mut face_tris: BTreeMap<FaceId, Vec<[usize; 3]>> = BTreeMap::new();
    let mut oriented = Vec::new();
    for t in &tets {
        for opp in 0..4 {
            let mut tri: Vec<usize> = (0..4).filter(|&v| v != opp).map(|v| t[v]).collect();
            let (a, b, c) = (nodes[tri[0]], nodes[tri[1]], nodes[tri[2]]);
            let n = cross(sub(b, a), sub(c, a));
            if dot(n, sub(a, nodes[t[opp]])) < 0.0 {
                tri.swap(1, 2);
            }
            let tri = [tri[0], tri[1], tri[2]];
            let mut key = tri;
            key.sort_unstable();
            let e = count.entry(key).or_insert((0, tri));
            e.0 += 1;
            if e.0 == 1 {
                oriented.push(key);
            }
        }
    }
    for key in oriented {
        let (n, tri) = count[&key];
        if n != 1 {
            continue;
        }
        let tol = 1e-9 * size[0].max(size[1]).max(size[2]);
        let on = |axis: usize, v: f64| tri.iter().all(|&i| (nodes[i][axis] - v).abs() < tol);
        let id = if on(0, 0.0) {
            1
        } else if on(0, size[0]) {
            2
        } else if on(1, 0.0) {
            3
        } else if on(1, size[1]) {
            4
        } else if on(2, 0.0) {
            5
        } else if on(2, size[2]) {
            6
        } else {
            panic!("boundary triangle on no box face");
        };
        face_tris.entry(FaceId(id)).or_default().push(tri);
    }
    let mut mid = Vec::new();
    if quadratic {
        let mut map: HashMap<(usize, usize), usize> = HashMap::new();
        for t in &tets {
            let mut m = [0; 6];
            for (e, [a, b]) in TET_EDGES.iter().enumerate() {
                let key = (t[*a].min(t[*b]), t[*a].max(t[*b]));
                m[e] = *map.entry(key).or_insert_with(|| {
                    let p = std::array::from_fn(|d| 0.5 * (nodes[key.0][d] + nodes[key.1][d]));
                    nodes.push(p);
                    nodes.len() - 1
                });
            }
            mid.push(m);
        }
    }
    let edge_lines = box_edge_lines(idx, cells);
    let mesh = FeMesh {
        nodes,
        tets,
        mid,
        face_tris,
        edge_lines,
        notes: Vec::new(),
        ..Default::default()
    };
    mesh.validate().unwrap();
    mesh
}

/// The twelve edges of the box, as `(id, free axis, the two fixed coordinates)`: along X
/// 1 (y=0, z=0), 2 (y=W, z=0), 3 (y=0, z=H), 4 (y=W, z=H); along Y 5 (x=0, z=0),
/// 6 (x=L, z=0), 7 (x=0, z=H), 8 (x=L, z=H); along Z 9 (x=0, y=0), 10 (x=L, y=0),
/// 11 (x=0, y=W), 12 (x=L, y=W). The fixed coordinates are 0 or 1 (start or end).
pub const BOX_EDGES: [(u32, usize, [usize; 2]); 12] = [
    (1, 0, [0, 0]),
    (2, 0, [1, 0]),
    (3, 0, [0, 1]),
    (4, 0, [1, 1]),
    (5, 1, [0, 0]),
    (6, 1, [1, 0]),
    (7, 1, [0, 1]),
    (8, 1, [1, 1]),
    (9, 2, [0, 0]),
    (10, 2, [1, 0]),
    (11, 2, [0, 1]),
    (12, 2, [1, 1]),
];

/// The other two axes of `axis`, in order.
fn others(axis: usize) -> [usize; 2] {
    match axis {
        0 => [1, 2],
        1 => [0, 2],
        _ => [0, 1],
    }
}

/// Mesh segments along the twelve box edges ([`BOX_EDGES`]), between neighbouring grid
/// corners (every cell edge is an edge of the Kuhn split's tetrahedra).
fn box_edge_lines(
    idx: impl Fn(usize, usize, usize) -> usize,
    cells: [usize; 3],
) -> BTreeMap<PartEdgeId, Vec<[usize; 2]>> {
    let mut out = BTreeMap::new();
    for (id, axis, at) in BOX_EDGES {
        let [a, b] = others(axis);
        let mut segs = Vec::new();
        for step in 0..cells[axis] {
            let mut c0 = [0usize; 3];
            c0[a] = at[0] * cells[a];
            c0[b] = at[1] * cells[b];
            c0[axis] = step;
            let mut c1 = c0;
            c1[axis] = step + 1;
            segs.push([idx(c0[0], c0[1], c0[2]), idx(c1[0], c1[1], c1[2])]);
        }
        out.insert(PartEdgeId(id), segs);
    }
    out
}

/// A fixture of `kind` on box edges ([`BOX_EDGES`] ids).
pub fn edge_fixture(name: &str, part: PartId, edges: &[u32], kind: FixtureKind) -> Fixture {
    Fixture {
        id: FixtureId(1),
        name: name.into(),
        suppressed: false,
        target: Target::PartEdges {
            part,
            edges: edges.iter().map(|e| PartEdgeId(*e)).collect(),
        },
        kind,
    }
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

pub fn fixture(name: &str, part: PartId, faces: &[FaceId]) -> Fixture {
    Fixture {
        id: FixtureId(1),
        name: name.into(),
        suppressed: false,
        target: Target::Faces {
            part,
            faces: faces.to_vec(),
        },
        kind: FixtureKind::Fixed,
    }
}

pub fn force(name: &str, part: PartId, faces: &[FaceId], f: [f64; 3]) -> Load {
    Load {
        id: LoadId(2),
        name: name.into(),
        suppressed: false,
        target: Target::Faces {
            part,
            faces: faces.to_vec(),
        },
        kind: LoadKind::Force {
            direction: ForceDirection::Vector {
                force: Vec3::new(f[0], f[1], f[2]),
                system: None,
            },
            distribution: ForceDistribution::Total,
        },
    }
}

/// The node nearest to `p`.
pub fn nearest(mesh: &FeMesh, p: [f64; 3]) -> usize {
    (0..mesh.nodes.len())
        .min_by(|&a, &b| {
            let d = |i: usize| {
                let q = sub(mesh.nodes[i], p);
                dot(q, q)
            };
            d(a).total_cmp(&d(b))
        })
        .unwrap()
}

/// Test-only constraints that stop rigid-body motion of a bar along x without
/// restraining Poisson contraction: ux of every node on x = 0; uy, uz at the origin;
/// uz at (0, ly, 0). All are consistent with the exact solution of a uniaxial bar.
pub fn bar_constraints(mesh: &FeMesh, ly: f64) -> Vec<(usize, usize)> {
    let mut c: Vec<(usize, usize)> = Vec::new();
    let mut ends: Vec<usize> = mesh.face_tris[&X0].iter().flatten().copied().collect();
    ends.sort_unstable();
    ends.dedup();
    if mesh.is_quadratic() {
        // mid nodes of the end face: any node with x = 0
        ends = (0..mesh.nodes.len())
            .filter(|&i| mesh.nodes[i][0].abs() < 1e-9)
            .collect();
    }
    for n in ends {
        c.push((n, 0));
    }
    let o = nearest(mesh, [0.0, 0.0, 0.0]);
    c.push((o, 1));
    c.push((o, 2));
    c.push((nearest(mesh, [0.0, ly, 0.0]), 2));
    c
}

/// Face ids of the box: 3 y=0, 5 z=0.
pub const Y0: FaceId = FaceId(3);
pub const Z0: FaceId = FaceId(5);

pub type Mat3 = [[f64; 3]; 3];

/// Rotation about Z by `deg` degrees (right-hand rule).
pub fn rot_z(deg: f64) -> Mat3 {
    let (s, c) = deg.to_radians().sin_cos();
    [[c, -s, 0.0], [s, c, 0.0], [0.0, 0.0, 1.0]]
}

/// Rotation about X by `deg` degrees (right-hand rule).
pub fn rot_x(deg: f64) -> Mat3 {
    let (s, c) = deg.to_radians().sin_cos();
    [[1.0, 0.0, 0.0], [0.0, c, -s], [0.0, s, c]]
}

pub fn mat_mul(a: &Mat3, b: &Mat3) -> Mat3 {
    std::array::from_fn(|i| std::array::from_fn(|j| (0..3).map(|k| a[i][k] * b[k][j]).sum()))
}

pub fn mat_vec(a: &Mat3, v: [f64; 3]) -> [f64; 3] {
    std::array::from_fn(|i| (0..3).map(|k| a[i][k] * v[k]).sum())
}

pub fn transpose(a: &Mat3) -> Mat3 {
    std::array::from_fn(|i| std::array::from_fn(|j| a[j][i]))
}

/// Rotates every node of `mesh` by `r` about the origin. Connectivity and face ids are
/// unchanged (a rotation keeps the orientation of every tetrahedron).
pub fn rotate_mesh(mesh: &mut FeMesh, r: &Mat3) {
    for p in mesh.nodes.iter_mut() {
        *p = mat_vec(r, *p);
    }
}

/// A fixture of the given kind.
pub fn support(name: &str, part: PartId, faces: &[FaceId], kind: FixtureKind) -> Fixture {
    let mut f = fixture(name, part, faces);
    f.kind = kind;
    f
}

/// A tube (or a sector of one) round the Z axis: inner radius `a`, outer radius `b`,
/// length `h` along Z, from angle 0 to `sweep_deg` degrees (360 for a full tube).
/// Built from [`box_mesh`] in (r − a, θ, z) and mapped to (r cos θ, r sin θ, z); mid-edge
/// nodes are mapped too, so Tet10 faces follow the circles. The map keeps orientation
/// (its Jacobian is r > 0), so outward normals stay outward. Face ids: 1 bore (r = a),
/// 2 outside (r = b), 3 θ = 0, 4 θ = sweep, 5 z = 0, 6 z = h; a full tube is closed up
/// (coincident nodes merged) and has no faces 3 and 4.
pub fn tube_mesh(
    a: f64,
    b: f64,
    h: f64,
    sweep_deg: f64,
    cells: [usize; 3],
    quadratic: bool,
) -> FeMesh {
    let sweep = sweep_deg.to_radians();
    let mut mesh = box_mesh([b - a, sweep, h], cells, quadratic, 0.0);
    for p in mesh.nodes.iter_mut() {
        let (r, t) = (a + p[0], p[1]);
        *p = [r * t.cos(), r * t.sin(), p[2]];
    }
    if (sweep_deg - 360.0).abs() < 1e-9 {
        // Merge the nodes of θ = 0 and θ = 2π, then drop the unused ones.
        let key = |p: [f64; 3]| {
            let q = |v: f64| (v * 1e7).round() as i64;
            (q(p[0]), q(p[1]), q(p[2]))
        };
        let mut first: HashMap<(i64, i64, i64), usize> = HashMap::new();
        let merged: Vec<usize> = (0..mesh.nodes.len())
            .map(|i| *first.entry(key(mesh.nodes[i])).or_insert(i))
            .collect();
        let mut new_index = vec![usize::MAX; mesh.nodes.len()];
        let mut nodes = Vec::new();
        for i in 0..mesh.nodes.len() {
            if merged[i] == i {
                new_index[i] = nodes.len();
                nodes.push(mesh.nodes[i]);
            }
        }
        let remap = |i: usize| new_index[merged[i]];
        for t in mesh.tets.iter_mut() {
            *t = t.map(remap);
        }
        for m in mesh.mid.iter_mut() {
            *m = m.map(remap);
        }
        mesh.face_tris.remove(&FaceId(3));
        mesh.face_tris.remove(&FaceId(4));
        // The box's edges are not edges of the tube.
        mesh.edge_lines.clear();
        for tris in mesh.face_tris.values_mut() {
            for t in tris.iter_mut() {
                *t = t.map(remap);
            }
        }
        mesh.nodes = nodes;
    }
    mesh.validate().unwrap();
    mesh
}

/// CAD face facts for [`tube_mesh`]: faces 1 and 2 are cylinders on the Z axis, the
/// rest planes.
pub fn tube_faces(a: f64, b: f64) -> Vec<Face> {
    (1..=6)
        .map(|i| {
            let round = i <= 2;
            Face {
                id: FaceId(i),
                kind: if round {
                    FaceKind::Cylinder
                } else {
                    FaceKind::Plane
                },
                area: 1.0,
                centroid: Vec3::default(),
                normal: None,
                axis: round.then(|| Axis {
                    origin: Vec3::new(0.0, 0.0, 0.0),
                    direction: Vec3::new(0.0, 0.0, 1.0),
                }),
                radius: round.then_some(if i == 1 { a } else { b }),
                fingerprint: format!("f{i}"),
            }
        })
        .collect()
}

/// The moment balance check of a solve (issue #245): it was made, it passed, and its two
/// sums cancel to 1e-8 of the moment scale (the solve meets its equations to about 1e-12;
/// this bound is far below the check's own 0.1 % limit, so a missing load or reaction
/// term would fail it). Returns the balance for value checks.
pub fn moments_balance(
    checks: &simplesim_core::run::SolveChecks,
) -> simplesim_core::run::MomentBalance {
    let m = checks
        .moment_balance
        .expect("the moment balance was checked");
    assert!(checks.moment_ok(), "{m:?}");
    assert!(
        m.imbalance() < 1e-8,
        "moment imbalance {:e}: {m:?}",
        m.imbalance()
    );
    assert!(m.scale > 0.0, "{m:?}");
    m
}

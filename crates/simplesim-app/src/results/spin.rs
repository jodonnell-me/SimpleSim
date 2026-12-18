//! Spinning an axisymmetric result into 3D, and the plane-stress slab. View only: the
//! numbers always come from the 2D result.
//!
//! **Spin.** The 2D section lies in the plane through the axis; `PlaneFrame` gives the
//! axis (through `origin`, along `v`), the radial direction `u` and the normal
//! `n = u × v`. A point turned by an angle θ about the axis is
//! `origin + R(θ) (p − origin)`, with the rotation matrix by Rodrigues' formula
//! `R = cos θ I + sin θ [v]ₓ + (1 − cos θ) v vᵀ` (so `R u = cos θ u − sin θ n`). Vectors
//! (displacement) turn as `R d` and the stress tensor as `σ' = R σ Rᵀ` (the standard
//! second-order tensor transformation, as in `PlaneFrame::stress_to_world`). Invariants
//! such as von Mises and the principal stresses do not change, and the hoop stress
//! `σθθ = (R n)ᵀ σ' (R n)` is the same at every angle: the plotted value of a spun node is
//! the value of its 2D node.
//!
//! The spun surface is closed: the boundary of the section swept round the axis, plus,
//! for the ¾ cut-away, the section itself at both ends of the sweep. The cut-away leaves
//! out the quarter from 270° to 360°, the quarter on the `+u`, `+n` side of the axis; the
//! section at 0° (the 2D result itself) is one of the two cut faces.
//!
//! **Slab.** A plane-stress plate is drawn as the section moved by ± half the thickness
//! along `n`, with the boundary as side walls.
//!
//! In both, the first nodes of the drawn mesh are the 2D nodes themselves (angle 0, or the
//! mid-plane of the slab), so a 2D node index also names a drawn node (max/min pins).
//! [`Shaped::source`] gives the 2D node of every drawn node (probe).

use std::collections::BTreeMap;

use simplesim_core::FaceId;
use simplesim_core::run::{FeMesh, PlaneFrame, Point};

use crate::view3d::surface2d::{boundary_segments, plane_surface};

/// How an axisymmetric result is spun into 3D (heads-up "Spin into 3D"). A view setting
/// for this session, not saved with the project.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Hash)]
pub enum Spin {
    /// Shown flat (the 2D section).
    #[default]
    Off,
    /// Spun all the way round.
    Full,
    /// Spun three quarters of the way round, so the inside shows.
    Wedge,
}

impl Spin {
    /// All choices, in menu order.
    pub const ALL: [Spin; 3] = [Spin::Off, Spin::Full, Spin::Wedge];

    /// Plain-English name for the menu.
    pub fn label(self) -> &'static str {
        match self {
            Spin::Off => "Off",
            Spin::Full => "Full 360\u{b0}",
            Spin::Wedge => "\u{be} cut-away",
        }
    }

    /// The `SIMPLESIM_SPIN` hook: `full`, `wedge` (also `off`), ignoring case.
    pub fn from_text(text: &str) -> Option<Spin> {
        match text.trim().to_ascii_lowercase().as_str() {
            "" | "off" | "flat" => Some(Spin::Off),
            "full" | "360" => Some(Spin::Full),
            "wedge" | "cut-away" | "cutaway" | "3/4" => Some(Spin::Wedge),
            _ => None,
        }
    }

    /// The angle swept (radians) and the number of steps round it.
    fn sweep(self) -> Option<(f64, usize)> {
        match self {
            Spin::Off => None,
            Spin::Full => Some((std::f64::consts::TAU, FULL_STEPS)),
            Spin::Wedge => Some((1.5 * std::f64::consts::PI, FULL_STEPS * 3 / 4)),
        }
    }
}

/// Steps in a full turn (5° each): smooth enough for a round part, small enough for big
/// meshes (only the boundary nodes are copied round).
pub const FULL_STEPS: usize = 72;

/// A rotation matrix (rows) of `angle` radians about the unit direction `axis`
/// (right-hand rule), by Rodrigues' formula.
pub fn rotation(axis: Point, angle: f64) -> [[f64; 3]; 3] {
    let (s, c) = angle.sin_cos();
    let [x, y, z] = axis;
    let t = 1.0 - c;
    [
        [c + t * x * x, t * x * y - s * z, t * x * z + s * y],
        [t * x * y + s * z, c + t * y * y, t * y * z - s * x],
        [t * x * z - s * y, t * y * z + s * x, c + t * z * z],
    ]
}

/// `r` times the vector `d`.
pub fn rotate_vector(r: &[[f64; 3]; 3], d: Point) -> Point {
    std::array::from_fn(|i| r[i][0] * d[0] + r[i][1] * d[1] + r[i][2] * d[2])
}

/// A point turned about the frame's axis (through `origin`, along `v`).
pub fn rotate_point(frame: &PlaneFrame, r: &[[f64; 3]; 3], p: Point) -> Point {
    let o = frame.origin;
    let d = rotate_vector(r, [p[0] - o[0], p[1] - o[1], p[2] - o[2]]);
    [o[0] + d[0], o[1] + d[1], o[2] + d[2]]
}

/// The stress tensor (xx, yy, zz, xy, yz, zx) turned by `r`: σ' = R σ Rᵀ.
pub fn rotate_stress(r: &[[f64; 3]; 3], s: &[f64; 6]) -> [f64; 6] {
    let [xx, yy, zz, xy, yz, zx] = *s;
    let m = [[xx, xy, zx], [xy, yy, yz], [zx, yz, zz]];
    let c = |i: usize, j: usize| {
        let mut sum = 0.0;
        for a in 0..3 {
            for b in 0..3 {
                sum += r[i][a] * m[a][b] * r[j][b];
            }
        }
        sum
    };
    [c(0, 0), c(1, 1), c(2, 2), c(0, 1), c(1, 2), c(2, 0)]
}

/// The hoop stress (MPa) of a world stress tensor at a point turned `angle` from the 2D
/// section: the normal stress along the turned plane normal, (R n)ᵀ σ (R n).
pub fn hoop_at(frame: &PlaneFrame, angle: f64, s: &[f64; 6]) -> f64 {
    let t = rotate_vector(&rotation(frame.v, angle), frame.normal());
    let [xx, yy, zz, xy, yz, zx] = *s;
    let m = [[xx, xy, zx], [xy, yy, yz], [zx, yz, zz]];
    let mut sum = 0.0;
    for i in 0..3 {
        for j in 0..3 {
            sum += t[i] * m[i][j] * t[j];
        }
    }
    sum
}

/// The drawn mesh of a spun or slab view.
#[derive(Debug, Clone, Default)]
pub struct Shaped {
    /// The surface to draw: nodes and outward-facing triangles in `face_tris` (one group).
    /// It has no elements, so a section view cuts it without a coloured cut face.
    pub mesh: FeMesh,
    /// The 2D node of each drawn node. The first `n` (2D node count) are `0..n`.
    pub source: Vec<usize>,
    /// The rotation of each drawn node (the identity for a slab).
    pub turn: Vec<[[f64; 3]; 3]>,
}

const IDENTITY: [[f64; 3]; 3] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];

fn sub(a: Point, b: Point) -> Point {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn cross(a: Point, b: Point) -> Point {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn dot(a: Point, b: Point) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// Collects outward triangles: each is kept with its corners ordered so its normal points
/// along `outward`; triangles with (almost) no area are dropped.
struct Builder<'a> {
    nodes: &'a [Point],
    tiny: f64,
    tris: Vec<[usize; 3]>,
}

impl Builder<'_> {
    fn push(&mut self, t: [usize; 3], outward: Point) {
        let [a, b, c] = t.map(|i| self.nodes[i]);
        let normal = cross(sub(b, a), sub(c, a));
        let twice_area = dot(normal, normal).sqrt();
        if twice_area <= self.tiny {
            return;
        }
        if dot(normal, outward) >= 0.0 {
            self.tris.push(t);
        } else {
            self.tris.push([t[0], t[2], t[1]]);
        }
    }
}

/// The square of the part's size, for the "no area" test.
fn size_squared(nodes: &[Point]) -> f64 {
    simplesim_core::run::bounds_of(nodes)
        .map(|(lo, hi)| dot(sub(hi, lo), sub(hi, lo)))
        .unwrap_or(0.0)
}

/// The in-plane outward normal of a boundary segment from `a` to `b` (inside on the
/// left, counter-clockwise in (u, v)), as a world vector.
fn segment_outward(frame: &PlaneFrame, a: Point, b: Point) -> Point {
    let (p, q) = (frame.to_local(a), frame.to_local(b));
    let (du, dv) = (q[0] - p[0], q[1] - p[1]);
    let (u, v) = (frame.u, frame.v);
    std::array::from_fn(|i| dv * u[i] - du * v[i])
}

fn surface_mesh(nodes: Vec<Point>, tris: Vec<[usize; 3]>) -> FeMesh {
    FeMesh {
        nodes,
        face_tris: BTreeMap::from([(FaceId(1), tris)]),
        ..Default::default()
    }
}

/// Spins a 2D mesh round its axis. `None` for [`Spin::Off`] or a mesh without a plane.
pub fn spin_mesh(mesh: &FeMesh, spin: Spin) -> Option<Shaped> {
    let frame = mesh.plane?;
    let (sweep, steps) = spin.sweep()?;
    let full = spin == Spin::Full;
    let n = mesh.nodes.len();
    let segments = boundary_segments(mesh);
    // Boundary nodes, in first-seen order, with their position in that list.
    let mut boundary = Vec::new();
    let mut slot = vec![usize::MAX; n];
    for s in &segments {
        for &i in s {
            if slot[i] == usize::MAX {
                slot[i] = boundary.len();
                boundary.push(i);
            }
        }
    }
    let nb = boundary.len();
    let angle = |k: usize| sweep * k as f64 / steps as f64;
    let turns: Vec<[[f64; 3]; 3]> = (0..=steps).map(|k| rotation(frame.v, angle(k))).collect();
    // Slices: 0 = the 2D nodes; 1..steps-1 = boundary nodes; the last slice is slice 0
    // again for a full turn, or every node again (the far cut face) for the cut-away.
    let last_base = n + (steps - 1) * nb;
    let index = |k: usize, i: usize| -> usize {
        if k == 0 || (full && k == steps) {
            i
        } else if k == steps {
            last_base + i
        } else {
            n + (k - 1) * nb + slot[i]
        }
    };
    let mut nodes = mesh.nodes.clone();
    let mut source: Vec<usize> = (0..n).collect();
    let mut turn = vec![IDENTITY; n];
    for (k, r) in turns.iter().enumerate().take(steps).skip(1) {
        for &i in &boundary {
            debug_assert_eq!(nodes.len(), index(k, i));
            nodes.push(rotate_point(&frame, r, mesh.nodes[i]));
            source.push(i);
            turn.push(*r);
        }
    }
    if !full {
        let r = turns[steps];
        for (i, p) in mesh.nodes.iter().enumerate() {
            nodes.push(rotate_point(&frame, &r, *p));
            source.push(i);
            turn.push(r);
        }
    }
    let tiny = 1e-18 * size_squared(&mesh.nodes);
    let mut b = Builder {
        nodes: &nodes,
        tiny,
        tris: Vec::new(),
    };
    // The outer surface: each boundary segment swept from step to step.
    for s in &segments {
        let out = segment_outward(&frame, mesh.nodes[s[0]], mesh.nodes[s[1]]);
        for k in 0..steps {
            let mid = rotation(frame.v, 0.5 * (angle(k) + angle(k + 1)));
            let outward = rotate_vector(&mid, out);
            let (a0, b0, a1, b1) = (
                index(k, s[0]),
                index(k, s[1]),
                index(k + 1, s[0]),
                index(k + 1, s[1]),
            );
            b.push([a0, b0, b1], outward);
            b.push([a0, b1, a1], outward);
        }
    }
    // The cut-away's two cut faces: the section at 0° and at the end of the sweep.
    if !full {
        // The sweep turns u towards −n, so the material at 0° lies on the −n side.
        let start_out = frame.normal();
        let end_out = rotate_vector(&turns[steps], start_out.map(|c| -c));
        for t in plane_surface(mesh).tris {
            b.push(t, start_out);
            b.push(t.map(|i| index(steps, i)), end_out);
        }
    }
    let tris = b.tris;
    Some(Shaped {
        mesh: surface_mesh(nodes, tris),
        source,
        turn,
    })
}

/// The plane-stress slab: the 2D mesh moved ± `thickness` / 2 along the plane normal,
/// with side walls. `None` for a mesh without a plane or a thickness that is not
/// positive.
pub fn slab_mesh(mesh: &FeMesh, thickness: f64) -> Option<Shaped> {
    let frame = mesh.plane?;
    if !(thickness.is_finite() && thickness > 0.0) {
        return None;
    }
    let n = mesh.nodes.len();
    let normal = frame.normal();
    let shift = |p: Point, f: f64| std::array::from_fn(|i| p[i] + f * normal[i]);
    let h = 0.5 * thickness;
    // Layers: 0 = the 2D nodes (mid-plane), 1 = front (+n), 2 = back (−n).
    let mut nodes = mesh.nodes.clone();
    nodes.extend(mesh.nodes.iter().map(|p| shift(*p, h)));
    nodes.extend(mesh.nodes.iter().map(|p| shift(*p, -h)));
    let tiny = 1e-18 * size_squared(&nodes);
    let mut b = Builder {
        nodes: &nodes,
        tiny,
        tris: Vec::new(),
    };
    let back = normal.map(|c| -c);
    for t in plane_surface(mesh).tris {
        b.push(t.map(|i| n + i), normal);
        b.push(t.map(|i| 2 * n + i), back);
    }
    for s in boundary_segments(mesh) {
        let outward = segment_outward(&frame, mesh.nodes[s[0]], mesh.nodes[s[1]]);
        let (f0, f1, k0, k1) = (n + s[0], n + s[1], 2 * n + s[0], 2 * n + s[1]);
        b.push([f0, k0, k1], outward);
        b.push([f0, k1, f1], outward);
    }
    let tris = b.tris;
    Some(Shaped {
        mesh: surface_mesh(nodes, tris),
        source: (0..3 * n).map(|i| i % n.max(1)).collect(),
        turn: vec![IDENTITY; 3 * n],
    })
}

impl Shaped {
    /// The displacement of each drawn node: its 2D node's, turned with it.
    pub fn displacement(&self, flat: &[Point]) -> Vec<Point> {
        self.source
            .iter()
            .zip(&self.turn)
            .map(|(&i, r)| rotate_vector(r, flat.get(i).copied().unwrap_or([0.0; 3])))
            .collect()
    }

    /// The stress tensor of each drawn node: its 2D node's, turned with it (σ' = R σ Rᵀ).
    pub fn stress(&self, flat: &[[f64; 6]]) -> Vec<[f64; 6]> {
        self.source
            .iter()
            .zip(&self.turn)
            .map(|(&i, r)| rotate_stress(r, &flat.get(i).copied().unwrap_or([0.0; 6])))
            .collect()
    }

    /// A plotted value for each drawn node: the value of its 2D node.
    pub fn values(&self, flat: &[f64]) -> Vec<f64> {
        self.source
            .iter()
            .map(|&i| flat.get(i).copied().unwrap_or(0.0))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::view3d::surface2d::tests::{two_tri6, two_tris};
    use simplesim_core::run::von_mises;

    /// Distance of a point from the frame's axis.
    fn radius(frame: &PlaneFrame, p: Point) -> f64 {
        let d = sub(p, frame.origin);
        let along = dot(d, frame.v);
        let off = sub(d, frame.v.map(|c| c * along));
        dot(off, off).sqrt()
    }

    /// A tube wall section (r = 1..3, z = 0..1) in a tilted frame, so no axis is special.
    fn tilted_tube() -> FeMesh {
        let mut mesh = two_tri6();
        let s = 0.5_f64.sqrt();
        let frame = PlaneFrame {
            origin: [5.0, -2.0, 1.0],
            u: [s, s, 0.0],
            v: [-0.5, 0.5, s],
        };
        mesh.nodes = mesh
            .nodes
            .iter()
            .map(|p| frame.to_world([p[0], p[2]]))
            .collect();
        mesh.plane = Some(frame);
        mesh
    }

    #[test]
    fn the_spun_mesh_has_the_right_node_count_and_radii() {
        let mesh = tilted_tube();
        let frame = mesh.plane.unwrap();
        let n = mesh.nodes.len();
        let nb = 8; // boundary nodes: 4 corners and 4 boundary mid nodes
        let full = spin_mesh(&mesh, Spin::Full).unwrap();
        assert_eq!(full.mesh.nodes.len(), n + (FULL_STEPS - 1) * nb);
        let wedge = spin_mesh(&mesh, Spin::Wedge).unwrap();
        let steps = FULL_STEPS * 3 / 4;
        assert_eq!(wedge.mesh.nodes.len(), n + (steps - 1) * nb + n);
        for shaped in [&full, &wedge] {
            assert_eq!(shaped.source.len(), shaped.mesh.nodes.len());
            // The first nodes are the 2D nodes themselves.
            assert_eq!(&shaped.mesh.nodes[..n], &mesh.nodes[..]);
            for (p, &i) in shaped.mesh.nodes.iter().zip(&shaped.source) {
                let (r, r0) = (radius(&frame, *p), radius(&frame, mesh.nodes[i]));
                assert!((r - r0).abs() < 1e-12, "{r} {r0}");
                // The height along the axis is kept too.
                let h = dot(sub(*p, frame.origin), frame.v);
                let h0 = dot(sub(mesh.nodes[i], frame.origin), frame.v);
                assert!((h - h0).abs() < 1e-12);
            }
        }
        assert!(spin_mesh(&mesh, Spin::Off).is_none());
    }

    #[test]
    fn the_spun_surface_is_closed_and_faces_outwards() {
        for spin in [Spin::Full, Spin::Wedge] {
            let shaped = spin_mesh(&tilted_tube(), spin).unwrap();
            let tris = &shaped.mesh.face_tris[&FaceId(1)];
            // Closed: every edge is used once in each direction.
            let mut edges = BTreeMap::new();
            for t in tris {
                for k in 0..3 {
                    *edges.entry((t[k], t[(k + 1) % 3])).or_insert(0) += 1;
                }
            }
            for (&(a, b), &count) in &edges {
                assert_eq!(count, 1);
                assert_eq!(edges.get(&(b, a)), Some(&1), "{spin:?}: open edge {a}-{b}");
            }
            // Outward: the enclosed volume (divergence theorem) is positive and close to
            // the exact solid of revolution, 2π·r̄·A over the swept fraction.
            let volume: f64 = tris
                .iter()
                .map(|t| {
                    let [a, b, c] = t.map(|i| shaped.mesh.nodes[i]);
                    dot(a, cross(b, c)) / 6.0
                })
                .sum();
            let fraction = if spin == Spin::Full { 1.0 } else { 0.75 };
            let exact = fraction * std::f64::consts::TAU * 2.0 * 2.0; // r̄ = 2, A = 2
            // Flat faces between the steps: each circle becomes a regular polygon, whose
            // area is sin Δ / Δ of the circle's (Δ = one step), so the volume is too.
            let step = std::f64::consts::TAU / FULL_STEPS as f64;
            let polygon = exact * step.sin() / step;
            assert!(
                (volume - polygon).abs() < 1e-9 * exact,
                "{spin:?} {volume} {polygon}"
            );
        }
    }

    #[test]
    fn the_cut_away_leaves_out_the_quarter_on_the_plus_u_plus_n_side() {
        let mesh = tilted_tube();
        let frame = mesh.plane.unwrap();
        let normal = frame.normal();
        let shaped = spin_mesh(&mesh, Spin::Wedge).unwrap();
        let mut quadrants = [0usize; 3];
        for t in &shaped.mesh.face_tris[&FaceId(1)] {
            let c = t
                .map(|i| shaped.mesh.nodes[i])
                .iter()
                .fold([0.0; 3], |s, p| std::array::from_fn(|k| s[k] + p[k] / 3.0));
            let d = sub(c, frame.origin);
            let (x, y) = (dot(d, frame.u), dot(d, normal));
            assert!(
                !(x > 1e-9 && y > 1e-9),
                "a triangle in the left-out quarter at ({x}, {y})"
            );
            let q = match (x >= -1e-9, y >= -1e-9) {
                (true, true) => continue, // on a cut face
                (true, false) => 0,
                (false, false) => 1,
                (false, true) => 2,
            };
            quadrants[q] += 1;
        }
        assert!(quadrants.iter().all(|&q| q > 0), "{quadrants:?}");
    }

    #[test]
    fn the_turned_tensor_keeps_von_mises_and_the_hoop_stress() {
        let mesh = tilted_tube();
        let frame = mesh.plane.unwrap();
        // 2D states (σrr, σaa, σθθ, τra) per node, as world tensors.
        let flat: Vec<[f64; 6]> = (0..mesh.nodes.len())
            .map(|i| {
                let k = i as f64;
                frame.stress_to_world([120.0 - 7.0 * k, -35.0 + 3.0 * k, 80.0 + k, 25.0 - 2.0 * k])
            })
            .collect();
        for spin in [Spin::Full, Spin::Wedge] {
            let shaped = spin_mesh(&mesh, spin).unwrap();
            let spun = shaped.stress(&flat);
            for (j, s) in spun.iter().enumerate() {
                let i = shaped.source[j];
                assert!((von_mises(s) - von_mises(&flat[i])).abs() < 1e-12);
                // The turn of this node, as an angle about the axis.
                let r = shaped.turn[j];
                let w = rotate_vector(&r, frame.u);
                let angle = (-dot(w, frame.normal())).atan2(dot(w, frame.u));
                let hoop = hoop_at(&frame, angle, s);
                let hoop_2d = frame.stress_to_section(&flat[i])[2];
                assert!((hoop - hoop_2d).abs() < 1e-12, "{hoop} {hoop_2d}");
                let p = simplesim_core::stress::principal_stresses(s);
                let p0 = simplesim_core::stress::principal_stresses(&flat[i]);
                for k in 0..3 {
                    assert!((p[k] - p0[k]).abs() < 1e-10);
                }
            }
        }
        // A quarter turn really turns the tensor: R n = u, so σθθ moves onto u.
        let r = rotation(frame.v, 0.5 * std::f64::consts::PI);
        let s = frame.stress_to_world([0.0, 0.0, 100.0, 0.0]);
        let turned = rotate_stress(&r, &s);
        let along_u = frame.stress_to_section(&turned)[0];
        assert!((along_u - 100.0).abs() < 1e-12);
    }

    #[test]
    fn displacements_turn_with_their_nodes() {
        let mesh = tilted_tube();
        let frame = mesh.plane.unwrap();
        let shaped = spin_mesh(&mesh, Spin::Full).unwrap();
        // A pure radial movement of 1 stays radial and of size 1 everywhere.
        let flat = vec![frame.u; mesh.nodes.len()];
        let moved = shaped.displacement(&flat);
        for (j, d) in moved.iter().enumerate() {
            assert!((dot(*d, *d) - 1.0).abs() < 1e-12);
            assert!(dot(*d, frame.v).abs() < 1e-12);
            let out = sub(shaped.mesh.nodes[j], frame.origin);
            let along = dot(out, frame.v);
            let radial = sub(out, frame.v.map(|c| c * along));
            let r = dot(radial, radial).sqrt();
            assert!((dot(*d, radial) - r).abs() < 1e-9, "radial at node {j}");
        }
        assert_eq!(shaped.values(&[1.0, 2.0])[..2], [1.0, 2.0]);
    }

    #[test]
    fn the_slab_is_a_closed_plate_of_the_thickness() {
        let mesh = two_tris();
        let slab = slab_mesh(&mesh, 0.5).unwrap();
        let n = mesh.nodes.len();
        assert_eq!(slab.mesh.nodes.len(), 3 * n);
        assert_eq!(slab.source[2 * n + 1], 1);
        let tris = &slab.mesh.face_tris[&FaceId(1)];
        assert_eq!(tris.len(), 2 + 2 + 4 * 2);
        let volume: f64 = tris
            .iter()
            .map(|t| {
                let [a, b, c] = t.map(|i| slab.mesh.nodes[i]);
                dot(a, cross(b, c)) / 6.0
            })
            .sum();
        assert!((volume - 2.0 * 0.5).abs() < 1e-12, "{volume}");
        assert!(slab_mesh(&mesh, 0.0).is_none());
        assert!(slab_mesh(&FeMesh::default(), 1.0).is_none());
    }

    #[test]
    fn the_spin_hook_reads_plain_words() {
        assert_eq!(Spin::from_text("full"), Some(Spin::Full));
        assert_eq!(Spin::from_text("WEDGE"), Some(Spin::Wedge));
        assert_eq!(Spin::from_text("off"), Some(Spin::Off));
        assert_eq!(Spin::from_text("half"), None);
        assert_eq!(Spin::Wedge.label(), "\u{be} cut-away");
    }
}

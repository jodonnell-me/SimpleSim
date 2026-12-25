//! Springs, pins and bolts of a study (0.9.4, issues #341 to #343).
//!
//! # Method
//! Every connector has places on parts ([`Hold`]). At each place it holds some of six
//! average movements v = B u of the faces and puts the matching forces x on them, Bᵀ x
//! (`patches`). Inside, a connector has a few movements q of its own with v = S q, a
//! stiffness and a force p₀ along its line that is there without any movement:
//!
//! ```text
//!   u = K⁻¹ (f + Bᵀ x)          the parts, K without connectors
//!   B u = S q                   the places move with the connector
//!   Sᵀ x + K_c q + a N = 0      the connector is in balance
//!   N = k_a (aᵀ q) + p₀         the pull along its line (aᵀ q: how much longer it gets)
//! ```
//!
//! With W = B K⁻¹ Bᵀ from one solve per force on the factor of K, this is a small dense
//! system for x and q (the force method with a bordered matrix). K is factorised once.
//!
//! **Parts that only connectors hold** have springs ([`Helper`]) in K so that it can be
//! factorised. Their forces y = k d·u are unknowns of the same small system and are taken
//! away again, so the answer does not depend on them.
//!
//! # Tightening
//! The typed force is the force in each bolt when all bolts are tightened and nothing else
//! loads the parts (docs/UI.md, section 3). Step 1: f = 0, no fixture moves, and every bolt
//! is a pair of forces N = P, without stiffness along its line; this gives the length change
//! Δ₁ of each. Step 2: all loads together, with N = P + k_a (Δ − Δ₁). Without other loads
//! step 2 has the solution of step 1, so every bolt then has exactly N = P; with loads the
//! bolts and the parts share them by their stiffness. A starting force of a spring is there
//! in both steps.
//!
//! # The connectors
//! * **Spring:** a stiffness along, across and about its line at the middle between its two
//!   places, joined to them by stiff arms, so a movement of everything together gives no
//!   force.
//! * **Pin:** a round bar with a node at the middle of every hole. A hole is held across the
//!   pin and about the two lines across it. Turning about the pin and sliding along it are
//!   held at the first hole only (which takes no force, but fixes the pin itself), or at all
//!   holes with the ticks. "Fully stiff": the nodes move as one stiff body.
//! * **Bolt:** a round bar with the tensile stress area over its clamped length, from the ring
//!   under the head to the ring under the nut, or to the middle of the thread. The rings have
//!   the inside of the hole and the outside of the head; the shank does not touch the hole.
//!
//! **On sheets** a hole is given by its round edge; `thin`, `holes` has the places.
//!
//! The bar is a beam with shear (Timoshenko). Its stiffness is the inverse of the movement of
//! the end of a cantilever of length L under a force P and a moment M there,
//! u = P (L³/3EI + L/κGA) + M L²/2EI and θ = P L²/2EI + M L/EI (beam theory: integrate
//! θ' = M/EI and u' = θ + V/κGA), with L/EA along and L/GJ about it. κ = 6(1+ν)/(7+6ν) for a
//! round section (G. R. Cowper, J. Appl. Mech. 33 (1966) 335–340 — to be checked).

use crate::coupling::cross;
use crate::patches::{Axes, Patch, Shape, axes_along, ring_share, round_share};
use crate::rigid::{Measure, Movements};
use crate::solve::{Assembled, Factor, LinearSystem, SolveError, check_cancel};
use crate::springs::Spring as Stiffness;
use crate::surface::{add_scaled, dot, norm, sub, unit};
use crate::thin::{Grips, SheetHole, Thin};
use crate::ties::TieMesh;
use faer::Mat;
use faer::prelude::Solve;
use simplesim_core::assembly::{
    self, Bolt, BoltEnd, Connector, ConnectorKind, Pin, Spring, bolt_place, pin_axis, pin_diameter,
    spring_direction, target_centre,
};
use simplesim_core::assembly_results::{
    ConnectorEnd, ConnectorResult, ConnectorType, FastenerCheck, SectionForces,
};
use simplesim_core::run::{FeMesh, Point, RunControl};
use simplesim_core::{FaceKind, Project, Study, Target};
use std::f64::consts::PI;

/// Solves A X = B in place of `b` (n × `columns`, both by rows). `None` when A cannot be
/// told from a singular matrix. `a` is not kept.
pub(crate) fn small_solve(a: &mut [f64], n: usize, b: &mut [f64], columns: usize) -> Option<()> {
    // Rows and columns to a like size first, so that the pivots can be judged.
    let mut row = vec![1.0; n];
    let mut col = vec![1.0; n];
    for _ in 0..4 {
        for i in 0..n {
            let m = a[i * n..(i + 1) * n]
                .iter()
                .fold(0.0_f64, |m, v| m.max(v.abs()));
            if m.is_nan() || m <= 0.0 {
                return None;
            }
            let s = 1.0 / m.sqrt();
            row[i] *= s;
            a[i * n..(i + 1) * n].iter_mut().for_each(|v| *v *= s);
        }
        for j in 0..n {
            let m = (0..n).fold(0.0_f64, |m, i| m.max(a[i * n + j].abs()));
            if m.is_nan() || m <= 0.0 {
                return None;
            }
            let s = 1.0 / m.sqrt();
            col[j] *= s;
            (0..n).for_each(|i| a[i * n + j] *= s);
        }
    }
    let m = Mat::from_fn(n, n, |i, j| a[i * n + j]);
    let lu = m.partial_piv_lu();
    let u = lu.U();
    let pivots = (0..n).map(|i| u[(i, i)].abs());
    let (lo, hi) = pivots.fold((f64::INFINITY, 0.0_f64), |(l, h), p| (l.min(p), h.max(p)));
    if lo.is_nan() || lo <= 1e-14 * hi {
        return None;
    }
    let rhs = Mat::from_fn(n, columns, |i, j| row[i] * b[i * columns + j]);
    let mut x = lu.solve(&rhs);
    // One round of refinement.
    let miss = &rhs - &m * &x;
    x += lu.solve(&miss);
    for i in 0..n {
        for j in 0..columns {
            b[i * columns + j] = col[i] * x[(i, j)];
        }
    }
    b.iter().all(|v| v.is_finite()).then_some(())
}

/// A place where a connector holds a part.
struct Hold {
    /// Place of the part in `FeMesh::parts`.
    part: usize,
    /// What it is of all that can move by itself: for a solid its part, for a sheet its piece
    /// (`thin::Pieces`).
    piece: usize,
    /// Which of the connector's targets.
    target: usize,
    /// The point its movements and forces are given for.
    point: Point,
    patch: Patch,
    /// Which of the six movements it holds (three along the axes, three turns).
    held: Vec<usize>,
}

/// A movement held at a place.
#[derive(Clone, Copy)]
struct Held {
    hold: usize,
    component: usize,
}

/// A spring, pin or bolt.
pub(crate) struct Connected<'a> {
    pub connector: &'a Connector,
    axes: Axes,
    holds: Vec<Hold>,
    movements: Vec<Held>,
    /// S, one row per movement held.
    s: Vec<f64>,
    /// Which of q are turns.
    turns: Vec<bool>,
    /// K_c without k_a.
    k: Vec<f64>,
    /// a: how much longer it gets per q.
    along: Vec<f64>,
    /// k_a.
    k_along: f64,
    /// Force along it before any movement: a spring's starting force; a bolt's P.
    start: f64,
    /// Its size, to compare turns with movements (mm).
    size: f64,
    /// Pins and bolts: the nodes along it.
    stations: Vec<Point>,
    /// Pins and bolts: area (mm²) and yield strength.
    section: Option<(f64, Option<f64>)>,
    /// The hole diameter (mm) of a pin or bolt.
    pub hole: Option<f64>,
    /// Bolts: "head" or "nut" and the share of its ring that is on the part, when clearly
    /// less than all of it.
    pub short_rings: Vec<(&'static str, f64)>,
    /// Holes of a pin that are only a part of a circle: the number of the hole, and the share.
    pub short_walls: Vec<ShortWall>,
    /// x: forces on the parts, one per movement held.
    x: Vec<f64>,
    q: Vec<f64>,
    /// N.
    pull: f64,
}

/// A stiff spring at a node of a part that only connectors hold; see the module notes.
pub(crate) struct Helper {
    pub node: usize,
    pub dir: Point,
    pub stiffness: f64,
}

impl Helper {
    /// As a stiffness of the equations, whose nodes are numbered by `place`.
    pub fn spring(&self, place: &[usize]) -> Stiffness {
        let (d, k) = (self.dir, self.stiffness);
        Stiffness {
            nodes: vec![place[self.node]],
            k: (0..9).map(|i| k * d[i / 3] * d[i % 3]).collect(),
            owner: usize::MAX,
        }
    }
}

/// The equations of the parts.
pub(crate) struct Whole<'a> {
    pub sys: &'a LinearSystem<'a>,
    pub system: &'a Assembled,
    pub factor: &'a Factor,
    /// The node of the equations for every node of the mesh.
    pub place: &'a [usize],
    pub control: &'a RunControl,
}

/// What [`solve`] found, 3 per node of the mesh.
pub(crate) struct Forces {
    /// Of the connectors on the parts (N).
    pub on_parts: Vec<f64>,
    /// What takes the helper springs away again (N).
    pub helpers: Vec<f64>,
}

fn refuse(c: &Connector, why: &str) -> SolveError {
    SolveError::NotSupported(format!("Connector '{}': {why}.", c.name))
}

/// The six movements at `to` of a stiff body that has the movements q at `from`, in `axes`:
/// by rows.
fn arm(axes: &Axes, from: Point, to: Point) -> [[f64; 6]; 6] {
    let r = sub(to, from);
    let mut out = [[0.0; 6]; 6];
    for i in 0..6 {
        out[i][i] = 1.0;
    }
    for (j, turn) in axes.iter().enumerate() {
        let u = cross(*turn, r);
        for i in 0..3 {
            out[i][3 + j] = dot(axes[i], u);
        }
    }
    out
}

/// Adds Gᵀ K G to `k` (n × n), where G = [−A at `a`, 1 at `b`] is the movement of one node
/// against what a stiff arm A from the other gives it.
fn add_between(k: &mut [f64], n: usize, a: (usize, &[[f64; 6]; 6]), b: usize, tip: &[[f64; 6]; 6]) {
    let mut g = vec![0.0; 6 * n];
    for i in 0..6 {
        for j in 0..6 {
            g[i * n + 6 * a.0 + j] -= a.1[i][j];
        }
        g[i * n + 6 * b + i] += 1.0;
    }
    add_product(k, n, &g, tip);
}

fn add_product(k: &mut [f64], n: usize, g: &[f64], tip: &[[f64; 6]; 6]) {
    for i in 0..n {
        for j in 0..n {
            for p in 0..6 {
                if g[p * n + i] != 0.0 {
                    for q in 0..6 {
                        k[i * n + j] += g[p * n + i] * tip[p][q] * g[q * n + j];
                    }
                }
            }
        }
    }
}

/// Force and moment at the end of a cantilever for its movement there (module notes), and
/// the stiffness along it, which is not in the matrix when `with_along` is false.
fn bar(e: f64, nu: f64, area: f64, length: f64, with_along: bool) -> ([[f64; 6]; 6], f64) {
    let d2 = 4.0 * area / PI;
    let inertia = PI * d2 * d2 / 64.0;
    let g = e / (2.0 * (1.0 + nu));
    let kappa = 6.0 * (1.0 + nu) / (7.0 + 6.0 * nu);
    let l = length;
    let uu = l * l * l / (3.0 * e * inertia) + l / (kappa * g * area);
    let ut = l * l / (2.0 * e * inertia);
    let tt = l / (e * inertia);
    let det = uu * tt - ut * ut;
    let along = e * area / l;
    let mut k = [[0.0; 6]; 6];
    // A turn about axis 1 moves the end along +axis 0, one about axis 0 along −axis 1.
    for (u, t, sign) in [(0, 4, 1.0), (1, 3, -1.0)] {
        k[u][u] = tt / det;
        k[t][t] = uu / det;
        k[u][t] = -sign * ut / det;
        k[t][u] = -sign * ut / det;
    }
    k[2][2] = if with_along { along } else { 0.0 };
    k[5][5] = g * 2.0 * inertia / l;
    (k, along)
}

/// The corner triangles of the faces of a target.
fn corners(project: &Project, mesh: &FeMesh, t: &Target) -> Vec<[usize; 3]> {
    let list = crate::assembly::triangles(project, mesh, t);
    list.into_iter().map(|t| t.0).collect()
}

/// The springs, pins and bolts of the study that are not switched off, in its order. `thin`: its
/// sheets; `piece_of`: the piece of every node.
pub(crate) fn build<'a>(
    project: &Project,
    study: &'a Study,
    tm: &TieMesh,
    thin: &Thin,
    piece_of: &[usize],
) -> Result<Vec<Connected<'a>>, SolveError> {
    let mut out = Vec::new();
    let at = &mut Places {
        project,
        tm,
        grips: Grips::new(thin),
        piece_of,
    };
    for c in study.assembly.connectors.iter().filter(|c| !c.suppressed) {
        out.push(match &c.kind {
            ConnectorKind::RigidLink(_) => continue,
            ConnectorKind::Spring(s) => spring(at, c, s)?,
            ConnectorKind::Pin(p) => pin(at, c, p)?,
            ConnectorKind::Bolt(b) => bolt(at, c, b)?,
        });
    }
    Ok(out)
}

/// What the places of connectors are made from.
struct Places<'p> {
    project: &'p Project,
    tm: &'p TieMesh<'p>,
    grips: Grips<'p>,
    piece_of: &'p [usize],
}

const TOO_THIN: &str = "its faces are too small or too thin to hold it";

impl Places<'_> {
    fn part(&self, c: &Connector, target: &Target) -> Result<usize, SolveError> {
        (self.project.target_part(target))
            .and_then(|p| self.tm.mesh.parts.iter().position(|m| m.keys.part == p))
            .ok_or_else(|| SolveError::EmptyTarget(c.name.clone()))
    }

    /// The place `target` (number `index`) of a connector, on the triangles `tris` of a solid.
    fn hold(
        &self,
        c: &Connector,
        (index, target): (usize, &Target),
        tris: &[[usize; 3]],
        point: Point,
        axes: &Axes,
        shape: Shape,
    ) -> Result<Hold, SolveError> {
        let part = self.part(c, target)?;
        if tris.is_empty() {
            return Err(SolveError::EmptyTarget(c.name.clone()));
        }
        let (mesh, edges) = (self.tm.mesh, self.tm.edges);
        let patch = Patch::new(&mesh.nodes, tris, edges, point, axes, shape)?
            .ok_or_else(|| refuse(c, TOO_THIN))?;
        Ok(Hold {
            part,
            piece: part,
            target: index,
            point,
            patch,
            held: (0..6).collect(),
        })
    }

    /// The same on a sheet.
    fn hold_sheet(
        &self,
        c: &Connector,
        (index, target): (usize, &Target),
        patch: Option<Patch>,
        point: Point,
    ) -> Result<Hold, SolveError> {
        let patch = patch.ok_or_else(|| refuse(c, TOO_THIN))?;
        let first = patch.nodes.first();
        let first = first.ok_or_else(|| SolveError::EmptyTarget(c.name.clone()))?;
        Ok(Hold {
            part: self.part(c, target)?,
            piece: self.piece_of[*first],
            target: index,
            point,
            patch,
            held: (0..6).collect(),
        })
    }
}

impl<'a> Connected<'a> {
    /// A connector whose place i moves with node `node[i]` of `nodes` × 6 movements.
    fn new(connector: &'a Connector, axes: Axes, holds: Vec<Hold>, nodes: usize) -> Self {
        let far = |h: &Hold| norm(sub(h.point, holds[0].point));
        let size = holds.iter().map(|h| far(h).max(h.patch.area.sqrt()));
        let size = size.fold(0.0, f64::max);
        let movements: Vec<Held> = (holds.iter().enumerate())
            .flat_map(|(i, h)| {
                h.held.iter().map(move |c| Held {
                    hold: i,
                    component: *c,
                })
            })
            .collect();
        let n = 6 * nodes;
        Self {
            connector,
            axes,
            s: vec![0.0; movements.len() * n],
            turns: (0..n).map(|i| i % 6 > 2).collect(),
            k: vec![0.0; n * n],
            along: vec![0.0; n],
            k_along: 0.0,
            start: 0.0,
            size,
            stations: Vec::new(),
            section: None,
            hole: None,
            short_rings: Vec::new(),
            short_walls: Vec::new(),
            x: vec![0.0; movements.len()],
            q: vec![0.0; n],
            pull: 0.0,
            holds,
            movements,
        }
    }

    /// Every place moves with node `node(place)`, at the same point.
    fn attach(&mut self, node: impl Fn(usize) -> usize) {
        let n = self.q.len();
        for (r, m) in self.movements.iter().enumerate() {
            self.s[r * n + 6 * node(m.hold) + m.component] = 1.0;
        }
    }
}

fn spring<'a>(at: &mut Places, c: &'a Connector, s: &Spring) -> Result<Connected<'a>, SolveError> {
    let project = at.project;
    let d = spring_direction(project, s).map_err(|why| refuse(c, &why))?;
    let axes = axes_along(d.to_array());
    let mut holds = Vec::new();
    for (i, t) in std::iter::once(&s.a).chain(&s.b).enumerate() {
        let empty = || SolveError::EmptyTarget(c.name.clone());
        let point = target_centre(project, t).ok_or_else(empty)?.to_array();
        holds.push(if at.grips.on_sheet(project, t) {
            let on = at.grips.faces(project, t, point, &axes)?;
            at.hold_sheet(c, (i, t), on, point)?
        } else {
            let tris = corners(project, at.tm.mesh, t);
            at.hold(c, (i, t), &tris, point, &axes, Shape::Whole)?
        });
    }
    let points: Vec<Point> = holds.iter().map(|h| h.point).collect();
    let mut out = Connected::new(c, axes, holds, points.len());
    out.attach(|i| i);
    let n = out.q.len();
    // The movements of the ends at the middle, second less first.
    let middle = match points.as_slice() {
        [a, b] => std::array::from_fn(|k| 0.5 * (a[k] + b[k])),
        _ => points[0],
    };
    let mut g = vec![0.0; 6 * n];
    for (e, p) in points.iter().enumerate() {
        let sign = if e == 0 { -1.0 } else { 1.0 };
        let a = arm(&axes, *p, middle);
        for i in 0..6 {
            for j in 0..6 {
                g[i * n + 6 * e + j] = sign * a[i][j];
            }
        }
    }
    let mut tip = [[0.0; 6]; 6];
    for i in 0..6 {
        tip[i][i] = match i {
            0 | 1 => s.sideways_stiffness,
            2 => 0.0,
            _ => s.turning_stiffness,
        };
    }
    add_product(&mut out.k, n, &g, &tip);
    out.along.copy_from_slice(&g[2 * n..3 * n]);
    out.k_along = s.stiffness;
    out.start = s.start_force;
    Ok(out)
}

/// A wall of a pin that goes only partly round.
#[derive(Debug, Clone, Copy)]
pub(crate) struct ShortWall {
    /// Which of its holes.
    pub hole: usize,
    /// The share of a full circle.
    pub share: f64,
    /// The hole itself goes all round: the rest of its wall is not picked.
    pub goes_on: bool,
}

/// Whether the round edges of the part at a hole make a full circle, picked or not. `ends`: where the
/// hole is along the line of the pin.
fn goes_all_round(
    project: &Project,
    t: &Target,
    (origin, d): (Point, Point),
    ends: [f64; 2],
) -> bool {
    let Some(part) = project.target_part(t).and_then(|p| project.part(p)) else {
        return false;
    };
    let near = assembly::GAP_LIMIT_MIN;
    let radius = (project.target_faces(t).iter())
        .find_map(|f| f.radius)
        .or_else(|| simplesim_core::bolt_holes::circle_of(project, t).map(|(_, c)| c.radius));
    // Arcs with one middle: how far along the pin, and their lengths together.
    let mut rounds: Vec<(f64, f64)> = Vec::new();
    for e in part.edges.iter() {
        let Some(c) = e.circle else { continue };
        let from = sub(c.centre.to_array(), origin);
        let z = dot(from, d);
        let beside = norm(add_scaled(from, -z, d));
        let square = dot(c.normal.to_array(), d).abs() > 1.0 - 1e-6;
        let same = radius.is_some_and(|r| (r - c.radius).abs() < near);
        if !(square && same && beside < near && z > ends[0] - near && z < ends[1] + near) {
            continue;
        }
        match rounds.iter_mut().find(|r| (r.0 - z).abs() < near) {
            Some(r) => r.1 += e.length,
            None => rounds.push((z, e.length)),
        }
    }
    let whole = radius.map_or(f64::INFINITY, |r| 2.0 * PI * r);
    rounds.iter().any(|r| r.1 > WHOLE_RING * whole)
}

fn pin<'a>(at: &mut Places, c: &'a Connector, p: &Pin) -> Result<Connected<'a>, SolveError> {
    let (project, tm) = (at.project, at.tm);
    let axis = pin_axis(project, p).map_err(|why| refuse(c, &why))?;
    let diameter = pin_diameter(project, p)
        .ok_or_else(|| refuse(c, "the diameter of its holes is not known"))?;
    let (origin, d) = (axis.origin.to_array(), axis.direction.to_array());
    let axes = axes_along(d);
    let along = |x: Point| dot(sub(x, origin), d);
    // Every separate hole is a place of its own: a fork has two.
    let mut found: Vec<(f64, Hold)> = Vec::new();
    let mut short_walls: Vec<ShortWall> = Vec::new();
    // `ends`: where the wall is along the pin.
    let mut check_wall = |hole: usize, share: f64, ends: [f64; 2]| {
        if share < WHOLE_RING && short_walls.iter().all(|w| w.hole != hole) {
            let goes_on = goes_all_round(project, &p.holes[hole], (origin, d), ends);
            short_walls.push(ShortWall {
                hole,
                share,
                goes_on,
            });
        }
    };
    for (i, t) in p.holes.iter().enumerate() {
        if at.grips.on_sheet(project, t) {
            let hole = at.grips.hole(project, &c.name, t)?;
            let z = along(hole.middle);
            let point = add_scaled(origin, z, d);
            let pieces = hole.around.iter().map(|p| p.as_slice());
            let half = 0.5 * hole.thickness;
            check_wall(i, round_share(pieces, point, &axes), [z - half, z + half]);
            let on = at.grips.wall(&hole, point, &axes)?;
            found.push((z, at.hold_sheet(c, (i, t), on, point)?));
            continue;
        }
        let mut tris = corners(project, tm.mesh, t);
        let ends = |t: &[usize; 3]| {
            let z = t.map(|n| along(tm.mesh.nodes[n]));
            (z[0].min(z[1]).min(z[2]), z[0].max(z[1]).max(z[2]))
        };
        tris.sort_by(|a, b| ends(a).0.total_cmp(&ends(b).0));
        let mut from = 0;
        while from < tris.len() {
            let (lo, mut hi) = ends(&tris[from]);
            let mut to = from + 1;
            while to < tris.len() && ends(&tris[to]).0 <= hi + 1e-3 * diameter {
                hi = hi.max(ends(&tris[to]).1);
                to += 1;
            }
            let z = 0.5 * (lo + hi);
            let point = add_scaled(origin, z, d);
            let own = &tris[from..to];
            let pieces: Vec<[Point; 3]> = own.iter().map(|t| t.map(|n| tm.mesh.nodes[n])).collect();
            let pieces = pieces.iter().map(|p| p.as_slice());
            check_wall(i, round_share(pieces, point, &axes), [lo, hi]);
            let h = at.hold(c, (i, t), own, point, &axes, Shape::Wall)?;
            found.push((z, h));
            from = to;
        }
        if from == 0 {
            return Err(SolveError::EmptyTarget(c.name.clone()));
        }
    }
    found.sort_by(|a, b| a.0.total_cmp(&b.0));
    // Nodes of the bar; holes round the same place share one.
    let mut z: Vec<f64> = Vec::new();
    let mut node = Vec::new();
    let mut holds = Vec::new();
    for (i, (level, mut h)) in found.into_iter().enumerate() {
        if z.last().is_none_or(|l| level - l > 0.01 * diameter) {
            z.push(level);
        }
        node.push(z.len() - 1);
        h.held = (0..6)
            .filter(|k| match k {
                2 => i == 0 || p.hold_sliding,
                5 => i == 0 || p.hold_turning,
                _ => true,
            })
            .collect();
        holds.push(h);
    }
    let stations: Vec<Point> = z.iter().map(|z| add_scaled(origin, *z, d)).collect();
    let area = PI / 4.0 * diameter * diameter;
    let material = p.material.and_then(|m| project.material(m));
    let bodies = if p.stiff { 1 } else { stations.len() };
    let mut out = Connected::new(c, axes, holds, bodies);
    let n = out.q.len();
    if p.stiff {
        let rows = out.movements.clone();
        for (r, m) in rows.iter().enumerate() {
            let a = arm(&axes, stations[0], stations[node[m.hold]]);
            out.s[r * n..(r + 1) * n].copy_from_slice(&a[m.component]);
        }
    } else {
        let m = material.ok_or_else(|| refuse(c, "a real pin needs a material"))?;
        out.attach(|i| node[i]);
        for (i, w) in stations.windows(2).enumerate() {
            let length = norm(sub(w[1], w[0]));
            let (tip, _) = bar(m.youngs_modulus, m.poisson_ratio, area, length, true);
            add_between(&mut out.k, n, (i, &arm(&axes, w[0], w[1])), i + 1, &tip);
        }
    }
    out.short_walls = short_walls;
    out.stations = stations;
    out.section = Some((area, material.and_then(|m| m.yield_strength)));
    let largest = (p.holes.iter())
        .flat_map(|t| project.target_faces(t))
        .filter_map(|f| f.radius);
    let round = (p.holes.iter())
        .filter_map(|t| simplesim_core::bolt_holes::circle_of(project, t))
        .map(|(_, c)| c.radius);
    let largest = largest.chain(round);
    out.hole = Some(largest.fold(0.5 * diameter, f64::max) * 2.0);
    Ok(out)
}

/// The triangles that the head or nut presses on: the flat faces of the part level with its
/// round edge that look along `out`, away from the bolt's other end.
fn seat(
    project: &Project,
    mesh: &FeMesh,
    t: &Target,
    centre: Point,
    out: Point,
) -> Vec<[usize; 3]> {
    let Target::PartEdges { part, .. } = t else {
        return Vec::new();
    };
    let Some(p) = project.part(*part) else {
        return Vec::new();
    };
    // Two holes on one bolt may be a little off one line, which tilts a short bolt. The face is then
    // square to its own hole, and level with the edge along its own normal: its middle can be far away.
    let axis = simplesim_core::bolt_holes::circle_of(project, t)
        .and_then(|(_, c)| unit(c.normal.to_array()));
    let edge = axis.map(|a| if dot(a, out) < 0.0 { a.map(|v| -v) } else { a });
    (p.faces.iter())
        .filter(|f| f.kind == FaceKind::Plane)
        .filter(|f| {
            let level = |way: Point| {
                let square = (f.normal).is_some_and(|n| dot(n.to_array(), way) > 1.0 - 1e-6);
                let off = dot(sub(f.centroid.to_array(), centre), way).abs();
                square && off < assembly::GAP_LIMIT_MIN
            };
            level(out) || edge.is_some_and(level)
        })
        .filter_map(|f| mesh.face_tris.get(&mesh.face_key(*part, f.id)?))
        .flatten()
        .copied()
        .collect()
}

/// A ring under a head or nut with less than this share of its area on the part is reported, and a hole
/// of a pin that goes less far round.
/// A whole one is measured within about half a percent ([`ring_share`]).
const WHOLE_RING: f64 = 0.95;

fn bolt<'a>(at: &mut Places, c: &'a Connector, b: &Bolt) -> Result<Connected<'a>, SolveError> {
    let (project, tm) = (at.project, at.tm);
    let place = bolt_place(project, b).map_err(|why| refuse(c, &why))?;
    let (mut head, mut end) = (place.head.to_array(), place.end.to_array());
    let mut d = place.direction.to_array();
    // The CAD data does not always say how thick the sheet round an edge is; the mesh does.
    let sheet = |t: &Target| -> Result<Option<SheetHole>, SolveError> {
        let on = at.grips.on_sheet(project, t);
        on.then(|| at.grips.hole(project, &c.name, t)).transpose()
    };
    let sheets = [
        sheet(&b.head)?,
        match &b.end {
            BoltEnd::Nut { edge } => sheet(edge)?,
            BoltEnd::Thread { .. } => None,
        },
    ];
    if sheets.iter().any(Option::is_some) {
        let from = sheets[0].as_ref().map_or(head, |s| s.middle);
        let to = sheets[1].as_ref().map_or(end, |s| s.middle);
        // Along the hole of a sheet, not from one middle to the other: the holes may be a little off
        // one line, which on thin sheets would tilt the bolt a lot.
        let way = sub(to, from);
        let axis = (sheets.iter().flatten()).find_map(|s| unit(s.axis));
        let far = axis.map(|a| dot(way, a));
        (d, _) = (axis.zip(far))
            .filter(|(_, far)| far.abs() > assembly::GAP_LIMIT_MIN)
            .map(|(a, far)| (a.map(|v| v * far.signum()), far))
            .ok_or_else(|| refuse(c, "its head and its other end are at the same place"))?;
        let half = |s: &Option<SheetHole>| s.as_ref().map_or(0.0, |s| 0.5 * s.thickness);
        head = add_scaled(from, -half(&sheets[0]), d);
        end = add_scaled(from, dot(way, d) + half(&sheets[1]), d);
    }
    let axes = axes_along(d);
    let radius = 0.5 * b.size.head_diameter();
    let ring = Shape::Ring(radius);
    let flat = |tris: Vec<[usize; 3]>, what: &str| {
        if tris.is_empty() {
            return Err(refuse(
                c,
                &format!(
                    "there is no flat face round the edge under its {what} that looks away from \
                     its other end. Pick the edge on the outside, where the {what} sits"
                ),
            ));
        }
        Ok(tris)
    };
    let mut short_rings = Vec::new();
    let mut check_ring = |what, tris: &[[usize; 3]], at: Point, hole: f64| {
        let radii = [0.5 * hole, 0.5 * b.size.head_diameter()];
        let share = ring_share(&tm.mesh.nodes, tris, at, &axes, radii);
        if share < WHOLE_RING {
            short_rings.push((what, share));
        }
    };
    let mut clamp = |at: &mut Places,
                     (i, t, what): (usize, &Target, &'static str),
                     (point, out): (Point, Point),
                     hole: f64|
     -> Result<Hold, SolveError> {
        let Some(own) = &sheets[i] else {
            let tris = flat(seat(project, tm.mesh, t, point, out), what)?;
            check_ring(what, &tris, point, hole);
            return at.hold(c, (i, t), &tris, point, &axes, ring);
        };
        let found = at
            .grips
            .ring(project, t, own, (out, radius), point, &axes)?;
        let (on, tris) = found.ok_or_else(|| refuse(c, TOO_THIN))?;
        check_ring(what, &tris, point, hole);
        at.hold_sheet(c, (i, t), Some(on), point)
    };
    let up = d.map(|v| -v);
    let mut holds = vec![clamp(
        at,
        (0, &b.head, "head"),
        (head, up),
        place.head_hole,
    )?];
    holds.push(match &b.end {
        BoltEnd::Nut { edge } => clamp(at, (1, edge, "nut"), (end, d), place.end_hole)?,
        BoltEnd::Thread { hole } => {
            let tris = corners(project, tm.mesh, hole);
            at.hold(c, (1, hole), &tris, end, &axes, Shape::Whole)?
        }
    });
    let (e, nu) =
        (b.elasticity(project)).ok_or_else(|| refuse(c, "its material does not exist"))?;
    let area = b.size.stress_area();
    let mut out = Connected::new(c, axes, holds, 2);
    out.attach(|i| i);
    let n = out.q.len();
    let (tip, along) = bar(e, nu, area, norm(sub(end, head)), false);
    add_between(&mut out.k, n, (0, &arm(&axes, head, end)), 1, &tip);
    (out.along[2], out.along[8]) = (-1.0, 1.0);
    out.k_along = along;
    out.start = b.preload();
    out.stations = vec![head, end];
    out.section = Some((area, b.yield_strength(project)));
    out.hole = Some(place.head_hole.max(place.end_hole));
    out.short_rings = short_rings;
    Ok(out)
}

/// Refuses bolts whose tightening nothing resists. `moves`: what holds the parts without the
/// connectors.
pub(crate) fn check_tightening(list: &[Connected], moves: &Movements) -> Result<(), SolveError> {
    if !list.iter().any(Connected::is_tightened) {
        return Ok(());
    }
    let mut moves = moves.clone();
    for c in list {
        c.add_to(&mut moves, !c.is_bolt())?;
    }
    let free = moves.free()?;
    for c in list.iter().filter(|c| c.is_bolt()) {
        let closes = free.iter().any(|v| {
            let end = |h: &Hold| moves.value(&c.measure(h, 2), v);
            (end(&c.holds[1]) - end(&c.holds[0])).abs() > 1e-6
        });
        if closes {
            return Err(refuse(
                c.connector,
                "nothing resists its tightening. The parts between its head and its nut must \
                 press on each other: add a Sliding or Bonded joint between them",
            ));
        }
    }
    Ok(())
}

impl Connected<'_> {
    fn is_bolt(&self) -> bool {
        matches!(self.connector.kind, ConnectorKind::Bolt(_))
    }

    fn is_tightened(&self) -> bool {
        self.is_bolt() && self.start != 0.0
    }

    fn measure(&self, h: &Hold, component: usize) -> Measure {
        Measure {
            part: h.piece,
            point: h.point,
            dir: self.axes[component % 3],
            turn: component > 2,
        }
    }

    /// Adds what it holds to the rigid movements of the parts.
    pub fn hold(&self, moves: &mut Movements) -> Result<(), SolveError> {
        self.add_to(moves, true)
    }

    /// With q at its best for the parts, v = S q within a unit stiffness:
    /// K_v = 1 − S (Sᵀ S + K_c)⁻¹ Sᵀ, turns times the size of the model and K_c over its
    /// largest number.
    fn add_to(&self, moves: &mut Movements, with_along: bool) -> Result<(), SolveError> {
        let (nv, nq) = (self.movements.len(), self.q.len());
        let size = moves.size;
        let len = |turn: bool| if turn { size } else { 1.0 };
        let mut k: Vec<f64> = (0..nq * nq)
            .map(|p| {
                let (i, j) = (p / nq, p % nq);
                let a = if with_along { self.k_along } else { 0.0 };
                (self.k[p] + a * self.along[i] * self.along[j])
                    / (len(self.turns[i]) * len(self.turns[j]))
            })
            .collect();
        let max = k.iter().fold(0.0_f64, |m, v| m.max(v.abs()));
        if max > 0.0 {
            k.iter_mut().for_each(|v| *v /= max);
        }
        let s: Vec<f64> = (0..nv * nq)
            .map(|p| {
                let turn = self.movements[p / nq].component > 2;
                self.s[p] * len(turn) / len(self.turns[p % nq])
            })
            .collect();
        for r in s.chunks(nq) {
            for i in 0..nq {
                for j in 0..nq {
                    k[i * nq + j] += r[i] * r[j];
                }
            }
        }
        let mut st: Vec<f64> = (0..nq * nv).map(|p| s[(p % nv) * nq + p / nv]).collect();
        small_solve(&mut k, nq, &mut st, nv)
            .ok_or_else(|| refuse(self.connector, "it cannot be calculated as it is"))?;
        let kv: Vec<f64> = (0..nv * nv)
            .map(|p| {
                let (i, j) = (p / nv, p % nv);
                let inner: f64 = (0..nq).map(|q| s[i * nq + q] * st[q * nv + j]).sum();
                f64::from(u8::from(i == j)) - inner
            })
            .collect();
        let measures: Vec<Measure> = (self.movements.iter())
            .map(|m| self.measure(&self.holds[m.hold], m.component))
            .collect();
        moves.spring(&measures, &kv);
        Ok(())
    }

    /// Its nodal forces for movement `r` (by nodes of the mesh).
    fn forces(&self, r: usize) -> &[(usize, Point)] {
        let m = &self.movements[r];
        &self.holds[m.hold].patch.unit[m.component]
    }

    /// Force and moment on the part at a place, the moment about its point.
    fn on_part(&self, hold: usize) -> (Point, Point) {
        let mut out = [[0.0; 3]; 2];
        for (m, x) in self.movements.iter().zip(&self.x) {
            if m.hold == hold {
                let to = &mut out[m.component / 3];
                *to = add_scaled(*to, *x, self.axes[m.component % 3]);
            }
        }
        (out[0], out[1])
    }

    /// For a spring to the ground: its point on the part, its force and its moment there.
    pub fn ground_on_part(&self) -> Option<(Point, Point, Point)> {
        self.connector.kind.is_grounded().then(|| {
            let (f, m) = self.on_part(0);
            (self.holds[0].point, f, m)
        })
    }

    /// The nodes it pushes on.
    pub fn nodes(&self) -> impl Iterator<Item = usize> {
        self.holds
            .iter()
            .flat_map(|h| h.patch.nodes.iter().copied())
    }

    /// The direction along it.
    pub fn direction(&self) -> Point {
        self.axes[2]
    }

    /// The two ends of a pin or bolt.
    pub fn line(&self) -> Option<[Point; 2]> {
        Some([*self.stations.first()?, *self.stations.last()?])
    }

    /// Its numbers for the results.
    pub fn result(&self, mesh: &FeMesh) -> ConnectorResult {
        let kind = match self.connector.kind {
            ConnectorKind::RigidLink(_) => ConnectorType::RigidLink,
            ConnectorKind::Spring(_) => ConnectorType::Spring,
            ConnectorKind::Pin(_) => ConnectorType::Pin,
            ConnectorKind::Bolt(_) => ConnectorType::Bolt,
        };
        let targets = self.connector.kind.targets().len();
        let mut ends = Vec::new();
        for t in 0..targets {
            let own: Vec<usize> = (0..self.holds.len())
                .filter(|h| self.holds[*h].target == t)
                .collect();
            let Some(first) = own.first() else { continue };
            let mut point = [0.0; 3];
            for h in &own {
                point = add_scaled(point, 1.0 / own.len() as f64, self.holds[*h].point);
            }
            let (mut force, mut moment) = ([0.0; 3], [0.0; 3]);
            for h in &own {
                let (f, m) = self.on_part(*h);
                force = add_scaled(force, 1.0, f);
                let turned = cross(sub(self.holds[*h].point, point), f);
                moment = add_scaled(add_scaled(moment, 1.0, m), 1.0, turned);
            }
            let part = mesh.parts.get(self.holds[*first].part).map(|p| p.keys.part);
            ends.push(ConnectorEnd {
                part,
                point,
                force,
                moment,
            });
        }
        if let Some((point, f, m)) = self.ground_on_part() {
            ends.push(ConnectorEnd {
                part: None,
                point,
                force: f.map(|v| -v),
                moment: m.map(|v| -v),
            });
        }
        let sections = self.sections();
        let is_spring = kind == ConnectorType::Spring;
        let largest = |s: &[SectionForces]| {
            s.iter()
                .map(|s| s.pull)
                .max_by(|a, b| a.abs().total_cmp(&b.abs()))
        };
        ConnectorResult {
            connector: self.connector.id,
            name: self.connector.name.clone(),
            kind,
            ends,
            pull: if is_spring || self.is_bolt() {
                Some(self.pull)
            } else {
                largest(&sections)
            },
            length_change: is_spring.then(|| dots(&self.along, &self.q)),
            check: self.check(&sections),
            sections,
            tightening: self.is_bolt().then_some(self.start),
        }
    }

    /// The forces inside a pin or bolt, from the balance of the piece before each cut.
    fn sections(&self) -> Vec<SectionForces> {
        let d = self.axes[2];
        let mut out = Vec::new();
        for w in self.stations.windows(2) {
            for cut in w {
                // What the parts before the cut do to the bar.
                let (mut force, mut moment) = ([0.0; 3], [0.0; 3]);
                for (i, h) in self.holds.iter().enumerate() {
                    if dot(sub(h.point, w[0]), d) < 0.5 * norm(sub(w[1], w[0])) {
                        let (f, m) = self.on_part(i);
                        force = add_scaled(force, -1.0, f);
                        let turned = cross(sub(h.point, *cut), f);
                        moment = add_scaled(add_scaled(moment, -1.0, m), -1.0, turned);
                    }
                }
                let (along, about) = (dot(force, d), dot(moment, d));
                out.push(SectionForces {
                    point: *cut,
                    pull: -along,
                    shear: norm(add_scaled(force, -along, d)),
                    bending: norm(add_scaled(moment, -about, d)),
                    torque: about.abs(),
                });
            }
        }
        out
    }

    /// See `FASTENER_FORMULA`.
    fn check(&self, sections: &[SectionForces]) -> Option<FastenerCheck> {
        let (area, yield_strength) = self.section?;
        let stiff = matches!(&self.connector.kind, ConnectorKind::Pin(p) if p.stiff);
        if stiff && yield_strength.is_none() {
            return None;
        }
        let d3 = (4.0 * area / PI).powf(1.5);
        let stress = |s: &SectionForces| {
            let normal = s.pull.abs() / area + 32.0 * s.bending / (PI * d3);
            let shear = 4.0 * s.shear / (3.0 * area) + 16.0 * s.torque / (PI * d3);
            (normal * normal + 3.0 * shear * shear).sqrt()
        };
        let (section, stress) =
            (sections.iter().map(stress).enumerate()).max_by(|a, b| a.1.total_cmp(&b.1))?;
        Some(FastenerCheck {
            stress,
            section,
            yield_strength,
            factor_of_safety: yield_strength.filter(|_| stress > 0.0).map(|y| y / stress),
        })
    }
}

fn dots(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b).map(|(a, b)| a * b).sum()
}

/// How many forces are solved for at once.
const BATCH: usize = 16;

/// Finds the forces of all connectors (see the module notes). `u`: the movement of the
/// equations' nodes without any connector, helper springs in place.
pub(crate) fn solve(
    list: &mut [Connected],
    helpers: &[Helper],
    whole: &Whole,
    u: &[f64],
) -> Result<Forces, SolveError> {
    // Every unknown force: its nodal forces and the length that makes a turn a movement.
    let mut columns: Vec<(Vec<(usize, Point)>, f64)> = Vec::new();
    for c in list.iter() {
        for (r, m) in c.movements.iter().enumerate() {
            let len = if m.component > 2 { c.size } else { 1.0 };
            columns.push((c.forces(r).to_vec(), len));
        }
    }
    let nx = columns.len();
    columns.extend(helpers.iter().map(|h| (vec![(h.node, h.dir)], 1.0)));
    let nb = columns.len();
    // W, from its columns in the equations.
    let n = whole.system.len();
    let mut sparse: Vec<Vec<(usize, f64)>> = Vec::with_capacity(nb);
    let mut nodal = vec![0.0; u.len()];
    let mut dense = vec![0.0; n];
    for (forces, len) in &columns {
        nodal.fill(0.0);
        dense.fill(0.0);
        for (node, f) in forces {
            let p = whole.place[*node];
            // (A moment M is M/len as an unknown, so its forces are `len` times larger.)
            (0..3).for_each(|k| nodal[3 * p + k] += len * f[k]);
        }
        whole.system.add_nodal(whole.sys, &nodal, &mut dense);
        sparse.push(
            (dense.iter().enumerate())
                .filter(|(_, v)| **v != 0.0)
                .map(|(i, v)| (i, *v))
                .collect(),
        );
    }
    let mut w = vec![0.0; nb * nb];
    for from in (0..nb).step_by(BATCH) {
        check_cancel(whole.control)?;
        let many = BATCH.min(nb - from);
        let mut x = vec![0.0; n * many];
        for (x, b) in x.chunks_mut(n).zip(&sparse[from..]) {
            b.iter().for_each(|(i, v)| x[*i] = *v);
        }
        whole.factor.solve(&mut x, many)?;
        for (j, x) in x.chunks(n).enumerate() {
            for (i, b) in sparse.iter().enumerate() {
                w[i * nb + from + j] = b.iter().map(|(e, v)| v * x[*e]).sum();
            }
        }
    }
    let without: Vec<f64> = (columns.iter())
        .map(|(forces, len)| {
            let at = |(n, f): &(usize, Point)| {
                let p = 3 * whole.place[*n];
                dot(*f, [u[p], u[p + 1], u[p + 2]])
            };
            len * forces.iter().map(at).sum::<f64>()
        })
        .collect();

    let nq: usize = list.iter().map(|c| c.q.len()).sum();
    let total = nb + nq;
    // One step: the forces x and the movements q, for the movements without connectors and
    // each connector's stiffness and force along its line.
    let step = |list: &[Connected], without: &[f64], line: &dyn Fn(&Connected) -> (f64, f64)| {
        let mut a = vec![0.0; total * total];
        let mut b = vec![0.0; total];
        for i in 0..nb {
            a[i * total..i * total + nb].copy_from_slice(&w[i * nb..(i + 1) * nb]);
            b[i] = -without[i];
        }
        for (i, h) in helpers.iter().enumerate() {
            a[(nx + i) * total + nx + i] -= 1.0 / h.stiffness;
        }
        let (mut r0, mut q0) = (0, nb);
        for c in list {
            let n = c.q.len();
            let len = |i: usize| if c.turns[i] { c.size } else { 1.0 };
            let (k_along, force) = line(c);
            for r in 0..c.movements.len() {
                for i in 0..n {
                    let s = c.s[r * n + i] * columns[r0 + r].1 / len(i);
                    a[(r0 + r) * total + q0 + i] = -s;
                    a[(q0 + i) * total + r0 + r] = s;
                }
            }
            for i in 0..n {
                for j in 0..n {
                    let k = c.k[i * n + j] + k_along * c.along[i] * c.along[j];
                    a[(q0 + i) * total + q0 + j] = k / (len(i) * len(j));
                }
                b[q0 + i] = -c.along[i] * force / len(i);
            }
            r0 += c.movements.len();
            q0 += n;
        }
        small_solve(&mut a, total, &mut b, 1).ok_or_else(|| {
            let names: Vec<&str> = list.iter().map(|c| c.connector.name.as_str()).collect();
            SolveError::NotSupported(format!(
                "The forces of the connectors ({}) cannot be told apart. This happens when \
                 fixtures hold all their faces, or when two stiff pins hold the same holes. \
                 Switch one off or pick other faces.",
                names.join(", ")
            ))
        })?;
        Ok::<_, SolveError>(b)
    };
    let lengths = |list: &[Connected], b: &[f64]| -> Vec<f64> {
        let mut q0 = nb;
        list.iter()
            .map(|c| {
                let n = c.q.len();
                let len = |i: usize| if c.turns[i] { c.size } else { 1.0 };
                let v = (0..n).map(|i| c.along[i] * b[q0 + i] / len(i)).sum();
                q0 += n;
                v
            })
            .collect()
    };
    // The force along each line at length change 0 in the last step.
    let mut at_zero: Vec<f64> = list.iter().map(|c| c.start).collect();
    if list.iter().any(Connected::is_tightened) {
        let line = |c: &Connected| (if c.is_bolt() { 0.0 } else { c.k_along }, c.start);
        let b = step(list, &vec![0.0; nb], &line)?;
        for ((c, p), change) in list.iter().zip(&mut at_zero).zip(lengths(list, &b)) {
            if c.is_bolt() {
                *p = c.start - c.k_along * change;
            }
        }
    }
    let ids: Vec<_> = list.iter().map(|c| c.connector.id).collect();
    let b = step(list, &without, &|c| {
        let i = ids.iter().position(|id| *id == c.connector.id);
        (c.k_along, i.map_or(0.0, |i| at_zero[i]))
    })?;
    let changes = lengths(list, &b);
    let mut on_parts = vec![0.0; 3 * whole.place.len()];
    let mut helper_forces = on_parts.clone();
    let (mut r0, mut q0) = (0, nb);
    for (i, c) in list.iter_mut().enumerate() {
        for r in 0..c.movements.len() {
            c.x[r] = b[r0 + r] * columns[r0 + r].1;
            for (n, f) in c.forces(r) {
                (0..3).for_each(|k| on_parts[3 * n + k] += c.x[r] * f[k]);
            }
        }
        for j in 0..c.q.len() {
            c.q[j] = b[q0 + j] / if c.turns[j] { c.size } else { 1.0 };
        }
        c.pull = c.k_along * changes[i] + at_zero[i];
        r0 += c.movements.len();
        q0 += c.q.len();
    }
    for (h, y) in helpers.iter().zip(&b[nx..nb]) {
        (0..3).for_each(|k| helper_forces[3 * h.node + k] += y * h.dir[k]);
    }
    Ok(Forces {
        on_parts,
        helpers: helper_forces,
    })
}

/// Checks in the final movements `u` (by the equations' nodes) that every connector's places
/// moved as it did.
pub(crate) fn check(list: &[Connected], u: &[f64], place: &[usize]) -> Result<(), SolveError> {
    let largest = u.iter().fold(0.0_f64, |m, v| m.max(v.abs()));
    for c in list {
        let n = c.q.len();
        for (r, m) in c.movements.iter().enumerate() {
            let at = |(node, f): &(usize, Point)| {
                let p = 3 * place[*node];
                dot(*f, [u[p], u[p + 1], u[p + 2]])
            };
            let v: f64 = c.forces(r).iter().map(at).sum();
            let len = if m.component > 2 { c.size } else { 1.0 };
            let miss = (v - dots(&c.s[r * n..(r + 1) * n], &c.q)).abs() * len;
            if miss.is_nan() || miss > 1e-6 * largest {
                return Err(SolveError::Numerical(format!(
                    "connector '{}' could not be calculated accurately. Check its stiffness and \
                     the elasticity of the parts it holds.",
                    c.connector.name
                )));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn small_systems_are_solved_and_singular_ones_refused() {
        // Rows of very different size, a zero on the diagonal.
        let a = [0.0, 2.0e6, 1.0, 3.0, 1.0e6, 0.0, 0.0, 1.0e6, 5.0];
        let x = [2.0, -1.0e-6, 4.0];
        let mut b: Vec<f64> = (0..3).map(|i| dots(&a[3 * i..3 * i + 3], &x)).collect();
        small_solve(&mut a.clone(), 3, &mut b, 1).unwrap();
        for (g, w) in b.iter().zip(&x) {
            assert!((g / w - 1.0).abs() < 1e-12, "{b:?}");
        }
        let mut s = [1.0, 2.0, 2.0, 4.0];
        assert!(small_solve(&mut s, 2, &mut [1.0, 1.0], 1).is_none());
    }

    #[test]
    fn a_bar_is_the_cantilever_and_feels_no_rigid_movement() {
        let (e, nu, area, l) = (210_000.0, 0.3, 50.0, 40.0);
        let axes = axes_along([0.0, 0.0, 1.0]);
        let (tip, along) = bar(e, nu, area, l, true);
        let mut k = vec![0.0; 144];
        let a = arm(&axes, [0.0; 3], [0.0, 0.0, l]);
        add_between(&mut k, 12, (0, &a), 1, &tip);
        for j in 0..6 {
            // Node 1 moves by unit j and node 2 with it.
            let mut q = [0.0; 12];
            q[j] = 1.0;
            (0..6).for_each(|i| q[6 + i] = a[i][j]);
            for r in k.chunks(12) {
                let scale: f64 = r.iter().zip(&q).map(|(a, b)| (a * b).abs()).sum();
                assert!(dots(r, &q).abs() <= 1e-12 * scale);
            }
        }
        // A force of 1 N across the free end: P L³/3EI + P L/κGA.
        let mut kt = tip.as_flattened().to_vec();
        let mut f = [1.0, 0.0, 0.0, 0.0, 0.0, 0.0];
        small_solve(&mut kt, 6, &mut f, 1).unwrap();
        let i = area * area / (4.0 * PI); // π d⁴/64 with d² = 4A/π
        let g = e / 2.6;
        let kappa = 6.0 * 1.3 / 8.8;
        let want = l.powi(3) / (3.0 * e * i) + l / (kappa * g * area);
        assert!((f[0] / want - 1.0).abs() < 1e-12);
        assert!((f[4] / (l * l / (2.0 * e * i)) - 1.0).abs() < 1e-12);
        assert!((along - e * area / l).abs() < 1e-9);
    }
}

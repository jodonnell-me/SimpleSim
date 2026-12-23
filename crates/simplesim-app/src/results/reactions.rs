//! The Reactions table of the Results tab: for each fixture the force (and, on request,
//! the moment) it carries, the sum, the applied loads and the balance error. Clicking a
//! row makes the fixture's faces flash and shows a red arrow along its reaction.
//!
//! The numbers come from [`RunResults::reactions`] (the solver's per-fixture reactions,
//! N and N·mm about the origin). The table is a view of a run: no command, nothing saved.
//! Everything here is pure except [`draw_focus`], which only paints.

use egui::{Color32, Painter, Pos2, Rect, Stroke, pos2, vec2};
use glam::{Mat4, Vec4};
use simplesim_core::run::{Point, RunResults};
use simplesim_core::units::{DisplayUnits, Quantity};
use simplesim_core::{EdgeId, FaceId, FixtureId, Project, Target};

use super::plots::format_value;
use crate::view3d::ViewState;

/// One row: a fixture and what it carries (internal units: N, N·mm).
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    /// The fixture.
    pub fixture: FixtureId,
    /// Its name.
    pub name: String,
    /// Reaction force (N, world axes).
    pub force: Point,
    /// Reaction moment about the origin (N·mm, world axes).
    pub moment: Point,
}

/// The table: one row per fixture, the sum, the applied loads and how well they balance.
#[derive(Debug, Clone, PartialEq)]
pub struct Table {
    /// One row per fixture that carries a reaction.
    pub rows: Vec<Row>,
    /// The sum of the rows' forces (N).
    pub sum: Point,
    /// The sum of the rows' moments (N·mm, about the origin).
    pub sum_moment: Point,
    /// The applied loads (N).
    pub applied: Point,
    /// Applied plus reactions (N): zero when the run is in balance.
    pub balance: Point,
    /// Size of the balance error as a share of the largest of the applied loads, the net
    /// reaction and the sum of the sizes of the single reactions (0 when all are zero).
    pub balance_share: f64,
    /// When the solver's total reaction differs from the rows' sum (supports that belong
    /// to no fixture, such as the axis of an axisymmetric study): the difference (N).
    pub unassigned: Option<Point>,
}

fn add(a: Point, b: Point) -> Point {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

/// Length of a vector.
pub fn size(v: Point) -> f64 {
    (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt()
}

impl Table {
    /// Counts the force and moment that the rest of the part puts on a fine model through
    /// its cut faces (N, N·mm) with the reactions. `share` is the run's own force balance
    /// (`SolveChecks::force_balance`): it judges against the forces at the nodes, because
    /// the forces through a cut usually cancel almost to zero.
    pub fn add_cut(&mut self, force: Point, moment: Point, share: f64) {
        self.sum = add(self.sum, force);
        self.sum_moment = add(self.sum_moment, moment);
        self.balance = add(self.applied, self.sum);
        self.balance_share = share;
    }
}

/// Builds the table for a run.
pub fn table(results: &RunResults) -> Table {
    let rows: Vec<Row> = results
        .reactions
        .iter()
        .map(|r| Row {
            fixture: r.fixture,
            name: r.name.clone(),
            force: r.force,
            moment: r.moment,
        })
        .collect();
    let sum = rows.iter().fold([0.0; 3], |a, r| add(a, r.force));
    let sum_moment = rows.iter().fold([0.0; 3], |a, r| add(a, r.moment));
    let applied = results.applied_total;
    let balance = add(applied, sum);
    // The scale is the largest of the applied loads, the net reaction and the sizes of the
    // single reactions, so reactions that cancel each other (two ends of a bar) are judged
    // against what they carry, not against their small sum.
    let carried: f64 = rows.iter().map(|r| size(r.force)).sum();
    let scale = size(applied).max(size(sum)).max(carried);
    let balance_share = if scale > 0.0 {
        size(balance) / scale
    } else {
        0.0
    };
    let total = results.reaction_total;
    let gap = [total[0] - sum[0], total[1] - sum[1], total[2] - sum[2]];
    // A difference above round-off (1e-6 of the larger total) is shown, not hidden.
    let unassigned =
        (size(gap) > 1e-6 * scale.max(size(total)).max(f64::MIN_POSITIVE)).then_some(gap);
    Table {
        rows,
        sum,
        sum_moment,
        applied,
        balance,
        balance_share,
        unassigned,
    }
}

/// A vector in display units as three texts, each written so that a value that is not
/// zero never reads "0" (scientific notation for tiny values).
pub fn vector_texts(units: DisplayUnits, q: Quantity, v: Point) -> [String; 3] {
    v.map(|c| format_value(units.to_display(q, c)))
}

/// True when component `i` of `v` is not zero but under a millionth of the largest
/// component: round-off, which the table writes as it is and explains on hover.
pub fn is_round_off(v: Point, i: usize) -> bool {
    let largest = v.iter().fold(0.0_f64, |m, c| m.max(c.abs()));
    let c = v[i].abs();
    c > 0.0 && c < 1.0e-6 * largest
}

/// The note under the table for a 2D study: the run's own note ("Results are per 1 mm of
/// thickness", "Forces are totals around the full circle") and what it means for the
/// reactions.
pub fn two_d_note(note: &str) -> String {
    if note.starts_with("Forces are totals") {
        format!("{note}; the radial forces balance themselves, so only the axial force shows.")
    } else {
        format!("{note}: the forces are per 1 mm, not for the whole part.")
    }
}

/// The size of a force or moment vector in display units, as text.
pub fn size_text(units: DisplayUnits, q: Quantity, v: Point) -> String {
    format_value(units.to_display(q, size(v)))
}

/// The balance error as a share, for example "0.0002 %" (never "0 %" for a value that is
/// not zero: tiny shares are written in scientific notation).
pub fn share_text(share: f64) -> String {
    format!("{} %", format_value(share * 100.0))
}

/// The fixture a clicked row stands for, when it was clicked (seconds on the UI clock)
/// and what to draw for it.
#[derive(Debug, Clone, PartialEq)]
pub struct Focus {
    /// The fixture.
    pub fixture: FixtureId,
    /// Time of the click.
    pub since: f64,
    /// Its faces or edges and its reaction; `None` when its target is not on the mesh.
    pub shape: Option<FocusShape>,
    /// The arrow's label, for example "Reaction 1200 N".
    pub label: String,
}

/// The Reactions section's own state (a view setting for this session, not saved).
#[derive(Debug, Clone, Default)]
pub struct ReactionState {
    /// Show the moment columns.
    pub show_moments: bool,
    /// The fixture whose row was clicked last.
    pub focus: Option<Focus>,
}

/// How long the faces pulse after a click (seconds); after that they stay lightly tinted.
pub const FLASH_SECONDS: f64 = 2.0;

/// Opacity (0 to 1) of the faces' tint `t` seconds after the click: two pulses, then a
/// steady light tint.
pub fn flash_alpha(t: f64) -> f32 {
    if !(0.0..FLASH_SECONDS).contains(&t) {
        return 0.25;
    }
    (0.45 + 0.30 * (t * std::f64::consts::TAU).sin()) as f32
}

/// Where a fixture's faces (3D) or edges (2D) are and what its reaction does: the mesh
/// triangles or segments on them (node indices), their middle and the reaction force.
#[derive(Debug, Clone, PartialEq)]
pub struct FocusShape {
    /// 3D: boundary triangles of the fixture's faces (node indices).
    pub triangles: Vec<[usize; 3]>,
    /// 2D: boundary segments of the fixture's edges (node indices).
    pub segments: Vec<[usize; 2]>,
    /// The fixture's reaction force (N).
    pub force: Point,
}

/// The faces or edges a fixture acts on, by its target. Nothing for a target the study's
/// mesh does not have.
pub fn focus_shape(
    project: &Project,
    results: &RunResults,
    fixture: FixtureId,
) -> Option<FocusShape> {
    let study = project.study(results.study)?;
    let cell = project.fixture_cell(study.fixture_cell)?;
    let fx = cell.fixtures.iter().find(|f| f.id == fixture)?;
    let force = results
        .reactions
        .iter()
        .find(|r| r.fixture == fixture)?
        .force;
    let mesh = &results.mesh;
    let (faces, edges): (Vec<FaceId>, Vec<EdgeId>) = match &fx.target {
        Target::Faces { faces, .. } => (faces.clone(), Vec::new()),
        Target::FaceGroup { group } => (project.face_group(*group)?.faces.clone(), Vec::new()),
        Target::Edges { edges, .. } => (Vec::new(), edges.clone()),
        Target::EdgeGroup { group } => (Vec::new(), project.edge_group(*group)?.edges.clone()),
        _ => return None,
    };
    // In a mesh of several parts the faces are numbered by key.
    let part = project.target_part(&fx.target);
    let triangles: Vec<[usize; 3]> = faces
        .iter()
        .filter_map(|f| match part {
            Some(p) => mesh.face_key(p, *f),
            None => Some(*f),
        })
        .collect::<Vec<_>>()
        .iter()
        .filter_map(|f| mesh.face_tris.get(f))
        .flatten()
        .copied()
        .collect();
    let segments: Vec<[usize; 2]> = edges
        .iter()
        .filter_map(|e| mesh.edge_segs.get(e))
        .flatten()
        .copied()
        .collect();
    if triangles.is_empty() && segments.is_empty() {
        return None;
    }
    Some(FocusShape {
        triangles,
        segments,
        force,
    })
}

/// The middle of the shape's nodes (mm), given where each node is drawn.
pub fn middle(shape: &FocusShape, at: impl Fn(usize) -> Option<Point>) -> Option<Point> {
    let mut sum = [0.0; 3];
    let mut n = 0usize;
    let nodes = shape
        .triangles
        .iter()
        .flatten()
        .chain(shape.segments.iter().flatten());
    for &i in nodes {
        let p = at(i)?;
        sum = add(sum, p);
        n += 1;
    }
    (n > 0).then(|| sum.map(|c| c / n as f64))
}

/// Projects a point to the screen inside `area`; `None` behind the camera.
fn to_screen(view_proj: Mat4, area: Rect, p: Point) -> Option<Pos2> {
    let [x, y, z] = p.map(|c| c as f32);
    let clip = view_proj * Vec4::new(x, y, z, 1.0);
    if clip.w <= 0.0 {
        return None;
    }
    Some(pos2(
        area.left() + (clip.x / clip.w * 0.5 + 0.5) * area.width(),
        area.top() + (0.5 - clip.y / clip.w * 0.5) * area.height(),
    ))
}

/// The red arrow of a reaction on screen: from the middle of the fixture along its force.
/// `length` is the arrow's length in the world (mm). `None` for a zero force or a point
/// behind the camera.
pub fn arrow_on_screen(
    view_proj: Mat4,
    area: Rect,
    middle: Point,
    force: Point,
    length: f64,
) -> Option<(Pos2, Pos2)> {
    let f = size(force);
    if !(f.is_finite() && f > 0.0) {
        return None;
    }
    let tip = add(middle, force.map(|c| c / f * length));
    Some((
        to_screen(view_proj, area, middle)?,
        to_screen(view_proj, area, tip)?,
    ))
}

/// Draws the focus: the fixture's faces tinted red (pulsing at first) and a red arrow
/// along its reaction, with the force's size. Asks for repaints while it pulses.
#[allow(clippy::too_many_arguments)]
pub fn draw_focus(
    painter: &Painter,
    area: Rect,
    view: &ViewState,
    shape: &FocusShape,
    label: &str,
    seconds: f64,
    dark: bool,
) {
    let Some(results) = view.results() else {
        return;
    };
    let deform = view.drawn_scale();
    let at = |i: usize| super::maxmin::node_point(results, i, deform);
    let aspect = (area.width() / area.height().max(1.0)).max(1e-3);
    let view_proj = view.camera.view_proj(aspect);
    let red = if dark {
        Color32::from_rgb(255, 90, 80)
    } else {
        Color32::from_rgb(210, 30, 30)
    };
    let tint = Color32::from_rgba_unmultiplied(
        red.r(),
        red.g(),
        red.b(),
        (flash_alpha(seconds) * 255.0) as u8,
    );
    let screen = |i: usize| at(i).and_then(|p| to_screen(view_proj, area, p));
    for t in &shape.triangles {
        if let (Some(a), Some(b), Some(c)) = (screen(t[0]), screen(t[1]), screen(t[2]))
            && faces_viewer(a, b, c)
        {
            painter.add(egui::Shape::convex_polygon(
                vec![a, b, c],
                tint,
                Stroke::NONE,
            ));
        }
    }
    for s in &shape.segments {
        if let (Some(a), Some(b)) = (screen(s[0]), screen(s[1])) {
            painter.line_segment([a, b], Stroke::new(4.0, tint));
        }
    }
    if let Some(mid) = middle(shape, at) {
        let length = view.camera.radius as f64 * 0.6;
        if let Some((from, to)) = arrow_on_screen(view_proj, area, mid, shape.force, length) {
            draw_arrow(painter, from, to, red);
            painter.text(
                to + vec2(6.0, -6.0),
                egui::Align2::LEFT_BOTTOM,
                label,
                egui::FontId::proportional(14.0),
                red,
            );
        }
    }
}

/// True if the triangle `a`, `b`, `c` (screen points, y down) faces the viewer. Boundary
/// triangles are wound counter-clockwise seen from outside (`simplesim-mesh` `volume.rs`);
/// the screen's y axis points down, which flips the sign, so a front face gives a
/// **negative** cross product here. The tint has no depth test, so triangles on the far side
/// of the part, which would show through it, are left out.
pub fn faces_viewer(a: Pos2, b: Pos2, c: Pos2) -> bool {
    (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x) < 0.0
}

/// A line with an arrow head at `to`.
fn draw_arrow(painter: &Painter, from: Pos2, to: Pos2, color: Color32) {
    painter.line_segment([from, to], Stroke::new(3.0, color));
    let d = to - from;
    let len = d.length();
    if len < 1.0 {
        return;
    }
    let dir = d / len;
    let side = vec2(-dir.y, dir.x);
    let back = to - dir * 12.0;
    painter.add(egui::Shape::convex_polygon(
        vec![to, back + side * 6.0, back - side * 6.0],
        color,
        Stroke::NONE,
    ));
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use simplesim_core::Dimension;
    use simplesim_core::run::{FeMesh, FixtureReaction, SolveChecks};
    use std::sync::Arc;

    fn run(reactions: Vec<FixtureReaction>, applied: Point, total: Point) -> RunResults {
        RunResults {
            error_estimate: None,
            adaptive: None,
            assembly: None,
            thin: None,
            study: simplesim_core::StudyId(1),
            dimension: Dimension::Solid3d,
            inputs_hash: String::new(),
            mesh: Arc::new(FeMesh::default()),
            displacement: vec![],
            stress: vec![],
            strain: vec![],
            reactions,
            von_mises: vec![],
            yield_strength: None,
            ultimate_strength: None,
            compressive_strength: None,
            reaction_total: total,
            applied_total: applied,
            checks: SolveChecks::default(),
            mesh_seconds: 0.0,
            solve_seconds: 0.0,
        }
    }

    fn reaction(id: u64, name: &str, force: Point, moment: Point) -> FixtureReaction {
        FixtureReaction {
            fixture: FixtureId(id),
            name: name.into(),
            force,
            moment,
            own: None,
        }
    }

    #[test]
    fn two_fixtures_sum_and_balance_with_the_applied_load() {
        // 1000 N pulled in +X, held by two fixtures that carry 600 N and 400 N in -X.
        let r = run(
            vec![
                reaction(1, "Left", [-600.0, 0.0, 0.0], [0.0, 0.0, 3.0]),
                reaction(2, "Right", [-400.0, 0.0, 0.0], [0.0, 0.0, 2.0]),
            ],
            [1000.0, 0.0, 0.0],
            [-1000.0, 0.0, 0.0],
        );
        let t = table(&r);
        assert_eq!(t.rows.len(), 2);
        assert_eq!(t.sum, [-1000.0, 0.0, 0.0]);
        assert_eq!(t.sum_moment, [0.0, 0.0, 5.0]);
        assert_eq!(t.balance, [0.0, 0.0, 0.0]);
        assert_eq!(t.balance_share, 0.0);
        assert_eq!(t.unassigned, None);
    }

    #[test]
    fn a_balance_error_is_shown_as_a_share_of_the_larger_sum() {
        // Applied 1000 N, reactions 998 N: error 2 N = 0.2 % of 1000 N.
        let r = run(
            vec![reaction(1, "Wall", [-998.0, 0.0, 0.0], [0.0; 3])],
            [1000.0, 0.0, 0.0],
            [-998.0, 0.0, 0.0],
        );
        let t = table(&r);
        assert!((size(t.balance) - 2.0).abs() < 1e-12);
        assert!(
            (t.balance_share - 0.002).abs() < 1e-15,
            "{}",
            t.balance_share
        );
        assert_eq!(share_text(t.balance_share), "0.2 %");
    }

    #[test]
    fn reactions_that_cancel_are_judged_against_what_they_carry() {
        // A bar held at both ends and loaded by nothing: +18800 N and -18800 N, sum 1e-10 N.
        let r = run(
            vec![
                reaction(1, "Bottom", [0.0, 0.0, -18800.0], [0.0; 3]),
                reaction(2, "Top", [0.0, 0.0, 18800.0 + 1.4e-10], [0.0; 3]),
            ],
            [0.0; 3],
            [0.0, 0.0, 1.4e-10],
        );
        let t = table(&r);
        assert!(t.balance_share < 1e-13, "{}", t.balance_share);
        assert_eq!(t.unassigned, None, "round-off is not an unassigned support");
    }

    #[test]
    fn reactions_the_fixtures_do_not_own_are_listed_not_hidden() {
        // The solver's total is -1000 N but the fixture rows add to -900 N.
        let r = run(
            vec![reaction(1, "Wall", [-900.0, 0.0, 0.0], [0.0; 3])],
            [1000.0, 0.0, 0.0],
            [-1000.0, 0.0, 0.0],
        );
        let gap = table(&r).unassigned.unwrap();
        assert!((gap[0] + 100.0).abs() < 1e-9, "{gap:?}");
    }

    #[test]
    fn tiny_values_are_never_written_as_zero_and_units_follow_the_project() {
        let t = vector_texts(
            DisplayUnits::MmNMpa,
            Quantity::Force,
            [1.0e-9, 0.0, -2500.0],
        );
        assert_eq!(
            t,
            ["1e-9".to_string(), "0".to_string(), "-2500".to_string()]
        );
        // 4.4482216152605 N is one pound-force.
        let lbf = vector_texts(
            DisplayUnits::Ips,
            Quantity::Force,
            [4.4482216152605, 0.0, 0.0],
        );
        assert_eq!(lbf[0], "1");
        assert_eq!(share_text(2.0e-9), "2e-7 %");
        assert_eq!(
            size_text(DisplayUnits::MmNMpa, Quantity::Force, [3.0, 4.0, 0.0]),
            "5"
        );
    }

    #[test]
    fn the_2d_notes_say_what_the_forces_mean() {
        use crate::results::plane2d::results_note;
        let axi = two_d_note(results_note(Dimension::Axisymmetric).unwrap());
        assert!(axi.contains("totals around the full circle"), "{axi}");
        assert!(axi.contains("radial forces balance themselves"), "{axi}");
        let strain = two_d_note(results_note(Dimension::PlaneStrain).unwrap());
        assert!(strain.contains("per 1 mm"), "{strain}");
    }

    #[test]
    fn round_off_is_marked_but_never_hidden() {
        let v = [1.36e-10, -4.85e-9, 1000.0];
        assert!(is_round_off(v, 0) && is_round_off(v, 1));
        assert!(!is_round_off(v, 2));
        assert!(
            !is_round_off([0.0, 0.0, 0.0], 0),
            "an exact zero is not round-off"
        );
        assert!(!is_round_off([1.0, 2.0, 3.0], 0));
        // The text still shows the number.
        let t = vector_texts(DisplayUnits::MmNMpa, Quantity::Force, v);
        assert_eq!(t[0], "1.36e-10");
    }

    #[test]
    fn the_flash_pulses_then_settles() {
        for k in 0..40 {
            let a = flash_alpha(k as f64 * 0.05);
            assert!((0.1..=0.8).contains(&a), "{a}");
        }
        assert_eq!(flash_alpha(FLASH_SECONDS + 1.0), 0.25);
        assert_eq!(flash_alpha(-1.0), 0.25);
    }

    #[test]
    fn the_arrow_follows_the_force_and_a_zero_force_has_none() {
        let area = Rect::from_min_size(pos2(0.0, 0.0), vec2(200.0, 100.0));
        // Looking down -Z from +Z: X to the right, Y up.
        let view = Mat4::IDENTITY;
        let (from, to) =
            arrow_on_screen(view, area, [0.0, 0.0, 0.0], [10.0, 0.0, 0.0], 0.5).unwrap();
        assert!((from.x - 100.0).abs() < 1e-3 && (from.y - 50.0).abs() < 1e-3);
        assert!(
            to.x > from.x && (to.y - from.y).abs() < 1e-3,
            "{from:?} {to:?}"
        );
        let (_, down) = arrow_on_screen(view, area, [0.0; 3], [0.0, -3.0, 0.0], 0.5).unwrap();
        assert!(down.y > from.y, "negative Y points down the screen");
        assert!(arrow_on_screen(view, area, [0.0; 3], [0.0; 3], 0.5).is_none());
    }

    #[test]
    fn the_middle_of_a_shape_is_the_mean_of_its_nodes() {
        let shape = FocusShape {
            triangles: vec![[0, 1, 2]],
            segments: vec![],
            force: [1.0, 0.0, 0.0],
        };
        let nodes = [[0.0, 0.0, 0.0], [3.0, 0.0, 0.0], [0.0, 3.0, 0.0]];
        let mid = middle(&shape, |i| nodes.get(i).copied()).unwrap();
        assert!((mid[0] - 1.0).abs() < 1e-12 && (mid[1] - 1.0).abs() < 1e-12);
        assert!(middle(&shape, |_| None).is_none());
    }

    #[test]
    fn a_triangle_wound_counter_clockwise_from_outside_faces_a_real_camera() {
        // The default camera looks down -Z from +Z (local z points to the viewer), so a
        // triangle in the z = 0 plane with outward normal +Z faces it.
        let mut camera = crate::view3d::camera::Camera::default();
        camera.fit(glam::Vec3::ZERO, 2.0, 1.0);
        let area = Rect::from_min_size(pos2(0.0, 0.0), vec2(400.0, 400.0));
        let view_proj = camera.view_proj(1.0);
        let screen = |tri: [Point; 3]| {
            let p: Vec<Pos2> = tri
                .iter()
                .map(|&q| to_screen(view_proj, area, q).unwrap())
                .collect();
            (p[0], p[1], p[2])
        };
        // Counter-clockwise seen from +Z: (0,0), (1,0), (0,1) has normal +Z.
        let outward = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
        let (a, b, c) = screen(outward);
        assert!(
            faces_viewer(a, b, c),
            "outward +Z triangle must face the camera"
        );
        // The same triangle wound the other way has its normal at -Z: facing away.
        let (a, b, c) = screen([outward[0], outward[2], outward[1]]);
        assert!(
            !faces_viewer(a, b, c),
            "a triangle facing away must be left out"
        );
        // Seen from the other side (turn the camera round), the first one faces away.
        camera.rot = glam::Quat::from_rotation_y(std::f32::consts::PI);
        let view_proj = camera.view_proj(1.0);
        let p: Vec<Pos2> = outward
            .iter()
            .map(|&q| to_screen(view_proj, area, q).unwrap())
            .collect();
        assert!(!faces_viewer(p[0], p[1], p[2]));
    }
}

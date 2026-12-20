//! Fixture and load symbols: small green cones on fixed faces, blue cones on roller faces,
//! red arrows for forces, red arrows normal to the face for pressure and one purple arrow
//! at the centre for gravity. Drawn as 3D shapes at the face centres, sized from the part's
//! bounding box.
//!
//! M6 adds: a hinge (green curved arrow round a dashed axis), a prescribed displacement
//! (green arrows along the set directions), an elastic support (green spring), a torque
//! (red double arrow along the axis) and a bearing load (red arrows across the half of the
//! hole facing the force, longest in the middle).

use glam::Vec3;
use simplesim_core::{
    FaceId, FixtureKind, ForceDirection, LoadKind, PartId, Project, Study, Target,
};

/// A material direction arrow stands clear of the part so its whole shaft shows: it starts
/// this many symbol lengths from the middle of the part (just outside the bounding sphere)
/// and is `DIRECTION_LENGTH` long.
const DIRECTION_START: f32 = 2.0;
/// How long an axis of a coordinate system's triad is, in symbol lengths.
const TRIAD_LENGTH: f32 = 1.0;
/// Length of a material direction arrow, in symbol lengths.
const DIRECTION_LENGTH: f32 = 1.0;

/// Number of arrows across the hole in a bearing load symbol.
const BEARING_ARROWS: i32 = 5;

use super::scene::{PartDisplay, Vertex};

/// Colour of fixture cones (green).
pub const FIXTURE_COLOR: [f32; 3] = [0.10, 0.62, 0.25];
/// Colour of roller cones (blue), so a roller reads differently from a fixed support.
pub const ROLLER_COLOR: [f32; 3] = [0.12, 0.42, 0.85];
/// Colour of load arrows (red).
pub const LOAD_COLOR: [f32; 3] = [0.85, 0.14, 0.14];
/// Colour of the gravity arrow (purple), so it does not read as a face load.
pub const GRAVITY_COLOR: [f32; 3] = [0.5, 0.2, 0.72];

/// What a symbol stands for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SymbolKind {
    /// A fixed support (and the other fixture kinds): a green cone with its tip on the face.
    Fixture,
    /// A roller support: a blue cone with its tip on the face.
    Roller,
    /// A force: a red arrow along the force.
    Force,
    /// A pressure: a red arrow into the face (or out of it for suction).
    Pressure,
    /// Gravity on the whole part: one purple arrow at the centre of the part.
    Gravity,
    /// A hinge: a green curved arrow round the dashed axis of a round face.
    Hinge,
    /// A prescribed displacement: a green arrow along the set direction.
    Displacement,
    /// An elastic support: a green spring standing on the face.
    Spring,
    /// A torque: a red double arrow along the axis.
    Torque,
    /// A bearing load: red arrows over the half of the hole facing the force.
    Bearing,
    /// A remote load / mass: a purple point with a line to a picked face.
    Remote,
    /// One of the material directions 1, 2, 3 (an arrow from the part's centre).
    MaterialDirection,
    /// One axis of a coordinate system's triad: an arrow from its origin along the axis,
    /// labelled X, Y or Z.
    CoordinateAxis,
}

/// One symbol to draw.
#[derive(Debug, Clone, PartialEq)]
pub struct Symbol {
    /// What it is.
    pub kind: SymbolKind,
    /// Point on the face (mm).
    pub anchor: Vec3,
    /// Unit vector: for a fixture the outward face normal; for loads the direction the
    /// arrow points.
    pub direction: Vec3,
    /// Outward unit normal of the face at the anchor.
    pub normal: Vec3,
    /// Unit axis of a round face, a torque or a hinge (zero when there is none).
    pub axis: Vec3,
    /// Radius of the round face (mm); zero when the symbol has no radius.
    pub radius: f32,
    /// Half the length of the round face along its axis (mm); zero when unknown.
    pub extent: f32,
    /// Sideways place in a row of symbols on one face, in steps of half a symbol length
    /// (0 is the middle). Keeps several symbols on one face from overlapping.
    pub slot: f32,
    /// Plain text drawn next to the symbol, for example "0.5 mm".
    pub label: Option<String>,
    /// The far end of a line: the remote point of a remote load (mm).
    pub to: Option<Vec3>,
    /// A colour to use instead of the kind's usual one.
    pub color: Option<[f32; 3]>,
    /// Set for the preview of a suggestion (see `view3d::ghost`): drawn light or faded.
    pub ghost: Option<GhostKind>,
}

/// How a preview symbol is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GhostKind {
    /// What the change would add or change: the usual colours, washed out towards white.
    New,
    /// What the change would remove: grey.
    Removed,
}

impl GhostKind {
    /// The colour of a vertex drawn in this ghost style.
    pub fn tint(self, color: [f32; 3]) -> [f32; 3] {
        let (to, by) = match self {
            Self::New => ([1.0, 1.0, 1.0], 0.62),
            Self::Removed => ([0.62, 0.62, 0.62], 0.85),
        };
        [
            color[0] + (to[0] - color[0]) * by,
            color[1] + (to[1] - color[1]) * by,
            color[2] + (to[2] - color[2]) * by,
        ]
    }
}

impl Symbol {
    /// A symbol with no axis and no radius.
    pub fn new(kind: SymbolKind, anchor: Vec3, direction: Vec3, normal: Vec3) -> Self {
        Self {
            kind,
            anchor,
            direction,
            normal,
            axis: Vec3::ZERO,
            radius: 0.0,
            extent: 0.0,
            slot: 0.0,
            label: None,
            to: None,
            color: None,
            ghost: None,
        }
    }
}

fn to_vec3(v: simplesim_core::Vec3) -> Vec3 {
    Vec3::new(v.x as f32, v.y as f32, v.z as f32)
}

/// The axis, radius and half length of a round face, and the centre of its upper end: the
/// point on the axis at the end of the face that points most upwards (+Z), so that a symbol
/// put there is seen from above. `None` for a face that is not round.
fn round_geometry(project: &Project, part: PartId, face: FaceId) -> Option<(Vec3, f32, f32, Vec3)> {
    let f = project.part(part)?.faces.iter().find(|f| f.id == face)?;
    let axis = f.axis?;
    let dir = to_vec3(axis.direction).normalize_or_zero();
    if dir == Vec3::ZERO {
        return None;
    }
    let origin = to_vec3(axis.origin);
    let radius = f.radius.unwrap_or(0.0) as f32;
    // The face is a cylinder of this radius, so its length is area / (2 pi r).
    let half = if radius > 0.0 {
        f.area as f32 / (std::f32::consts::TAU * radius) * 0.5
    } else {
        0.0
    };
    // The centroid of the face is mid-length on the axis; go to the upper end.
    let mid = f.centroid;
    let mid = origin + dir * (to_vec3(mid) - origin).dot(dir);
    let up = if dir.z >= 0.0 { dir } else { -dir };
    Some((dir, radius, half, mid + up * half))
}

/// The faces a target covers on `part`, or nothing for other kinds of target.
fn target_faces(project: &Project, target: &Target, part: PartId) -> Vec<FaceId> {
    match target {
        Target::Faces { part: p, faces } if *p == part => faces.clone(),
        Target::FaceGroup { group } => project
            .face_group(*group)
            .filter(|g| g.part == part)
            .map(|g| g.faces.clone())
            .unwrap_or_default(),
        _ => Vec::new(),
    }
}

/// Where to put the symbols of a support along CAD edges of `part`: the start, the
/// middle and the end of each edge (`Part::edges`), each with the direction away from the
/// middle of the part as its "normal" (the side the symbol stands on). Nothing for other
/// targets, or when the part's edges are not known (a part from a format 4 file).
fn anchors_on_edges(
    project: &Project,
    target: &Target,
    part: PartId,
    display: &PartDisplay,
) -> Vec<(Vec3, Vec3)> {
    let Target::PartEdges { part: p, edges } = target else {
        return Vec::new();
    };
    let Some(on) = project.part(*p).filter(|_| *p == part) else {
        return Vec::new();
    };
    let v = |p: simplesim_core::Vec3| Vec3::new(p.x as f32, p.y as f32, p.z as f32);
    let mut out = Vec::new();
    for e in edges.iter().filter_map(|id| on.edge(*id)) {
        let mut points = vec![v(e.start), v(e.midpoint)];
        if e.end.minus(e.start).length() > 1e-9 * (1.0 + e.length) {
            points.push(v(e.end));
        }
        for point in points {
            let away = (point - display.center).normalize_or_zero();
            let normal = if away == Vec3::ZERO { Vec3::Z } else { away };
            out.push((point, normal));
        }
    }
    out
}

/// Where to put a symbol on `face`, and the outward normal there. A flat face uses its
/// centroid; any other face uses the surface point nearest the centroid (the centroid of
/// a hole lies in the air).
fn anchor_on_face(
    project: &Project,
    part: PartId,
    face: FaceId,
    display: &PartDisplay,
) -> Option<(Vec3, Vec3)> {
    let f = project.part(part)?.faces.iter().find(|f| f.id == face)?;
    let centroid = Vec3::new(
        f.centroid.x as f32,
        f.centroid.y as f32,
        f.centroid.z as f32,
    );
    if let Some(n) = f.normal {
        let n = Vec3::new(n.x as f32, n.y as f32, n.z as f32).normalize_or_zero();
        if n != Vec3::ZERO {
            return Some((centroid, n));
        }
    }
    // Nearest triangle (by its centre) of this face to the centroid.
    let mut best: Option<(f32, Vec3, Vec3)> = None;
    for (i, t) in display.mesh.triangles.iter().enumerate() {
        if display.mesh.triangle_faces.get(i) != Some(&face) {
            continue;
        }
        let [a, b, c] = t.map(|v| display.pos.get(v as usize).copied().unwrap_or(Vec3::ZERO));
        let middle = (a + b + c) / 3.0;
        let d = middle.distance_squared(centroid);
        if best.as_ref().is_none_or(|(bd, _, _)| d < *bd) {
            let n = (b - a).cross(c - a).normalize_or_zero();
            best = Some((d, middle, n));
        }
    }
    best.map(|(_, p, n)| (p, n))
}

/// The three axes (global unit vectors) a movement follows: the global axes for `None`, the
/// coordinate system's axes otherwise (`None` when the system no longer exists).
fn axes_of(project: &Project, system: Option<simplesim_core::CsId>) -> Option<[Vec3; 3]> {
    let frame = simplesim_core::coords::frame_of(project, system)?;
    let v = |a: simplesim_core::Vec3| Vec3::new(a.x as f32, a.y as f32, a.z as f32);
    Some([v(frame.x), v(frame.y), v(frame.z)])
}

/// All symbols for the study's fixtures and loads on the shown part. Suppressed items are
/// left out, as is torque (it has no face to draw on). Gravity is drawn once, at the centre
/// of the part.
pub fn symbols_for(
    project: &Project,
    study: &Study,
    part: PartId,
    display: &PartDisplay,
) -> Vec<Symbol> {
    symbols_for_only(project, study, part, display, &|_| true, &|_| true)
}

/// Like [`symbols_for`], but only for the fixtures and loads that `fixture` and `load`
/// accept (by id). Used for the preview of a suggestion.
pub fn symbols_for_only(
    project: &Project,
    study: &Study,
    part: PartId,
    display: &PartDisplay,
    fixture_ok: &dyn Fn(simplesim_core::FixtureId) -> bool,
    load_ok: &dyn Fn(simplesim_core::LoadId) -> bool,
) -> Vec<Symbol> {
    let mut out = Vec::new();
    if let Some(cell) = project.fixture_cell(study.fixture_cell) {
        for fixture in cell
            .fixtures
            .iter()
            .filter(|f| !f.suppressed && fixture_ok(f.id))
        {
            // Where the symbols go: on each face, or along each CAD edge (a support on a
            // line has no face; a hinge, the only kind that needs the face itself, cannot
            // be on edges).
            let places: Vec<(Option<FaceId>, Vec3, Vec3)> =
                target_faces(project, &fixture.target, part)
                    .into_iter()
                    .filter_map(|face| {
                        anchor_on_face(project, part, face, display)
                            .map(|(a, n)| (Some(face), a, n))
                    })
                    .chain(
                        anchors_on_edges(project, &fixture.target, part, display)
                            .into_iter()
                            .map(|(a, n)| (None, a, n)),
                    )
                    .collect();
            for (face, anchor, normal) in places {
                match &fixture.kind {
                    FixtureKind::Hinge => {
                        let Some((axis, radius, extent, end)) =
                            face.and_then(|face| round_geometry(project, part, face))
                        else {
                            continue;
                        };
                        out.push(Symbol {
                            axis,
                            radius,
                            extent,
                            ..Symbol::new(SymbolKind::Hinge, end, axis, normal)
                        });
                    }
                    FixtureKind::Displacement { x, y, z, system } => {
                        let units = project.display_units;
                        // The arrows follow the axes of the coordinate system, if one is
                        // used (a system that no longer exists draws nothing).
                        let Some(axes) = axes_of(project, *system) else {
                            continue;
                        };
                        let set: Vec<(Vec3, f64)> = [(axes[0], x), (axes[1], y), (axes[2], z)]
                            .into_iter()
                            .filter_map(|(unit, v)| v.map(|v| (unit, v)))
                            .collect();
                        let count = set.len() as f32;
                        for (i, (unit, value)) in set.into_iter().enumerate() {
                            let mut symbol = if value == 0.0 {
                                // Held still in that direction: the fixed-support cone.
                                let mut c = Symbol::new(SymbolKind::Fixture, anchor, unit, normal);
                                c.label = Some("held".into());
                                c
                            } else {
                                let mut a = Symbol::new(
                                    SymbolKind::Displacement,
                                    anchor,
                                    unit * value.signum() as f32,
                                    normal,
                                );
                                a.label = Some(format!(
                                    "{} {}",
                                    crate::summary::fmt_number(
                                        units.to_display(simplesim_core::Quantity::Length, value)
                                    ),
                                    units.unit_label(simplesim_core::Quantity::Length)
                                ));
                                a
                            };
                            symbol.slot = i as f32 - (count - 1.0) * 0.5;
                            out.push(symbol);
                        }
                    }
                    FixtureKind::Elastic { .. } => {
                        // A row of three springs under the face.
                        for slot in [-1.0, 0.0, 1.0] {
                            let mut sp = Symbol::new(SymbolKind::Spring, anchor, normal, normal);
                            sp.slot = slot;
                            out.push(sp);
                        }
                    }
                    FixtureKind::Roller => {
                        out.push(Symbol::new(SymbolKind::Roller, anchor, normal, normal));
                    }
                    // Its symbol comes with its editor (issue #304).
                    FixtureKind::Cylindrical { .. } => {}
                    FixtureKind::Fixed => {
                        out.push(Symbol::new(SymbolKind::Fixture, anchor, normal, normal));
                    }
                }
            }
        }
    }
    if let Some(cell) = project.load_cell(study.load_cell) {
        for load in cell.loads.iter().filter(|l| !l.suppressed && load_ok(l.id)) {
            if let (Target::Body, LoadKind::Gravity { acceleration }) = (&load.target, &load.kind) {
                let direction = Vec3::new(
                    acceleration.x as f32,
                    acceleration.y as f32,
                    acceleration.z as f32,
                )
                .normalize_or_zero();
                if direction != Vec3::ZERO {
                    out.push(Symbol::new(
                        SymbolKind::Gravity,
                        display.center,
                        direction,
                        direction,
                    ));
                }
                continue;
            }
            for face in target_faces(project, &load.target, part) {
                let Some((anchor, normal)) = anchor_on_face(project, part, face, display) else {
                    continue;
                };
                match &load.kind {
                    LoadKind::Remote { point, .. } => {
                        let to = to_vec3(*point);
                        let direction = (to - anchor).normalize_or_zero();
                        out.push(Symbol {
                            to: Some(to),
                            ..Symbol::new(SymbolKind::Remote, anchor, direction, normal)
                        });
                        continue;
                    }
                    LoadKind::Torque { axis, .. } => {
                        let dir = to_vec3(axis.direction).normalize_or_zero();
                        if dir != Vec3::ZERO {
                            let origin = to_vec3(axis.origin);
                            let centre = origin + dir * (anchor - origin).dot(dir);
                            // On a round face the symbol stands at its upper end.
                            let (centre, radius) = match round_geometry(project, part, face) {
                                Some((_, radius, _, end)) => {
                                    (origin + dir * (end - origin).dot(dir), radius)
                                }
                                None => (centre, 0.0),
                            };
                            out.push(Symbol {
                                axis: dir,
                                radius,
                                ..Symbol::new(SymbolKind::Torque, centre, dir, normal)
                            });
                        }
                        continue;
                    }
                    LoadKind::Bearing { force } => {
                        let f = to_vec3(*force).normalize_or_zero();
                        if f == Vec3::ZERO {
                            continue;
                        }
                        if let Some((axis, radius, extent, end)) =
                            round_geometry(project, part, face)
                        {
                            out.push(Symbol {
                                axis,
                                radius,
                                extent,
                                ..Symbol::new(SymbolKind::Bearing, end, f, normal)
                            });
                        } else {
                            // Not a round face: a plain force arrow.
                            out.push(Symbol::new(SymbolKind::Force, anchor, f, normal));
                        }
                        continue;
                    }
                    _ => {}
                }
                let (kind, direction) = match &load.kind {
                    LoadKind::Force {
                        direction: ForceDirection::Vector { force, system },
                        ..
                    } => {
                        // Along the axes of the coordinate system, if one is used.
                        let Some(frame) = simplesim_core::coords::frame_of(project, *system) else {
                            continue;
                        };
                        let f = frame.vector_to_global(*force);
                        (
                            SymbolKind::Force,
                            Vec3::new(f.x as f32, f.y as f32, f.z as f32),
                        )
                    }
                    // Positive pushes into the face: against the outward normal.
                    LoadKind::Force {
                        direction: ForceDirection::Normal { magnitude },
                        ..
                    } => (SymbolKind::Force, -normal * magnitude.signum() as f32),
                    // An equation's sign is not known here: drawn as pushing in.
                    LoadKind::Pressure { value } => (
                        SymbolKind::Pressure,
                        -normal * value.constant().unwrap_or(1.0).signum() as f32,
                    ),
                    _ => continue,
                };
                let direction = direction.normalize_or_zero();
                if direction != Vec3::ZERO {
                    out.push(Symbol::new(kind, anchor, direction, normal));
                }
            }
        }
    }
    out
}

fn push_tri(out: &mut Vec<Vertex>, p: [Vec3; 3], n: [Vec3; 3], color: [f32; 3]) {
    for k in 0..3 {
        out.push(Vertex {
            pos: p[k].to_array(),
            normal: n[k].to_array(),
            value: 0.0,
            tint: [color[0], color[1], color[2], 1.0],
        });
    }
}

const SIDES: usize = 12;

/// A cone with its tip at `tip`, opening towards `tip + axis * height`.
fn cone(out: &mut Vec<Vertex>, tip: Vec3, axis: Vec3, height: f32, radius: f32, color: [f32; 3]) {
    let (u, v) = axis.any_orthonormal_pair();
    let base_c = tip + axis * height;
    for i in 0..SIDES {
        let a0 = std::f32::consts::TAU * i as f32 / SIDES as f32;
        let a1 = std::f32::consts::TAU * (i + 1) as f32 / SIDES as f32;
        let r0 = u * a0.cos() + v * a0.sin();
        let r1 = u * a1.cos() + v * a1.sin();
        let (p0, p1) = (base_c + r0 * radius, base_c + r1 * radius);
        // Side normals lean along the axis by the cone's slope.
        let lean = radius / height.max(1e-6);
        let n0 = (r0 - axis * lean).normalize_or_zero();
        let n1 = (r1 - axis * lean).normalize_or_zero();
        let nt = ((n0 + n1) * 0.5).normalize_or_zero();
        push_tri(out, [tip, p0, p1], [nt, n0, n1], color);
        // Base disc.
        push_tri(out, [base_c, p1, p0], [axis; 3], color);
    }
}

/// A cylinder from `a` to `b`.
fn shaft(out: &mut Vec<Vertex>, a: Vec3, b: Vec3, radius: f32, color: [f32; 3]) {
    let axis = (b - a).normalize_or_zero();
    let (u, v) = axis.any_orthonormal_pair();
    for i in 0..SIDES {
        let a0 = std::f32::consts::TAU * i as f32 / SIDES as f32;
        let a1 = std::f32::consts::TAU * (i + 1) as f32 / SIDES as f32;
        let r0 = u * a0.cos() + v * a0.sin();
        let r1 = u * a1.cos() + v * a1.sin();
        let (a0p, a1p) = (a + r0 * radius, a + r1 * radius);
        let (b0p, b1p) = (b + r0 * radius, b + r1 * radius);
        push_tri(out, [a0p, a1p, b1p], [r0, r1, r1], color);
        push_tri(out, [a0p, b1p, b0p], [r0, r1, r0], color);
    }
}

/// An arrow whose tip is at `tip`, pointing along `dir`, `length` long.
fn arrow(out: &mut Vec<Vertex>, tip: Vec3, dir: Vec3, length: f32, color: [f32; 3]) {
    let head = length * 0.38;
    let head_radius = length * 0.13;
    let shaft_radius = length * 0.04;
    let tail = tip - dir * length;
    let neck = tip - dir * head;
    shaft(out, tail, neck, shaft_radius, color);
    // The head opens backwards from the tip.
    cone(out, tip, -dir, head, head_radius, color);
}

/// Radius to draw a round symbol with: the face radius, or a fallback from the symbol size.
fn symbol_radius(s: &Symbol, length: f32) -> f32 {
    if s.radius > 0.0 {
        s.radius
    } else {
        length * 0.3
    }
}

/// A curved arrow of three quarters of a turn round `axis` (right-handed), `radius` from
/// the axis, with one head or, for a moment, two heads one behind the other.
fn arc_arrow(
    out: &mut Vec<Vertex>,
    centre: Vec3,
    axis: Vec3,
    radius: f32,
    tube: f32,
    double: bool,
    color: [f32; 3],
) {
    let axis = axis.normalize_or_zero();
    if axis == Vec3::ZERO {
        return;
    }
    let (u, _) = axis.any_orthonormal_pair();
    let v = axis.cross(u);
    let sweep = std::f32::consts::TAU * 0.75;
    let steps = 18;
    let point = |a: f32| centre + (u * a.cos() + v * a.sin()) * radius;
    for i in 0..steps {
        let a0 = sweep * i as f32 / steps as f32;
        let a1 = sweep * (i + 1) as f32 / steps as f32;
        shaft(out, point(a0), point(a1), tube, color);
    }
    let head = radius * 0.4;
    let tangent_at = |a: f32| (-u * a.sin() + v * a.cos()).normalize_or_zero();
    let mut tip_angle = sweep + head / radius * 0.8;
    let heads = if double { 2 } else { 1 };
    for _ in 0..heads {
        cone(
            out,
            point(tip_angle),
            -tangent_at(tip_angle),
            head,
            head * 0.4,
            color,
        );
        tip_angle -= head / radius * 0.9;
    }
}

/// A hinge: a dashed axis through the hole, and a curved arrow round it.
fn hinge(out: &mut Vec<Vertex>, s: &Symbol, length: f32) {
    let axis = s.axis.normalize_or_zero();
    if axis == Vec3::ZERO {
        return;
    }
    let r = symbol_radius(s, length);
    let tube = (r * 0.06).max(length * 0.012);
    // Dashed axis, a little longer than the hole.
    let dash = r * 0.5;
    let reach = r * 1.8;
    let mut at = -reach;
    while at < reach {
        let end = (at + dash).min(reach);
        shaft(
            out,
            s.anchor + axis * at,
            s.anchor + axis * end,
            tube,
            FIXTURE_COLOR,
        );
        at += dash * 1.8;
    }
    arc_arrow(out, s.anchor, axis, r * 1.35, tube, false, FIXTURE_COLOR);
}

/// An elastic support: a zig-zag spring standing on the face, with a short plate at the end.
fn spring(out: &mut Vec<Vertex>, s: &Symbol, length: f32) {
    let n = s.direction.normalize_or_zero();
    if n == Vec3::ZERO {
        return;
    }
    let (u, _) = n.any_orthonormal_pair();
    let total = length * 0.6;
    let width = length * 0.08;
    let tube = length * 0.015;
    let coils = 6;
    let lead = total * 0.12;
    let mut previous = s.anchor;
    shaft(out, s.anchor, s.anchor + n * lead, tube, FIXTURE_COLOR);
    previous += n * lead;
    for i in 0..coils {
        let t = lead + (total - 2.0 * lead) * (i as f32 + 0.5) / coils as f32;
        let side = if i % 2 == 0 { 1.0 } else { -1.0 };
        let next = s.anchor + n * t + u * (width * side);
        shaft(out, previous, next, tube, FIXTURE_COLOR);
        previous = next;
    }
    let top = s.anchor + n * (total - lead);
    shaft(out, previous, top, tube, FIXTURE_COLOR);
    let end = s.anchor + n * total;
    shaft(out, top, end, tube, FIXTURE_COLOR);
    // The plate the spring pushes against.
    shaft(
        out,
        end - u * (width * 2.0),
        end + u * (width * 2.0),
        tube * 1.5,
        FIXTURE_COLOR,
    );
}

/// A bearing load: arrows over the half of the hole that faces the force. The arrow in the
/// middle is the longest and the ones at the sides are shorter, like the cosine shape.
fn bearing(out: &mut Vec<Vertex>, s: &Symbol, length: f32) {
    let axis = s.axis.normalize_or_zero();
    let along = s.direction - axis * s.direction.dot(axis);
    let push = along.normalize_or_zero();
    let r = symbol_radius(s, length);
    if axis == Vec3::ZERO || push == Vec3::ZERO {
        arrow(out, s.anchor, s.direction, length, LOAD_COLOR);
        return;
    }
    let half = BEARING_ARROWS / 2;
    for i in -half..=half {
        let angle = (i as f32) * std::f32::consts::FRAC_PI_6;
        let radial = glam::Quat::from_axis_angle(axis, angle) * push;
        let tip = s.anchor + radial * r;
        arrow(out, tip, push, length * 0.9 * angle.cos(), LOAD_COLOR);
    }
}

/// A remote load: a thin purple line from the face to the point, and a small purple
/// diamond (two cones) at the point.
fn remote(out: &mut Vec<Vertex>, s: &Symbol, length: f32) {
    let Some(to) = s.to else { return };
    let line = (to - s.anchor).length();
    if line > 1e-6 {
        shaft(out, s.anchor, to, (length * 0.012).max(1e-4), GRAVITY_COLOR);
    }
    let r = length * 0.1;
    cone(
        out,
        to + Vec3::Z * r * 1.6,
        -Vec3::Z,
        r * 1.6,
        r,
        GRAVITY_COLOR,
    );
    cone(
        out,
        to - Vec3::Z * r * 1.6,
        Vec3::Z,
        r * 1.6,
        r,
        GRAVITY_COLOR,
    );
}

/// The symbol moved sideways by its slot.
fn placed_symbol(s: &Symbol, length: f32) -> Symbol {
    let mut moved = s.clone();
    if s.slot != 0.0 {
        let (u, _) = s.normal.normalize_or_zero().any_orthonormal_pair();
        moved.anchor += u * (s.slot * length * 0.5);
    }
    moved
}

/// Where the label of a symbol goes: at the free end of its arrow, or beside its cone.
fn label_position(s: &Symbol, length: f32) -> Vec3 {
    let s = placed_symbol(s, length);
    match s.kind {
        SymbolKind::Displacement | SymbolKind::Force | SymbolKind::Pressure => {
            if s.direction.dot(s.normal) <= 0.0 {
                s.anchor - s.direction * length * 1.05
            } else {
                s.anchor + s.direction * length * 1.05
            }
        }
        SymbolKind::MaterialDirection => {
            s.anchor + s.direction * length * (DIRECTION_START + DIRECTION_LENGTH + 0.3)
        }
        SymbolKind::CoordinateAxis => s.anchor + s.direction * length * (TRIAD_LENGTH + 0.12),
        _ => s.anchor + s.normal * length * 0.55,
    }
}

/// Draws the text of the symbols that have one (for example "0.5 mm" next to a
/// displacement arrow) over the 3D view. `size` is the part's bounding-sphere radius.
pub fn draw_labels(
    painter: &egui::Painter,
    camera: &super::camera::Camera,
    rect: egui::Rect,
    aspect: f32,
    symbols: &[Symbol],
    size: f32,
    dark: bool,
) {
    let proj = crate::measure::overlay::Projector::new(camera, rect, aspect);
    let length = size * 0.35;
    let text = if dark {
        egui::Color32::WHITE
    } else {
        egui::Color32::BLACK
    };
    for s in symbols {
        let Some(label) = &s.label else { continue };
        let Some((at, _)) = proj.project(label_position(s, length)) else {
            continue;
        };
        let galley = painter.layout_no_wrap(label.clone(), egui::FontId::proportional(13.0), text);
        let rect = egui::Align2::CENTER_CENTER.anchor_size(at, galley.size());
        painter.rect_filled(
            rect.expand(2.0),
            0.0,
            if dark {
                egui::Color32::from_black_alpha(190)
            } else {
                egui::Color32::from_white_alpha(220)
            },
        );
        painter.galley(rect.min, galley, text);
    }
}

/// Triangles for all symbols. `size` is the part's bounding-sphere radius (mm); symbols
/// are sized from it so they look the same on a small and a large part.
pub fn symbol_vertices(symbols: &[Symbol], size: f32) -> Vec<Vertex> {
    let length = size * 0.35;
    let mut out = Vec::new();
    for placed in symbols {
        let start = out.len();
        let moved = placed_symbol(placed, length);
        let s = &moved;
        match s.kind {
            SymbolKind::Fixture | SymbolKind::Roller => {
                // Cone standing on the face: tip on the surface, opening outwards.
                let color = if s.kind == SymbolKind::Roller {
                    ROLLER_COLOR
                } else {
                    FIXTURE_COLOR
                };
                cone(
                    &mut out,
                    s.anchor,
                    s.direction,
                    length * 0.45,
                    length * 0.2,
                    color,
                );
            }
            SymbolKind::Gravity => {
                // Centred on the part: the arrow's middle is at the centre of the box.
                let tip = s.anchor + s.direction * (length * 0.5);
                arrow(&mut out, tip, s.direction, length, GRAVITY_COLOR);
            }
            SymbolKind::Force | SymbolKind::Pressure | SymbolKind::Displacement => {
                // The arrow always touches the face: it arrives at the face when it
                // points into the part, and leaves from it when it points out.
                let color = if s.kind == SymbolKind::Displacement {
                    FIXTURE_COLOR
                } else {
                    LOAD_COLOR
                };
                if s.direction.dot(s.normal) <= 0.0 {
                    arrow(&mut out, s.anchor, s.direction, length, color);
                } else {
                    arrow(
                        &mut out,
                        s.anchor + s.direction * length,
                        s.direction,
                        length,
                        color,
                    );
                }
            }
            SymbolKind::Hinge => hinge(&mut out, s, length),
            SymbolKind::Spring => spring(&mut out, s, length),
            SymbolKind::Torque => {
                // A ring round the axis with two heads, turning right-handed about the
                // stored direction (Reverse flips it).
                let r = symbol_radius(s, length) * 1.35;
                let tube = (r * 0.05).max(length * 0.012);
                arc_arrow(&mut out, s.anchor, s.direction, r, tube, true, LOAD_COLOR);
            }
            SymbolKind::Bearing => bearing(&mut out, s, length),
            SymbolKind::Remote => remote(&mut out, s, length),
            SymbolKind::CoordinateAxis => {
                // From the origin of the system along its axis.
                let tip = s.anchor + s.direction * (length * TRIAD_LENGTH);
                arrow(
                    &mut out,
                    tip,
                    s.direction,
                    length * TRIAD_LENGTH,
                    s.color.unwrap_or(LOAD_COLOR),
                );
            }
            SymbolKind::MaterialDirection => {
                // Floating just outside the part, pointing away from its middle.
                let tip = s.anchor + s.direction * (length * (DIRECTION_START + DIRECTION_LENGTH));
                arrow(
                    &mut out,
                    tip,
                    s.direction,
                    length * DIRECTION_LENGTH,
                    s.color.unwrap_or(LOAD_COLOR),
                );
            }
        }
        if let Some(ghost) = placed.ghost {
            for v in &mut out[start..] {
                let c = ghost.tint([v.tint[0], v.tint[1], v.tint[2]]);
                v.tint = [c[0], c[1], c[2], v.tint[3]];
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use simplesim_core::{
        Command, Dimension, FaceKind, FixtureKind, ForceDistribution, Session, StepFile, Vec3 as V3,
    };
    use std::sync::Arc;

    fn project_with_box() -> (Session, PartId, PartDisplay) {
        let display = PartDisplay::new(Arc::new(super::super::scene::test_data::box_display()));
        let faces = (1..=6)
            .map(|i| {
                let (centroid, normal) = match i {
                    1 => (V3::new(0.0, 10.0, 15.0), V3::new(-1.0, 0.0, 0.0)),
                    2 => (V3::new(10.0, 10.0, 15.0), V3::new(1.0, 0.0, 0.0)),
                    6 => (V3::new(5.0, 10.0, 30.0), V3::new(0.0, 0.0, 1.0)),
                    _ => (V3::new(5.0, 10.0, 15.0), V3::new(0.0, 1.0, 0.0)),
                };
                simplesim_core::Face {
                    id: FaceId(i),
                    kind: FaceKind::Plane,
                    area: 100.0,
                    centroid,
                    normal: Some(normal),
                    axis: None,
                    radius: None,
                    fingerprint: format!("plane {i}"),
                }
            })
            .chain(std::iter::once(simplesim_core::Face {
                id: FaceId(7),
                kind: FaceKind::Cylinder,
                area: 50.0,
                centroid: V3::new(5.0, 10.0, 15.0),
                // A real round face has no normal; this one gets one so that the test
                // box (which has no triangles for face 7) can still place a symbol.
                normal: Some(V3::new(0.0, 0.0, 1.0)),
                axis: Some(simplesim_core::Axis {
                    origin: V3::new(5.0, 10.0, 15.0),
                    direction: V3::new(0.0, 1.0, 0.0),
                }),
                radius: Some(3.0),
                fingerprint: "hole".into(),
            }))
            .collect();
        let mut s = Session::new(Project::new("t"));
        let created = s
            .apply(Command::AddPart {
                name: "Box".into(),
                step: StepFile::new("box.step", b"x".to_vec()),
                faces,
                edges: Vec::new(),
            })
            .unwrap();
        let part = PartId(created.created[0]);
        s.apply(Command::NewStudy {
            name: "S".into(),
            dimension: Dimension::Solid3d,
            part: Some(part),
            section: None,
        })
        .unwrap();
        (s, part, display)
    }

    #[test]
    fn symbols_follow_the_fixtures_and_loads_of_the_study() {
        let (mut s, part, display) = project_with_box();
        let study = s.project().studies[0].id;
        s.apply(Command::AddFixture {
            study,
            name: "Fixed".into(),
            target: Target::Faces {
                part,
                faces: vec![FaceId(1)],
            },
            kind: FixtureKind::Fixed,
        })
        .unwrap();
        s.apply(Command::AddLoad {
            study,
            name: "Force".into(),
            target: Target::Faces {
                part,
                faces: vec![FaceId(2)],
            },
            kind: LoadKind::Force {
                direction: ForceDirection::Vector {
                    force: V3::new(0.0, 0.0, -50.0),
                    system: None,
                },
                distribution: ForceDistribution::Total,
            },
        })
        .unwrap();
        s.apply(Command::AddLoad {
            study,
            name: "Pressure".into(),
            target: Target::Faces {
                part,
                faces: vec![FaceId(6)],
            },
            kind: LoadKind::Pressure {
                value: simplesim_core::Magnitude::Value(2.0),
            },
        })
        .unwrap();
        let project = s.project();
        let syms = symbols_for(project, &project.studies[0], part, &display);
        assert_eq!(syms.len(), 3);
        let fixed = syms.iter().find(|s| s.kind == SymbolKind::Fixture).unwrap();
        assert_eq!(fixed.anchor, Vec3::new(0.0, 10.0, 15.0));
        assert_eq!(fixed.direction, Vec3::new(-1.0, 0.0, 0.0));
        let force = syms.iter().find(|s| s.kind == SymbolKind::Force).unwrap();
        assert_eq!(force.direction, Vec3::new(0.0, 0.0, -1.0));
        // Positive pressure pushes into the top face: the arrow points down.
        let pressure = syms
            .iter()
            .find(|s| s.kind == SymbolKind::Pressure)
            .unwrap();
        assert_eq!(pressure.direction, Vec3::new(0.0, 0.0, -1.0));

        let verts = symbol_vertices(&syms, display.radius);
        assert!(!verts.is_empty() && verts.len().is_multiple_of(3));
        // Colours: green for the fixture, red for the others.
        assert!(verts.iter().any(|v| v.tint[..3] == FIXTURE_COLOR));
        assert!(verts.iter().any(|v| v.tint[..3] == LOAD_COLOR));
        assert!(verts.iter().all(|v| v.pos.iter().all(|c| c.is_finite())));
    }

    #[test]
    fn m6_symbols_are_made_for_hinge_displacement_spring_torque_and_bearing() {
        use simplesim_core::Axis;
        let (mut s, part, display) = project_with_box();
        // Face 7 (see `project_with_box`) is a round hole along Y through (5, 10, 15).
        let study = s.project().studies[0].id;
        let on = |face: u32| Target::Faces {
            part,
            faces: vec![FaceId(face)],
        };
        let fixtures = [
            (FixtureKind::Hinge, 7),
            (
                FixtureKind::Displacement {
                    x: Some(0.5),
                    y: None,
                    z: Some(0.0),
                    system: None,
                },
                2,
            ),
            (
                FixtureKind::Elastic {
                    stiffness_per_area: 1.0,
                },
                1,
            ),
        ];
        for (kind, face) in fixtures {
            s.apply(Command::AddFixture {
                study,
                name: "F".into(),
                target: on(face),
                kind,
            })
            .unwrap();
        }
        for (kind, face) in [
            (
                LoadKind::Torque {
                    value: 100.0,
                    axis: Axis {
                        origin: V3::new(5.0, 10.0, 15.0),
                        direction: V3::new(0.0, 1.0, 0.0),
                    },
                },
                7,
            ),
            (
                LoadKind::Bearing {
                    force: V3::new(0.0, 0.0, -50.0),
                },
                7,
            ),
        ] {
            s.apply(Command::AddLoad {
                study,
                name: "L".into(),
                target: on(face),
                kind,
            })
            .unwrap();
        }
        let project = s.project();
        let syms = symbols_for(project, &project.studies[0], part, &display);
        let kinds: Vec<SymbolKind> = syms.iter().map(|s| s.kind).collect();
        for wanted in [
            SymbolKind::Hinge,
            SymbolKind::Displacement,
            SymbolKind::Fixture, // the zero displacement in Z
            SymbolKind::Spring,
            SymbolKind::Torque,
            SymbolKind::Bearing,
        ] {
            assert!(kinds.contains(&wanted), "{wanted:?} missing in {kinds:?}");
        }
        let hinge = syms.iter().find(|s| s.kind == SymbolKind::Hinge).unwrap();
        assert_eq!(hinge.axis, Vec3::new(0.0, 1.0, 0.0));
        assert_eq!(hinge.radius, 3.0);
        let disp = syms
            .iter()
            .find(|s| s.kind == SymbolKind::Displacement)
            .unwrap();
        assert_eq!(disp.direction, Vec3::X);
        // Every symbol makes finite triangles, in the right colours.
        for sym in &syms {
            let verts = symbol_vertices(std::slice::from_ref(sym), display.radius);
            assert!(
                !verts.is_empty() && verts.len().is_multiple_of(3),
                "{sym:?}"
            );
            assert!(verts.iter().all(|v| v.pos.iter().all(|c| c.is_finite())));
        }
        let bearing = syms.iter().find(|s| s.kind == SymbolKind::Bearing).unwrap();
        let arrows = symbol_vertices(std::slice::from_ref(bearing), display.radius).len();
        let one = symbol_vertices(
            &[Symbol::new(SymbolKind::Force, Vec3::ZERO, Vec3::Z, Vec3::Z)],
            display.radius,
        )
        .len();
        assert_eq!(arrows, one * BEARING_ARROWS as usize, "five arrows");
    }

    #[test]
    fn gravity_is_one_purple_arrow_at_the_centre_of_the_part() {
        let (mut s, _part, display) = project_with_box();
        let study = s.project().studies[0].id;
        s.apply(Command::AddLoad {
            study,
            name: "Gravity 1 g, down".into(),
            target: Target::Body,
            kind: LoadKind::Gravity {
                acceleration: V3::new(0.0, 0.0, -simplesim_core::STANDARD_GRAVITY.z.abs()),
            },
        })
        .unwrap();
        let project = s.project();
        let syms = symbols_for(project, &project.studies[0], _part, &display);
        assert_eq!(syms.len(), 1);
        assert_eq!(syms[0].kind, SymbolKind::Gravity);
        assert_eq!(syms[0].anchor, display.center);
        assert_eq!(syms[0].direction, Vec3::new(0.0, 0.0, -1.0));
        let verts = symbol_vertices(&syms, display.radius);
        assert!(verts.iter().any(|v| v.tint[..3] == GRAVITY_COLOR));
        assert!(verts.iter().all(|v| v.pos.iter().all(|c| c.is_finite())));
    }

    #[test]
    fn a_roller_gets_its_own_blue_symbol() {
        let (mut s, part, display) = project_with_box();
        let study = s.project().studies[0].id;
        s.apply(Command::AddFixture {
            study,
            name: "Roller 1".into(),
            target: Target::Faces {
                part,
                faces: vec![FaceId(1)],
            },
            kind: FixtureKind::Roller,
        })
        .unwrap();
        let project = s.project();
        let syms = symbols_for(project, &project.studies[0], part, &display);
        assert_eq!(syms.len(), 1);
        assert_eq!(syms[0].kind, SymbolKind::Roller);
        let verts = symbol_vertices(&syms, display.radius);
        assert!(verts.iter().any(|v| v.tint[..3] == ROLLER_COLOR));
        assert!(verts.iter().all(|v| v.tint[..3] != FIXTURE_COLOR));
    }

    #[test]
    fn suppressed_and_other_part_items_have_no_symbol() {
        let (mut s, part, display) = project_with_box();
        let study = s.project().studies[0].id;
        let created = s
            .apply(Command::AddFixture {
                study,
                name: "Fixed".into(),
                target: Target::Faces {
                    part,
                    faces: vec![FaceId(1)],
                },
                kind: FixtureKind::Fixed,
            })
            .unwrap();
        let project = s.project();
        assert_eq!(
            symbols_for(project, &project.studies[0], PartId(9999), &display).len(),
            0
        );
        s.apply(Command::SetSuppressed {
            id: created.created[0],
            suppressed: true,
        })
        .unwrap();
        let project = s.project();
        assert!(symbols_for(project, &project.studies[0], part, &display).is_empty());
    }

    #[test]
    fn a_movement_and_a_force_along_a_coordinate_system_are_drawn_along_its_axes() {
        use simplesim_core::coords::CsDefinition;
        let (mut s, part, display) = project_with_box();
        s.apply(Command::AddCoordinateSystem {
            name: "Turned".into(),
            definition: CsDefinition::Typed {
                origin: V3::new(0.0, 0.0, 0.0),
                angles_deg: [0.0, 0.0, 90.0],
            },
        })
        .unwrap();
        let system = s.project().coordinate_systems[0].id;
        let study = s.project().studies[0].id;
        let on = Target::Faces {
            part,
            faces: vec![FaceId(2)],
        };
        s.apply(Command::AddFixture {
            study,
            name: "Along".into(),
            target: on.clone(),
            kind: FixtureKind::Displacement {
                x: Some(0.5),
                y: None,
                z: None,
                system: Some(system),
            },
        })
        .unwrap();
        s.apply(Command::AddLoad {
            study,
            name: "Push".into(),
            target: on,
            kind: LoadKind::Force {
                direction: ForceDirection::Vector {
                    force: V3::new(10.0, 0.0, 0.0),
                    system: Some(system),
                },
                distribution: simplesim_core::ForceDistribution::Total,
            },
        })
        .unwrap();
        let syms = symbols_for(s.project(), &s.project().studies[0], part, &display);
        // The system's X is the global Y: both arrows point along +Y.
        let movement = syms
            .iter()
            .find(|x| x.kind == SymbolKind::Displacement)
            .unwrap();
        assert!(
            (movement.direction - Vec3::Y).length() < 1e-6,
            "{:?}",
            movement.direction
        );
        let force = syms.iter().find(|x| x.kind == SymbolKind::Force).unwrap();
        assert!(
            (force.direction - Vec3::Y).length() < 1e-6,
            "{:?}",
            force.direction
        );
    }

    #[test]
    fn a_triad_axis_is_an_arrow_from_the_origin_with_its_label_at_the_tip() {
        let mut axis = Symbol::new(
            SymbolKind::CoordinateAxis,
            Vec3::new(1.0, 2.0, 3.0),
            Vec3::X,
            Vec3::X,
        );
        axis.color = Some([0.1, 0.2, 0.3]);
        axis.label = Some("X".into());
        let verts = symbol_vertices(&[axis.clone()], 10.0);
        assert!(!verts.is_empty() && verts.len().is_multiple_of(3));
        assert!(verts.iter().all(|v| v.tint[..3] == [0.1, 0.2, 0.3]));
        // The arrow starts at the origin and runs along +X, never behind it.
        assert!(verts.iter().all(|v| v.pos[0] >= 1.0 - 1e-4));
        let reach = verts.iter().map(|v| v.pos[0]).fold(f32::MIN, f32::max);
        assert!(reach > 1.0 + 0.5 * 10.0 * 0.35, "{reach}");
        assert!(label_position(&axis, 3.5).x > reach - 1e-3);
    }
}

#[cfg(test)]
mod direction_tests {
    use super::*;

    #[test]
    fn a_material_direction_arrow_has_triangles_and_reaches_out_of_the_part() {
        let mut s = Symbol::new(SymbolKind::MaterialDirection, Vec3::ZERO, Vec3::X, Vec3::X);
        s.color = Some([1.0, 0.0, 0.0]);
        let size = 10.0;
        let verts = symbol_vertices(&[s], size);
        assert!(!verts.is_empty());
        let far = verts.iter().map(|v| v.pos[0]).fold(f32::MIN, f32::max);
        // The head tip stands beyond the part's bounding sphere.
        assert!(far > size, "{far}");
    }
}

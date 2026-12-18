//! Fixture and load symbols: small green cones on fixed faces, blue cones on roller faces,
//! red arrows for forces, red arrows normal to the face for pressure and one purple arrow
//! at the centre for gravity. Drawn as 3D shapes at the face centres, sized from the part's
//! bounding box.

use glam::Vec3;
use simplesim_core::{
    FaceId, FixtureKind, ForceDirection, LoadKind, PartId, Project, Study, Target,
};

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
}

/// One symbol to draw.
#[derive(Debug, Clone, Copy, PartialEq)]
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

/// All symbols for the study's fixtures and loads on the shown part. Suppressed items are
/// left out, as is torque (it has no face to draw on). Gravity is drawn once, at the centre
/// of the part.
pub fn symbols_for(
    project: &Project,
    study: &Study,
    part: PartId,
    display: &PartDisplay,
) -> Vec<Symbol> {
    let mut out = Vec::new();
    if let Some(cell) = project.fixture_cell(study.fixture_cell) {
        for fixture in cell.fixtures.iter().filter(|f| !f.suppressed) {
            // Rollers get their own colour; the other kinds share the fixed-support cone.
            let kind = match fixture.kind {
                FixtureKind::Roller => SymbolKind::Roller,
                _ => SymbolKind::Fixture,
            };
            for face in target_faces(project, &fixture.target, part) {
                if let Some((anchor, normal)) = anchor_on_face(project, part, face, display) {
                    out.push(Symbol {
                        kind,
                        anchor,
                        direction: normal,
                        normal,
                    });
                }
            }
        }
    }
    if let Some(cell) = project.load_cell(study.load_cell) {
        for load in cell.loads.iter().filter(|l| !l.suppressed) {
            if let (Target::Body, LoadKind::Gravity { acceleration }) = (&load.target, &load.kind) {
                let direction = Vec3::new(
                    acceleration.x as f32,
                    acceleration.y as f32,
                    acceleration.z as f32,
                )
                .normalize_or_zero();
                if direction != Vec3::ZERO {
                    out.push(Symbol {
                        kind: SymbolKind::Gravity,
                        anchor: display.center,
                        direction,
                        normal: direction,
                    });
                }
                continue;
            }
            for face in target_faces(project, &load.target, part) {
                let Some((anchor, normal)) = anchor_on_face(project, part, face, display) else {
                    continue;
                };
                let (kind, direction) = match &load.kind {
                    LoadKind::Force {
                        direction: ForceDirection::Vector { force },
                        ..
                    } => (
                        SymbolKind::Force,
                        Vec3::new(force.x as f32, force.y as f32, force.z as f32),
                    ),
                    // Positive pushes into the face: against the outward normal.
                    LoadKind::Force {
                        direction: ForceDirection::Normal { magnitude },
                        ..
                    } => (SymbolKind::Force, -normal * magnitude.signum() as f32),
                    LoadKind::Pressure { value } => {
                        (SymbolKind::Pressure, -normal * value.signum() as f32)
                    }
                    _ => continue,
                };
                let direction = direction.normalize_or_zero();
                if direction != Vec3::ZERO {
                    out.push(Symbol {
                        kind,
                        anchor,
                        direction,
                        normal,
                    });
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

/// Triangles for all symbols. `size` is the part's bounding-sphere radius (mm); symbols
/// are sized from it so they look the same on a small and a large part.
pub fn symbol_vertices(symbols: &[Symbol], size: f32) -> Vec<Vertex> {
    let length = size * 0.35;
    let mut out = Vec::new();
    for s in symbols {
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
            SymbolKind::Force | SymbolKind::Pressure => {
                // The arrow always touches the face: it arrives at the face when it
                // points into the part, and leaves from it when it points out.
                if s.direction.dot(s.normal) <= 0.0 {
                    arrow(&mut out, s.anchor, s.direction, length, LOAD_COLOR);
                } else {
                    arrow(
                        &mut out,
                        s.anchor + s.direction * length,
                        s.direction,
                        length,
                        LOAD_COLOR,
                    );
                }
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
            .collect();
        let mut s = Session::new(Project::new("t"));
        let created = s
            .apply(Command::AddPart {
                name: "Box".into(),
                step: StepFile::new("box.step", b"x".to_vec()),
                faces,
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
            kind: LoadKind::Pressure { value: 2.0 },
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
}

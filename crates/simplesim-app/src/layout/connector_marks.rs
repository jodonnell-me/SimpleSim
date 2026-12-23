//! Connectors drawn over the 3D view (0.9.4): a bolt as a shank with head and nut, a pin as
//! a rod, a spring as a zigzag, a rigid link as a dashed line. They are drawn on top of the
//! parts, like the lines of a split, and follow the exploded view. A connector with a
//! hidden part is not drawn.

use egui::{Color32, Painter, Pos2, Rect, Stroke, Vec2, vec2};
use glam::Vec3;
use simplesim_core::assembly::{ConnectorKind, bolt_place, spring_direction, target_centre};
use simplesim_core::{PartId, Project, Study, Target};

use crate::app::SimpleSimApp;
use crate::measure::overlay::Projector;

const COLOUR: Color32 = Color32::from_rgb(130, 70, 180);

fn vec3(v: simplesim_core::Vec3) -> Vec3 {
    Vec3::new(v.x as f32, v.y as f32, v.z as f32)
}

/// What is drawn of one connector: its points in the model (mm).
#[derive(Debug, Clone, PartialEq)]
pub struct Mark {
    /// Its name.
    pub name: String,
    /// The line it is drawn along: two or more points.
    pub points: Vec<Vec3>,
    kind: Style,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Style {
    Bolt { head: f32 },
    Pin,
    Spring,
    Link,
}

/// The marks of the study's connectors. `offset` gives how far a part is drawn from its
/// place, or `None` when it is not drawn.
pub fn marks(
    project: &Project,
    study: &Study,
    offset: &dyn Fn(PartId) -> Option<Vec3>,
) -> Vec<Mark> {
    let middle = |t: &Target| {
        let part = project.target_part(t)?;
        Some(vec3(target_centre(project, t)?) + offset(part)?)
    };
    let mut out = Vec::new();
    for c in study.assembly.connectors.iter().filter(|c| !c.suppressed) {
        let mark = match &c.kind {
            ConnectorKind::Bolt(b) => {
                let parts: Vec<PartId> = c
                    .kind
                    .targets()
                    .into_iter()
                    .filter_map(|t| project.target_part(t))
                    .collect();
                let Ok(place) = bolt_place(project, b) else {
                    continue;
                };
                let [head, end] = parts[..] else {
                    continue;
                };
                let (Some(a), Some(z)) = (offset(head), offset(end)) else {
                    continue;
                };
                Some((
                    vec![vec3(place.head) + a, vec3(place.end) + z],
                    Style::Bolt {
                        head: b.size.head_diameter() as f32 / 2.0,
                    },
                ))
            }
            ConnectorKind::Pin(p) => {
                let points: Option<Vec<Vec3>> = p.holes.iter().map(middle).collect();
                points.map(|x| (x, Style::Pin))
            }
            ConnectorKind::RigidLink(l) => middle(&l.a)
                .zip(middle(&l.b))
                .map(|(a, b)| (vec![a, b], Style::Link)),
            ConnectorKind::Spring(s) => middle(&s.a).and_then(|a| {
                let b = match &s.b {
                    Some(t) => middle(t)?,
                    None => {
                        let d = vec3(spring_direction(project, s).ok()?);
                        let size = project
                            .target_faces(&s.a)
                            .iter()
                            .map(|f| f.area)
                            .sum::<f64>()
                            .sqrt() as f32;
                        a + d * size.max(1.0)
                    }
                };
                Some((vec![a, b], Style::Spring))
            }),
        };
        if let Some((points, kind)) = mark {
            out.push(Mark {
                name: c.name.clone(),
                points,
                kind,
            });
        }
    }
    out
}

fn zigzag(a: Pos2, b: Pos2) -> Vec<Pos2> {
    let along = b - a;
    let side = vec2(-along.y, along.x).normalized() * 7.0;
    let mut out = vec![a];
    for i in 1..12 {
        let t = i as f32 / 12.0;
        let sign: f32 = if i % 2 == 0 { -1.0 } else { 1.0 };
        let shift: Vec2 = if i == 1 || i == 11 {
            Vec2::ZERO
        } else {
            side * sign
        };
        out.push(a + along * t + shift);
    }
    out.push(b);
    out
}

fn draw_mark(painter: &Painter, proj: &Projector, mark: &Mark) {
    let screen: Vec<Pos2> = (mark.points.iter())
        .filter_map(|p| proj.project(*p).map(|x| x.0))
        .collect();
    let (Some(first), Some(last)) = (screen.first().copied(), screen.last().copied()) else {
        return;
    };
    match mark.kind {
        Style::Spring => {
            painter.add(egui::Shape::line(
                zigzag(first, last),
                Stroke::new(2.5, COLOUR),
            ));
        }
        Style::Link => {
            painter.extend(egui::Shape::dashed_line(
                &screen,
                Stroke::new(3.0, COLOUR),
                8.0,
                5.0,
            ));
        }
        Style::Pin => {
            painter.add(egui::Shape::line(screen.clone(), Stroke::new(5.0, COLOUR)));
        }
        Style::Bolt { head } => {
            painter.add(egui::Shape::line(screen.clone(), Stroke::new(4.0, COLOUR)));
            // Head and nut as bars across the shank, as wide as they are in the model.
            let (a, b) = (mark.points[0], mark.points[mark.points.len() - 1]);
            let axis = (b - a).normalize_or_zero();
            let across = axis.any_orthonormal_vector() * head;
            let other = axis.cross(across);
            for at in [a, b] {
                let circle: Vec<Pos2> = (0..=32)
                    .filter_map(|i| {
                        let t = i as f32 / 32.0 * std::f32::consts::TAU;
                        proj.project(at + across * t.cos() + other * t.sin())
                            .map(|x| x.0)
                    })
                    .collect();
                painter.add(egui::Shape::line(circle, Stroke::new(2.5, COLOUR)));
            }
        }
    }
    for p in [first, last] {
        painter.circle_filled(p, 3.5, COLOUR);
    }
    // On a plate of its own, so that the name can be read over the part.
    let text = painter.layout_no_wrap(mark.name.clone(), egui::FontId::proportional(12.0), COLOUR);
    let at = last + vec2(12.0, 14.0);
    let plate = Rect::from_min_size(at, text.size()).expand(2.0);
    painter.rect_filled(
        plate,
        0.0,
        Color32::from_rgba_unmultiplied(255, 255, 255, 220),
    );
    painter.galley(at, text, COLOUR);
}

/// Draws the connectors of the active study over `area`.
pub fn show(app: &SimpleSimApp, ui: &egui::Ui, area: Rect) {
    let Some(study) = app.doc.active_study().filter(|s| !s.dimension.is_2d()) else {
        return;
    };
    if app.view.showing_results() || app.view.flat || app.setup.choose_bodies.is_some() {
        return;
    }
    let offset = |part: PartId| match &app.view.assembly {
        Some(scene) => scene.part(part).map(|p| p.offset),
        None => study.has_part(part).then_some(Vec3::ZERO),
    };
    let proj = Projector::new(
        &app.view.camera,
        area,
        area.width() / area.height().max(1.0),
    );
    let painter = ui.painter_at(area);
    for mark in marks(app.doc.project(), study, &offset) {
        draw_mark(&painter, &proj, &mark);
    }
}

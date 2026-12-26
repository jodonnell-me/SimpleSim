//! Holes in sheets for bolts and pins (issue #368): where the middle of the sheet is at a round
//! edge, and what a connector cannot do on a part calculated as a shell.
//!
//! A sheet has no wall round its hole, so the hole is given by its round edge. What is calculated
//! is the middle of the sheet, which can be half the thickness away from the CAD face
//! ([`crate::shell::SurfacePosition`]). The head of a bolt sits on the outside of the sheet, half
//! the thickness beyond the middle.

use crate::assembly::{BoltEnd, Connector, ConnectorKind, GAP_LIMIT_MIN};
use crate::geom::Vec3;
use crate::ids::FaceId;
use crate::model::{EdgeCircle, Face, FaceKind, Project, Target};

/// Largest sine of the angle between the axis of a hole and the normal of its sheet.
const SQUARE: f64 = 1e-3;

/// The sheet round a round edge.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SheetHole {
    /// The face it is in.
    pub face: FaceId,
    /// The place on the axis of the hole in the middle of the sheet (mm).
    pub middle: Vec3,
    /// Thickness of the sheet (mm); 0 while it is not known.
    pub thickness: f64,
    /// False when several faces of different sheets lie in the plane of the edge. The CAD data
    /// does not say which one has the edge; the nearest is taken, and the mesh decides.
    pub sure: bool,
}

/// Whether a target is on a part calculated as a shell.
pub(crate) fn on_sheet(p: &Project, t: &Target) -> bool {
    p.target_part(t).is_some_and(|id| p.is_shell(id))
}

/// The sheet round a hole of a shell, from the plane of its round edge. `None` for a solid, and
/// when no flat face of the shell lies in that plane.
pub fn sheet_hole(p: &Project, t: &Target, circle: &EdgeCircle) -> Option<SheetHole> {
    let part = p.part(p.target_part(t)?)?;
    let shell = part.shell.as_ref()?;
    let axis = circle.normal.normalized()?;
    let mut found: Vec<(&Face, Vec3, f64)> = Vec::new();
    for own in &shell.faces {
        let Some(face) = part.faces.iter().find(|f| f.id == own.face) else {
            continue;
        };
        let Some(n) = face.normal.filter(|_| face.kind == FaceKind::Plane) else {
            continue;
        };
        let level = face.centroid.minus(circle.centre).dot(n).abs() < GAP_LIMIT_MIN;
        if level && n.cross(axis).length() < SQUARE {
            let t = own.thickness().unwrap_or(0.0);
            let by = shell.position(own).middle_offset(t);
            let c = circle.centre;
            let middle = Vec3::new(c.x + by * n.x, c.y + by * n.y, c.z + by * n.z);
            found.push((face, middle, t));
        }
    }
    let far = |f: &Face| f.centroid.minus(circle.centre).length();
    let nearest = (found.iter()).min_by(|a, b| far(a.0).total_cmp(&far(b.0)))?;
    let same = |x: &(&Face, Vec3, f64)| {
        x.1.minus(nearest.1).length() < GAP_LIMIT_MIN && (x.2 - nearest.2).abs() < GAP_LIMIT_MIN
    };
    Some(SheetHole {
        face: nearest.0.id,
        middle: nearest.1,
        thickness: nearest.2,
        sure: found.iter().all(same),
    })
}

/// Why a connector cannot be on the sheets it is on, as a sentence without its name.
pub(crate) fn sheet_problem(p: &Project, kind: &ConnectorKind) -> Option<String> {
    let faces = |t: &Target| !matches!(t, Target::PartEdges { .. });
    match kind {
        ConnectorKind::Pin(pin) if pin.holes.iter().any(|t| faces(t) && on_sheet(p, t)) => Some(
            "in a part calculated as a shell a pin goes through a hole in a flat sheet, given by \
             its round edge. Pick the round edge; if the sheet is rolled round the pin, \
             calculate the part as a solid"
                .into(),
        ),
        ConnectorKind::Bolt(b) => match &b.end {
            BoltEnd::Thread { hole } if on_sheet(p, hole) => Some(
                "a part calculated as a shell has no wall for a thread. Pick the round edge of \
                 the hole as the edge under a nut (also for a nut that is pressed or welded in), \
                 or calculate the part as a solid"
                    .into(),
            ),
            _ => None,
        },
        _ => None,
    }
}

/// Pins and bolts through round edges of a shell with no flat sheet round them, which stop a run.
pub(crate) fn not_flat(p: &Project, c: &Connector) -> Option<String> {
    if !matches!(c.kind, ConnectorKind::Pin(_) | ConnectorKind::Bolt(_)) {
        return None;
    }
    let bent = |t: &&Target| {
        let circle = crate::bolt_holes::circle_of(p, t).filter(|_| on_sheet(p, t));
        circle.is_some_and(|(_, circle)| sheet_hole(p, t, &circle).is_none())
    };
    c.kind.targets().into_iter().find(bent).map(|t| {
        format!(
            "Connector '{}': the sheet of part '{}' is not flat round the picked edge, or not \
             square to the hole. A pin or bolt needs a flat sheet; calculate the part as a solid.",
            c.name,
            p.target_part(t)
                .map_or_else(String::new, |id| p.part_name(id)),
        )
    })
}

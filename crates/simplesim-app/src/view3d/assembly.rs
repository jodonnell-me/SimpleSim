//! Several parts on screen (0.9.4): which are shown, hidden or see-through, how far the
//! exploded view moves them apart, and picking and drawing them all.
//!
//! Everything here is for the screen only. Nothing in it changes the project, its results
//! or a part's place.

use std::collections::BTreeSet;
use std::sync::Arc;

use glam::Vec3;
use simplesim_core::{FaceId, PartId};

use super::scene::{Hit, LineVertex, PartDisplay, SELECTED_TINT, Vertex};
use super::slice::SectionPlane;

/// How far the exploded view goes with the slider at its end: every part moves away from
/// the middle by this much times its own distance from the middle.
pub const EXPLODE_REACH: f32 = 1.5;

/// What the user chose to see of the parts. Per session, never saved and not a command
/// (`docs/UI.md`, 0.9.4: "View only: a hidden part is still calculated").
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PartsView {
    /// Parts that are not drawn and cannot be picked.
    pub hidden: BTreeSet<PartId>,
    /// Parts drawn see-through.
    pub see_through: BTreeSet<PartId>,
    /// The exploded view slider, 0 (as built) to 1.
    pub explode: f32,
}

impl PartsView {
    /// Hides `part`.
    pub fn hide(&mut self, part: PartId) {
        self.hidden.insert(part);
    }

    /// Hides `part`, or shows it again.
    pub fn toggle_hidden(&mut self, part: PartId) {
        if !self.hidden.remove(&part) {
            self.hidden.insert(part);
        }
    }

    /// Makes `part` see-through, or solid again. A hidden part is shown.
    pub fn toggle_see_through(&mut self, part: PartId) {
        if self.hidden.remove(&part) || !self.see_through.remove(&part) {
            self.see_through.insert(part);
        }
    }

    /// Hides every part of `all` except `part`.
    pub fn show_only(&mut self, part: PartId, all: &[PartId]) {
        self.hidden = all.iter().copied().filter(|p| *p != part).collect();
        self.see_through.remove(&part);
    }

    /// Shows every part, solid.
    pub fn show_all(&mut self) {
        self.hidden.clear();
        self.see_through.clear();
    }

    /// How many of `parts` are hidden.
    pub fn hidden_count(&self, parts: &[PartId]) -> usize {
        parts.iter().filter(|p| self.hidden.contains(p)).count()
    }
}

/// How far each part is moved from its place for the exploded view. `boxes` are the parts'
/// lowest and highest corners (mm); the middle is that of the box round them all, and a
/// part moves away from it along the line to the middle of its own box.
pub fn explode_offsets(boxes: &[(Vec3, Vec3)], amount: f32) -> Vec<Vec3> {
    let (lo, hi) = union(boxes.iter().copied()).unwrap_or_default();
    let middle = (lo + hi) * 0.5;
    let far = amount.clamp(0.0, 1.0) * EXPLODE_REACH;
    boxes
        .iter()
        .map(|(a, b)| ((*a + *b) * 0.5 - middle) * far)
        .collect()
}

fn union(boxes: impl Iterator<Item = (Vec3, Vec3)>) -> Option<(Vec3, Vec3)> {
    boxes.reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)))
}

/// One part as drawn.
#[derive(Debug, Clone)]
pub struct ScenePart {
    /// Which part.
    pub id: PartId,
    /// Its drawing, at its place in the project.
    pub display: Arc<PartDisplay>,
    /// How far the exploded view moves it (mm).
    pub offset: Vec3,
    /// Drawn see-through.
    pub see_through: bool,
}

/// The parts drawn in place of a single part. Hidden parts are not in it.
#[derive(Debug, Clone, Default)]
pub struct AssemblyScene {
    /// The shown parts.
    pub parts: Vec<ScenePart>,
    /// All parts of the study, hidden ones included.
    pub all: Vec<PartId>,
}

/// What decides the vertex buffers of a scene.
pub(crate) type SceneSignature = Vec<(PartId, usize, [u32; 3], bool)>;

/// The part colour of the shader, for a see-through part without a mark.
const PART_RGB: [f32; 3] = [0.72, 0.74, 0.78];
/// Tint strength of a see-through triangle: above 1.5 the shader leaves every second pixel
/// out (as for the ghost of a clipped part), and at this value it draws no cut face.
const SEE_THROUGH: f32 = 2.5;
/// Colour of a part selected as a whole.
const LIT_TINT: [f32; 4] = [0.10, 0.38, 0.95, 0.45];

impl ScenePart {
    fn see_tint(&self, tint: [f32; 4]) -> [f32; 4] {
        if !self.see_through {
            return tint;
        }
        let a = tint[3].clamp(0.0, 1.0);
        let mix = |k: usize| PART_RGB[k] * (1.0 - a) + tint[k] * a;
        [mix(0), mix(1), mix(2), SEE_THROUGH]
    }
}

/// How the faces of the scene are marked.
pub(crate) struct Marks<'a> {
    /// The part that `selected`, `hover`, `hidden_faces` and the preview belong to.
    pub face_part: Option<PartId>,
    /// The part the cursor is over.
    pub hover: Option<(PartId, FaceId)>,
    /// Selected faces of `face_part`.
    pub selected: &'a BTreeSet<FaceId>,
    /// Selected faces of other parts.
    pub extra: &'a BTreeSet<(PartId, FaceId)>,
    /// Faces of `face_part` hidden while picking (Alt-click).
    pub hidden_faces: &'a BTreeSet<FaceId>,
    /// A part selected as a whole.
    pub lit: Option<PartId>,
    /// The colour preview of a load formula, on `face_part`.
    pub preview: Option<&'a super::preview::LoadPreview>,
}

impl AssemblyScene {
    /// Lowest and highest corner of what is drawn.
    pub fn bounds(&self) -> Option<(Vec3, Vec3)> {
        union(self.parts.iter().filter_map(|p| {
            p.display
                .bounding_box()
                .map(|(lo, hi)| (lo + p.offset, hi + p.offset))
        }))
    }

    /// Centre and radius of what is drawn, for the camera fit.
    pub fn sphere(&self) -> Option<(Vec3, f32)> {
        self.bounds()
            .map(|(lo, hi)| ((lo + hi) * 0.5, ((hi - lo).length() * 0.5).max(1e-6)))
    }

    /// The radius of the largest shown part (symbols are sized by it).
    pub fn symbol_size(&self) -> f32 {
        self.parts
            .iter()
            .map(|p| p.display.radius)
            .fold(0.0, f32::max)
    }

    /// The shown part with this id.
    pub fn part(&self, id: PartId) -> Option<&ScenePart> {
        self.parts.iter().find(|p| p.id == id)
    }

    /// The nearest face hit by a ray over all shown parts, and whose it is. Faces in
    /// `hidden_faces` of `face_part` cannot be hit.
    pub fn pick(
        &self,
        origin: Vec3,
        dir: Vec3,
        clip: Option<&SectionPlane>,
        face_part: Option<PartId>,
        hidden_faces: &BTreeSet<FaceId>,
    ) -> Option<(PartId, Hit, FaceId)> {
        let none = BTreeSet::new();
        self.parts
            .iter()
            .filter_map(|p| {
                let hidden = if face_part == Some(p.id) {
                    hidden_faces
                } else {
                    &none
                };
                // The ray is moved instead of the part; the plane moves with it.
                let plane = clip.map(|c| SectionPlane {
                    offset: c.offset - p.offset[c.axis.index()],
                    ..*c
                });
                let (hit, face) =
                    p.display
                        .pick_filtered(origin - p.offset, dir, plane.as_ref(), hidden)?;
                Some((p.id, hit, face))
            })
            .min_by(|a, b| a.1.dist.total_cmp(&b.1.dist))
    }

    pub(crate) fn signature(&self) -> SceneSignature {
        self.parts
            .iter()
            .map(|p| {
                (
                    p.id,
                    Arc::as_ptr(&p.display.mesh) as usize,
                    p.offset.to_array().map(f32::to_bits),
                    p.see_through,
                )
            })
            .collect()
    }

    /// Triangles of all shown parts, marked.
    pub(crate) fn vertices(&self, marks: &Marks<'_>) -> Vec<Vertex> {
        let none = BTreeSet::new();
        let mut out = Vec::new();
        for part in &self.parts {
            let own = marks.face_part == Some(part.id);
            let hidden = if own { marks.hidden_faces } else { &none };
            let mut tris = part.display.vertices_at(
                |f, pos| {
                    let tint = match marks.preview.filter(|p| own && p.faces.contains(&f)) {
                        Some(p) => p.tint_at(pos),
                        None if (own && marks.selected.contains(&f))
                            || marks.extra.contains(&(part.id, f)) =>
                        {
                            SELECTED_TINT
                        }
                        None if marks.hover == Some((part.id, f)) => super::scene::HOVER_TINT,
                        None if marks.lit == Some(part.id) => LIT_TINT,
                        None => super::scene::NO_TINT,
                    };
                    part.see_tint(tint)
                },
                hidden,
            );
            shift(tris.iter_mut().map(|v| &mut v.pos), part.offset);
            out.append(&mut tris);
        }
        out
    }

    /// CAD edges of all shown parts.
    pub(crate) fn edge_vertices(&self) -> Vec<LineVertex> {
        let mut out = Vec::new();
        for part in &self.parts {
            let mut lines = part.display.edge_vertices();
            shift(lines.iter_mut().map(|v| &mut v.pos), part.offset);
            out.append(&mut lines);
        }
        out
    }
}

fn shift<'a>(positions: impl Iterator<Item = &'a mut [f32; 3]>, by: Vec3) {
    for p in positions {
        *p = (Vec3::from_array(*p) + by).to_array();
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::view3d::scene::test_data::box_display;

    fn two() -> AssemblyScene {
        let display = Arc::new(PartDisplay::new(Arc::new(box_display())));
        AssemblyScene {
            parts: [(1, 0.0), (2, 100.0)]
                .map(|(id, x)| ScenePart {
                    id: PartId(id),
                    display: Arc::clone(&display),
                    offset: Vec3::new(x, 0.0, 0.0),
                    see_through: false,
                })
                .to_vec(),
            all: vec![PartId(1), PartId(2)],
        }
    }

    #[test]
    fn a_pick_names_the_part_and_the_face_although_face_numbers_repeat() {
        let scene = two();
        let none = BTreeSet::new();
        // The box of the test data is 10 x 20 x 30 from the origin: straight down on each.
        let down = Vec3::new(0.0, 0.0, -1.0);
        let at = |x: f32| scene.pick(Vec3::new(x, 10.0, 100.0), down, None, None, &none);
        let (a, b) = (at(5.0).unwrap(), at(105.0).unwrap());
        assert_eq!((a.0, b.0), (PartId(1), PartId(2)));
        assert_eq!(a.2, b.2, "both are the top face of their own part");
        assert!(at(50.0).is_none());
        // Alt-hidden faces count for one part only.
        let hidden = BTreeSet::from([a.2]);
        let pick = |x: f32| {
            scene.pick(
                Vec3::new(x, 10.0, 100.0),
                down,
                None,
                Some(PartId(1)),
                &hidden,
            )
        };
        assert_ne!(pick(5.0).unwrap().2, a.2);
        assert_eq!(pick(105.0).unwrap().2, a.2);
    }

    #[test]
    fn a_part_that_is_not_in_the_scene_cannot_be_picked() {
        let mut scene = two();
        scene.parts.remove(0);
        let none = BTreeSet::new();
        let hit = scene.pick(
            Vec3::new(5.0, 10.0, 100.0),
            Vec3::new(0.0, 0.0, -1.0),
            None,
            None,
            &none,
        );
        assert!(hit.is_none());
    }

    #[test]
    fn exploding_moves_parts_from_the_middle_and_zero_moves_nothing() {
        let cube = |x: f32| (Vec3::new(x, 0.0, 0.0), Vec3::new(x + 10.0, 10.0, 10.0));
        let boxes = [cube(0.0), cube(10.0)];
        assert_eq!(explode_offsets(&boxes, 0.0), [Vec3::ZERO; 2]);
        let far = explode_offsets(&boxes, 1.0);
        assert_eq!(far[0], Vec3::new(-5.0 * EXPLODE_REACH, 0.0, 0.0));
        assert_eq!(far[1], -far[0]);
    }

    #[test]
    fn show_only_hides_the_others_and_show_all_brings_them_back() {
        let all = [PartId(1), PartId(2), PartId(3)];
        let mut v = PartsView::default();
        v.toggle_see_through(PartId(2));
        v.show_only(PartId(2), &all);
        assert_eq!(v.hidden_count(&all), 2);
        assert!(v.see_through.is_empty());
        v.show_all();
        assert_eq!(v, PartsView::default());
    }
}

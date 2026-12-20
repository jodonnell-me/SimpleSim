//! Face names on the view cube, printed **on the face like a sticker** (`docs/UI.md`,
//! "0.9.1 — owner decisions 2026-12-20", part 4; issue #272).
//!
//! The name is laid out once as ordinary egui text (a galley), and every vertex of its
//! glyph mesh is carried onto the face: galley point `q` (points from the galley's
//! centre, y down) goes to the cube point `n + s·q.x·R − s·q.y·U`, which is then
//! projected like the rest of the cube. `n` is the face's outward normal (its centre on a
//! cube of half size 1), and `R`, `U` are the screen right and up of that face's standard
//! view ([`view_rotation`]), so a name reads upright and centred when the face is looked
//! at straight on, and turns, tilts and shrinks with the face as the cube turns.
//!
//! The cube is drawn with a parallel (orthographic) projection, [`project`] in
//! `view_cube.rs`, which is linear. A linear map of a plane is affine, so the mapping
//! above is the exact projection of a sticker on the face, not an approximation: the
//! glyph quads are drawn as their true projected shapes and never slide over the face.
//!
//! `R × U = n` for every face (they are the columns of a right-handed rotation whose
//! third column is `n`), so seen from outside the cube the sticker is never mirrored;
//! only faces that face the viewer are drawn.
//!
//! **Fading.** With `c = n · (towards the viewer)` (the cosine of the angle between the
//! face normal and the view direction) the name is fully drawn for `c ≥ FADE_FULL`,
//! fades smoothly to nothing between `FADE_FULL` and `FADE_HIDE`, and is hidden for
//! `c ≤ FADE_HIDE` ([`sticker_alpha`]). `FADE_HIDE = 0.15` is the threshold suggested in
//! issue #272 (about 81° from straight on); `FADE_FULL = 0.5` (60°) is our choice.
//!
//! **Size and sharpness.** All six names share one font size, chosen so the widest name
//! ([`FACE_NAMES`]) is [`NAME_WIDTH`] of the face width when seen straight on
//! ([`name_font_size`]). The glyphs are laid out at that size, so egui rasterises them at
//! the final on-screen size for the current pixels-per-point and a face seen straight on
//! maps one galley point to one screen point: crisp, not a small font stretched. A slight
//! second copy shifted sideways ([`EMBOLDEN`]) makes the strokes a little heavier.

use egui::{Color32, FontId, Mesh, Painter, Pos2, Shape, TextureId, Vec2, epaint::Vertex, vec2};
use glam::{Quat, Vec3};

use crate::view_cube::view_rotation;

/// At or below this cosine between face normal and view direction the name is hidden.
pub const FADE_HIDE: f32 = 0.15;
/// At or above this cosine the name is drawn fully opaque.
pub const FADE_FULL: f32 = 0.5;
/// Widest a name may be, in cube units (the face is 2 wide), so it stays on the face.
const MAX_WIDTH: f32 = 1.6;
/// Tallest a name may be, in cube units.
const MAX_HEIGHT: f32 = 0.8;
/// Share of the face width the widest name fills when seen straight on (owner request in
/// the #272 review: about 70–75 %).
pub const NAME_WIDTH: f32 = 0.72;
/// Sideways shift of the second copy that thickens the strokes, as a share of the font
/// size (a "faux bold"; SimpleSim ships no bold font).
pub const EMBOLDEN: f32 = 0.04;
/// The six face names, as `CubePick::label` gives them; the widest sets the font size.
pub const FACE_NAMES: [&str; 6] = ["Top", "Bottom", "Front", "Back", "Left", "Right"];
/// Font size (points) the names are measured at before scaling to [`name_font_size`].
const MEASURE_SIZE: f32 = 20.0;

/// The font size (points) for all face names on a cube of half size `half` points, given
/// `widest` (points), the width of the widest name laid out at `measure` points. Text
/// width grows in proportion to font size, so the widest name ends up `NAME_WIDTH` of the
/// face width (`2·half`) at the returned size.
pub fn name_font_size(widest: f32, measure: f32, half: f32) -> f32 {
    measure * NAME_WIDTH * 2.0 * half / widest.max(1e-3)
}

/// How opaque a face's name is (0 hidden, 1 fully drawn) for `cos`, the cosine between
/// the face's outward normal and the direction towards the viewer. Smooth and
/// non-decreasing in `cos`; 0 for `cos ≤ FADE_HIDE`, 1 for `cos ≥ FADE_FULL`.
pub fn sticker_alpha(cos: f32) -> f32 {
    let t = ((cos - FADE_HIDE) / (FADE_FULL - FADE_HIDE)).clamp(0.0, 1.0);
    // Smoothstep 3t² − 2t³: monotone on [0, 1], flat at both ends.
    t * t * (3.0 - 2.0 * t)
}

/// The face's "right" and "up" on the cube, the screen right and up of its standard view.
pub fn face_axes(normal: Vec3) -> (Vec3, Vec3) {
    let q = view_rotation(normal);
    (q * Vec3::X, q * Vec3::Y)
}

/// Parallel projection of a cube point, the same as `view_cube::project`: points from the
/// cube's centre on screen, y down, for a cube of half size `half` points.
fn project(rot: Quat, p: Vec3, half: f32) -> Vec2 {
    let c = rot.inverse() * p;
    vec2(c.x, -c.y) * half
}

/// The affine map from galley points to screen points for one face's name.
///
/// `screen = origin + ex·q.x + ey·q.y`, with `q` in points from the galley's centre
/// (y down) and the result in points from the cube's centre on screen (y down).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StickerMap {
    /// Where the galley's centre lands (the projected face centre).
    pub origin: Vec2,
    /// Screen image of one galley point to the right.
    pub ex: Vec2,
    /// Screen image of one galley point down.
    pub ey: Vec2,
}

impl StickerMap {
    /// The map for the face with outward unit normal `normal` (an axis direction), camera
    /// rotation `rot`, cube half size `half` points, and `scale` cube units per galley
    /// point.
    pub fn new(rot: Quat, normal: Vec3, half: f32, scale: f32) -> Self {
        let (right, up) = face_axes(normal);
        // The projection is linear, so the images of the axes are enough.
        Self {
            origin: project(rot, normal, half),
            ex: project(rot, right, half) * scale,
            ey: -project(rot, up, half) * scale,
        }
    }

    /// Screen offset of galley offset `q`.
    pub fn apply(&self, q: Vec2) -> Vec2 {
        self.origin + self.ex * q.x + self.ey * q.y
    }
}

/// Cube units per galley point for a name `size` points large, on a cube of half size
/// `half` points: straight on, one galley point is one screen point (the same size the
/// names had before #272), shrunk if needed so the name stays well inside the face.
pub fn sticker_scale(size: Vec2, half: f32) -> f32 {
    let natural = 1.0 / half.max(1.0);
    let fit_w = MAX_WIDTH / size.x.max(1.0);
    let fit_h = MAX_HEIGHT / size.y.max(1.0);
    natural.min(fit_w).min(fit_h)
}

/// Draws `label` as a sticker on the face with outward unit normal `normal`, for a cube
/// centred on `centre`, turned by `rot`, of half size `half` points, in `colour`. Nothing
/// is drawn when the face is (nearly) edge-on or turned away. The font size is shared by
/// all face names ([`name_font_size`]).
pub fn draw_sticker(
    painter: &Painter,
    centre: Pos2,
    rot: Quat,
    half: f32,
    normal: Vec3,
    label: String,
    colour: Color32,
) {
    let alpha = sticker_alpha((rot * Vec3::Z).dot(normal));
    if alpha <= 0.0 {
        return;
    }
    // egui caches laid-out text, so measuring the six names each frame is cheap.
    let widest = FACE_NAMES
        .iter()
        .map(|name| {
            painter
                .layout_no_wrap(
                    (*name).to_string(),
                    FontId::proportional(MEASURE_SIZE),
                    colour,
                )
                .rect
                .width()
        })
        .fold(0.0_f32, f32::max);
    let size = name_font_size(widest, MEASURE_SIZE, half);
    let galley = painter.layout_no_wrap(label, FontId::proportional(size), colour);
    // Glyph UVs in a galley are in texels of the font atlas; the tessellator normally
    // divides by the atlas size, so we do the same. If the atlas grows later in this
    // frame the name may look wrong for that one frame only.
    let [tex_w, tex_h] = painter.fonts(|f| f.font_image_resolution());
    let uv_scale = vec2(1.0 / tex_w.max(1) as f32, 1.0 / tex_h.max(1) as f32);
    let box_centre = galley.rect.center();
    let map = StickerMap::new(rot, normal, half, sticker_scale(galley.rect.size(), half));
    let colour = colour.gamma_multiply(alpha);
    let mut mesh = Mesh::with_texture(TextureId::default());
    for shift in [-0.5 * EMBOLDEN * size, 0.5 * EMBOLDEN * size] {
        for row in &galley.rows {
            let base = mesh.vertices.len() as u32;
            mesh.indices
                .extend(row.visuals.mesh.indices.iter().map(|i| i + base));
            mesh.vertices
                .extend(row.visuals.mesh.vertices.iter().map(|v| {
                    let q = (row.pos + v.pos.to_vec2()) - box_centre + vec2(shift, 0.0);
                    Vertex {
                        pos: centre + map.apply(q),
                        uv: (v.uv.to_vec2() * uv_scale).to_pos2(),
                        color: colour,
                    }
                }));
        }
    }
    painter.add(Shape::mesh(mesh));
}

#[cfg(test)]
mod tests {
    use super::*;

    const HALF: f32 = 56.0;

    fn faces() -> [Vec3; 6] {
        [Vec3::X, -Vec3::X, Vec3::Y, -Vec3::Y, Vec3::Z, -Vec3::Z]
    }

    /// A spread of camera rotations: turns about Z, tilts, and some roll.
    fn rotations() -> Vec<Quat> {
        let mut out = Vec::new();
        for i in 0..12 {
            for j in 0..7 {
                for k in 0..3 {
                    let yaw = i as f32 * 0.53;
                    let tilt = -1.4 + j as f32 * 0.47;
                    let roll = k as f32 * 0.9;
                    out.push(
                        (Quat::from_rotation_z(yaw)
                            * Quat::from_rotation_x(tilt)
                            * Quat::from_rotation_z(roll))
                        .normalize(),
                    );
                }
            }
        }
        out
    }

    fn cross(a: Vec2, b: Vec2) -> f32 {
        a.x * b.y - a.y * b.x
    }

    /// The face's four corners on screen, in order around the face.
    fn face_quad(rot: Quat, n: Vec3) -> [Vec2; 4] {
        let (r, u) = face_axes(n);
        [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]
            .map(|(a, b)| project(rot, n + r * a + u * b, HALF))
    }

    fn inside_convex(p: Vec2, quad: &[Vec2; 4]) -> bool {
        let signs: Vec<f32> = (0..4)
            .map(|i| cross(quad[(i + 1) % 4] - quad[i], p - quad[i]))
            .collect();
        signs.iter().all(|s| *s >= -1e-3) || signs.iter().all(|s| *s <= 1e-3)
    }

    #[test]
    fn face_names_match_the_cube_labels() {
        use crate::view_cube::{CubePick, PickKind};
        let mut labels: Vec<String> = CubePick::all()
            .into_iter()
            .filter(|p| p.kind() == PickKind::Face)
            .map(|p| p.label())
            .collect();
        let mut names: Vec<String> = FACE_NAMES.iter().map(|n| n.to_string()).collect();
        labels.sort();
        names.sort();
        assert_eq!(labels, names);
    }

    #[test]
    fn the_widest_name_fills_about_three_quarters_of_the_face_and_fits() {
        // Roughly Roboto: "Bottom" is about 3.2 em wide and a row about 1.2 em tall.
        for half in [26.0_f32, 56.0] {
            let measure = 20.0;
            let widest = 3.2 * measure;
            let size = name_font_size(widest, measure, half);
            let width = widest * size / measure;
            let height = 1.2 * size;
            // Face-on, one galley point is one screen point (natural scale).
            let scale = sticker_scale(vec2(width, height), half);
            assert!(
                (scale - 1.0 / half).abs() < 1e-6,
                "half {half}: scale {scale}"
            );
            let share = width * scale / 2.0;
            assert!(
                (share - NAME_WIDTH).abs() < 1e-4,
                "half {half}: share {share}"
            );
            assert!((0.70..=0.75).contains(&share));
            assert!(height * scale <= MAX_HEIGHT);
        }
    }

    #[test]
    fn face_axes_are_right_handed_with_the_normal() {
        for n in faces() {
            let (r, u) = face_axes(n);
            assert!((r.cross(u) - n).length() < 1e-5, "{n:?}");
            assert!(r.dot(n).abs() < 1e-6 && u.dot(n).abs() < 1e-6);
        }
    }

    #[test]
    fn name_corners_lie_inside_the_projected_face() {
        // A long name ("Bottom" at the largest font) and a short one.
        for size in [
            vec2(38.0, 13.0),
            vec2(20.0, 13.0),
            vec2(200.0, 40.0),
            // The widest name at its real size on this cube, with the faux-bold shift.
            vec2(NAME_WIDTH * 2.0 * HALF + 2.0, 0.5 * HALF),
        ] {
            let scale = sticker_scale(size, HALF);
            let h = size * 0.5;
            let corners = [
                vec2(-h.x, -h.y),
                vec2(h.x, -h.y),
                vec2(h.x, h.y),
                vec2(-h.x, h.y),
            ];
            for rot in rotations() {
                for n in faces() {
                    if (rot * Vec3::Z).dot(n) <= FADE_HIDE {
                        continue;
                    }
                    let map = StickerMap::new(rot, n, HALF, scale);
                    let quad = face_quad(rot, n);
                    for c in corners {
                        assert!(
                            inside_convex(map.apply(c), &quad),
                            "corner {c:?} of a {size:?} name is off face {n:?}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn front_view_name_is_upright_centred_and_natural_size() {
        let front = -Vec3::Y;
        let rot = view_rotation(front);
        let scale = sticker_scale(vec2(30.0, 13.0), HALF);
        let map = StickerMap::new(rot, front, HALF, scale);
        assert!(map.origin.length() < 1e-4, "centred: {:?}", map.origin);
        assert!((map.ex - vec2(1.0, 0.0)).length() < 1e-4, "ex {:?}", map.ex);
        assert!((map.ey - vec2(0.0, 1.0)).length() < 1e-4, "ey {:?}", map.ey);
    }

    #[test]
    fn every_face_reads_upright_in_its_own_standard_view() {
        for n in faces() {
            let map = StickerMap::new(view_rotation(n), n, HALF, 1.0 / HALF);
            assert!(map.origin.length() < 1e-4, "{n:?}");
            assert!(
                (map.ex - vec2(1.0, 0.0)).length() < 1e-4,
                "{n:?}: {:?}",
                map.ex
            );
            assert!(
                (map.ey - vec2(0.0, 1.0)).length() < 1e-4,
                "{n:?}: {:?}",
                map.ey
            );
        }
    }

    #[test]
    fn name_turns_with_the_camera_roll() {
        let front = -Vec3::Y;
        for k in 0..8 {
            let roll = k as f32 * 0.4;
            // Rolling the camera by `roll` about its view axis turns the picture by
            // `-roll` on screen (y down flips the sense once more, so the screen angle of
            // the text's right direction is `roll`).
            let rot = view_rotation(front) * Quat::from_rotation_z(roll);
            let map = StickerMap::new(rot, front, HALF, 1.0 / HALF);
            let angle = map.ex.y.atan2(map.ex.x);
            let want = roll;
            let diff = (angle - want + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU)
                - std::f32::consts::PI;
            assert!(diff.abs() < 1e-4, "roll {roll}: angle {angle}");
            // Still the same size and still upright relative to the face.
            assert!((map.ex.length() - 1.0).abs() < 1e-4);
            assert!((map.ey.length() - 1.0).abs() < 1e-4);
            assert!(map.ex.dot(map.ey).abs() < 1e-4);
        }
    }

    #[test]
    fn name_turns_and_shrinks_with_the_face_when_the_cube_turns() {
        // Turning about Z from the front view: the Front name narrows by cos(angle) and
        // its centre moves with the face centre.
        let front = -Vec3::Y;
        for k in 0..6 {
            let yaw = k as f32 * 0.2;
            let rot = Quat::from_rotation_z(yaw) * view_rotation(front);
            let map = StickerMap::new(rot, front, HALF, 1.0 / HALF);
            assert!((map.ex.length() - yaw.cos()).abs() < 1e-4, "yaw {yaw}");
            assert!((map.ey - vec2(0.0, 1.0)).length() < 1e-4, "yaw {yaw}");
            assert!((map.origin - project(rot, front, HALF)).length() < 1e-4);
        }
    }

    #[test]
    fn visible_names_are_never_mirrored() {
        for rot in rotations() {
            for n in faces() {
                let cos = (rot * Vec3::Z).dot(n);
                let map = StickerMap::new(rot, n, HALF, 1.0 / HALF);
                // Screen y is down, so an unmirrored picture has cross(ex, ey) > 0. A unit
                // square on a face projects (parallel projection) to signed area cos, so
                // the sign follows the side the face is seen from: positive for every
                // face that faces the viewer (the only ones drawn).
                let area = cross(map.ex, map.ey);
                assert!((area - cos).abs() < 1e-4, "{n:?}: area {area}, cos {cos}");
                if cos > 1e-3 {
                    assert!(area > 0.0, "{n:?} mirrored for {rot:?}");
                }
            }
        }
    }

    #[test]
    fn alpha_falls_monotonically_to_zero_as_the_face_turns_edge_on() {
        assert_eq!(sticker_alpha(1.0), 1.0);
        assert_eq!(sticker_alpha(FADE_FULL), 1.0);
        assert_eq!(sticker_alpha(FADE_HIDE), 0.0);
        assert_eq!(sticker_alpha(0.0), 0.0);
        assert_eq!(sticker_alpha(-0.5), 0.0);
        // Turning a face from straight on (0°) to edge-on (90°).
        let mut last = f32::INFINITY;
        for i in 0..=90 {
            let a = sticker_alpha((i as f32).to_radians().cos());
            assert!(a <= last + 1e-6, "alpha rose at {i}°");
            assert!((0.0..=1.0).contains(&a));
            last = a;
        }
        assert_eq!(last, 0.0);
        let mid = sticker_alpha(0.5 * (FADE_HIDE + FADE_FULL));
        assert!(mid > 0.0 && mid < 1.0);
    }
}

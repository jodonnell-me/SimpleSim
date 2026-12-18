//! Perspective orbit camera, Z up (the usual CAD orientation).
//!
//! Ported from FEASolver (`fea-gui/src/camera.rs`, same owner, GPL), changed from an
//! orthographic to a perspective view and with the tilt limited so Z always stays up.

use glam::{Mat3, Mat4, Quat, Vec2, Vec3, Vec4};

/// Vertical field of view (radians): 35 degrees, a mild perspective like most CAD tools.
pub const FOV_Y: f32 = 35.0 * std::f32::consts::PI / 180.0;

/// One of the seven standard views.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StandardView {
    /// Looking from the front-right-top corner.
    Isometric,
    /// Looking along +Y (from -Y).
    Front,
    /// Looking along -Y (from +Y).
    Back,
    /// Looking down.
    Top,
    /// Looking up.
    Bottom,
    /// Looking along +X (from -X).
    Left,
    /// Looking along -X (from +X).
    Right,
}

impl StandardView {
    /// All seven views, in the order of the shortcuts Ctrl+1 to Ctrl+7 (front, back, left,
    /// right, top, bottom, isometric).
    pub const SHORTCUT_ORDER: [StandardView; 7] = [
        StandardView::Front,
        StandardView::Back,
        StandardView::Left,
        StandardView::Right,
        StandardView::Top,
        StandardView::Bottom,
        StandardView::Isometric,
    ];

    /// Plain-English name.
    pub fn label(self) -> &'static str {
        match self {
            StandardView::Isometric => "Isometric",
            StandardView::Front => "Front",
            StandardView::Back => "Back",
            StandardView::Top => "Top",
            StandardView::Bottom => "Bottom",
            StandardView::Left => "Left",
            StandardView::Right => "Right",
        }
    }

    /// (direction towards the viewer, up direction on screen)
    fn axes(self) -> (Vec3, Vec3) {
        match self {
            StandardView::Isometric => {
                let back = Vec3::new(1.0, -1.0, 1.0).normalize();
                let up = (Vec3::Z - back * back.dot(Vec3::Z)).normalize();
                (back, up)
            }
            StandardView::Front => (-Vec3::Y, Vec3::Z),
            StandardView::Back => (Vec3::Y, Vec3::Z),
            StandardView::Top => (Vec3::Z, Vec3::Y),
            StandardView::Bottom => (-Vec3::Z, -Vec3::Y),
            StandardView::Left => (-Vec3::X, Vec3::Z),
            StandardView::Right => (Vec3::X, Vec3::Z),
        }
    }
}

/// The camera: it looks at `target` from a distance set by `half_height`.
#[derive(Debug, Clone, Copy)]
pub struct Camera {
    /// The point the camera looks at and orbits around (mm).
    pub target: Vec3,
    /// Orientation: local x = right, y = up, z = towards the viewer.
    pub rot: Quat,
    /// Half of the visible height at the target (mm). The distance follows from it.
    pub half_height: f32,
    /// Radius of the model's bounding sphere (mm); sets the clip planes and zoom limits.
    pub radius: f32,
}

impl Default for Camera {
    fn default() -> Self {
        let mut c = Self {
            target: Vec3::ZERO,
            rot: Quat::IDENTITY,
            half_height: 1.0,
            radius: 1.0,
        };
        c.set_view(StandardView::Isometric);
        c
    }
}

impl Camera {
    fn tan_half(&self) -> f32 {
        (FOV_Y * 0.5).tan()
    }

    /// Screen-right direction in the world.
    pub fn right(&self) -> Vec3 {
        self.rot * Vec3::X
    }

    /// Screen-up direction in the world.
    pub fn up(&self) -> Vec3 {
        self.rot * Vec3::Y
    }

    /// Direction from the target towards the viewer.
    pub fn back(&self) -> Vec3 {
        self.rot * Vec3::Z
    }

    /// Looks along a standard view direction (keeps the target and zoom).
    pub fn set_view(&mut self, view: StandardView) {
        let (back, up) = view.axes();
        let right = up.cross(back);
        self.rot = Quat::from_mat3(&Mat3::from_cols(right, up, back)).normalize();
    }

    /// Looks along any direction (keeps the target and zoom): `back` points from the
    /// target towards the viewer and `up` is screen up. `up` is made square to `back`;
    /// when the two are parallel (or either is zero) another up is chosen.
    pub fn look_along(&mut self, back: Vec3, up: Vec3) {
        let Some(back) = back.try_normalize() else {
            return;
        };
        let up = (up - back * up.dot(back))
            .try_normalize()
            .or_else(|| (Vec3::Z - back * back.z).try_normalize())
            .unwrap_or(Vec3::Y);
        let right = up.cross(back);
        self.rot = Quat::from_mat3(&Mat3::from_cols(right, up, back)).normalize();
    }

    /// Frames a bounding sphere in a viewport of the given aspect ratio (width / height)
    /// so the whole sphere is visible.
    pub fn fit(&mut self, center: Vec3, radius: f32, aspect: f32) {
        self.target = center;
        self.radius = radius.max(1e-6);
        let half_angle = (FOV_Y * 0.5).min((self.tan_half() * aspect.max(1e-3)).atan());
        let dist = self.radius * 1.1 / half_angle.sin();
        self.half_height = dist * self.tan_half();
    }

    /// Distance from the eye to the target (mm).
    pub fn distance(&self) -> f32 {
        self.half_height / self.tan_half()
    }

    /// The eye position (mm).
    pub fn eye(&self) -> Vec3 {
        self.target + self.back() * self.distance()
    }

    /// World to clip space (wgpu: depth 0 to 1).
    pub fn view_proj(&self, aspect: f32) -> Mat4 {
        let (r, u, b, e) = (self.right(), self.up(), self.back(), self.eye());
        let view = Mat4::from_cols(
            Vec4::new(r.x, u.x, b.x, 0.0),
            Vec4::new(r.y, u.y, b.y, 0.0),
            Vec4::new(r.z, u.z, b.z, 0.0),
            Vec4::new(-r.dot(e), -u.dot(e), -b.dot(e), 1.0),
        );
        let dist = self.distance();
        let (near, far) = (dist * 0.02, dist + 50.0 * self.radius);
        // Right-handed perspective projection to wgpu clip space (depth 0 to 1).
        let f = 1.0 / self.tan_half();
        let proj = Mat4::from_cols(
            Vec4::new(f / aspect.max(1e-3), 0.0, 0.0, 0.0),
            Vec4::new(0.0, f, 0.0, 0.0),
            Vec4::new(0.0, 0.0, far / (near - far), -1.0),
            Vec4::new(0.0, 0.0, near * far / (near - far), 0.0),
        );
        proj * view
    }

    /// Turntable orbit about world Z, then a tilt about the camera's right axis. Delta in
    /// pixels. The tilt stops when the view would turn upside down, so Z stays up.
    pub fn orbit(&mut self, delta: Vec2) {
        let yaw = Quat::from_rotation_z(-delta.x * 0.008);
        let turned = (yaw * self.rot).normalize();
        let pitch = Quat::from_axis_angle(turned * Vec3::X, -delta.y * 0.008);
        let tilted = (pitch * turned).normalize();
        let new_up_z = (tilted * Vec3::Y).z;
        let old_up_z = (self.rot * Vec3::Y).z;
        self.rot = if new_up_z < 0.0 && new_up_z < old_up_z {
            turned
        } else {
            tilted
        };
    }

    /// Pans by a pixel delta in a viewport `height_px` tall.
    pub fn pan(&mut self, delta: Vec2, height_px: f32) {
        let scale = 2.0 * self.half_height / height_px.max(1.0);
        self.target += (-self.right() * delta.x + self.up() * delta.y) * scale;
    }

    /// Zooms by `factor` (below 1 zooms in) keeping the point under `ndc` fixed on screen.
    pub fn zoom(&mut self, factor: f32, ndc: Vec2, aspect: f32) {
        let new_h = (self.half_height * factor).clamp(self.radius * 0.01, self.radius * 100.0);
        let dh = self.half_height - new_h;
        self.target += (self.right() * ndc.x * aspect + self.up() * ndc.y) * dh;
        self.half_height = new_h;
    }

    /// World-space ray (origin, unit direction) through a point given in normalised
    /// device coordinates (x right, y up, both -1 to 1).
    pub fn ray(&self, ndc: Vec2, aspect: f32) -> (Vec3, Vec3) {
        let t = self.tan_half();
        let dir = -self.back() + self.right() * ndc.x * aspect * t + self.up() * ndc.y * t;
        (self.eye(), dir.normalize())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const VIEWS: [StandardView; 7] = StandardView::SHORTCUT_ORDER;

    #[test]
    fn fit_puts_the_whole_bounding_sphere_in_view_for_every_standard_view() {
        let center = Vec3::new(30.0, -20.0, 12.0);
        let radius = 55.0;
        for aspect in [0.5_f32, 1.0, 1.6, 3.0] {
            for view in VIEWS {
                let mut cam = Camera::default();
                cam.set_view(view);
                cam.fit(center, radius, aspect);
                let vp = cam.view_proj(aspect);
                // Points all over the sphere surface must land inside the screen.
                for i in 0..=24 {
                    for j in 0..24 {
                        let theta = std::f32::consts::PI * i as f32 / 24.0;
                        let phi = std::f32::consts::TAU * j as f32 / 24.0;
                        let p = center
                            + radius
                                * Vec3::new(
                                    theta.sin() * phi.cos(),
                                    theta.sin() * phi.sin(),
                                    theta.cos(),
                                );
                        let clip = vp * p.extend(1.0);
                        assert!(clip.w > 0.0, "{view:?} aspect {aspect}: behind the eye");
                        let (x, y) = (clip.x / clip.w, clip.y / clip.w);
                        assert!(
                            x.abs() <= 1.0 && y.abs() <= 1.0,
                            "{view:?} aspect {aspect}: ({x}, {y}) outside the view"
                        );
                        let z = clip.z / clip.w;
                        assert!((0.0..=1.0).contains(&z), "{view:?}: depth {z}");
                    }
                }
            }
        }
    }

    #[test]
    fn standard_views_look_the_right_way_with_z_up() {
        let look = |v: StandardView| {
            let mut c = Camera::default();
            c.set_view(v);
            c
        };
        assert!((look(StandardView::Front).back() - (-Vec3::Y)).length() < 1e-5);
        assert!((look(StandardView::Top).back() - Vec3::Z).length() < 1e-5);
        assert!((look(StandardView::Right).back() - Vec3::X).length() < 1e-5);
        // All side views and the isometric view have Z pointing up on screen.
        for v in [
            StandardView::Front,
            StandardView::Back,
            StandardView::Left,
            StandardView::Right,
            StandardView::Isometric,
        ] {
            assert!(look(v).up().z > 0.5, "{v:?}");
            assert!(look(v).right().z.abs() < 1e-5, "{v:?}");
        }
    }

    #[test]
    fn orbit_keeps_z_up() {
        let mut cam = Camera::default();
        // Wild dragging in every direction: the screen-right axis stays horizontal and the
        // view never turns upside down.
        let mut seed = 12345_u32;
        let mut next = || {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            (seed >> 8) as f32 / (1u32 << 24) as f32 * 2.0 - 1.0
        };
        for _ in 0..500 {
            cam.orbit(Vec2::new(next() * 300.0, next() * 300.0));
            assert!(cam.right().z.abs() < 1e-4, "right axis tilted");
            assert!(cam.up().z >= -1e-4, "view upside down: {}", cam.up().z);
        }
    }

    #[test]
    fn zoom_keeps_the_point_under_the_cursor_fixed() {
        let mut cam = Camera::default();
        cam.fit(Vec3::ZERO, 50.0, 1.5);
        let aspect = 1.5;
        let ndc = Vec2::new(0.4, -0.3);
        let (o, d) = cam.ray(ndc, aspect);
        // The point on the target plane under the cursor.
        let plane_dist = (cam.target - o).dot(-cam.back()) / d.dot(-cam.back());
        let p = o + d * plane_dist;
        cam.zoom(0.5, ndc, aspect);
        let (o2, d2) = cam.ray(ndc, aspect);
        // p is still on the ray through the same pixel.
        let off = (p - o2) - d2 * (p - o2).dot(d2);
        assert!(off.length() < 1e-3, "{off:?}");
    }

    #[test]
    fn ray_through_the_centre_points_at_the_target() {
        let mut cam = Camera::default();
        cam.fit(Vec3::new(1.0, 2.0, 3.0), 10.0, 1.0);
        let (o, d) = cam.ray(Vec2::ZERO, 1.0);
        let to_target = (cam.target - o).normalize();
        assert!((d - to_target).length() < 1e-5);
    }
}

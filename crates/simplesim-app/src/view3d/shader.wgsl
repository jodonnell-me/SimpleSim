// Shaders for the 3D view. Ported from FEASolver (fea-gui/src/shader.wgsl, same owner,
// GPL). Colours are ordinary (sRGB-encoded) values written as they are: the target is a
// plain Rgba8Unorm texture, which is what egui expects of an image and what a screenshot
// should hold.

struct Uniforms {
    view_proj: mat4x4<f32>,
    // eye position (xyz)
    eye: vec4<f32>,
    // x = range min, y = range max, z = bands (0 = smooth), w = mode (0 plain, 1 contour)
    params: vec4<f32>,
    // x = reverse colour map (1/0), y = section view on (1/0), z = clip tolerance (mm)
    extra: vec4<f32>,
    bg_top: vec4<f32>,
    bg_bottom: vec4<f32>,
    edge: vec4<f32>,
    // section plane: xyz = unit normal pointing into the cut-away side, w = offset, so a
    // point p is cut away when dot(normal, p) - w > extra.z
    clip: vec4<f32>,
    // the neutral colour of the cut face of a part without results
    cap: vec4<f32>,
    // the colour map: 256 RGB entries
    cmap: array<vec4<f32>, 256>,
};

@group(0) @binding(0) var<uniform> u: Uniforms;

fn colormap(t_in: f32) -> vec3<f32> {
    let x = clamp(t_in, 0.0, 1.0) * 255.0;
    let i0 = u32(floor(x));
    let i1 = min(i0 + 1u, 255u);
    return mix(u.cmap[i0].xyz, u.cmap[i1].xyz, x - floor(x));
}

struct VsIn {
    @location(0) pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) value: f32,
    @location(3) tint: vec4<f32>,
};

struct VsOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) normal: vec3<f32>,
    @location(1) value: f32,
    @location(2) tint: vec4<f32>,
    @location(3) world: vec3<f32>,
};

@vertex
fn vs_surface(v: VsIn) -> VsOut {
    var o: VsOut;
    o.clip = u.view_proj * vec4<f32>(v.pos, 1.0);
    o.world = v.pos;
    o.normal = v.normal;
    o.value = v.value;
    o.tint = v.tint;
    return o;
}

fn cut_away(world: vec3<f32>) -> bool {
    return u.extra.y > 0.5 && dot(u.clip.xyz, world) - u.clip.w > u.extra.z;
}

@fragment
fn fs_surface(i: VsOut, @builtin(front_facing) front: bool) -> @location(0) vec4<f32> {
    if (cut_away(i.world)) {
        discard;
    }
    // A wireframe part's unmarked triangles (tint alpha above 4) are not drawn from the
    // front, and not at all without a section view.
    if (i.tint.a > 4.5 && (front || u.extra.y < 0.5)) {
        discard;
    }
    // With a section view on, the inside of the part is seen through the cut: its back
    // faces are drawn in the flat cap colour, which is the cut face of a closed part.
    // (Cut faces drawn from the mesh mark themselves with a negative tint alpha.)
    // A see-through part of an assembly (tint alpha 2.5) gets no cut face.
    if (!front && u.extra.y > 0.5 && i.tint.a >= 0.0 && abs(i.tint.a - 2.5) > 0.1) {
        return vec4<f32>(u.cap.rgb, 1.0);
    }
    // The ghost (tint alpha above 1) is see-through: every second pixel is left out
    // (screen-door), so what lies behind it shows through.
    if (i.tint.a > 1.5) {
        let px = vec2<u32>(u32(i.clip.x), u32(i.clip.y));
        if ((px.x + px.y) % 2u == 0u) {
            discard;
        }
    }
    var base = vec3<f32>(0.72, 0.74, 0.78);
    if (u.params.w > 0.5) {
        let span = max(u.params.y - u.params.x, 1e-30);
        var t = clamp((i.value - u.params.x) / span, 0.0, 1.0);
        let bands = u.params.z;
        if (bands > 0.5) {
            t = (min(floor(t * bands), bands - 1.0) + 0.5) / bands;
        }
        if (u.extra.x > 0.5) {
            t = 1.0 - t;
        }
        base = colormap(t);
    }
    base = mix(base, i.tint.rgb, clamp(i.tint.a, 0.0, 1.0));
    // Two-sided headlight (a light at the eye) plus ambient.
    let n = normalize(i.normal);
    let to_eye = normalize(u.eye.xyz - i.world);
    let diffuse = abs(dot(n, to_eye));
    let shade = 0.35 + 0.65 * diffuse;
    return vec4<f32>(base * shade, 1.0);
}

struct LineOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) world: vec3<f32>,
};

@vertex
fn vs_line(@location(0) pos: vec3<f32>) -> LineOut {
    var o: LineOut;
    o.clip = u.view_proj * vec4<f32>(pos, 1.0);
    o.world = pos;
    return o;
}

// Lines on a section view's cut face: pulled slightly towards the viewer so that they win
// the depth test against the cut face they lie in.
@vertex
fn vs_cut_line(@location(0) pos: vec3<f32>) -> LineOut {
    var o: LineOut;
    o.clip = u.view_proj * vec4<f32>(pos, 1.0);
    o.clip.z = o.clip.z - 2.0e-4 * o.clip.w;
    o.world = pos;
    return o;
}

@fragment
fn fs_line(i: LineOut) -> @location(0) vec4<f32> {
    if (cut_away(i.world)) {
        discard;
    }
    return vec4<f32>(u.edge.rgb, 1.0);
}

struct BgOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) t: f32,
};

// Full-screen triangle with a vertical gradient.
@vertex
fn vs_bg(@builtin(vertex_index) idx: u32) -> BgOut {
    let x = f32((idx << 1u) & 2u) * 2.0 - 1.0;
    let y = f32(idx & 2u) * 2.0 - 1.0;
    var o: BgOut;
    o.clip = vec4<f32>(x, y, 1.0, 1.0);
    o.t = y * 0.5 + 0.5;
    return o;
}

@fragment
fn fs_bg(i: BgOut) -> @location(0) vec4<f32> {
    return vec4<f32>(mix(u.bg_bottom.rgb, u.bg_top.rgb, clamp(i.t, 0.0, 1.0)), 1.0);
}

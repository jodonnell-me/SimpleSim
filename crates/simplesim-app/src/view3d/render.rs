//! wgpu renderer for the 3D view. Draws into an offscreen multisampled target that is
//! resolved into a texture, which egui shows as an image (or which is read back for a
//! screenshot).
//!
//! Ported from FEASolver (`fea-gui/src/render.rs`, same owner, GPL): the section plane was
//! left out, the colour map is a 256-entry table and the light is at the eye (perspective).

use bytemuck::{Pod, Zeroable};
use egui_wgpu::wgpu;
use egui_wgpu::wgpu::util::DeviceExt;
use glam::{Mat4, Vec3};

use super::colormap::{ColorMap, TABLE_SIZE};
use super::scene::{CLIP_TOLERANCE, LineVertex, Vertex};
use super::slice::SectionPlane;

/// The neutral colour of the cut face of a part without results (a mid blue-grey, darker
/// than the part so the cut stands out).
pub const CAP_COLOR: [f32; 3] = [0.42, 0.50, 0.62];

/// Not an sRGB format: egui shows the texture as it is, and screenshots read the bytes.
const COLOR_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
const SAMPLES: u32 = 4;

/// The values the shaders read, once per frame. The layout must match `Uniforms` in
/// `shader.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct Uniforms {
    view_proj: [[f32; 4]; 4],
    eye: [f32; 4],
    params: [f32; 4],
    extra: [f32; 4],
    bg_top: [f32; 4],
    bg_bottom: [f32; 4],
    edge: [f32; 4],
    clip: [f32; 4],
    cap: [f32; 4],
    cmap: [[f32; 4]; TABLE_SIZE],
}

/// How to colour the surface by a plotted value.
#[derive(Debug, Clone, Copy)]
pub struct ContourParams {
    /// Value at the low end of the colour map.
    pub min: f32,
    /// Value at the high end of the colour map.
    pub max: f32,
    /// Number of colour bands (0 = smooth).
    pub bands: u32,
    /// Flip the colour map.
    pub reverse: bool,
    /// The colour map.
    pub color_map: ColorMap,
}

/// Background colours (top, bottom) in light or dark mode: light grey or dark grey.
pub fn background(dark: bool) -> ([f32; 3], [f32; 3]) {
    if dark {
        ([0.13, 0.14, 0.17], [0.22, 0.23, 0.26])
    } else {
        ([0.80, 0.82, 0.86], [0.95, 0.96, 0.97])
    }
}

impl Uniforms {
    /// True when the section view is on.
    fn section_on(&self) -> bool {
        self.extra[1] > 0.5
    }

    /// Builds the uniforms for one frame.
    pub fn new(
        view_proj: Mat4,
        eye: Vec3,
        contour: Option<ContourParams>,
        section: Option<SectionPlane>,
        dark: bool,
    ) -> Self {
        let (clip, clip_on) = match section {
            Some(plane) => {
                let (n, d) = plane.normal_and_offset();
                ([n.x, n.y, n.z, d], 1.0)
            }
            None => ([0.0; 4], 0.0),
        };
        let (params, reverse, map) = match contour {
            Some(c) => (
                [c.min, c.max, c.bands as f32, 1.0],
                c.reverse as u32 as f32,
                c.color_map,
            ),
            None => ([0.0, 1.0, 0.0, 0.0], 0.0, ColorMap::Viridis),
        };
        let table = map.table();
        let (top, bottom) = background(dark);
        Self {
            view_proj: view_proj.to_cols_array_2d(),
            eye: eye.extend(1.0).to_array(),
            params,
            extra: [reverse, clip_on, CLIP_TOLERANCE, 0.0],
            bg_top: [top[0], top[1], top[2], 1.0],
            bg_bottom: [bottom[0], bottom[1], bottom[2], 1.0],
            edge: [0.08, 0.08, 0.10, 1.0],
            clip,
            cap: [CAP_COLOR[0], CAP_COLOR[1], CAP_COLOR[2], 1.0],
            cmap: std::array::from_fn(|i| [table[i][0], table[i][1], table[i][2], 1.0]),
        }
    }
}

struct Targets {
    size: [u32; 2],
    msaa: wgpu::TextureView,
    depth: wgpu::TextureView,
    resolve_tex: wgpu::Texture,
    resolve: wgpu::TextureView,
    /// True once egui has been pointed at `resolve`.
    registered: bool,
}

/// The 3D renderer. Create it with [`Renderer::new`] once a device exists.
pub struct Renderer {
    surface_pipeline: wgpu::RenderPipeline,
    front_pipeline: wgpu::RenderPipeline,
    back_pipeline: wgpu::RenderPipeline,
    line_pipeline: wgpu::RenderPipeline,
    cut_line_pipeline: wgpu::RenderPipeline,
    bg_pipeline: wgpu::RenderPipeline,
    uniform_buf: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
    targets: Option<Targets>,
    tri_buf: Option<(wgpu::Buffer, u32)>,
    /// The cut face of a section view of results, kept apart so that moving the plane
    /// only uploads this.
    cap_buf: Option<(wgpu::Buffer, u32)>,
    line_buf: Option<(wgpu::Buffer, u32)>,
    /// The see-through surface drawn behind everything else (see [`Renderer::set_context`]).
    context_buf: Option<(wgpu::Buffer, u32)>,
    /// The mesh lines on the cut face (Mesh style with a section view).
    cut_line_buf: Option<(wgpu::Buffer, u32)>,
    texture_id: Option<egui::TextureId>,
}

impl Renderer {
    /// Builds the pipelines.
    pub fn new(device: &wgpu::Device) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("simplesim shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shader.wgsl").into()),
        });
        let uniform_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("uniforms"),
            size: std::mem::size_of::<Uniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("uniform layout"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("uniforms"),
            layout: &bgl,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: uniform_buf.as_entire_binding(),
            }],
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("simplesim layout"),
            bind_group_layouts: &[Some(&bgl)],
            immediate_size: 0,
        });

        let tri_attrs =
            wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32, 3 => Float32x4];
        let line_attrs = wgpu::vertex_attr_array![0 => Float32x3];
        let pipeline = |label: &str,
                        vs: &str,
                        fs: &str,
                        buffers: &[Option<wgpu::VertexBufferLayout>],
                        topology: wgpu::PrimitiveTopology,
                        cull: Option<wgpu::Face>,
                        depth: wgpu::DepthStencilState| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some(vs),
                    compilation_options: Default::default(),
                    buffers,
                },
                primitive: wgpu::PrimitiveState {
                    topology,
                    cull_mode: cull,
                    ..Default::default()
                },
                depth_stencil: Some(depth),
                multisample: wgpu::MultisampleState {
                    count: SAMPLES,
                    ..Default::default()
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(fs),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: COLOR_FORMAT,
                        blend: None,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let depth = |write: bool, compare: wgpu::CompareFunction, bias: wgpu::DepthBiasState| {
            wgpu::DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled: Some(write),
                depth_compare: Some(compare),
                stencil: Default::default(),
                bias,
            }
        };
        // Push filled triangles slightly back so CAD edges draw on top of them.
        let surface_bias = wgpu::DepthBiasState {
            constant: 2,
            slope_scale: 1.0,
            clamp: 0.0,
        };
        let surface_layout = [Some(wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<Vertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &tri_attrs,
        })];
        // Without a section view: every triangle, whichever way it faces.
        let surface_pipeline = pipeline(
            "surface",
            "vs_surface",
            "fs_surface",
            &surface_layout,
            wgpu::PrimitiveTopology::TriangleList,
            None,
            depth(true, wgpu::CompareFunction::Less, surface_bias),
        );
        // With a section view: faces seen from the front as usual...
        let front_pipeline = pipeline(
            "surface (front)",
            "vs_surface",
            "fs_surface",
            &surface_layout,
            wgpu::PrimitiveTopology::TriangleList,
            Some(wgpu::Face::Back),
            depth(true, wgpu::CompareFunction::Less, surface_bias),
        );
        // Faces seen from behind (the inside of the part, which a section view shows as the
        // cut face) are pulled slightly towards the viewer instead, so that edge lines on
        // the far wall, which lie in those faces, stay hidden behind the cut face.
        let back_bias = wgpu::DepthBiasState {
            constant: -3,
            slope_scale: 0.0,
            clamp: 0.0,
        };
        let back_pipeline = pipeline(
            "surface (seen from behind)",
            "vs_surface",
            "fs_surface",
            &surface_layout,
            wgpu::PrimitiveTopology::TriangleList,
            Some(wgpu::Face::Front),
            depth(true, wgpu::CompareFunction::Less, back_bias),
        );
        let line_pipeline = pipeline(
            "edges",
            "vs_line",
            "fs_line",
            &[Some(wgpu::VertexBufferLayout {
                array_stride: std::mem::size_of::<LineVertex>() as u64,
                step_mode: wgpu::VertexStepMode::Vertex,
                attributes: &line_attrs,
            })],
            wgpu::PrimitiveTopology::LineList,
            None,
            depth(false, wgpu::CompareFunction::LessEqual, Default::default()),
        );
        // Lines on the cut face lie in the plane of the cut face (which is pulled towards the
        // viewer when seen from behind, see `back_bias`): their vertex shader pulls them a
        // little further. (A depth bias is not allowed for lines.)
        let cut_line_pipeline = pipeline(
            "cut face lines",
            "vs_cut_line",
            "fs_line",
            &[Some(wgpu::VertexBufferLayout {
                array_stride: std::mem::size_of::<LineVertex>() as u64,
                step_mode: wgpu::VertexStepMode::Vertex,
                attributes: &line_attrs,
            })],
            wgpu::PrimitiveTopology::LineList,
            None,
            depth(false, wgpu::CompareFunction::LessEqual, Default::default()),
        );
        let bg_pipeline = pipeline(
            "background",
            "vs_bg",
            "fs_bg",
            &[],
            wgpu::PrimitiveTopology::TriangleList,
            None,
            depth(false, wgpu::CompareFunction::Always, Default::default()),
        );
        Self {
            surface_pipeline,
            front_pipeline,
            back_pipeline,
            line_pipeline,
            cut_line_pipeline,
            bg_pipeline,
            uniform_buf,
            bind_group,
            targets: None,
            tri_buf: None,
            cap_buf: None,
            line_buf: None,
            context_buf: None,
            cut_line_buf: None,
            texture_id: None,
        }
    }

    /// Replaces the cut face drawn with a section view of results (empty for none).
    pub fn set_cap(&mut self, device: &wgpu::Device, cap: &[Vertex]) {
        self.cap_buf = (!cap.is_empty()).then(|| {
            (
                device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("cut face"),
                    contents: bytemuck::cast_slice(cap),
                    usage: wgpu::BufferUsages::VERTEX,
                }),
                cap.len() as u32,
            )
        });
    }

    /// Replaces the mesh lines drawn on the cut face (empty for none).
    pub fn set_cut_lines(&mut self, device: &wgpu::Device, lines: &[LineVertex]) {
        self.cut_line_buf = (!lines.is_empty()).then(|| {
            (
                device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("cut face lines"),
                    contents: bytemuck::cast_slice(lines),
                    usage: wgpu::BufferUsages::VERTEX,
                }),
                lines.len() as u32,
            )
        });
    }

    /// Replaces the surface drawn behind everything else (empty for none). Whatever its
    /// place in space, it never hides the other triangles and lines.
    pub fn set_context(&mut self, device: &wgpu::Device, tris: &[Vertex]) {
        self.context_buf = (!tris.is_empty()).then(|| {
            (
                device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("context"),
                    contents: bytemuck::cast_slice(tris),
                    usage: wgpu::BufferUsages::VERTEX,
                }),
                tris.len() as u32,
            )
        });
    }

    /// Replaces the drawn triangles and edge lines (and removes the cut face and its lines;
    /// set them again with [`Renderer::set_cap`] and [`Renderer::set_cut_lines`]).
    pub fn set_geometry(&mut self, device: &wgpu::Device, tris: &[Vertex], lines: &[LineVertex]) {
        self.cap_buf = None;
        self.cut_line_buf = None;
        let make = |label: &str, bytes: &[u8]| {
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some(label),
                contents: bytes,
                usage: wgpu::BufferUsages::VERTEX,
            })
        };
        self.tri_buf = (!tris.is_empty()).then(|| {
            (
                make("triangles", bytemuck::cast_slice(tris)),
                tris.len() as u32,
            )
        });
        self.line_buf = (!lines.is_empty()).then(|| {
            (
                make("edges", bytemuck::cast_slice(lines)),
                lines.len() as u32,
            )
        });
    }

    /// Makes sure the render targets match `size` (physical pixels).
    fn ensure_targets(&mut self, device: &wgpu::Device, size: [u32; 2]) {
        let size = [size[0].clamp(1, 8192), size[1].clamp(1, 8192)];
        if self.targets.as_ref().is_some_and(|t| t.size == size) {
            return;
        }
        let extent = wgpu::Extent3d {
            width: size[0],
            height: size[1],
            depth_or_array_layers: 1,
        };
        let tex = |label: &str, format, samples, usage| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: extent,
                mip_level_count: 1,
                sample_count: samples,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage,
                view_formats: &[],
            })
        };
        let msaa = tex(
            "msaa",
            COLOR_FORMAT,
            SAMPLES,
            wgpu::TextureUsages::RENDER_ATTACHMENT,
        );
        let depth = tex(
            "depth",
            DEPTH_FORMAT,
            SAMPLES,
            wgpu::TextureUsages::RENDER_ATTACHMENT,
        );
        let resolve_tex = tex(
            "viewport",
            COLOR_FORMAT,
            1,
            wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC,
        );
        let resolve = resolve_tex.create_view(&Default::default());
        self.targets = Some(Targets {
            size,
            msaa: msaa.create_view(&Default::default()),
            depth: depth.create_view(&Default::default()),
            resolve_tex,
            resolve,
            registered: false,
        });
    }

    /// Draws the scene into the render target (`size` in physical pixels).
    pub fn draw(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        size: [u32; 2],
        uniforms: &Uniforms,
    ) {
        self.ensure_targets(device, size);
        let Some(targets) = self.targets.as_ref() else {
            return;
        };
        queue.write_buffer(&self.uniform_buf, 0, bytemuck::bytes_of(uniforms));
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("viewport"),
        });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("viewport"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &targets.msaa,
                    depth_slice: None,
                    resolve_target: Some(&targets.resolve),
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::WHITE),
                        store: wgpu::StoreOp::Discard,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &targets.depth,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Discard,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_bind_group(0, &self.bind_group, &[]);
            pass.set_pipeline(&self.bg_pipeline);
            pass.draw(0..3, 0..1);
            // The context surface takes the far half of the depth range and everything
            // else the near half, so it is always behind.
            if let Some((buf, n)) = &self.context_buf {
                let [w, h] = targets.size.map(|v| v as f32);
                pass.set_viewport(0.0, 0.0, w, h, 0.5, 1.0);
                pass.set_pipeline(&self.surface_pipeline);
                pass.set_vertex_buffer(0, buf.slice(..));
                pass.draw(0..*n, 0..1);
                pass.set_viewport(0.0, 0.0, w, h, 0.0, 0.5);
            }
            // Under a section view the inside of the part is the cut face; see `back_bias`.
            let passes: &[&wgpu::RenderPipeline] = if uniforms.section_on() {
                &[&self.front_pipeline, &self.back_pipeline]
            } else {
                &[&self.surface_pipeline]
            };
            for (pipeline, buffer) in passes.iter().flat_map(|p| {
                [&self.tri_buf, &self.cap_buf]
                    .into_iter()
                    .map(move |b| (*p, b))
            }) {
                if let Some((buf, n)) = buffer {
                    pass.set_pipeline(pipeline);
                    pass.set_vertex_buffer(0, buf.slice(..));
                    pass.draw(0..*n, 0..1);
                }
            }
            if let Some((buf, n)) = &self.line_buf {
                pass.set_pipeline(&self.line_pipeline);
                pass.set_vertex_buffer(0, buf.slice(..));
                pass.draw(0..*n, 0..1);
            }
            if let Some((buf, n)) = &self.cut_line_buf {
                pass.set_pipeline(&self.cut_line_pipeline);
                pass.set_vertex_buffer(0, buf.slice(..));
                pass.draw(0..*n, 0..1);
            }
        }
        queue.submit([encoder.finish()]);
    }

    /// The egui texture showing the last drawn frame (registers it on first use and
    /// whenever the size changed).
    pub fn egui_texture(
        &mut self,
        device: &wgpu::Device,
        egui_renderer: &mut egui_wgpu::Renderer,
    ) -> Option<egui::TextureId> {
        let targets = self.targets.as_mut()?;
        if !targets.registered {
            match self.texture_id {
                Some(id) => egui_renderer.update_egui_texture_from_wgpu_texture(
                    device,
                    &targets.resolve,
                    wgpu::FilterMode::Linear,
                    id,
                ),
                None => {
                    self.texture_id = Some(egui_renderer.register_native_texture(
                        device,
                        &targets.resolve,
                        wgpu::FilterMode::Linear,
                    ))
                }
            }
            targets.registered = true;
        }
        self.texture_id
    }

    /// Reads the last drawn frame back as tightly packed RGBA bytes, with its
    /// width and height. Waits for the GPU.
    pub fn read_pixels(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
    ) -> Result<(Vec<u8>, u32, u32), String> {
        let targets = self.targets.as_ref().ok_or("nothing has been drawn yet")?;
        let [w, h] = targets.size;
        let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let row = (w * 4).div_ceil(align) * align;
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("readback"),
            size: u64::from(row) * u64::from(h),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = device.create_command_encoder(&Default::default());
        encoder.copy_texture_to_buffer(
            targets.resolve_tex.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(row),
                    rows_per_image: Some(h),
                },
            },
            wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
        );
        queue.submit([encoder.finish()]);
        let (tx, rx) = std::sync::mpsc::channel();
        buffer.slice(..).map_async(wgpu::MapMode::Read, move |r| {
            let _ = tx.send(r);
        });
        device
            .poll(wgpu::PollType::wait_indefinitely())
            .map_err(|e| format!("The graphics card did not finish: {e}"))?;
        rx.recv()
            .map_err(|e| e.to_string())?
            .map_err(|e| format!("Could not read the picture back: {e}"))?;
        let mapped = buffer
            .slice(..)
            .get_mapped_range()
            .map_err(|e| e.to_string())?;
        let mut pixels = Vec::with_capacity((w * h * 4) as usize);
        for y in 0..h as usize {
            let start = y * row as usize;
            pixels.extend_from_slice(&mapped[start..start + (w * 4) as usize]);
        }
        Ok((pixels, w, h))
    }
}

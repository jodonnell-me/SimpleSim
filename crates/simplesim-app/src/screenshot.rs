//! `simplesim --screenshot out.bmp [file.ssim|file.step]`: draws the 3D view once, off
//! screen, at 1280 x 800 and writes a BMP. Used for checks in CI and for reviews.
//!
//! The image is made by the same renderer as the window. A `.step` file is imported into a
//! new in-memory project (nothing is saved); a `.ssim` file shows its first study's part.

use std::future::Future;
use std::path::Path;
use std::sync::Arc;
use std::task::{Context, Poll, Waker};

use egui_wgpu::wgpu;
use simplesim_core::run::DisplayMesh;
use simplesim_core::stress::FosCriterion;
use simplesim_core::{Command, PartId, StepFile};

use crate::document::Document;
use crate::results::legend;
use crate::results::plots::{self, Plot};
use crate::view3d::render::Renderer;
use crate::view3d::widget::ViewInput;
use crate::view3d::{ColorMap, PartDisplay, ViewState, shown_part, symbols_for};

/// Width of a screenshot (pixels).
pub const WIDTH: u32 = 1280;
/// Height of a screenshot (pixels).
pub const HEIGHT: u32 = 800;

/// A picture: tightly packed RGBA bytes, top row first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Image {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// RGBA bytes (sRGB).
    pub rgba: Vec<u8>,
}

impl Image {
    /// The RGBA value of one pixel.
    pub fn pixel(&self, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * self.width + x) * 4) as usize;
        [
            self.rgba[i],
            self.rgba[i + 1],
            self.rgba[i + 2],
            self.rgba[i + 3],
        ]
    }
}

/// Runs a future that finishes without waiting for anything else (the graphics set-up).
fn block_on<F: Future>(future: F) -> F::Output {
    let mut future = std::pin::pin!(future);
    let mut cx = Context::from_waker(Waker::noop());
    loop {
        match future.as_mut().poll(&mut cx) {
            Poll::Ready(value) => return value,
            Poll::Pending => std::thread::yield_now(),
        }
    }
}

/// A graphics device that needs no window, or a plain-English reason there is none. Falls
/// back to a software renderer (for example lavapipe) when there is no graphics card.
pub fn headless_device() -> Result<(wgpu::Device, wgpu::Queue), String> {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let mut adapter = None;
    for fallback in [false, true] {
        adapter = block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::default(),
            force_fallback_adapter: fallback,
            compatible_surface: None,
            apply_limit_buckets: false,
        }))
        .ok();
        if adapter.is_some() {
            break;
        }
    }
    let adapter = adapter.ok_or("No graphics card or software renderer was found.")?;
    block_on(adapter.request_device(&wgpu::DeviceDescriptor::default()))
        .map_err(|e| format!("The graphics card could not be used: {e}"))
}

/// Draws the view off screen and returns the picture.
pub fn render_image(
    view: &mut ViewState,
    input: &ViewInput<'_>,
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    size: [u32; 2],
) -> Result<Image, String> {
    let mut renderer = Renderer::new(device);
    let aspect = size[0] as f32 / size[1].max(1) as f32;
    let uniforms = view.prepare(device, &mut renderer, input, aspect);
    renderer.draw(device, queue, size, &uniforms);
    let (rgba, width, height) = renderer.read_pixels(device, queue)?;
    Ok(Image {
        width,
        height,
        rgba,
    })
}

/// A 24-bit BMP file (bottom row first, rows padded to 4 bytes), written by hand.
pub fn bmp_bytes(image: &Image) -> Vec<u8> {
    let row = (image.width as usize * 3).div_ceil(4) * 4;
    let data_size = row * image.height as usize;
    let mut out = Vec::with_capacity(54 + data_size);
    out.extend_from_slice(b"BM");
    out.extend_from_slice(&((54 + data_size) as u32).to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&54u32.to_le_bytes());
    out.extend_from_slice(&40u32.to_le_bytes());
    out.extend_from_slice(&(image.width as i32).to_le_bytes());
    out.extend_from_slice(&(image.height as i32).to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&24u16.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&(data_size as u32).to_le_bytes());
    out.extend_from_slice(&2835u32.to_le_bytes());
    out.extend_from_slice(&2835u32.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    for y in (0..image.height).rev() {
        let start = out.len();
        for x in 0..image.width {
            let [r, g, b, _] = image.pixel(x, y);
            out.extend_from_slice(&[b, g, r]);
        }
        out.resize(start + row, 0);
    }
    out
}

/// What the screenshot shows: a project and the display mesh of its part.
pub(crate) struct Loaded {
    pub(crate) doc: Document,
    pub(crate) part: Option<(PartId, Arc<DisplayMesh>)>,
}

/// Opens a `.ssim` or a CAD file, or starts with an empty project.
fn load(input: Option<&Path>) -> Result<Loaded, String> {
    let Some(path) = input else {
        return Ok(Loaded {
            doc: Document::new(),
            part: None,
        });
    };
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    if ext == "ssim" {
        let doc = Document::open(path).map_err(|e| format!("Could not open '{name}'. {e}"))?;
        let project = doc.project();
        let part = shown_part(project, doc.active_study())
            .and_then(|id| project.part(id))
            .map(|p| {
                simplesim_mesh::split::import_part(p)
                    .map(|i| (p.id, Arc::new(i.display)))
                    .map_err(|e| format!("Could not read the part in '{name}'. {e}"))
            })
            .transpose()?;
        return Ok(Loaded { doc, part });
    }
    let bytes = std::fs::read(path).map_err(|e| format!("Could not read '{name}': {e}"))?;
    let imported = simplesim_mesh::import_cad(&name, &bytes)
        .map_err(|e| format!("Could not read '{name}'. {e}"))?;
    let mut doc = Document::new();
    let stem = path
        .file_stem()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "Part".into());
    let created = doc
        .apply(Command::AddPart {
            name: stem,
            step: StepFile::new(name, bytes),
            faces: imported.faces,
            edges: Vec::new(),
        })
        .map_err(|e| e.to_string())?;
    let id = PartId(*created.created.first().ok_or("The part was not added.")?);
    if let Some(study) = doc.active_study().map(|s| s.id) {
        doc.apply(Command::SetStudyPart {
            study,
            part: Some(id),
        })
        .map_err(|e| e.to_string())?;
    }
    Ok(Loaded {
        doc,
        part: Some((id, Arc::new(imported.display))),
    })
}

/// What the colour legend of a screenshot shows: the plot, its colour range and the
/// deformed-shape label (if the deformed shape is drawn).
#[derive(Debug, Clone, PartialEq)]
pub struct LegendSpec {
    /// The plot whose colours are shown.
    pub plot: Plot,
    /// The colour bar's title (`plots::legend_title`).
    pub title: String,
    /// The colour range (low, high).
    pub range: [f64; 2],
    /// "Shown 250× larger" and the like, when the deformed shape is drawn.
    pub deform: Option<String>,
}

/// Reads a texture back as tightly packed RGBA bytes (`width` x `height`). Waits for the GPU.
fn read_texture(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    texture: &wgpu::Texture,
    width: u32,
    height: u32,
) -> Result<Vec<u8>, String> {
    let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let row = (width * 4).div_ceil(align) * align;
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("legend readback"),
        size: u64::from(row) * u64::from(height),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&Default::default());
    encoder.copy_texture_to_buffer(
        texture.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(row),
                rows_per_image: Some(height),
            },
        },
        wgpu::Extent3d {
            width,
            height,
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
    let mut pixels = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height as usize {
        let start = y * row as usize;
        pixels.extend_from_slice(&mapped[start..start + (width * 4) as usize]);
    }
    Ok(pixels)
}

/// Draws the colour legend (and the deformed-shape label) over `image`, with the same
/// code as the window (`results::legend`). The legend is painted with egui onto a
/// transparent picture the same size, which is then laid over the 3D picture.
pub fn draw_legend(
    image: &mut Image,
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    spec: &LegendSpec,
) -> Result<(), String> {
    draw_overlay(image, device, queue, |ui, screen| {
        let painter = ui.ctx().layer_painter(egui::LayerId::background());
        legend::draw(
            &painter,
            screen,
            spec.plot,
            &spec.title,
            spec.range,
            ColorMap::Viridis,
            false,
            spec.deform.as_deref(),
        );
    })
}

/// Paints with egui (`paint` gets a `Ui` over the whole picture and its rectangle; it may be
/// called more than once) onto a
/// transparent picture the same size as `image`, and lays that over `image`.
pub fn draw_overlay(
    image: &mut Image,
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    paint: impl FnMut(&mut egui::Ui, egui::Rect),
) -> Result<(), String> {
    draw_overlay_scaled(image, device, queue, 1.0, paint)
}

/// [`draw_overlay`] at `pixels_per_point` (2 draws like a high-DPI screen: the picture is
/// `image.width / 2` points wide and every point is two pixels).
pub fn draw_overlay_scaled(
    image: &mut Image,
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    pixels_per_point: f32,
    mut paint: impl FnMut(&mut egui::Ui, egui::Rect),
) -> Result<(), String> {
    let (width, height) = (image.width, image.height);
    let ctx = egui::Context::default();
    ctx.set_pixels_per_point(pixels_per_point);
    ctx.set_theme(egui::Theme::Light);
    crate::layout::square_corners(&ctx);
    ctx.set_fonts(crate::fonts::definitions());
    let screen = egui::Rect::from_min_size(
        egui::Pos2::ZERO,
        egui::vec2(width as f32, height as f32) / pixels_per_point,
    );
    let raw = || egui::RawInput {
        screen_rect: Some(screen),
        ..Default::default()
    };
    // The first frame loads the fonts; the second one is drawn.
    let mut warmup = ctx.run_ui(raw(), |_| {});
    // egui may run the closure again (a sizing pass for a grid or a folding header asks
    // for one), so it is called on every pass and the last pass is the one drawn.
    let mut output = ctx.run_ui(raw(), |ui| paint(ui, screen));
    let mut renderer = egui_wgpu::Renderer::new(
        device,
        wgpu::TextureFormat::Rgba8Unorm,
        egui_wgpu::RendererOptions::default(),
    );
    for frame in [&warmup, &output] {
        for (id, deltas) in &frame.textures_delta.set {
            for delta in deltas {
                renderer.update_texture(device, queue, *id, delta);
            }
        }
    }
    warmup.textures_delta.clear();
    let primitives = ctx.tessellate(output.shapes, output.pixels_per_point);
    let screen_descriptor = egui_wgpu::ScreenDescriptor {
        size_in_pixels: [width, height],
        pixels_per_point: output.pixels_per_point,
    };
    let target = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("legend overlay"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = target.create_view(&Default::default());
    let mut encoder = device.create_command_encoder(&Default::default());
    let extra =
        renderer.update_buffers(device, queue, &mut encoder, &primitives, &screen_descriptor);
    {
        let mut pass = encoder
            .begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("legend overlay"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            })
            .forget_lifetime();
        renderer.render(&mut pass, &primitives, &screen_descriptor);
    }
    queue.submit(extra.into_iter().chain([encoder.finish()]));
    for id in &output.textures_delta.free {
        renderer.free_texture(id);
    }
    output.textures_delta.clear();
    // The overlay is premultiplied (egui's blending), so each channel is added over the
    // picture, scaled by what the overlay leaves uncovered.
    let overlay = read_texture(device, queue, &target, width, height)?;
    let pixels = image.rgba.len().min(overlay.len()) / 4;
    for i in 0..pixels {
        let (dst, src) = (
            &mut image.rgba[i * 4..i * 4 + 4],
            &overlay[i * 4..i * 4 + 4],
        );
        let keep = 255 - u32::from(src[3]);
        for c in 0..3 {
            let mixed = u32::from(src[c]) + (u32::from(dst[c]) * keep + 127) / 255;
            dst[c] = mixed.min(255) as u8;
        }
    }
    Ok(())
}

/// Draws egui `primitives` on their own into a picture (the whole window, 3D view
/// included, as its textures are in `renderer`).
pub(crate) fn render_egui(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    renderer: &mut egui_wgpu::Renderer,
    primitives: &[egui::ClippedPrimitive],
    screen: &egui_wgpu::ScreenDescriptor,
) -> Result<Image, String> {
    let [width, height] = screen.size_in_pixels;
    let target = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("window picture"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = target.create_view(&wgpu::TextureViewDescriptor::default());
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    let extra = renderer.update_buffers(device, queue, &mut encoder, primitives, screen);
    {
        let mut pass = encoder
            .begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("window picture"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::WHITE),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            })
            .forget_lifetime();
        renderer.render(&mut pass, primitives, screen);
    }
    queue.submit(extra.into_iter().chain([encoder.finish()]));
    Ok(Image {
        width,
        height,
        rgba: read_texture(device, queue, &target, width, height)?,
    })
}

/// Whether `SIMPLESIM_DEFORMED` asks for the deformed shape (`1`, `true` or `yes`).
pub fn deformed_from_env(value: Option<&str>) -> bool {
    value.is_some_and(|v| matches!(v.trim(), "1" | "true" | "yes"))
}

/// The legend of a solved picture. The colour bar is always drawn. With `deformed`, the view
/// shows the deformed shape at the suggested scale and the
/// legend carries its "Shown N× larger" label; otherwise the shape is at true size.
pub fn legend_for_results(
    project: &simplesim_core::Project,
    results: &simplesim_core::run::RunResults,
    view: &mut ViewState,
    deformed: bool,
    plot: Plot,
    criterion: FosCriterion,
) -> Option<LegendSpec> {
    view.show_deformed = deformed;
    if deformed {
        view.deform_scale = plots::rounded_scale(plots::suggested_scale(results));
    }
    let mut spec = plots::plot_data(results, plot, criterion).map(|data| LegendSpec {
        plot,
        title: plots::legend_title(plot, criterion),
        range: data.range,
        deform: deformed.then(|| plots::deform_label(view.deform_scale)),
    })?;
    // Shells and beams: the range of what is drawn, and the side of the sheets.
    if results.thin.is_some() {
        spec.range = crate::results::thin_draw::draw(
            results,
            &crate::results::thin_draw::Materials::of(project, results),
            plot,
            criterion,
            ColorMap::Viridis,
            None,
            Default::default(),
            &crate::results::thin_draw::Shown::all(),
        )?
        .view
        .range;
        let sheets = results.thin.as_ref().is_some_and(|t| !t.shells.is_empty());
        if sheets && crate::results::thin_draw::has_sides(plot) {
            spec.title = format!("{}, highest of both sides", spec.title);
        }
    }
    Some(spec)
}

/// The plot named by the `SIMPLESIM_PLOT` hook: `von-mises` (also when unset),
/// `displacement`, `ux|uy|uz`, `stress-x|y|z` (also `sxx` ...), `sxy|syz|szx`, `p1`, `p2`, `p3`, `tresca`, `fos`, `mesh-quality`, and for 2D results
/// `hoop`, `radial`, `axial` (axisymmetric), `stress-u`, `stress-v` (plane), and the strain
/// plots `strain` (equivalent), `strain-x|y|z`, `shear-xy|yz|zx`, `e1|e2|e3` (principal),
/// `strain-u|v` (plane) and `strain-radial|axial|hoop` (axisymmetric), ignoring case.
pub fn plot_from_text(text: Option<&str>) -> Result<Plot, String> {
    let Some(text) = text else {
        return Ok(Plot::VonMises);
    };
    match text.trim().to_ascii_lowercase().as_str() {
        "" | "von-mises" | "vm" => Ok(Plot::VonMises),
        "displacement" => Ok(Plot::Displacement),
        "ux" => Ok(Plot::DisplacementX),
        "uy" => Ok(Plot::DisplacementY),
        "uz" => Ok(Plot::DisplacementZ),
        "sx" | "sxx" | "stress-x" => Ok(Plot::StressX),
        "sy" | "syy" | "stress-y" => Ok(Plot::StressY),
        "sz" | "szz" | "stress-z" => Ok(Plot::StressZ),
        "sxy" | "tau-xy" => Ok(Plot::StressXY),
        "syz" | "tau-yz" => Ok(Plot::StressYZ),
        "szx" | "tau-zx" => Ok(Plot::StressZX),
        "p1" => Ok(Plot::PrincipalP1),
        "p2" => Ok(Plot::PrincipalP2),
        "p3" => Ok(Plot::PrincipalP3),
        "tresca" => Ok(Plot::Tresca),
        "fos" => Ok(Plot::FactorOfSafety),
        "mesh-quality" | "quality" => Ok(Plot::MeshQuality),
        "error-estimate" | "error" => Ok(Plot::ErrorEstimate),
        "strain" | "equivalent-strain" => Ok(Plot::EquivalentStrain),
        "strain-x" | "ex" => Ok(Plot::StrainX),
        "strain-y" | "ey" => Ok(Plot::StrainY),
        "strain-z" | "ez" => Ok(Plot::StrainZ),
        "shear-xy" | "gxy" => Ok(Plot::ShearXY),
        "shear-yz" | "gyz" => Ok(Plot::ShearYZ),
        "shear-zx" | "gzx" => Ok(Plot::ShearZX),
        "e1" => Ok(Plot::PrincipalE1),
        "e2" => Ok(Plot::PrincipalE2),
        "e3" => Ok(Plot::PrincipalE3),
        "strain-u" | "eu" => Ok(Plot::StrainU),
        "strain-v" | "ev" => Ok(Plot::StrainV),
        "strain-radial" | "er" => Ok(Plot::StrainRadial),
        "strain-axial" | "ea" => Ok(Plot::StrainAxial),
        "strain-hoop" | "eh" => Ok(Plot::StrainHoop),
        "hoop" => Ok(Plot::HoopStress),
        "radial" => Ok(Plot::RadialStress),
        "axial" => Ok(Plot::AxialStress),
        "stress-u" | "u" => Ok(Plot::StressU),
        "stress-v" | "v" => Ok(Plot::StressV),
        _ => Err(format!(
            "'{text}' is not a plot. Use von-mises, displacement, p1, p2, p3, tresca, fos, \
             mesh-quality, ux, uy, uz, stress-x, stress-y, stress-z, sxy, syz, szx, hoop, radial, axial, stress-u, stress-v, strain, strain-x, strain-y, \
             strain-z, shear-xy, shear-yz, shear-zx, e1, e2, e3, strain-u, strain-v, strain-radial, \
             strain-axial or strain-hoop."
        )),
    }
}

/// How a screenshot draws results of `dimension`: the `SIMPLESIM_SPIN` hook (`full`,
/// `wedge`, `off`; axisymmetric results only) and the `SIMPLESIM_THICKNESS` hook (`1`:
/// plane-stress results as a slab).
pub fn shape_from_env(
    dimension: simplesim_core::Dimension,
    spin: Option<&str>,
    thickness: Option<&str>,
) -> Result<crate::results::Shape, String> {
    let spin = match spin {
        None => crate::results::Spin::Off,
        Some(text) => crate::results::Spin::from_text(text)
            .ok_or_else(|| format!("'{text}' is not a spin. Use full, wedge or off."))?,
    };
    Ok(crate::results::Shape::choose(
        dimension,
        spin,
        deformed_from_env(thickness),
    ))
}

/// The criterion named by the `SIMPLESIM_FOS` hook (the command-line names, see
/// `FosCriterion::cli_name`); von Mises when unset.
pub fn criterion_from_text(text: Option<&str>) -> Result<FosCriterion, String> {
    match text {
        None => Ok(FosCriterion::default()),
        Some(t) => FosCriterion::from_cli_name(t).ok_or_else(|| {
            format!(
                "'{t}' is not a criterion. Use {}.",
                FosCriterion::ALL.map(FosCriterion::cli_name).join(", ")
            )
        }),
    }
}

/// Makes the screenshot and writes it to `out`. With `solve`, the project is solved first,
/// the von Mises results are drawn with the colour legend at true size
/// (`SIMPLESIM_PLOT` picks another plot and `SIMPLESIM_FOS` the factor-of-safety
/// criterion). With the environment
/// hook `SIMPLESIM_DEFORMED=1` the deformed shape is shown at the suggested scale with its
/// "Shown N× larger" label.
pub fn run(out: &Path, input: Option<&Path>, solve: bool) -> Result<(), String> {
    if solve
        && !input.is_some_and(|p| {
            p.extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("ssim"))
        })
    {
        return Err(
            "--run needs a project file (.ssim) with a material, a fixture and a load.".into(),
        );
    }
    let mut loaded = load(input)?;
    if let Ok(mode) = std::env::var("SIMPLESIM_COMPARE")
        && !matches!(mode.trim(), "" | "0")
    {
        // For checks: Compare, the studies side by side (see `compare::screenshot`).
        return crate::compare::screenshot::run(out, loaded, solve, &mode);
    }
    if let Ok(text) = std::env::var("SIMPLESIM_DESIGN") {
        // For checks: the Design study window with its table and graph (see
        // `design::screenshot`).
        return crate::design::screenshot::run(out, loaded, &text);
    }
    if let Ok(text) = std::env::var("SIMPLESIM_HELP") {
        // For checks: the help window on a page (see `help::screenshot`).
        return crate::help::screenshot::run(out, loaded, &text);
    }
    if let Ok(text) = std::env::var("SIMPLESIM_AGENT") {
        // For checks: the Agent tab with example suggestions (see `screenshot_agent`).
        return crate::screenshot_agent::run(out, loaded, &text);
    }
    if let Ok(text) = std::env::var("SIMPLESIM_FINE") {
        // For checks: the fine model screens of the whole window (see `screenshot_fine`).
        return crate::screenshot_fine::run(out, loaded, &text);
    }
    if let Ok(text) = std::env::var("SIMPLESIM_SECTION2D") {
        // For checks: the 2D shape view or panel (see `screenshot2d`).
        return crate::screenshot2d::run(out, loaded, &text);
    }
    if let Ok(text) = std::env::var("SIMPLESIM_SPLIT") {
        // For checks: the split line and split point editors and the work tree folder (see
        // `screenshot_split`).
        return crate::screenshot_split::run(out, loaded, &text);
    }
    if let Ok(text) = std::env::var("SIMPLESIM_START") {
        // For checks: the Start page (see `screenshot_start`).
        return crate::screenshot_start::run(out, &text);
    }
    if let Ok(text) = std::env::var("SIMPLESIM_THIN") {
        // For checks: the screens of shells and beams (see `screenshot_thin`).
        return crate::screenshot_thin::run(out, &text);
    }
    if let Ok(text) = std::env::var("SIMPLESIM_PARTS") {
        // For checks: the screens of a study with several parts (see `screenshot_parts`).
        return crate::screenshot_parts::run(out, &text);
    }
    if let Ok(text) = std::env::var("SIMPLESIM_TREE") {
        // For checks: the work tree over the 3D view, folded or open (see `screenshot_tree`).
        return crate::screenshot_tree::run(out, loaded, &text);
    }
    if let Ok(text) = std::env::var("SIMPLESIM_CUBE") {
        // For checks: the view cubes and the Section panel (see `screenshot_cube`).
        return crate::screenshot_cube::run(out, loaded, &text);
    }
    if let Ok(text) = std::env::var("SIMPLESIM_DIAGRAM") {
        // For checks: the Diagram window next to the 3D view (see `screenshot_diagram`).
        return crate::screenshot_diagram::run(out, loaded, &text, solve);
    }
    if let Ok(text) = std::env::var("SIMPLESIM_MESH_EDITOR") {
        // For checks: the Mesh editor beside the part (see `screenshot_mesh`).
        return crate::screenshot_mesh::run(out, loaded, &text);
    }
    if let Ok(text) = std::env::var("SIMPLESIM_EDITOR") {
        // For checks: an editor next to the 3D view with its symbols (see
        // `screenshot_editor`).
        return crate::screenshot_editor::run(out, loaded, &text);
    }
    if let Ok(text) = std::env::var("SIMPLESIM_RESULTS_TAB") {
        // For checks: the 3D view of the results next to the Results tab (see
        // `screenshot_results`).
        return crate::screenshot_results::run(out, loaded, &text, solve);
    }
    if let Ok(text) = std::env::var("SIMPLESIM_REPORT") {
        // For checks: the Report window (see `screenshot_report`).
        return crate::screenshot_report::run(out, loaded, &text);
    }
    if let Ok(text) = std::env::var("SIMPLESIM_KEYS") {
        // For checks: the Settings window on its Keys and mouse tab (see `screenshot_keys`).
        return crate::screenshot_keys::run(out, loaded, &text);
    }
    if let Ok(text) = std::env::var("SIMPLESIM_PROFILE_QUESTION") {
        // For checks: the first-start question (see `screenshot_profile`).
        return crate::screenshot_profile::run(out, loaded, &text);
    }
    if let Ok(text) = std::env::var("SIMPLESIM_MATERIALS") {
        // For checks: the Materials tab alone (see `screenshot_materials`).
        return crate::screenshot_materials::run(out, loaded, &text);
    }
    if let Ok(text) = std::env::var("SIMPLESIM_STUDIES") {
        // For checks: the study manager under the 3D view (see `screenshot_studies`).
        return crate::screenshot_studies::run(out, loaded, &text, solve);
    }
    let component_text = std::env::var("SIMPLESIM_COMPONENT").ok();
    if component_text.is_some() {
        crate::screenshot_editor::add_example_system(&mut loaded.doc)?;
    }
    let display = loaded
        .part
        .as_ref()
        .map(|(_, m)| PartDisplay::new(Arc::clone(m)));
    let part = loaded
        .part
        .as_ref()
        .zip(display.as_ref())
        .map(|((id, _), d)| (*id, d));
    let mut symbols = match (&part, loaded.doc.active_study()) {
        (Some((id, d)), Some(study)) => symbols_for(loaded.doc.project(), study, *id, d),
        _ => Vec::new(),
    };
    // `SIMPLESIM_COMPONENT=stress:hoop` (see `results::component::from_text`): the project
    // gets the example coordinate system, with its triad drawn, and the component is plotted.
    let component = match &component_text {
        Some(text) => Some(crate::results::component::from_text(
            loaded.doc.project(),
            text,
        )?),
        None => None,
    };
    if component.is_some() {
        symbols.extend(crate::editors::coord_system::triads(
            loaded.doc.project(),
            crate::settings::UiMode::Advanced,
            None,
            loaded
                .doc
                .project()
                .coordinate_systems
                .first()
                .map(|c| c.id),
        ));
    }
    let message = part.is_none().then(|| ("No part yet.".to_string(), false));
    let input = ViewInput {
        part,
        symbols: &symbols,
        dark: false,
        message,
    };
    let mut view = ViewState::new();
    let mut legend_spec = None;
    if let Ok(text) = std::env::var("SIMPLESIM_SECTION") {
        // For checks: a section view, for example `z`, `x=12.5` or `-y` (see
        // `ViewState::set_section_from_text`).
        view.set_section_from_text(&text, display.as_ref().and_then(|d| d.bounding_box()))?;
    }
    if let Ok(text) = std::env::var("SIMPLESIM_STYLE") {
        // For checks: the display style, for example `wireframe` or `mesh`.
        view.style = crate::view3d::DisplayStyle::from_text(&text).ok_or_else(|| {
            format!("'{text}' is not a style. Use shaded, edges, wireframe or mesh.")
        })?;
    }
    if solve {
        let study = loaded
            .doc
            .active_study()
            .ok_or("The project has no study.")?
            .id;
        let control = simplesim_core::run::RunControl::new();
        if std::env::var_os("SIMPLESIM_TIMINGS").is_some() {
            // For measuring: the stage timings of the run and the first picture go to
            // the error output at the end.
            simplesim_core::timing::start();
        }
        let results = crate::run::solve_study(loaded.doc.project(), study, &control)
            .map_err(|e| e.to_string())?;
        let plot = if component.is_some() {
            Plot::Component
        } else {
            plot_from_text(std::env::var("SIMPLESIM_PLOT").ok().as_deref())?
        };
        let criterion = criterion_from_text(std::env::var("SIMPLESIM_FOS").ok().as_deref())?;
        if plot == Plot::FactorOfSafety {
            results
                .check_strengths(criterion)
                .map_err(|e| e.to_string())?;
        }
        // 2D results: flat and face-on, or spun / as a slab (`SIMPLESIM_SPIN=full|wedge`,
        // `SIMPLESIM_THICKNESS=1`).
        let shape = shape_from_env(
            results.dimension,
            std::env::var("SIMPLESIM_SPIN").ok().as_deref(),
            std::env::var("SIMPLESIM_THICKNESS").ok().as_deref(),
        )?;
        crate::results::plane2d::aim_camera(&results, shape, &mut view);
        view.set_results(simplesim_core::timing::time("results: plot values", || {
            // Shells and beams with the project, as the window draws them.
            if results.thin.is_some() {
                return crate::results::thin_draw::draw(
                    &results,
                    &crate::results::thin_draw::Materials::of(loaded.doc.project(), &results),
                    plot,
                    criterion,
                    ColorMap::Viridis,
                    component.as_ref(),
                    Default::default(),
                    &crate::results::thin_draw::Shown::all(),
                )
                .map(|d| d.view);
            }
            plots::build_view_with(
                &results,
                plot,
                criterion,
                ColorMap::Viridis,
                component.as_ref(),
            )
            .map(|flat| crate::results::plane2d::shaped_view(flat, shape).view)
        }));
        // For checks: one frame of the deformation animation, `SIMPLESIM_ANIMATE_PHASE=0..1`.
        let phase = crate::view3d::animation::phase_from_env(
            std::env::var("SIMPLESIM_ANIMATE_PHASE").ok().as_deref(),
        );
        legend_spec = legend_for_results(
            loaded.doc.project(),
            &results,
            &mut view,
            phase.is_some()
                || deformed_from_env(std::env::var("SIMPLESIM_DEFORMED").ok().as_deref()),
            plot,
            criterion,
        );
        if let Some(c) = &component {
            let data = crate::results::component::plot_data(&results, c)?;
            legend_spec = Some(LegendSpec {
                plot,
                title: c.legend_title(),
                range: data.range,
                deform: legend_spec.and_then(|l| l.deform),
            });
        }
        // For checks: iso / clip, for example `ge:120`, `le:120`, `surface:120` or `lines:120` (2D).
        if let Ok(text) = std::env::var("SIMPLESIM_ISO") {
            view.set_iso(crate::view3d::iso::IsoState::from_text(&text)?);
        }
        if let Some(phase) = phase {
            view.animate = true;
            view.animation_phase = phase;
        }
    }
    let (device, queue) = headless_device()?;
    let draw = simplesim_core::timing::Stage::begin("draw: first picture (all)");
    let mut image = render_image(&mut view, &input, &device, &queue, [WIDTH, HEIGHT])?;
    draw.end();
    if simplesim_core::timing::is_on() {
        for (stage, seconds) in simplesim_core::timing::finish() {
            eprintln!("| {stage} | {seconds:.3} s |");
        }
    }
    if let Some(spec) = &legend_spec {
        draw_legend(&mut image, &device, &queue, spec)?;
    }
    if std::env::var("SIMPLESIM_ISO").is_ok()
        && let Some(range) = view.results().map(|r| r.range)
    {
        // The Iso / clip panel, drawn by the same code as the window, at the top right.
        let plot = plot_from_text(std::env::var("SIMPLESIM_PLOT").ok().as_deref())?;
        let model = crate::layout::iso_panel::Model {
            state: view.iso(),
            range,
            two_d: view.results().is_some_and(|r| r.mesh.is_2d()),
            problem: view.iso_problem.clone(),
            counts: view.iso_overlay.as_ref().map(|o| (o.kept, o.total)),
            big: false,
            lines: (view.iso().mode == crate::view3d::iso::IsoMode::Lines)
                .then(|| view.iso_overlay.as_ref().map(|o| o.lines.len()))
                .flatten(),
        };
        draw_overlay(&mut image, &device, &queue, |ui, screen| {
            let rect = egui::Rect::from_min_size(
                screen.right_top() + egui::vec2(-292.0, 12.0),
                egui::vec2(280.0, 330.0),
            );
            ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.set_width(260.0);
                    crate::layout::iso_panel::contents(ui, &model, &|v| plots::value_text(plot, v));
                });
            });
        })?;
    }
    std::fs::write(out, bmp_bytes(&image))
        .map_err(|e| format!("Could not write '{}': {e}", out.display()))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::results::plots;
    use crate::view3d::ResultsView;
    use crate::view3d::colormap::ColorMap;
    use crate::view3d::scene::test_data::{box_display, two_tets};

    /// A device, or `None` (the test is skipped) where there is no graphics at all. Set
    /// `SIMPLESIM_REQUIRE_GPU=1` to fail instead of skipping.
    fn device() -> Option<(wgpu::Device, wgpu::Queue)> {
        match headless_device() {
            Ok(d) => Some(d),
            Err(e) => {
                assert!(
                    !std::env::var("SIMPLESIM_REQUIRE_GPU").is_ok_and(|v| v == "1"),
                    "a graphics device is required (SIMPLESIM_REQUIRE_GPU=1): {e}"
                );
                eprintln!("skipped: {e}");
                None
            }
        }
    }

    fn dump(image: &Image, name: &str) {
        if let Some(dir) = std::env::var_os("SIMPLESIM_SCREENSHOT_DIR") {
            let _ = std::fs::write(Path::new(&dir).join(name), bmp_bytes(image));
        }
    }

    #[test]
    fn bmp_has_a_valid_header_and_the_right_size() {
        let image = Image {
            width: 3,
            height: 2,
            rgba: (0..24).collect(),
        };
        let bmp = bmp_bytes(&image);
        assert_eq!(&bmp[..2], b"BM");
        // 3 pixels * 3 bytes = 9, padded to 12; two rows.
        assert_eq!(bmp.len(), 54 + 24);
        assert_eq!(
            u32::from_le_bytes(bmp[2..6].try_into().unwrap()) as usize,
            bmp.len()
        );
        assert_eq!(u32::from_le_bytes(bmp[18..22].try_into().unwrap()), 3);
        assert_eq!(u32::from_le_bytes(bmp[22..26].try_into().unwrap()), 2);
        // The first stored row is the bottom row; pixels are stored as B, G, R.
        let bottom_first = image.pixel(0, 1);
        assert_eq!(
            &bmp[54..57],
            &[bottom_first[2], bottom_first[1], bottom_first[0]]
        );
    }

    #[test]
    fn a_box_part_shows_in_the_picture() {
        let Some((device, queue)) = device() else {
            return;
        };
        let mesh = Arc::new(box_display());
        let part = PartDisplay::new(Arc::clone(&mesh));
        let input = ViewInput {
            part: Some((PartId(1), &part)),
            symbols: &[],
            dark: false,
            message: None,
        };
        let mut view = ViewState::new();
        let image = render_image(&mut view, &input, &device, &queue, [WIDTH, HEIGHT]).unwrap();
        assert_eq!((image.width, image.height), (WIDTH, HEIGHT));
        dump(&image, "box.bmp");
        let centre = image.pixel(WIDTH / 2, HEIGHT / 2);
        let corner = image.pixel(2, 2);
        assert_ne!(centre, corner, "the part should differ from the background");
        // The box is grey (no strong colour), the light background is lighter than the
        // dark one.
        let mut dark_view = ViewState::new();
        let dark_input = ViewInput {
            dark: true,
            ..input
        };
        let dark = render_image(
            &mut dark_view,
            &dark_input,
            &device,
            &queue,
            [WIDTH, HEIGHT],
        )
        .unwrap();
        let (light_bg, dark_bg) = (image.pixel(2, 2), dark.pixel(2, 2));
        assert!(light_bg[0] > dark_bg[0] + 40, "{light_bg:?} vs {dark_bg:?}");
        assert_eq!(dark.pixel(WIDTH / 2, HEIGHT / 2), centre);
    }

    #[test]
    fn selected_and_hovered_faces_are_blue() {
        let Some((device, queue)) = device() else {
            return;
        };
        let part = PartDisplay::new(Arc::new(box_display()));
        let input = ViewInput {
            part: Some((PartId(1), &part)),
            symbols: &[],
            dark: false,
            message: None,
        };
        let mut plain_view = ViewState::new();
        let plain =
            render_image(&mut plain_view, &input, &device, &queue, [WIDTH, HEIGHT]).unwrap();
        let mut view = ViewState::new();
        // The isometric view looks at the +Z, -Y and +X faces.
        view.selected_faces.insert(simplesim_core::FaceId(6));
        let blue = render_image(&mut view, &input, &device, &queue, [WIDTH, HEIGHT]).unwrap();
        dump(&blue, "box-selected.bmp");
        let differing = plain
            .rgba
            .chunks(4)
            .zip(blue.rgba.chunks(4))
            .filter(|(a, b)| {
                let blueish = |p: &[u8]| i32::from(p[2]) - i32::from(p[0]) > 30;
                blueish(b) && !blueish(a)
            })
            .count();
        assert!(differing > 1000, "only {differing} pixels turned blue");
    }

    /// The whole command on a real STEP file (needs Gmsh and a graphics device; skipped
    /// where either is missing unless `SIMPLESIM_REQUIRE_GMSH=1` / `SIMPLESIM_REQUIRE_GPU=1`).
    #[test]
    fn the_screenshot_command_draws_a_step_file() {
        if !simplesim_mesh::is_available() {
            assert!(
                !std::env::var("SIMPLESIM_REQUIRE_GMSH").is_ok_and(|v| v == "1"),
                "Gmsh is required (SIMPLESIM_REQUIRE_GMSH=1) but could not be loaded"
            );
            eprintln!("skipped: the Gmsh library is not available");
            return;
        }
        if device().is_none() {
            return;
        }
        let step =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../simplesim-mesh/tests/data/bracket.step");
        let out = std::env::temp_dir().join(format!("simplesim-shot-{}.bmp", std::process::id()));
        run(&out, Some(&step), false).unwrap();
        let bmp = std::fs::read(&out).unwrap();
        let _ = std::fs::remove_file(&out);
        assert_eq!(&bmp[..2], b"BM");
        assert_eq!(u32::from_le_bytes(bmp[18..22].try_into().unwrap()), WIDTH);
        assert_eq!(u32::from_le_bytes(bmp[22..26].try_into().unwrap()), HEIGHT);
        // Pixel test: the middle of the picture (the part) differs from the corner
        // (the background). Rows are bottom-up, 3 bytes per pixel, padded to 4.
        let row = (WIDTH as usize * 3).div_ceil(4) * 4;
        let px = |x: usize, y_from_top: usize| {
            let y = HEIGHT as usize - 1 - y_from_top;
            let i = 54 + y * row + x * 3;
            [bmp[i], bmp[i + 1], bmp[i + 2]]
        };
        assert_ne!(
            px(WIDTH as usize / 2 + 40, HEIGHT as usize / 2 + 80),
            px(2, 2)
        );
    }

    /// Counts the neutral dark pixels (text) and the strongly coloured pixels (the colour
    /// bar) in a rectangle of the picture.
    fn legend_pixels(image: &Image, x0: u32, y0: u32, x1: u32, y1: u32) -> (usize, usize) {
        let (mut text, mut coloured) = (0, 0);
        for y in y0..y1 {
            for x in x0..x1 {
                let [r, g, b, _] = image.pixel(x, y);
                let max = r.max(g).max(b);
                let min = r.min(g).min(b);
                if max < 150 && max - min < 30 {
                    text += 1;
                } else if max - min > 60 {
                    coloured += 1;
                }
            }
        }
        (text, coloured)
    }

    #[test]
    fn the_legend_is_drawn_bottom_right_with_its_labels() {
        let Some((device, queue)) = device() else {
            return;
        };
        let grey = [200u8, 200, 200, 255];
        let blank = || Image {
            width: WIDTH,
            height: HEIGHT,
            rgba: grey.repeat((WIDTH * HEIGHT) as usize),
        };
        let spec = LegendSpec {
            plot: Plot::VonMises,
            title: Plot::VonMises.legend_title().into(),
            range: [0.0, 250.0],
            deform: None,
        };
        let plain = blank();
        let mut with = blank();
        draw_legend(&mut with, &device, &queue, &spec).unwrap();
        dump(&with, "legend.bmp");
        // The legend sits in the bottom-right corner: the bar and its labels are there.
        let (text, coloured) = legend_pixels(&with, 1070, 530, 1270, 790);
        assert!(text > 100, "only {text} label pixels");
        assert!(coloured > 200, "only {coloured} colour bar pixels");
        let (plain_text, plain_coloured) = legend_pixels(&plain, 1070, 530, 1270, 790);
        assert_eq!((plain_text, plain_coloured), (0, 0));
        // Nothing far from the corner changes.
        assert_eq!(with.pixel(2, 2), plain.pixel(2, 2));
        assert_eq!(
            with.pixel(WIDTH / 2, HEIGHT / 2),
            plain.pixel(WIDTH / 2, HEIGHT / 2)
        );
    }

    #[test]
    fn the_deformed_label_only_shows_when_the_hook_asks_for_it() {
        use simplesim_core::run::{FeMesh, RunResults};
        let doc = Document::new();
        let study = doc.active_study().unwrap().id;
        let results = RunResults {
            error_estimate: None,
            adaptive: None,
            assembly: None,
            thin: None,
            strain: Vec::new(),
            reactions: Vec::new(),
            dimension: simplesim_core::Dimension::Solid3d,
            study,
            inputs_hash: String::new(),
            mesh: Arc::new(FeMesh::default()),
            displacement: vec![],
            stress: vec![],
            von_mises: vec![1.0, 2.0],
            yield_strength: None,
            ultimate_strength: None,
            compressive_strength: None,
            reaction_total: [0.0; 3],
            applied_total: [0.0; 3],
            checks: Default::default(),
            mesh_seconds: 0.0,
            solve_seconds: 0.0,
        };
        assert!(deformed_from_env(Some("1")));
        assert!(deformed_from_env(Some(" yes ")));
        assert!(!deformed_from_env(Some("0")));
        assert!(!deformed_from_env(None));
        // Default: true size, colour bar only, no label.
        let mut view = ViewState::new();
        let plain = legend_for_results(
            &simplesim_core::Project::new("p"),
            &results,
            &mut view,
            deformed_from_env(None),
            Plot::VonMises,
            FosCriterion::VonMises,
        )
        .unwrap();
        assert_eq!(plain.deform, None);
        assert!(!view.show_deformed);
        // With SIMPLESIM_DEFORMED=1: the deformed shape and its label.
        let mut view = ViewState::new();
        let shown = legend_for_results(
            &simplesim_core::Project::new("p"),
            &results,
            &mut view,
            deformed_from_env(Some("1")),
            Plot::VonMises,
            FosCriterion::VonMises,
        )
        .unwrap();
        assert!(view.show_deformed);
        assert!(
            shown
                .deform
                .as_deref()
                .is_some_and(|t| t.starts_with("Shown"))
        );
    }

    #[test]
    fn plot_and_criterion_hooks() {
        assert_eq!(plot_from_text(None), Ok(Plot::VonMises));
        assert_eq!(plot_from_text(Some("P1")), Ok(Plot::PrincipalP1));
        assert_eq!(plot_from_text(Some("p3")), Ok(Plot::PrincipalP3));
        assert_eq!(plot_from_text(Some("tresca")), Ok(Plot::Tresca));
        assert_eq!(plot_from_text(Some("fos")), Ok(Plot::FactorOfSafety));
        assert!(
            plot_from_text(Some("sideways"))
                .unwrap_err()
                .contains("not a plot")
        );
        assert_eq!(criterion_from_text(None), Ok(FosCriterion::VonMises));
        assert_eq!(
            criterion_from_text(Some("mohr-coulomb")),
            Ok(FosCriterion::MohrCoulomb)
        );
        assert!(criterion_from_text(Some("x")).is_err());
    }

    #[test]
    fn the_deformed_shape_label_is_drawn_with_the_legend() {
        let Some((device, queue)) = device() else {
            return;
        };
        let blank = || Image {
            width: WIDTH,
            height: HEIGHT,
            rgba: [200u8, 200, 200, 255].repeat((WIDTH * HEIGHT) as usize),
        };
        let mut without = blank();
        let plain_spec = LegendSpec {
            plot: Plot::VonMises,
            title: Plot::VonMises.legend_title().into(),
            range: [0.0, 250.0],
            deform: None,
        };
        draw_legend(&mut without, &device, &queue, &plain_spec).unwrap();
        let mut with = blank();
        let labelled = LegendSpec {
            deform: Some(plots::deform_label(250.0)),
            ..plain_spec
        };
        draw_legend(&mut with, &device, &queue, &labelled).unwrap();
        dump(&with, "legend-deformed.bmp");
        // The label adds text under the colour bar.
        let (text_without, _) = legend_pixels(&without, 1070, 530, 1270, 790);
        let (text_with, _) = legend_pixels(&with, 1070, 530, 1270, 790);
        assert!(
            text_with > text_without + 100,
            "{text_with} text pixels with the label, {text_without} without"
        );
    }

    #[test]
    fn symbols_are_drawn_green_and_red() {
        use crate::view3d::{Symbol, SymbolKind};
        let Some((device, queue)) = device() else {
            return;
        };
        let part = PartDisplay::new(Arc::new(box_display()));
        let symbols = [
            Symbol::new(
                SymbolKind::Fixture,
                glam::Vec3::new(10.0, 10.0, 15.0),
                glam::Vec3::X,
                glam::Vec3::X,
            ),
            Symbol::new(
                SymbolKind::Force,
                glam::Vec3::new(5.0, 10.0, 30.0),
                -glam::Vec3::Z,
                glam::Vec3::Z,
            ),
        ];
        let input = ViewInput {
            part: Some((PartId(1), &part)),
            symbols: &symbols,
            dark: false,
            message: None,
        };
        let mut view = ViewState::new();
        let with = render_image(&mut view, &input, &device, &queue, [WIDTH, HEIGHT]).unwrap();
        dump(&with, "box-symbols.bmp");
        let count = |image: &Image, f: &dyn Fn(i32, i32, i32) -> bool| {
            image
                .rgba
                .chunks(4)
                .filter(|p| f(i32::from(p[0]), i32::from(p[1]), i32::from(p[2])))
                .count()
        };
        let green = count(&with, &|r, g, b| g > r + 40 && g > b + 40);
        let red = count(&with, &|r, g, b| r > g + 60 && r > b + 60);
        assert!(green > 200, "only {green} green pixels");
        assert!(red > 200, "only {red} red pixels");
        // Symbols off: none of them.
        let mut hidden = ViewState::new();
        hidden.show_symbols = false;
        let without = render_image(&mut hidden, &input, &device, &queue, [WIDTH, HEIGHT]).unwrap();
        assert_eq!(count(&without, &|r, g, b| g > r + 40 && g > b + 40), 0);
        assert_eq!(count(&without, &|r, g, b| r > g + 60 && r > b + 60), 0);
    }

    #[test]
    fn a_contour_is_coloured_by_the_values() {
        let Some((device, queue)) = device() else {
            return;
        };
        let mesh = Arc::new(two_tets());
        for color_map in [ColorMap::Viridis, ColorMap::Rainbow] {
            let mut view = ViewState::new();
            view.set_results(Some(ResultsView {
                displacement: vec![[0.0; 3]; mesh.nodes.len()],
                values: mesh.nodes.iter().map(|p| p[2]).collect(),
                mesh: Arc::clone(&mesh),
                range: [0.0, 10.0],
                color_map,
                bands: 0,
                reverse: false,
                element_values: None,
            }));
            let input = ViewInput {
                part: None,
                symbols: &[],
                dark: false,
                message: None,
            };
            let image = render_image(&mut view, &input, &device, &queue, [WIDTH, HEIGHT]).unwrap();
            dump(&image, &format!("contour-{}.bmp", color_map.label()));
            // Many different colours: a contour, not a flat grey part.
            let mut colours = std::collections::BTreeSet::new();
            for px in image.rgba.chunks(4) {
                colours.insert([px[0] / 16, px[1] / 16, px[2] / 16]);
            }
            assert!(
                colours.len() > 12,
                "{color_map:?}: {} colours",
                colours.len()
            );
        }
    }

    #[test]
    fn the_2d_hooks_name_the_2d_plots_and_the_spin() {
        use crate::results::{Shape, Spin};
        use simplesim_core::Dimension;
        assert_eq!(plot_from_text(Some("hoop")).unwrap(), Plot::HoopStress);
        assert_eq!(plot_from_text(Some("Radial")).unwrap(), Plot::RadialStress);
        assert_eq!(plot_from_text(Some("axial")).unwrap(), Plot::AxialStress);
        assert_eq!(plot_from_text(Some("stress-u")).unwrap(), Plot::StressU);
        assert_eq!(plot_from_text(Some("stress-v")).unwrap(), Plot::StressV);
        let axi = Dimension::Axisymmetric;
        assert_eq!(shape_from_env(axi, None, None).unwrap(), Shape::Flat);
        assert_eq!(
            shape_from_env(axi, Some("full"), None).unwrap(),
            Shape::Spun(Spin::Full)
        );
        assert_eq!(
            shape_from_env(axi, Some("wedge"), None).unwrap(),
            Shape::Spun(Spin::Wedge)
        );
        assert!(shape_from_env(axi, Some("sideways"), None).is_err());
        let plate = Dimension::PlaneStress { thickness: 3.0 };
        assert_eq!(
            shape_from_env(plate, None, Some("1")).unwrap(),
            Shape::Slab(3.0)
        );
        // A 3D result ignores both hooks.
        assert_eq!(
            shape_from_env(Dimension::Solid3d, Some("full"), Some("1")).unwrap(),
            Shape::Solid
        );
    }

    #[test]
    fn the_plot_hook_knows_mesh_quality() {
        assert_eq!(plot_from_text(Some("mesh-quality")), Ok(Plot::MeshQuality));
        assert_eq!(plot_from_text(Some("Quality")), Ok(Plot::MeshQuality));
        assert_eq!(
            plot_from_text(Some("error-estimate")),
            Ok(Plot::ErrorEstimate)
        );
    }
}

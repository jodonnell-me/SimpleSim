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
use simplesim_core::{Command, PartId, StepFile};

use crate::document::Document;
use crate::view3d::render::Renderer;
use crate::view3d::widget::ViewInput;
use crate::view3d::{PartDisplay, ViewState, shown_part, symbols_for};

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
struct Loaded {
    doc: Document,
    part: Option<(PartId, Arc<DisplayMesh>)>,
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
                simplesim_mesh::import_cad(&p.step.file_name, &p.step.bytes)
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

/// Makes the screenshot and writes it to `out`. With `solve`, the project is solved first
/// and the von Mises results are drawn (the legend is drawn by the window, not here).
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
    let loaded = load(input)?;
    let display = loaded
        .part
        .as_ref()
        .map(|(_, m)| PartDisplay::new(Arc::clone(m)));
    let part = loaded
        .part
        .as_ref()
        .zip(display.as_ref())
        .map(|((id, _), d)| (*id, d));
    let symbols = match (&part, loaded.doc.active_study()) {
        (Some((id, d)), Some(study)) => symbols_for(loaded.doc.project(), study, *id, d),
        _ => Vec::new(),
    };
    let message = part.is_none().then(|| ("No part yet.".to_string(), false));
    let input = ViewInput {
        part,
        symbols: &symbols,
        dark: false,
        message,
    };
    let mut view = ViewState::new();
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
        let results = simplesim_solver::run_study(
            loaded.doc.project(),
            study,
            |part, settings, ctl| {
                simplesim_mesh::mesh_part(part, settings, ctl).map_err(|e| e.to_string())
            },
            &control,
        )
        .map_err(|e| e.to_string())?;
        view.set_results(crate::results::plots::build_view(
            &results,
            crate::results::Plot::VonMises,
            crate::view3d::ColorMap::Viridis,
        ));
    }
    let (device, queue) = headless_device()?;
    let image = render_image(&mut view, &input, &device, &queue, [WIDTH, HEIGHT])?;
    std::fs::write(out, bmp_bytes(&image))
        .map_err(|e| format!("Could not write '{}': {e}", out.display()))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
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

    #[test]
    fn symbols_are_drawn_green_and_red() {
        use crate::view3d::{Symbol, SymbolKind};
        let Some((device, queue)) = device() else {
            return;
        };
        let part = PartDisplay::new(Arc::new(box_display()));
        let symbols = [
            Symbol {
                kind: SymbolKind::Fixture,
                anchor: glam::Vec3::new(10.0, 10.0, 15.0),
                direction: glam::Vec3::X,
                normal: glam::Vec3::X,
            },
            Symbol {
                kind: SymbolKind::Force,
                anchor: glam::Vec3::new(5.0, 10.0, 30.0),
                direction: -glam::Vec3::Z,
                normal: glam::Vec3::Z,
            },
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
}

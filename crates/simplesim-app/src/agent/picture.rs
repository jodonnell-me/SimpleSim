//! The picture the AI asks for (`view_picture`, read-only): one window screenshot, the 3D
//! view cut out of it, scaled down so its long side is at most [`MAX_SIDE`] pixels, and sent
//! to every program waiting for it.
//!
//! The window is captured with `ViewportCommand::Screenshot` (like File → Export PNG). The
//! capture arrives a frame or more later; the requests stay queued meanwhile and the
//! connection threads, not the window, do the waiting. Nothing about the view, the project
//! or the selection changes.

use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::{Duration, Instant};

use egui::{ColorImage, Rect};
use simplesim_core::export::png_bytes;

use crate::app::SimpleSimApp;
use crate::results::plots;

/// The longest side of the picture the AI gets, in pixels.
pub const MAX_SIDE: usize = 1024;

/// How long a window screenshot may take before the waiting programs get an answer anyway.
pub const CAPTURE_TIMEOUT: Duration = Duration::from_secs(10);

/// Said when the view is not drawn (minimised window, no view area).
pub const NOT_ON_SCREEN: &str = "The 3D view is not on screen right now.";

/// Said while the studies are shown side by side.
pub const COMPARE_MODE: &str = "The studies are shown side by side (Compare), so there is no single 3D view. Leave Compare and ask again.";

/// Said when the window gave no screenshot in time.
pub const NO_ANSWER: &str = "The window did not give a picture within 10 seconds. Try again.";

/// A window screenshot that was asked for and has not arrived yet.
#[derive(Debug)]
pub(crate) struct Capture {
    image: Receiver<Arc<ColorImage>>,
    since: Instant,
    /// How many of the queued requests this capture answers (later ones wait for the next).
    serves: usize,
    /// Where the 3D view was and the scale of the window when it was asked for.
    rect: Rect,
    pixels_per_point: f32,
}

/// Scales tightly packed RGBA bytes (`width` x `height`) down by a box filter so the long
/// side is at most `max_side`, keeping the aspect ratio. A picture that already fits is
/// returned as it is. Each new pixel is the average of the source pixels it covers.
pub fn scale_down(
    rgba: &[u8],
    width: usize,
    height: usize,
    max_side: usize,
) -> (usize, usize, Vec<u8>) {
    let long = width.max(height);
    if long <= max_side || width == 0 || height == 0 || max_side == 0 {
        return (width, height, rgba.to_vec());
    }
    let ratio = max_side as f64 / long as f64;
    let new_w = ((width as f64 * ratio).round() as usize).clamp(1, max_side);
    let new_h = ((height as f64 * ratio).round() as usize).clamp(1, max_side);
    let mut out = Vec::with_capacity(new_w * new_h * 4);
    for ny in 0..new_h {
        let y0 = ny * height / new_h;
        let y1 = ((ny + 1) * height).div_ceil(new_h).clamp(y0 + 1, height);
        for nx in 0..new_w {
            let x0 = nx * width / new_w;
            let x1 = ((nx + 1) * width).div_ceil(new_w).clamp(x0 + 1, width);
            let mut sum = [0u64; 4];
            for y in y0..y1 {
                for x in x0..x1 {
                    let i = (y * width + x) * 4;
                    for (c, s) in sum.iter_mut().enumerate() {
                        *s += u64::from(rgba[i + c]);
                    }
                }
            }
            let n = ((y1 - y0) * (x1 - x0)) as u64;
            out.extend(sum.iter().map(|s| ((s + n / 2) / n) as u8));
        }
    }
    (new_w, new_h, out)
}

/// The PNG the AI gets: the view area of `window` (points, at `pixels_per_point`), scaled
/// to at most [`MAX_SIDE`] pixels on its long side.
///
/// # Errors
/// [`NOT_ON_SCREEN`] when the area holds no pixels of the window.
pub fn picture_png(
    window: &ColorImage,
    rect: Rect,
    pixels_per_point: f32,
) -> Result<Vec<u8>, String> {
    let (w, h, rgba) = crate::export::view_rgba(window, rect, pixels_per_point)
        .ok_or_else(|| NOT_ON_SCREEN.to_string())?;
    let (w, h, rgba) = scale_down(&rgba, w, h, MAX_SIDE);
    png_bytes(w as u32, h as u32, &rgba).ok_or_else(|| "The picture could not be made.".into())
}

impl SimpleSimApp {
    /// What the picture shows, in plain English, for the text that goes with it: the study,
    /// the plot and its unit, the deformed shape (on or off, with its scale) and the
    /// section (on or off).
    pub fn view_description(&self) -> String {
        let mut parts = Vec::new();
        if let Some(study) = self.doc.active_study() {
            parts.push(format!("Study: {}.", study.name));
        }
        if self.compare.is_on() {
            parts.push("The studies are shown side by side (Compare).".into());
        } else if self.view.showing_results() {
            if let Some((_, f)) =
                (self.results.fine_model()).and_then(|id| self.doc.project().fine_model(id))
            {
                parts.push(if self.results.fine_area().is_some() {
                    format!(
                        "Fine model '{}': its fine area in colour, the rest of the part in grey.",
                        f.name
                    )
                } else {
                    format!(
                        "The full run that drove fine model '{}' is shown, not the fine model.",
                        f.name
                    )
                });
            }
            let plot = self.results.plots().current();
            let unit = plot.unit();
            parts.push(if unit.is_empty() {
                format!("Plot: {} (no unit).", plot.label())
            } else {
                format!("Plot: {} in {unit}.", plot.label())
            });
        } else {
            parts.push("No result plot is shown; this is the part itself.".into());
        }
        parts.push(if self.view.shows_deformation() {
            format!(
                "Deformed shape: on ({}).",
                plots::deform_label(self.view.deform_scale).to_lowercase()
            )
        } else {
            "Deformed shape: off.".into()
        });
        parts.push(if self.view.section_on {
            format!(
                "Section: on (cut across the {:?} axis at {} mm).",
                self.view.section.axis,
                plots::plain_number(f64::from(self.view.section.offset))
            )
        } else {
            "Section: off.".into()
        });
        parts.join(" ")
    }

    /// Once per frame: finishes the window screenshot when it has arrived, and asks for one
    /// when requests are waiting. `ctx` is `None` in tests that run no frames.
    pub(crate) fn pictures_frame(&mut self, ctx: Option<&egui::Context>) {
        let timeout = self.agent.picture_timeout;
        if let Some(capture) = &self.agent.capture {
            let outcome = match capture.image.try_recv() {
                Ok(image) => Some(picture_png(&image, capture.rect, capture.pixels_per_point)),
                Err(TryRecvError::Disconnected) => Some(Err(NO_ANSWER.to_string())),
                Err(TryRecvError::Empty) if capture.since.elapsed() >= timeout => {
                    Some(Err(NO_ANSWER.to_string()))
                }
                Err(TryRecvError::Empty) => {
                    if let Some(ctx) = ctx {
                        ctx.request_repaint_after(Duration::from_millis(100));
                    }
                    None
                }
            };
            if let Some(png) = outcome {
                let serves = capture.serves.min(self.agent.picture_requests.len());
                self.agent.capture = None;
                for request in self.agent.picture_requests.drain(..serves) {
                    let _ = request.send(png.clone());
                }
            }
        }
        if self.agent.capture.is_some() || self.agent.picture_requests.is_empty() {
            return;
        }
        match self.capture_start(ctx) {
            Ok(capture) => self.agent.capture = Some(capture),
            Err(why) => {
                for request in self.agent.picture_requests.drain(..) {
                    let _ = request.send(Err(why.clone()));
                }
            }
        }
    }

    /// Asks the window for a screenshot, if the 3D view is on screen.
    fn capture_start(&self, ctx: Option<&egui::Context>) -> Result<Capture, String> {
        let Some(ctx) = ctx else {
            return Err("SimpleSim cannot take a picture right now.".into());
        };
        if self.compare.is_on() {
            return Err(COMPARE_MODE.into());
        }
        let rect = self
            .export
            .view_rect
            .filter(|r| r.width() >= 1.0 && r.height() >= 1.0)
            .ok_or_else(|| NOT_ON_SCREEN.to_string())?;
        if ctx.input(|i| i.viewport().minimized) == Some(true) {
            return Err(NOT_ON_SCREEN.into());
        }
        let (tx, image) = mpsc::channel();
        let repaint = ctx.clone();
        ctx.request_screenshot(move |image| {
            let _ = tx.send(image);
            repaint.request_repaint();
        });
        ctx.request_repaint();
        Ok(Capture {
            image,
            since: Instant::now(),
            serves: self.agent.picture_requests.len(),
            rect,
            pixels_per_point: ctx.pixels_per_point(),
        })
    }
}

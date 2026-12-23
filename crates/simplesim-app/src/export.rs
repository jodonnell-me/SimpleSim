//! File → Export results: VTU (ParaView), CSV (spreadsheets) and PNG (a picture of the 3D
//! view). Exports do not change the project, so they are not commands (like Measure). The
//! file writing is in [`simplesim_core::export`]; the command line uses the same functions.
//!
//! The PNG is a copy of what the window shows now: the 3D view with its colour legend,
//! markers and probe, at the size it has on screen. The window is captured by egui and the
//! area of the 3D view is cut out of it.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};

use egui::Rect;
use simplesim_core::export;

use crate::app::SimpleSimApp;

/// A picture on its way: the file it goes to and the receiver of the PNG bytes.
type PendingPicture = (PathBuf, Receiver<Result<Vec<u8>, String>>);

/// What the export needs to remember between frames.
#[derive(Default)]
pub struct ExportState {
    /// Where the 3D view was drawn in the last frame (points).
    pub view_rect: Option<Rect>,
    /// A picture that is on its way: the file it goes to and the answer when it is written.
    pending: Option<PendingPicture>,
}

/// The kinds of file the export menu offers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExportKind {
    /// VTU, for ParaView.
    Vtu,
    /// CSV, one row per node.
    Csv,
    /// PNG picture of the 3D view.
    Png,
}

impl ExportKind {
    /// The three kinds, in menu order.
    pub const ALL: [ExportKind; 3] = [Self::Vtu, Self::Csv, Self::Png];

    /// Menu text.
    pub fn label(self) -> &'static str {
        match self {
            Self::Vtu => "VTU file (ParaView)…",
            Self::Csv => "CSV file (spreadsheet)…",
            Self::Png => "PNG picture of the 3D view…",
        }
    }

    /// File extension without the dot.
    pub fn extension(self) -> &'static str {
        match self {
            Self::Vtu => "vtu",
            Self::Csv => "csv",
            Self::Png => "png",
        }
    }
}

/// The 3D view cut out of a captured window: width, height and tightly packed RGBA bytes.
/// `rect` is in points; `pixels_per_point` turns it into pixels. The area is cut to what the
/// window holds; `None` when nothing is left.
pub fn view_rgba(
    window: &egui::ColorImage,
    rect: Rect,
    pixels_per_point: f32,
) -> Option<(usize, usize, Vec<u8>)> {
    let [w, h] = window.resolution();
    let to_px = |v: f32, max: usize| ((v * pixels_per_point).round().max(0.0) as usize).min(max);
    let (x0, x1) = (to_px(rect.min.x, w), to_px(rect.max.x, w));
    let (y0, y1) = (to_px(rect.min.y, h), to_px(rect.max.y, h));
    if x1 <= x0 || y1 <= y0 {
        return None;
    }
    let raw = window.as_raw();
    let mut rgba = Vec::with_capacity((x1 - x0) * (y1 - y0) * 4);
    for y in y0..y1 {
        rgba.extend_from_slice(&raw[(y * w + x0) * 4..(y * w + x1) * 4]);
    }
    Some((x1 - x0, y1 - y0, rgba))
}

/// The part of a captured window that holds the 3D view, as PNG bytes (see [`view_rgba`]).
///
/// # Errors
/// A plain-English message when the area is empty or outside the picture.
pub fn view_png(
    window: &egui::ColorImage,
    rect: Rect,
    pixels_per_point: f32,
) -> Result<Vec<u8>, String> {
    let (w, h, rgba) = view_rgba(window, rect, pixels_per_point)
        .ok_or_else(|| "The 3D view is not on screen, so there is nothing to save.".to_string())?;
    export::png_bytes(w as u32, h as u32, &rgba)
        .ok_or_else(|| "The picture could not be made.".to_string())
}

/// "Saved <file>", with the note that the factor of safety was left out when it was (only
/// VTU and CSV files hold it; a picture shows the plot as it is).
pub fn saved_text(path: &Path, kind: ExportKind, left_out: Option<String>) -> String {
    match (kind, left_out) {
        (ExportKind::Vtu | ExportKind::Csv, Some(note)) => {
            format!("Saved {}. {note}", path.display())
        }
        _ => format!("Saved {}", path.display()),
    }
}

/// Asks where to save, with the right extension added if the name has none.
fn pick_path(kind: ExportKind, suggested_stem: &str) -> Option<PathBuf> {
    let ext = kind.extension();
    let mut path = rfd::FileDialog::new()
        .add_filter(ext.to_uppercase(), &[ext])
        .set_file_name(format!("{suggested_stem}.{ext}"))
        .save_file()?;
    if path.extension().is_none() {
        path.set_extension(ext);
    }
    Some(path)
}

impl SimpleSimApp {
    /// True when there are results to export.
    pub fn can_export(&self) -> bool {
        self.results.results().is_some()
    }

    /// Exports the shown results: asks for a file name, then writes the file. A PNG is
    /// written a frame or two later, when the window has been captured.
    pub fn export_results(&mut self, ctx: &egui::Context, kind: ExportKind) {
        if !self.can_export() {
            return;
        }
        let stem = self.export_stem();
        let Some(path) = pick_path(kind, &stem) else {
            return;
        };
        self.export_results_to(ctx, kind, &path);
    }

    /// The file name offered, without its ending. A fine model's results, and the full run
    /// shown for it (not the study's results for a draft study), say so.
    pub(crate) fn export_stem(&self) -> String {
        let project = self.doc.display_name();
        let project = project.trim_end_matches(".ssim");
        let fine = (self.results.fine_model()).and_then(|id| self.doc.project().fine_model(id));
        match fine {
            Some((_, f)) if self.results.fine_area().is_some() => {
                format!("{project} {} results", f.name)
            }
            Some((_, f)) => format!("{project} full run for {}", f.name),
            None => format!("{project} results"),
        }
    }

    /// Exports to a known path (no dialog).
    pub fn export_results_to(&mut self, ctx: &egui::Context, kind: ExportKind, path: &Path) {
        let units = self.doc.project().display_units;
        let criterion = self.results.criterion();
        let outcome = match (kind, self.results.results()) {
            (_, None) => return,
            (ExportKind::Vtu, Some(r)) => export::write_vtu(r, criterion, path),
            (ExportKind::Csv, Some(r)) => export::write_csv(r, units, criterion, path),
            (ExportKind::Png, Some(_)) => {
                self.request_png(ctx, path);
                return;
            }
        };
        let left_out = self
            .results
            .results()
            .and_then(|r| export::fos_left_out_note(r, criterion));
        match outcome {
            Ok(()) => self.status_note = saved_text(path, kind, left_out),
            Err(e) => self.error = Some(e.to_string()),
        }
    }

    /// Asks the window for a picture; [`Self::poll_export`] writes it when it arrives.
    fn request_png(&mut self, ctx: &egui::Context, path: &Path) {
        let Some(rect) = self.export.view_rect else {
            self.error = Some("The 3D view is not on screen, so there is nothing to save.".into());
            return;
        };
        let ppp = ctx.pixels_per_point();
        let (tx, rx) = channel();
        let repaint = ctx.clone();
        ctx.request_screenshot(move |image| {
            let _ = tx.send(view_png(&image, rect, ppp));
            repaint.request_repaint();
        });
        self.export.pending = Some((path.to_path_buf(), rx));
        self.status_note = "Saving the picture…".into();
    }

    /// Writes a captured picture once it has arrived. Call every frame.
    pub fn poll_export(&mut self) {
        let Some((path, rx)) = &self.export.pending else {
            return;
        };
        let Ok(answer) = rx.try_recv() else {
            return;
        };
        let path = path.clone();
        self.export.pending = None;
        match answer.and_then(|bytes| export::write_file(&path, &bytes).map_err(|e| e.to_string()))
        {
            Ok(()) => self.status_note = format!("Saved {}", path.display()),
            Err(e) => self.error = Some(e),
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use egui::{Color32, ColorImage, pos2};

    #[test]
    fn the_view_is_cut_out_of_the_window_at_the_right_size() {
        // A 20 x 10 pixel window at 2 pixels per point; the view is 4 x 2 points = 8 x 4 px.
        let mut pixels = vec![Color32::BLACK; 200];
        pixels[3 * 20 + 4] = Color32::from_rgb(1, 2, 3);
        let window = ColorImage::new([20, 10], pixels);
        let rect = Rect::from_min_max(pos2(2.0, 1.0), pos2(6.0, 3.0));
        let png = view_png(&window, rect, 2.0).unwrap();
        assert_eq!(&png[..8], &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]);
        assert_eq!(u32::from_be_bytes(png[16..20].try_into().unwrap()), 8);
        assert_eq!(u32::from_be_bytes(png[20..24].try_into().unwrap()), 4);
    }

    #[test]
    fn an_area_off_screen_is_refused() {
        let window = ColorImage::new([4, 4], vec![Color32::BLACK; 16]);
        let rect = Rect::from_min_max(pos2(10.0, 10.0), pos2(20.0, 20.0));
        assert!(view_png(&window, rect, 1.0).is_err());
    }

    #[test]
    fn saved_text_names_a_left_out_factor_of_safety() {
        let path = Path::new("a.csv");
        assert_eq!(saved_text(path, ExportKind::Csv, None), "Saved a.csv");
        let note = "The factor of safety by Mohr-Coulomb was left out: the material has no compressive strength.";
        assert_eq!(
            saved_text(path, ExportKind::Csv, Some(note.into())),
            format!("Saved a.csv. {note}")
        );
        assert_eq!(
            saved_text(path, ExportKind::Png, Some(note.into())),
            "Saved a.csv"
        );
    }

    #[test]
    fn export_is_greyed_without_results() {
        let app = SimpleSimApp::with_settings(Default::default());
        assert!(!app.can_export());
    }
}

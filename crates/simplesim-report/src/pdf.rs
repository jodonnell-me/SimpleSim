//! Writes the laid-out pages as a PDF file with krilla. The font (Roboto) is embedded as a
//! subset: only the characters the report uses.

use std::sync::Arc;

use krilla::Document as PdfDocument;
use krilla::color::rgb;
use krilla::geom::{PathBuilder, Point, Size, Transform};
use krilla::image::Image;
use krilla::metadata::{DateTime, Metadata};
use krilla::page::PageSettings;
use krilla::paint::{Fill, Stroke};
use krilla::text::{Font, TextDirection};

use crate::font::ROBOTO;
use crate::layout::{self, ImageSource, Item, PAGE_H, PAGE_W, Page, Rgb};
use crate::model::{Document, LogoFormat};

fn color(c: Rgb) -> krilla::paint::Paint {
    rgb::Color::new(c[0], c[1], c[2]).into()
}

fn rect_path(x: f32, y: f32, w: f32, h: f32) -> Option<krilla::geom::Path> {
    let mut pb = PathBuilder::new();
    pb.push_rect(krilla::geom::Rect::from_xywh(
        x,
        y,
        w.max(0.01),
        h.max(0.01),
    )?);
    pb.finish()
}

fn draw_page(document: &mut PdfDocument, page: &Page, font: &Font) -> Result<(), String> {
    let size = krilla::geom::Size::from_wh(PAGE_W, PAGE_H).ok_or("bad page size")?;
    let mut pdf_page = document.start_page_with(PageSettings::new(size));
    let mut surface = pdf_page.surface();
    for item in &page.items {
        match item {
            Item::Text {
                x,
                y,
                size,
                color: c,
                text,
            } => {
                if text.trim().is_empty() {
                    continue;
                }
                surface.set_stroke(None);
                surface.set_fill(Some(Fill {
                    paint: color(*c),
                    ..Fill::default()
                }));
                surface.draw_text(
                    Point::from_xy(*x, *y),
                    font.clone(),
                    *size,
                    text,
                    false,
                    TextDirection::LeftToRight,
                );
            }
            Item::Rect {
                x,
                y,
                w,
                h,
                fill,
                stroke,
            } => {
                let Some(path) = rect_path(*x, *y, *w, *h) else {
                    continue;
                };
                surface.set_fill(fill.map(|c| Fill {
                    paint: color(c),
                    ..Fill::default()
                }));
                surface.set_stroke(stroke.map(|c| Stroke {
                    paint: color(c),
                    width: 0.75,
                    ..Stroke::default()
                }));
                surface.draw_path(&path);
            }
            Item::Line {
                x1,
                y1,
                x2,
                y2,
                color: c,
                width,
            } => {
                let mut pb = PathBuilder::new();
                pb.move_to(*x1, *y1);
                pb.line_to(*x2, *y2);
                let Some(path) = pb.finish() else { continue };
                surface.set_fill(None);
                surface.set_stroke(Some(Stroke {
                    paint: color(*c),
                    width: *width,
                    ..Stroke::default()
                }));
                surface.draw_path(&path);
            }
            Item::Image { x, y, w, h, source } => {
                let image = match source {
                    ImageSource::Picture(p) => Image::from_rgba8(p.rgba.clone(), p.width, p.height),
                    ImageSource::Logo(logo) => {
                        let data: krilla::Data = Arc::clone(&logo.bytes).into();
                        match logo.format {
                            LogoFormat::Png => Image::from_png(data, true),
                            LogoFormat::Jpeg => Image::from_jpeg(data, true),
                        }
                        .map_err(|e| format!("The logo could not be added: {e}"))?
                    }
                };
                let Some(size) = Size::from_wh(*w, *h) else {
                    continue;
                };
                surface.push_transform(&Transform::from_translate(*x, *y));
                surface.draw_image(image, size);
                surface.pop();
            }
        }
    }
    surface.finish();
    pdf_page.finish();
    Ok(())
}

/// The date "YYYY-MM-DD" as a PDF date, if it reads.
fn pdf_date(text: &str) -> Option<DateTime> {
    let mut parts = text.split('-');
    let y: u16 = parts.next()?.parse().ok()?;
    let m: u8 = parts.next()?.parse().ok()?;
    let d: u8 = parts.next()?.parse().ok()?;
    Some(DateTime::new(y).month(m).day(d))
}

/// Lays the document out and writes it as PDF bytes.
pub fn write_pdf(doc: &Document) -> Result<Vec<u8>, String> {
    let pages = layout::layout(doc);
    write_pages(doc, &pages)
}

/// Writes already laid-out pages (see [`layout::layout`]).
pub fn write_pages(doc: &Document, pages: &[Page]) -> Result<Vec<u8>, String> {
    let font = Font::new(Arc::new(ROBOTO.to_vec()).into(), 0)
        .ok_or("The report font could not be read.")?;
    let mut document = PdfDocument::new();
    let mut metadata = Metadata::new()
        .title(if doc.title_page.title.trim().is_empty() {
            "Simulation report".to_owned()
        } else {
            doc.title_page.title.trim().to_owned()
        })
        .creator("SimpleSim".to_owned())
        .producer("SimpleSim (krilla)".to_owned())
        .language("en".to_owned());
    if !doc.title_page.author.trim().is_empty() {
        metadata = metadata.authors(vec![doc.title_page.author.trim().to_owned()]);
    }
    if let Some(date) = pdf_date(&doc.title_page.date) {
        metadata = metadata.creation_date(date);
    }
    document.set_metadata(metadata);
    for page in pages {
        draw_page(&mut document, page, &font)?;
    }
    document
        .finish()
        .map_err(|e| format!("The PDF could not be written: {e:?}"))
}

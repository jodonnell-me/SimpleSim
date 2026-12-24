//! Puts a [`Document`] on A4 pages: text wrapping, tables that continue on the next page,
//! pictures that never straddle a page break. The result is a plain list of drawing
//! items per page (no PDF yet), so page counts and texts can be checked without reading a
//! PDF.

use std::sync::Arc;

use crate::font::Metrics;
use crate::model::{Block, Column, Document, GraphLine, Logo, Picture, PictureSize};

/// Page width (A4, points; 72 points = 1 inch).
pub const PAGE_W: f32 = 595.28;
/// Page height (A4, points).
pub const PAGE_H: f32 = 841.89;
const MARGIN_X: f32 = 56.0;
const MARGIN_TOP: f32 = 60.0;
const MARGIN_BOTTOM: f32 = 64.0;
const BODY: f32 = 10.0;
const LEADING: f32 = 14.0;

/// A colour (red, green, blue).
pub type Rgb = [u8; 3];
const INK: Rgb = [0x20, 0x24, 0x2a];
const GREY: Rgb = [0x6b, 0x72, 0x7b];
const RULE: Rgb = [0xc5, 0xca, 0xd1];
const HEAD_FILL: Rgb = [0xe8, 0xec, 0xf1];
const ACCENT: Rgb = [0x1f, 0x4e, 0x8c];
const GREEN: Rgb = [0x1b, 0x7f, 0x3b];
const AMBER: Rgb = [0xb4, 0x6a, 0x00];

/// What an image item shows.
#[derive(Debug, Clone)]
pub enum ImageSource {
    /// A picture of the 3D view.
    Picture(Arc<Picture>),
    /// The company logo.
    Logo(Logo),
}

/// One thing to draw on a page. Positions are in points from the top left of the page.
#[derive(Debug, Clone)]
pub enum Item {
    /// A line of text; `y` is the baseline.
    Text {
        /// Left edge.
        x: f32,
        /// Baseline.
        y: f32,
        /// Font size.
        size: f32,
        /// Colour.
        color: Rgb,
        /// The text (every character is in the font).
        text: String,
    },
    /// A filled rectangle, with an optional outline.
    Rect {
        /// Left edge.
        x: f32,
        /// Top edge.
        y: f32,
        /// Width.
        w: f32,
        /// Height.
        h: f32,
        /// Fill colour.
        fill: Option<Rgb>,
        /// Outline colour.
        stroke: Option<Rgb>,
    },
    /// A straight line.
    Line {
        /// Start x.
        x1: f32,
        /// Start y.
        y1: f32,
        /// End x.
        x2: f32,
        /// End y.
        y2: f32,
        /// Colour.
        color: Rgb,
        /// Width in points.
        width: f32,
    },
    /// A picture.
    Image {
        /// Left edge.
        x: f32,
        /// Top edge.
        y: f32,
        /// Width.
        w: f32,
        /// Height.
        h: f32,
        /// The picture.
        source: ImageSource,
    },
}

/// One page.
#[derive(Debug, Clone, Default)]
pub struct Page {
    /// What is drawn, in order.
    pub items: Vec<Item>,
}

impl Page {
    /// All text of the page, one line per text item, in drawing order.
    pub fn text(&self) -> String {
        self.items
            .iter()
            .filter_map(|i| match i {
                Item::Text { text, .. } => Some(text.as_str()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("\n")
    }
}

/// Wraps `text` into lines no wider than `width` points at `size`.
pub fn wrap(metrics: &Metrics, text: &str, size: f32, width: f32) -> Vec<String> {
    let mut lines = Vec::new();
    for paragraph in text.split('\n') {
        let mut line = String::new();
        for word in paragraph.split_whitespace() {
            let mut word = word.to_owned();
            // A word wider than the line is cut where it fills it.
            while metrics.width(&word, size) > width {
                let mut cut = 0;
                let mut used = 0.0;
                for (i, c) in word.char_indices() {
                    used += metrics.advance(c) * size;
                    if used > width {
                        break;
                    }
                    cut = i + c.len_utf8();
                }
                if cut == 0 {
                    cut = word.chars().next().map_or(word.len(), char::len_utf8);
                }
                if !line.is_empty() {
                    lines.push(std::mem::take(&mut line));
                }
                lines.push(word[..cut].to_owned());
                word = word[cut..].to_owned();
            }
            let candidate = if line.is_empty() {
                word.clone()
            } else {
                format!("{line} {word}")
            };
            if line.is_empty() || metrics.width(&candidate, size) <= width {
                line = candidate;
            } else {
                lines.push(std::mem::replace(&mut line, word));
            }
        }
        lines.push(line);
    }
    // A text with nothing in it still takes no lines; an empty paragraph inside is a gap.
    while lines.last().is_some_and(String::is_empty) {
        lines.pop();
    }
    lines
}

struct Layouter<'a> {
    metrics: &'a Metrics,
    pages: Vec<Page>,
    y: f32,
}

impl Layouter<'_> {
    fn page(&mut self) -> &mut Page {
        if self.pages.is_empty() {
            self.pages.push(Page::default());
        }
        let last = self.pages.len() - 1;
        &mut self.pages[last]
    }

    fn new_page(&mut self) {
        self.pages.push(Page::default());
        self.y = MARGIN_TOP;
    }

    fn at_top(&self) -> bool {
        (self.y - MARGIN_TOP).abs() < 0.01
    }

    /// Starts a new page unless `height` still fits below the cursor.
    fn need(&mut self, height: f32) {
        if self.y + height > PAGE_H - MARGIN_BOTTOM && !self.at_top() {
            self.new_page();
        }
    }

    fn text(&mut self, x: f32, baseline: f32, size: f32, color: Rgb, text: &str) {
        let text = self.metrics.clean(text);
        self.page().items.push(Item::Text {
            x,
            y: baseline,
            size,
            color,
            text,
        });
    }

    fn paragraph(&mut self, text: &str, size: f32, color: Rgb, indent: f32) {
        let width = PAGE_W - 2.0 * MARGIN_X - indent;
        let text = self.metrics.clean(text);
        let leading = size * 1.4;
        let lines = wrap(self.metrics, &text, size, width);
        if lines.is_empty() {
            return;
        }
        // Keep the first two lines together.
        self.need(leading * lines.len().min(2) as f32);
        for line in lines {
            self.need(leading);
            if !line.is_empty() {
                let baseline = self.y + size;
                self.text(MARGIN_X + indent, baseline, size, color, &line);
            }
            self.y += leading;
        }
    }

    fn heading(&mut self, text: &str) {
        self.need(80.0);
        if !self.at_top() {
            self.y += 12.0;
        }
        let baseline = self.y + 15.0;
        self.text(MARGIN_X, baseline, 16.0, ACCENT, text);
        let rule = self.y + 22.0;
        self.page().items.push(Item::Line {
            x1: MARGIN_X,
            y1: rule,
            x2: PAGE_W - MARGIN_X,
            y2: rule,
            color: RULE,
            width: 0.75,
        });
        self.y += 32.0;
    }

    fn sub_heading(&mut self, text: &str) {
        self.need(60.0);
        self.y += 6.0;
        let baseline = self.y + 11.0;
        self.text(MARGIN_X, baseline, 12.0, INK, text);
        self.y += 20.0;
    }

    fn bullets(&mut self, items: &[String]) {
        for item in items {
            let width = PAGE_W - 2.0 * MARGIN_X - 14.0;
            let text = self.metrics.clean(item);
            let lines = wrap(self.metrics, &text, BODY, width);
            self.need(LEADING * lines.len().clamp(1, 2) as f32);
            for (i, line) in lines.iter().enumerate() {
                self.need(LEADING);
                let baseline = self.y + BODY;
                if i == 0 {
                    self.text(MARGIN_X + 2.0, baseline, BODY, INK, "-");
                }
                self.text(MARGIN_X + 14.0, baseline, BODY, INK, line);
                self.y += LEADING;
            }
        }
        self.y += 4.0;
    }

    fn pairs(&mut self, pairs: &[(String, String)]) {
        let label_w = 130.0;
        let width = PAGE_W - 2.0 * MARGIN_X - label_w;
        for (name, value) in pairs {
            let lines = wrap(self.metrics, &self.metrics.clean(value), BODY, width);
            let rows = lines.len().max(1);
            self.need(LEADING * rows.min(2) as f32);
            let baseline = self.y + BODY;
            self.text(MARGIN_X, baseline, BODY, GREY, name);
            for (i, line) in lines.iter().enumerate() {
                if i > 0 {
                    self.need(LEADING);
                }
                let baseline = self.y + BODY;
                self.text(MARGIN_X + label_w, baseline, BODY, INK, line);
                self.y += LEADING;
            }
            if lines.is_empty() {
                self.y += LEADING;
            }
        }
        self.y += 4.0;
    }

    fn table(&mut self, columns: &[Column], rows: &[Vec<String>]) {
        let total: f32 = columns.iter().map(|c| c.weight).sum::<f32>().max(0.001);
        let full = PAGE_W - 2.0 * MARGIN_X;
        let widths: Vec<f32> = columns.iter().map(|c| full * c.weight / total).collect();
        let pad = 4.0;
        let size = 9.0;
        let lead = 12.0;
        let cell_lines = |this: &Self, row: &[String]| -> Vec<Vec<String>> {
            columns
                .iter()
                .enumerate()
                .map(|(i, _)| {
                    let text = row.get(i).map_or("", String::as_str);
                    wrap(
                        this.metrics,
                        &this.metrics.clean(text),
                        size,
                        widths[i] - 2.0 * pad,
                    )
                })
                .collect()
        };
        let titles: Vec<String> = columns.iter().map(|c| c.title.clone()).collect();
        let draw_row = |this: &mut Self, cells: &[Vec<String>], fill: Option<Rgb>, ruled: bool| {
            let lines = cells.iter().map(Vec::len).max().unwrap_or(1).max(1);
            let h = lines as f32 * lead + 2.0 * pad - 2.0;
            let top = this.y;
            if let Some(fill) = fill {
                this.page().items.push(Item::Rect {
                    x: MARGIN_X,
                    y: top,
                    w: full,
                    h,
                    fill: Some(fill),
                    stroke: None,
                });
            }
            let mut x = MARGIN_X;
            for (i, cell) in cells.iter().enumerate() {
                for (n, line) in cell.iter().enumerate() {
                    let w = this.metrics.width(line, size);
                    let tx = if columns[i].right {
                        x + widths[i] - pad - w
                    } else {
                        x + pad
                    };
                    let baseline = top + pad + size + n as f32 * lead - 1.0;
                    this.text(tx, baseline, size, INK, line);
                }
                x += widths[i];
            }
            if ruled {
                this.page().items.push(Item::Line {
                    x1: MARGIN_X,
                    y1: top + h,
                    x2: MARGIN_X + full,
                    y2: top + h,
                    color: RULE,
                    width: 0.5,
                });
            }
            this.y += h;
        };
        let head_cells: Vec<Vec<String>> = titles
            .iter()
            .enumerate()
            .map(|(i, t)| {
                wrap(
                    self.metrics,
                    &self.metrics.clean(t),
                    size,
                    widths[i] - 2.0 * pad,
                )
            })
            .collect();
        let head_h =
            head_cells.iter().map(Vec::len).max().unwrap_or(1).max(1) as f32 * lead + 2.0 * pad;
        self.need(head_h + 2.0 * lead + 8.0);
        draw_row(self, &head_cells, Some(HEAD_FILL), true);
        for row in rows {
            let cells = cell_lines(self, row);
            let lines = cells.iter().map(Vec::len).max().unwrap_or(1).max(1);
            let h = lines as f32 * lead + 2.0 * pad - 2.0;
            if self.y + h > PAGE_H - MARGIN_BOTTOM {
                self.new_page();
                draw_row(self, &head_cells, Some(HEAD_FILL), true);
            }
            draw_row(self, &cells, None, true);
        }
        self.y += 8.0;
    }

    fn picture(&mut self, picture: &Arc<Picture>, caption: &str, size: PictureSize) {
        let full = PAGE_W - 2.0 * MARGIN_X;
        let (max_w, max_h) = match size {
            PictureSize::Small => (full * 0.62, 220.0),
            PictureSize::Large => (full, 330.0),
        };
        let aspect = picture.width.max(1) as f32 / picture.height.max(1) as f32;
        let mut w = max_w;
        let mut h = w / aspect;
        if h > max_h {
            h = max_h;
            w = h * aspect;
        }
        let cap_lines = wrap(self.metrics, &self.metrics.clean(caption), 9.0, full);
        let total = h + 6.0 + cap_lines.len() as f32 * 12.0 + 10.0;
        self.need(total);
        let x = MARGIN_X;
        let top = self.y;
        self.page().items.push(Item::Rect {
            x,
            y: top,
            w,
            h,
            fill: None,
            stroke: Some(RULE),
        });
        self.page().items.push(Item::Image {
            x,
            y: top,
            w,
            h,
            source: ImageSource::Picture(Arc::clone(picture)),
        });
        self.y += h + 6.0;
        for line in cap_lines {
            let baseline = self.y + 9.0;
            self.text(x, baseline, 9.0, GREY, &line);
            self.y += 12.0;
        }
        self.y += 10.0;
    }

    fn check(&mut self, ok: bool, text: &str) {
        let width = PAGE_W - 2.0 * MARGIN_X - 62.0;
        let lines = wrap(self.metrics, &self.metrics.clean(text), BODY, width);
        self.need(LEADING * lines.len().clamp(1, 2) as f32);
        let (label, color) = if ok {
            ("Pass", GREEN)
        } else {
            ("Warning", AMBER)
        };
        let baseline = self.y + BODY;
        self.text(MARGIN_X, baseline, BODY, color, label);
        for (i, line) in lines.iter().enumerate() {
            if i > 0 {
                self.need(LEADING);
            }
            let baseline = self.y + BODY;
            self.text(MARGIN_X + 62.0, baseline, BODY, INK, line);
            self.y += LEADING;
        }
        self.y += 3.0;
    }

    fn chart(
        &mut self,
        title: &str,
        x_label: &str,
        y_label: &str,
        points: &[(f64, f64)],
        limit: Option<&(f64, String)>,
    ) {
        let full = PAGE_W - 2.0 * MARGIN_X;
        let height = 190.0;
        self.need(height + 40.0);
        let top = self.y;
        self.text(MARGIN_X, top + 10.0, 10.0, INK, title);
        let (left, right) = (MARGIN_X + 52.0, MARGIN_X + full - 12.0);
        let (upper, lower) = (top + 24.0, top + height - 30.0);
        self.page().items.push(Item::Rect {
            x: left,
            y: upper,
            w: right - left,
            h: lower - upper,
            fill: None,
            stroke: Some(RULE),
        });
        let finite: Vec<(f64, f64)> = points
            .iter()
            .copied()
            .filter(|(x, y)| x.is_finite() && y.is_finite())
            .collect();
        if !finite.is_empty() {
            let (x0, x1) = finite
                .iter()
                .fold((f64::MAX, f64::MIN), |(a, b), p| (a.min(p.0), b.max(p.0)));
            let (mut y0, mut y1) = finite
                .iter()
                .fold((f64::MAX, f64::MIN), |(a, b), p| (a.min(p.1), b.max(p.1)));
            if let Some((v, _)) = limit {
                y0 = y0.min(*v);
                y1 = y1.max(*v);
            }
            if (y1 - y0).abs() < 1e-12 {
                y0 -= 0.5;
                y1 += 0.5;
            }
            let sx = |x: f64| {
                if (x1 - x0).abs() < 1e-12 {
                    f64::from(left + right) / 2.0
                } else {
                    f64::from(left) + (x - x0) / (x1 - x0) * f64::from(right - left)
                }
            };
            let sy = |y: f64| f64::from(lower) - (y - y0) / (y1 - y0) * f64::from(lower - upper);
            if let Some((v, label)) = limit {
                let y = sy(*v) as f32;
                let mut x = left;
                while x < right {
                    self.page().items.push(Item::Line {
                        x1: x,
                        y1: y,
                        x2: (x + 6.0).min(right),
                        y2: y,
                        color: AMBER,
                        width: 1.0,
                    });
                    x += 10.0;
                }
                let w = self.metrics.width(label, 8.0);
                self.text(right - w - 4.0, y - 3.0, 8.0, AMBER, label);
            }
            for pair in finite.windows(2) {
                self.page().items.push(Item::Line {
                    x1: sx(pair[0].0) as f32,
                    y1: sy(pair[0].1) as f32,
                    x2: sx(pair[1].0) as f32,
                    y2: sy(pair[1].1) as f32,
                    color: ACCENT,
                    width: 1.5,
                });
            }
            for p in &finite {
                let (px, py) = (sx(p.0) as f32, sy(p.1) as f32);
                self.page().items.push(Item::Rect {
                    x: px - 2.0,
                    y: py - 2.0,
                    w: 4.0,
                    h: 4.0,
                    fill: Some(ACCENT),
                    stroke: None,
                });
            }
            let label = |v: f64| crate::text::number(v);
            self.text(MARGIN_X, lower + 3.0, 8.0, GREY, &label(y0));
            self.text(MARGIN_X, upper + 8.0, 8.0, GREY, &label(y1));
            self.text(left, lower + 12.0, 8.0, GREY, &label(x0));
            let end = label(x1);
            let w = self.metrics.width(&end, 8.0);
            self.text(right - w, lower + 12.0, 8.0, GREY, &end);
        }
        let mid = (left + right) / 2.0;
        let w = self.metrics.width(x_label, 9.0);
        self.text(mid - w / 2.0, lower + 24.0, 9.0, GREY, x_label);
        self.text(MARGIN_X, upper - 3.0, 8.0, GREY, y_label);
        self.y += height + 6.0;
    }

    fn graph(
        &mut self,
        title: &str,
        x_label: &str,
        y_label: &str,
        lines: &[GraphLine],
        marks: &[((f64, f64), String)],
    ) {
        let full = PAGE_W - 2.0 * MARGIN_X;
        let height = 150.0;
        self.need(height + 30.0);
        let top = self.y;
        self.text(MARGIN_X, top + 10.0, 10.0, INK, title);
        let (left, right) = (MARGIN_X + 52.0, MARGIN_X + full - 12.0);
        let (upper, lower) = (top + 28.0, top + height - 24.0);
        self.page().items.push(Item::Rect {
            x: left,
            y: upper,
            w: right - left,
            h: lower - upper,
            fill: None,
            stroke: Some(RULE),
        });
        let points = lines.iter().flat_map(|l| l.points.iter());
        let finite = points.filter(|(x, y)| x.is_finite() && y.is_finite());
        let (mut x0, mut x1, mut y0, mut y1) = (f64::MAX, f64::MIN, 0.0_f64, 0.0_f64);
        for &(x, y) in finite {
            (x0, x1, y0, y1) = (x0.min(x), x1.max(x), y0.min(y), y1.max(y));
        }
        if x1 > x0 {
            if y1 - y0 < 1e-12 {
                (y0, y1) = (y0 - 1.0, y1 + 1.0);
            }
            // Room for the labels above the highest and below the lowest point.
            let pad = (y1 - y0) * 0.1;
            let (lo, hi) = (y0 - pad, y1 + pad);
            let sx = |x: f64| left + ((x - x0) / (x1 - x0)) as f32 * (right - left);
            let sy = |y: f64| lower - ((y - lo) / (hi - lo)) as f32 * (lower - upper);
            let line = |x1, y1, x2, y2, color, width| Item::Line {
                x1,
                y1,
                x2,
                y2,
                color,
                width,
            };
            let zero = line(left, sy(0.0), right, sy(0.0), GREY, 0.5);
            self.page().items.push(zero);
            for (i, l) in lines.iter().enumerate() {
                let color = if i == 0 { ACCENT } else { AMBER };
                for pair in l.points.windows(2) {
                    let item = line(
                        sx(pair[0].0),
                        sy(pair[0].1),
                        sx(pair[1].0),
                        sy(pair[1].1),
                        color,
                        1.5,
                    );
                    self.page().items.push(item);
                }
                // The name of each line, in its colour.
                let name_x = right - 110.0 * (lines.len() - i) as f32;
                self.text(name_x, upper - 4.0, 8.0, color, &l.name);
            }
            let mut placed: Vec<(f32, f32)> = Vec::new();
            for ((x, y), text) in marks {
                let (px, py) = (sx(*x), sy(*y));
                self.page().items.push(Item::Rect {
                    x: px - 2.0,
                    y: py - 2.0,
                    w: 4.0,
                    h: 4.0,
                    fill: Some(INK),
                    stroke: None,
                });
                let w = self.metrics.width(text, 8.0);
                let tx = if px + 4.0 + w > right {
                    px - 4.0 - w
                } else {
                    px + 4.0
                };
                let mut ty = if py - 4.0 < upper + 8.0 {
                    py + 10.0
                } else {
                    py - 4.0
                };
                while placed
                    .iter()
                    .any(|(a, b)| (a - tx).abs() < 50.0 && (b - ty).abs() < 9.0)
                {
                    ty += 9.0;
                }
                placed.push((tx, ty));
                self.text(tx, ty, 8.0, INK, text);
            }
            let number = |v: f64| crate::text::number(v);
            self.text(MARGIN_X, lower, 8.0, GREY, &number(y0));
            self.text(MARGIN_X, upper + 8.0, 8.0, GREY, &number(y1));
            self.text(left, lower + 10.0, 8.0, GREY, &number(x0));
            let end = number(x1);
            let w = self.metrics.width(&end, 8.0);
            self.text(right - w, lower + 10.0, 8.0, GREY, &end);
        }
        let mid = (left + right) / 2.0;
        let w = self.metrics.width(x_label, 9.0);
        self.text(mid - w / 2.0, lower + 20.0, 9.0, GREY, x_label);
        self.text(MARGIN_X, upper - 4.0, 8.0, GREY, y_label);
        self.y += height + 6.0;
    }

    fn title_page(&mut self, doc: &Document) {
        let t = &doc.title_page;
        self.page();
        let mut y = 150.0;
        if let Some(logo) = &t.logo {
            let (max_w, max_h) = (180.0_f32, 80.0_f32);
            let aspect = logo.width as f32 / logo.height as f32;
            let mut w = max_w;
            let mut h = w / aspect;
            if h > max_h {
                h = max_h;
                w = h * aspect;
            }
            self.page().items.push(Item::Image {
                x: MARGIN_X,
                y: 70.0,
                w,
                h,
                source: ImageSource::Logo(logo.clone()),
            });
        }
        let title = if t.title.trim().is_empty() {
            "Simulation report"
        } else {
            t.title.trim()
        };
        let width = PAGE_W - 2.0 * MARGIN_X;
        for line in wrap(self.metrics, &self.metrics.clean(title), 30.0, width) {
            self.text(MARGIN_X, y + 30.0, 30.0, ACCENT, &line);
            y += 38.0;
        }
        y += 6.0;
        self.page().items.push(Item::Line {
            x1: MARGIN_X,
            y1: y,
            x2: MARGIN_X + 120.0,
            y2: y,
            color: ACCENT,
            width: 2.0,
        });
        y += 22.0;
        if !t.subtitle.trim().is_empty() {
            for line in wrap(self.metrics, &self.metrics.clean(&t.subtitle), 14.0, width) {
                self.text(MARGIN_X, y + 14.0, 14.0, INK, &line);
                y += 20.0;
            }
            y += 8.0;
        }
        for (label, value) in [
            ("Author", t.author.as_str()),
            ("Company", t.company.as_str()),
            ("Date", t.date.as_str()),
        ] {
            if value.trim().is_empty() {
                continue;
            }
            self.text(MARGIN_X, y + 11.0, 10.0, GREY, label);
            self.text(MARGIN_X + 70.0, y + 11.0, 12.0, INK, value.trim());
            y += 22.0;
        }
        self.text(
            MARGIN_X,
            PAGE_H - 56.0,
            9.0,
            GREY,
            "Made with SimpleSim. Check the results against hand calculations before relying on them.",
        );
    }
}

/// Puts the document on pages: the title page first, then the blocks.
pub fn layout(doc: &Document) -> Vec<Page> {
    let metrics = Metrics::roboto();
    let mut l = Layouter {
        metrics: &metrics,
        pages: Vec::new(),
        y: MARGIN_TOP,
    };
    l.title_page(doc);
    l.new_page();
    for block in &doc.blocks {
        match block {
            Block::Heading(t) => l.heading(t),
            Block::SubHeading(t) => l.sub_heading(t),
            Block::Text(t) => {
                l.paragraph(t, BODY, INK, 0.0);
                l.y += 4.0;
            }
            Block::Bullets(items) => l.bullets(items),
            Block::Pairs(pairs) => l.pairs(pairs),
            Block::Table { columns, rows } => l.table(columns, rows),
            Block::Picture {
                picture,
                caption,
                size,
            } => l.picture(picture, caption, *size),
            Block::Check { ok, text } => l.check(*ok, text),
            Block::Chart {
                title,
                x_label,
                y_label,
                points,
                limit,
            } => l.chart(title, x_label, y_label, points, limit.as_ref()),
            Block::Graph {
                title,
                x_label,
                y_label,
                lines,
                marks,
            } => l.graph(title, x_label, y_label, lines, marks),
            Block::Spacer(h) => l.y += h,
            Block::PageBreak => {
                if !l.at_top() {
                    l.new_page();
                }
            }
        }
    }
    // A trailing empty page (nothing after the title page) is dropped.
    if l.pages.len() > 1 && l.pages.last().is_some_and(|p| p.items.is_empty()) {
        l.pages.pop();
    }
    // Footer on every page after the first.
    let total = l.pages.len();
    for (i, page) in l.pages.iter_mut().enumerate().skip(1) {
        let y = PAGE_H - 36.0;
        page.items.push(Item::Line {
            x1: MARGIN_X,
            y1: y - 12.0,
            x2: PAGE_W - MARGIN_X,
            y2: y - 12.0,
            color: RULE,
            width: 0.5,
        });
        let footer = metrics.clean(&doc.footer);
        page.items.push(Item::Text {
            x: MARGIN_X,
            y,
            size: 8.0,
            color: GREY,
            text: footer,
        });
        let label = format!("Page {} of {}", i + 1, total);
        let w = metrics.width(&label, 8.0);
        page.items.push(Item::Text {
            x: PAGE_W - MARGIN_X - w,
            y,
            size: 8.0,
            color: GREY,
            text: label,
        });
    }
    l.pages
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wrap_breaks_at_spaces_and_cuts_long_words() {
        let m = Metrics::roboto();
        let lines = wrap(
            &m,
            "one two three four five six seven eight nine ten",
            10.0,
            80.0,
        );
        assert!(lines.len() > 2);
        assert!(lines.iter().all(|l| m.width(l, 10.0) <= 80.0 + 0.01));
        assert_eq!(
            lines.join(" "),
            "one two three four five six seven eight nine ten"
        );
        let long = wrap(&m, &"W".repeat(60), 10.0, 100.0);
        assert!(long.len() > 3 && long.iter().all(|l| m.width(l, 10.0) <= 100.01));
        assert!(wrap(&m, "", 10.0, 100.0).is_empty());
        assert_eq!(wrap(&m, "a\n\nb", 10.0, 100.0), vec!["a", "", "b"]);
    }

    #[test]
    fn a_long_table_continues_on_the_next_page_with_its_heading() {
        let rows: Vec<Vec<String>> = (0..120)
            .map(|i| vec![format!("row {i}"), "x".into()])
            .collect();
        let doc = Document {
            blocks: vec![Block::Table {
                columns: vec![Column::text("Name", 2.0), Column::number("Value", 1.0)],
                rows,
            }],
            ..Document::default()
        };
        let pages = layout(&doc);
        assert!(pages.len() >= 3, "{}", pages.len());
        for page in &pages[1..] {
            assert!(page.text().contains("Name"), "heading repeats");
        }
        assert!(pages[pages.len() - 1].text().contains("row 119"));
    }

    #[test]
    fn no_item_leaves_the_page() {
        let doc = Document {
            blocks: vec![
                Block::Heading("Heading".into()),
                Block::Text("word ".repeat(400)),
                Block::Picture {
                    picture: Arc::new(Picture {
                        width: 4,
                        height: 3,
                        rgba: vec![255; 48],
                    }),
                    caption: "A picture".into(),
                    size: PictureSize::Large,
                },
            ],
            ..Document::default()
        };
        for page in layout(&doc) {
            for item in &page.items {
                if let Item::Image { y, h, .. } = item {
                    assert!(y + h <= PAGE_H - MARGIN_BOTTOM + 0.01);
                }
                if let Item::Text { y, .. } = item {
                    assert!(*y <= PAGE_H);
                }
            }
        }
    }
}

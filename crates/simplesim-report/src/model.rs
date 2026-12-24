//! The page model of a report: a title page and a list of blocks (headings, text, tables,
//! pictures). It knows nothing about PDF; [`crate::layout`] puts it on pages and
//! [`crate::pdf`] writes them.

use std::sync::Arc;

/// A picture: tightly packed RGBA bytes, top row first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Picture {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// RGBA bytes (sRGB).
    pub rgba: Vec<u8>,
}

/// How big a picture is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PictureSize {
    /// About half a page wide: set-up pictures.
    Small,
    /// The full width of the text: the mesh and the result plots.
    Large,
}

/// The format of a logo file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogoFormat {
    /// A PNG file.
    Png,
    /// A JPEG file.
    Jpeg,
}

/// The company logo (a PNG or JPEG file), checked when it is made.
#[derive(Debug, Clone)]
pub struct Logo {
    /// The file's bytes.
    pub bytes: Arc<Vec<u8>>,
    /// Which format they are.
    pub format: LogoFormat,
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
}

impl Logo {
    /// Reads a logo from file bytes (PNG or JPEG), or says in plain English why not.
    pub fn from_bytes(bytes: Vec<u8>) -> Result<Self, String> {
        let format = if bytes.starts_with(b"\x89PNG") {
            LogoFormat::Png
        } else if bytes.starts_with(&[0xFF, 0xD8]) {
            LogoFormat::Jpeg
        } else {
            return Err("The logo must be a PNG or JPEG picture.".into());
        };
        let bytes = Arc::new(bytes);
        let data: krilla::Data = Arc::clone(&bytes).into();
        let image = match format {
            LogoFormat::Png => krilla::image::Image::from_png(data, false),
            LogoFormat::Jpeg => krilla::image::Image::from_jpeg(data, false),
        }
        .map_err(|e| format!("The logo picture could not be read: {e}"))?;
        let (width, height) = image.size();
        if width == 0 || height == 0 {
            return Err("The logo picture is empty.".into());
        }
        Ok(Self {
            bytes,
            format,
            width,
            height,
        })
    }
}

/// Everything on the title page.
#[derive(Debug, Clone, Default)]
pub struct TitlePage {
    /// The report title.
    pub title: String,
    /// The project's name (a line under the title).
    pub subtitle: String,
    /// Author (left out when empty).
    pub author: String,
    /// Company (left out when empty).
    pub company: String,
    /// The date as text.
    pub date: String,
    /// The company logo, if any.
    pub logo: Option<Logo>,
}

/// One column of a table.
#[derive(Debug, Clone, PartialEq)]
pub struct Column {
    /// Heading.
    pub title: String,
    /// Share of the table's width (only the proportions matter).
    pub weight: f32,
    /// Right-aligned (numbers).
    pub right: bool,
}

impl Column {
    /// A left-aligned column.
    pub fn text(title: impl Into<String>, weight: f32) -> Self {
        Self {
            title: title.into(),
            weight,
            right: false,
        }
    }

    /// A right-aligned (number) column.
    pub fn number(title: impl Into<String>, weight: f32) -> Self {
        Self {
            title: title.into(),
            weight,
            right: true,
        }
    }
}

/// One line of a [`Block::Graph`].
#[derive(Debug, Clone, PartialEq)]
pub struct GraphLine {
    /// Its name.
    pub name: String,
    /// The points, in order (x, y).
    pub points: Vec<(f64, f64)>,
}

/// A piece of the report, in reading order.
#[derive(Debug, Clone)]
pub enum Block {
    /// A section heading (never left alone at the bottom of a page).
    Heading(String),
    /// A smaller heading inside a section.
    SubHeading(String),
    /// A paragraph; a new line in the text starts a new paragraph.
    Text(String),
    /// A bulleted list.
    Bullets(Vec<String>),
    /// Name and value pairs (a two-column list without lines).
    Pairs(Vec<(String, String)>),
    /// A table; the heading row repeats on every page.
    Table {
        /// The columns.
        columns: Vec<Column>,
        /// The rows (one text per column).
        rows: Vec<Vec<String>>,
    },
    /// A picture with a caption under it.
    Picture {
        /// The picture.
        picture: Arc<Picture>,
        /// The caption.
        caption: String,
        /// How big it is drawn.
        size: PictureSize,
    },
    /// A check: a green tick (`ok`) or an amber warning, then the text.
    Check {
        /// Passed?
        ok: bool,
        /// What was checked.
        text: String,
    },
    /// A line chart: values against a column of numbers (the design study graph).
    Chart {
        /// Title above the chart.
        title: String,
        /// Label of the horizontal axis.
        x_label: String,
        /// Label of the vertical axis.
        y_label: String,
        /// The points, in order (x, y).
        points: Vec<(f64, f64)>,
        /// A dashed horizontal line (value, label), such as a target.
        limit: Option<(f64, String)>,
    },
    /// A graph of one or more lines over a column of numbers (the forces along beams).
    Graph {
        /// Title above the graph.
        title: String,
        /// Label of the horizontal axis.
        x_label: String,
        /// Label of the vertical axis.
        y_label: String,
        /// The lines, each with its points in order.
        lines: Vec<GraphLine>,
        /// Points that are marked, with what is written there.
        marks: Vec<((f64, f64), String)>,
    },
    /// Some empty space (points).
    Spacer(f32),
    /// Start a new page.
    PageBreak,
}

/// A whole report.
#[derive(Debug, Clone, Default)]
pub struct Document {
    /// The title page.
    pub title_page: TitlePage,
    /// The rest, in order.
    pub blocks: Vec<Block>,
    /// Text in the footer of every page after the first (the project name).
    pub footer: String,
}

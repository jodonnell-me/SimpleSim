//! The Start page: it fills the 3D view area (the panels stay) with the ways to begin.
//! **Start** (New from STEP, Open, New empty project), **Recent projects** and the example
//! cards. The logic behind the buttons is in [`crate::start`].

use std::time::SystemTime;

use egui::{
    Color32, ColorImage, CornerRadius, Frame, Margin, Rect, RichText, ScrollArea, Stroke, Ui,
    UiBuilder, vec2,
};
use egui_phosphor::regular as icons;
use simplesim_core::ago_text;
use simplesim_core::examples::{Example, ExampleKind};

use crate::app::SimpleSimApp;
use crate::png_picture;
use crate::start::{ExamplesList, StartAction};

/// Width of the picture on a card, in points (the files are 320 x 200).
const PICTURE_WIDTH: f32 = 200.0;
/// Height of the picture on a card.
const PICTURE_HEIGHT: f32 = 125.0;
/// Height of a whole card, so the cards of a row line up.
const CARD_HEIGHT: f32 = 304.0;
/// The widest the content grows, so lines stay readable on a big window.
const CONTENT_WIDTH: f32 = 1180.0;

/// What the user clicked this frame.
#[derive(Default)]
struct Clicks {
    action: Option<StartAction>,
    new_empty: bool,
    open: bool,
    remove: Option<String>,
}

/// Draws the Start page into `ui` (the area of the 3D view).
pub fn show(app: &mut SimpleSimApp, ui: &mut Ui) {
    let ctx = ui.ctx().clone();
    ui.painter()
        .rect_filled(ui.max_rect(), CornerRadius::ZERO, ui.visuals().panel_fill);
    let mut clicks = Clicks::default();
    ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        ui.add_space(18.0);
        ui.horizontal(|ui| {
            ui.add_space(24.0);
            ui.vertical(|ui| {
                ui.set_max_width((ui.available_width() - 24.0).min(CONTENT_WIDTH));
                ui.horizontal_top(|ui| {
                    ui.vertical(|ui| start_section(ui, &mut clicks));
                    ui.add_space(40.0);
                    ui.vertical(|ui| recent_section(app, ui, &mut clicks));
                });
                ui.add_space(22.0);
                examples_section(app, ui, &ctx, &mut clicks);
                ui.add_space(24.0);
            });
        });
    });
    if let Some(path) = clicks.remove {
        app.settings.remove_recent(&path);
    }
    if clicks.open {
        app.request_open();
    } else if clicks.new_empty {
        app.request_new();
    } else if let Some(action) = clicks.action {
        app.request_start_action(action);
    }
}

fn heading(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).size(20.0).strong());
    ui.add_space(6.0);
}

/// "New from STEP…", "Open…" and "New empty project".
fn start_section(ui: &mut Ui, clicks: &mut Clicks) {
    heading(ui, "Start");
    ui.vertical(|ui| {
        let size = vec2(190.0, 34.0);
        let big =
            |icon: &str, text: &str| egui::Button::new(format!("{icon}  {text}")).min_size(size);
        if ui
            .add(big(icons::CUBE, "New from STEP…"))
            .on_hover_text("Start a new project with a part from a STEP or IGES file")
            .clicked()
        {
            clicks.action = Some(StartAction::NewFromStep);
        }
        if ui
            .add(big(icons::FOLDER_OPEN, "Open…"))
            .on_hover_text("Open a SimpleSim project file")
            .clicked()
        {
            clicks.open = true;
        }
        if ui
            .add(big(icons::FILE_PLUS, "New empty project"))
            .on_hover_text("Start a new, empty project")
            .clicked()
        {
            clicks.new_empty = true;
        }
    });
}

/// The recent projects: name, folder, date; missing files greyed with a Remove.
fn recent_section(app: &SimpleSimApp, ui: &mut Ui, clicks: &mut Clicks) {
    heading(ui, "Recent projects");
    if app.settings.recent_projects.is_empty() {
        ui.weak("No projects yet. The projects you open or save appear here.");
        return;
    }
    let now = SystemTime::now();
    egui::Grid::new("start_recent")
        .num_columns(4)
        .spacing([18.0, 6.0])
        .show(ui, |ui| {
            for recent in &app.settings.recent_projects {
                let exists = recent.exists();
                let name = RichText::new(recent.name()).strong();
                if exists {
                    if ui
                        .add(egui::Button::new(name).frame(false))
                        .on_hover_text(recent.path.clone())
                        .clicked()
                    {
                        clicks.action = Some(StartAction::OpenRecent(recent.path.clone()));
                    }
                } else {
                    ui.add_enabled(false, egui::Label::new(name));
                }
                ui.add_enabled(false, egui::Label::new(recent.folder()));
                if exists {
                    ui.weak(ago_text(recent.time(), now));
                    ui.label("");
                } else {
                    ui.colored_label(ui.visuals().warn_fg_color, "File not found");
                    if ui.button("Remove").clicked() {
                        clicks.remove = Some(recent.path.clone());
                    }
                }
                ui.end_row();
            }
        });
}

/// The example cards, or the plain reason there are none.
fn examples_section(app: &mut SimpleSimApp, ui: &mut Ui, ctx: &egui::Context, clicks: &mut Clicks) {
    heading(ui, "Examples");
    let (dir, list) = match app.start.examples().clone() {
        ExamplesList::Ready { dir, list } => (dir, list),
        ExamplesList::NotFound => {
            ui.label("Examples not found (they come with the download).");
            return;
        }
        ExamplesList::Broken(message) => {
            ui.label("Examples not found (they come with the download).");
            ui.weak(message);
            return;
        }
    };
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(14.0, 14.0);
        for example in &list {
            let texture = picture(app, ctx, example, &dir);
            card(ui, example, texture.as_ref(), clicks);
        }
    });
}

/// The picture of `example`, read from its file the first time (none if it cannot be read).
fn picture(
    app: &mut SimpleSimApp,
    ctx: &egui::Context,
    example: &Example,
    dir: &std::path::Path,
) -> Option<egui::TextureHandle> {
    app.start
        .pictures
        .entry(example.id.clone())
        .or_insert_with(|| {
            let bytes = std::fs::read(example.picture_path(dir)).ok()?;
            let picture = png_picture::decode(&bytes).ok()?;
            let image =
                ColorImage::from_rgba_unmultiplied([picture.width, picture.height], &picture.rgba);
            Some(ctx.load_texture(
                format!("example-{}", example.id),
                image,
                egui::TextureOptions::LINEAR,
            ))
        })
        .clone()
}

/// One example card: picture, title, kind tag, one line and Open.
fn card(
    ui: &mut Ui,
    example: &Example,
    texture: Option<&egui::TextureHandle>,
    clicks: &mut Clicks,
) {
    const PAD: f32 = 8.0;
    let (outer, _) = ui.allocate_exact_size(
        vec2(PICTURE_WIDTH + 2.0 * PAD, CARD_HEIGHT),
        egui::Sense::hover(),
    );
    let stroke = ui.visuals().widgets.noninteractive.bg_stroke;
    ui.painter().rect(
        outer,
        CornerRadius::ZERO,
        ui.visuals().extreme_bg_color,
        stroke,
        egui::StrokeKind::Inside,
    );
    let inner = outer.shrink(PAD);
    let mut card = ui.new_child(
        UiBuilder::new()
            .max_rect(inner)
            .layout(egui::Layout::top_down(egui::Align::Min)),
    );
    let size = vec2(PICTURE_WIDTH, PICTURE_HEIGHT);
    match texture {
        Some(texture) => {
            card.add(egui::Image::new((texture.id(), size)));
        }
        None => {
            let (rect, _) = card.allocate_exact_size(size, egui::Sense::hover());
            card.painter()
                .rect_filled(rect, CornerRadius::ZERO, card.visuals().faint_bg_color);
        }
    }
    card.add_space(4.0);
    card.label(RichText::new(&example.title).strong().size(16.0));
    kind_tag(&mut card, example.kind);
    card.add_space(2.0);
    card.add(egui::Label::new(&example.summary).wrap());
    let button = Rect::from_min_size(
        egui::pos2(inner.left(), inner.bottom() - 28.0),
        vec2(PICTURE_WIDTH, 28.0),
    );
    if card
        .put(button, egui::Button::new(RichText::new("Open").strong()))
        .clicked()
    {
        clicks.action = Some(StartAction::OpenExample(example.id.clone()));
    }
}

/// The small tag naming the kind of example ("3D", "2D plane stress", …).
fn kind_tag(ui: &mut Ui, kind: ExampleKind) {
    let text = match kind {
        ExampleKind::Solid3d => "3D",
        ExampleKind::PlaneStress => "2D plane stress",
        ExampleKind::Axisymmetric => "2D axisymmetric",
        ExampleKind::Compare => "Compare",
    };
    let colour = ui.visuals().weak_text_color();
    Frame::NONE
        .stroke(Stroke::new(1.0, colour))
        .fill(Color32::TRANSPARENT)
        .corner_radius(CornerRadius::ZERO)
        .inner_margin(Margin::symmetric(5, 1))
        .show(ui, |ui| {
            ui.label(RichText::new(text).size(11.0).color(colour));
        });
}

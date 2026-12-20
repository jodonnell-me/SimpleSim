//! The help window: page list and search on the left, the page on the right.

use egui::{Context, RichText, ScrollArea, TextEdit, Ui, Window};

use super::{FIRST_PAGE, Hit, page_exists, page_source, page_title, render, search};
use crate::app::SimpleSimApp;

/// What the help window remembers while the program runs. The window's size and place are
/// remembered by the window itself.
#[derive(Debug, Clone, Default)]
pub struct HelpState {
    /// True while the window is shown.
    open: bool,
    /// The id of the page shown.
    page: String,
    /// Pages shown before this one (for Back).
    history: Vec<String>,
    /// The search words.
    query: String,
    /// True when the page just changed, so the page text scrolls to the top.
    scroll_top: bool,
    /// True while the "Tours" entry is shown in place of a page.
    tours: bool,
    /// True while the "About SimpleSim" entry is shown in place of a page.
    about: bool,
    /// What the About entry remembers (search words, Gmsh version).
    about_state: crate::about::AboutState,
    /// The tour the user asked for in the Tours list (the window handles it after drawing).
    start_tour: Option<String>,
}

impl HelpState {
    /// True while the window is shown.
    pub fn is_open(&self) -> bool {
        self.open
    }

    /// The id of the page shown (the first page when none was opened yet).
    pub fn page(&self) -> &str {
        if self.page.is_empty() {
            FIRST_PAGE
        } else {
            &self.page
        }
    }

    /// The search words.
    pub fn query(&self) -> &str {
        &self.query
    }

    /// Sets the search words.
    pub fn set_query(&mut self, query: &str) {
        self.query = query.to_owned();
    }

    /// Opens the window on a page. An unknown id opens the first page.
    pub fn open_on(&mut self, id: &str) {
        let id = if page_exists(id) { id } else { FIRST_PAGE };
        self.go(id);
        self.open = true;
    }

    /// Opens the window on the list of tours.
    pub fn open_tours(&mut self) {
        self.tours = true;
        self.open = true;
    }

    /// Opens the window on the "About SimpleSim" entry.
    pub fn open_about(&mut self) {
        self.tours = false;
        self.about = true;
        self.open = true;
    }

    /// True while the "About SimpleSim" entry is shown in place of a page.
    pub fn shows_about(&self) -> bool {
        self.about
    }

    /// What the About entry remembers.
    pub fn about_state_mut(&mut self) -> &mut crate::about::AboutState {
        &mut self.about_state
    }

    /// True while the list of tours is shown in place of a page.
    pub fn shows_tours(&self) -> bool {
        self.tours
    }

    /// Closes the window.
    pub fn close(&mut self) {
        self.open = false;
    }

    /// Shows page `id`, keeping the page shown now for Back.
    fn go(&mut self, id: &str) {
        if !self.page.is_empty() && self.page != id {
            self.history.push(std::mem::take(&mut self.page));
        }
        self.page = id.to_owned();
        self.scroll_top = true;
        self.tours = false;
        self.about = false;
    }

    /// Goes back to the page before this one. Returns false when there is none.
    pub fn back(&mut self) -> bool {
        match self.history.pop() {
            Some(previous) => {
                self.page = previous;
                self.scroll_top = true;
                true
            }
            None => false,
        }
    }

    /// True when Back has a page to go to.
    pub fn can_go_back(&self) -> bool {
        !self.history.is_empty()
    }
}

/// Draws the help window when it is open.
pub fn show(app: &mut SimpleSimApp, ctx: &Context) {
    if !app.help.open {
        return;
    }
    let mut open = true;
    Window::new("Help")
        .open(&mut open)
        .default_size([760.0, 520.0])
        .min_size([420.0, 240.0])
        .resizable(true)
        .show(ctx, |ui| body(&mut app.help, ui));
    if !open {
        app.help.close();
    }
    if let Some(id) = app.help.start_tour.take() {
        crate::tour::start_from_help(app, &id);
    }
}

pub(crate) fn body(state: &mut HelpState, ui: &mut Ui) {
    let hits = search(&state.query);
    let mut chosen: Option<String> = None;
    egui::Panel::left("help_pages")
        .resizable(true)
        .default_size(210.0)
        .show(ui, |ui| {
            ui.add(
                TextEdit::singleline(&mut state.query)
                    .hint_text("Search help")
                    .desired_width(f32::INFINITY),
            );
            ui.add_space(4.0);
            if state.query.trim().is_empty() {
                if ui.selectable_label(state.tours, "Tours").clicked() {
                    state.tours = true;
                    state.about = false;
                }
                if ui
                    .selectable_label(state.about, "About SimpleSim")
                    .clicked()
                {
                    state.about = true;
                    state.tours = false;
                }
            }
            ScrollArea::vertical()
                .id_salt("help_list")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    if hits.is_empty() {
                        ui.label(RichText::new("No page has these words.").weak());
                    }
                    for hit in &hits {
                        if page_row(
                            ui,
                            hit,
                            !state.tours && !state.about && state.page() == hit.id,
                        ) {
                            chosen = Some(hit.id.to_owned());
                        }
                    }
                });
        });
    egui::CentralPanel::default().show(ui, |ui| {
        if state.about {
            crate::about::draw(&mut state.about_state, ui);
            return;
        }
        if state.tours {
            tours_list(state, ui);
            return;
        }
        ui.horizontal(|ui| {
            let back = ui
                .add_enabled(
                    state.can_go_back(),
                    egui::Button::new(format!("{} Back", egui_phosphor::regular::ARROW_LEFT)),
                )
                .on_hover_text("Go back to the page before");
            if back.clicked() {
                state.back();
            }
            if let Some(title) = page_title(state.page()) {
                ui.label(RichText::new(title).weak());
            }
        });
        ui.separator();
        let blocks = page_source(state.page())
            .map(render::parse)
            .unwrap_or_default();
        let mut area = ScrollArea::vertical()
            .id_salt("help_page")
            .auto_shrink([false, false]);
        if std::mem::take(&mut state.scroll_top) {
            area = area.vertical_scroll_offset(0.0);
        }
        let opened = area.show(ui, |ui| render::draw(ui, &blocks)).inner;
        if opened.is_some() {
            chosen = opened;
        }
    });
    if let Some(id) = chosen {
        state.go(&id);
    }
}

/// One entry in the list on the left: the title and, for a search, the line that fits.
/// Returns true when it is clicked.
fn page_row(ui: &mut Ui, hit: &Hit, selected: bool) -> bool {
    let mut clicked = ui.selectable_label(selected, hit.title).clicked();
    if let Some(line) = &hit.line {
        let line = ui.add(
            egui::Label::new(RichText::new(shorten(line)).small().weak())
                .wrap()
                .sense(egui::Sense::click()),
        );
        clicked |= line.clicked();
    }
    clicked
}

/// Cuts a long line for the list.
fn shorten(line: &str) -> String {
    const MAX: usize = 90;
    if line.chars().count() <= MAX {
        line.to_owned()
    } else {
        let cut: String = line.chars().take(MAX).collect();
        format!("{}\u{2026}", cut.trim_end())
    }
}

/// The "Tours" entry: one row for each guided tour, with a button that starts it.
fn tours_list(state: &mut HelpState, ui: &mut Ui) {
    ui.label(RichText::new("Tours").weak());
    ui.separator();
    ui.label(
        "A tour shows the main buttons of an example, one at a time. It changes nothing in \
         the example. Each tour starts when you open its example from the Start page. \
         \"Show me\" opens the example for you.",
    );
    ui.add_space(6.0);
    ScrollArea::vertical()
        .id_salt("help_tours")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            for tour in crate::tour::all() {
                ui.horizontal(|ui| {
                    if ui.button("Show me").clicked() {
                        state.start_tour = Some(tour.id.clone());
                    }
                    ui.vertical(|ui| {
                        ui.label(RichText::new(&tour.title).strong());
                        ui.label(RichText::new(&tour.summary).weak());
                    });
                });
                ui.add_space(4.0);
            }
        });
}

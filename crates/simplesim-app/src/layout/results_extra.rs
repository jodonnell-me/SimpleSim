//! The extra sections of the Results tab: notes about the run, the Reactions table, the
//! Hot spots list and the Picked points table. The numbers and the rules are in
//! [`crate::results::reactions`], [`crate::results::hot_spots`] and
//! [`crate::results::picked`]; this module only lays them out and passes the clicks on.

use egui::{CollapsingHeader, Grid, RichText, Ui};
use egui_phosphor::regular as icons;
use simplesim_core::units::Quantity;

use crate::app::SimpleSimApp;
use crate::results::hot_spots::{self, MAX_ROWS};
use crate::results::picked;
use crate::results::plots::Plot;
use crate::results::reactions::{self, Focus};
use crate::ui_help::{self, ids};
use simplesim_core::hot_spots::Extreme;

/// Context flag that opens the folded sections (pictures and tests; the user's own folding
/// is not remembered between runs).
const OPEN_ALL: &str = "results_sections_open";

/// Opens the folded sections of the tab in `ctx` (screenshot hook and tests).
pub(crate) fn open_all_sections(ctx: &egui::Context) {
    ctx.data_mut(|d| d.insert_temp(egui::Id::NULL.with(OPEN_ALL), true));
}

/// A section that starts folded (unless [`open_all_sections`] was called).
pub(crate) fn folded(
    ui: &Ui,
    title: impl Into<egui::WidgetText>,
    salt: &'static str,
) -> CollapsingHeader<'static> {
    let all = ui
        .ctx()
        .data(|d| d.get_temp::<bool>(egui::Id::NULL.with(OPEN_ALL)))
        .unwrap_or(false);
    let header = CollapsingHeader::new(title)
        .id_salt(salt)
        .default_open(false);
    if all { header.open(Some(true)) } else { header }
}

/// Draws all four sections for the current results.
pub fn show(app: &mut SimpleSimApp, ui: &mut Ui) {
    // A fine model's notes are all at the top of the tab.
    if app.results.fine_area().is_none() {
        notes(app, ui);
    }
    reactions_section(app, ui);
    hot_spots_section(app, ui);
    picked_section(app, ui);
}

/// What the mesher or the run has to say (for example that the automatic mesh was kept
/// coarser than thin walls need). Nothing is drawn when there is nothing to say.
fn notes(app: &SimpleSimApp, ui: &mut Ui) {
    let Some(results) = app.results.results() else {
        return;
    };
    let notes: Vec<&String> = (results.mesh.notes.iter())
        .filter(|n| crate::layout::results_thin::note_shown(app, n))
        .collect();
    if notes.is_empty() {
        return;
    }
    folded(ui, "Notes about this run", "results_notes").show(ui, |ui| {
        for note in notes {
            ui.label(RichText::new(note).weak());
        }
    });
}

fn reactions_section(app: &mut SimpleSimApp, ui: &mut Ui) {
    let Some(results) = app.results.results() else {
        return;
    };
    let units = app.doc.project().display_units;
    let dimension = results.dimension;
    let mut table = reactions::table(results);
    let share = results.checks.force_balance;
    // A fine model is also held by the rest of the part, through its cut faces.
    let cut = (app.results.fine_area())
        .and_then(|id| app.fine.results(id))
        .map(|r| (r.outcome.cut_force, r.outcome.cut_moment));
    if let Some((force, moment)) = cut {
        table.add_cut(force, moment, share);
    }
    let moments = app.results.reactions().show_moments;
    let focused = app.results.reactions().focus.as_ref().map(|f| f.fixture);
    let force_unit = units.unit_label(Quantity::Force);
    let moment_unit = units.unit_label(Quantity::Moment);
    let mut clicked: Option<usize> = None;
    let mut moments_now = moments;
    folded(ui, "Reactions", "results_reactions").show(ui, |ui| {
        if table.rows.is_empty() && cut.is_none() {
            ui.label(RichText::new("No fixture carries a reaction.").weak());
            return;
        }
        egui::ScrollArea::horizontal()
            .id_salt("reactions_scroll")
            .show(ui, |ui| {
                Grid::new("reactions_grid").striped(true).show(ui, |ui| {
                    ui.label(RichText::new("Fixture").strong());
                    for axis in ["X", "Y", "Z"] {
                        ui.label(RichText::new(format!("F{axis} ({force_unit})")).strong());
                    }
                    if moments {
                        for axis in ["X", "Y", "Z"] {
                            ui.label(RichText::new(format!("M{axis} ({moment_unit})")).strong());
                        }
                    }
                    ui.end_row();
                    for (i, row) in table.rows.iter().enumerate() {
                        let selected = focused == Some(row.fixture);
                        let name = ui.selectable_label(selected, &row.name);
                        let name = crate::ui_help::meta(
                            ui,
                            name,
                            crate::ui_help::more::ids::RESULTS_FIXTURE_ROW,
                        );
                        if name.clicked() {
                            clicked = Some(i);
                        }
                        vector_cells(ui, units, Quantity::Force, row.force);
                        if moments {
                            vector_cells(ui, units, Quantity::Moment, row.moment);
                        }
                        ui.end_row();
                    }
                    if let Some((force, moment)) = cut {
                        ui.label("Cut faces (the rest of the part)");
                        vector_cells(ui, units, Quantity::Force, force);
                        if moments {
                            vector_cells(ui, units, Quantity::Moment, moment);
                        }
                        ui.end_row();
                    }
                    ui.label(RichText::new("Sum of reactions").strong());
                    vector_cells(ui, units, Quantity::Force, table.sum);
                    if moments {
                        vector_cells(ui, units, Quantity::Moment, table.sum_moment);
                    }
                    ui.end_row();
                    ui.label(RichText::new("Applied loads").strong());
                    vector_cells(ui, units, Quantity::Force, table.applied);
                    ui.end_row();
                });
            });
        let balance = ui.label(format!(
            "Balance error: {} {force_unit} ({})",
            reactions::size_text(units, Quantity::Force, table.balance),
            reactions::share_text(table.balance_share),
        ));
        crate::ui_help::meta(ui, balance, crate::ui_help::more::ids::RESULTS_BALANCE);
        if let Some(gap) = table.unassigned {
            ui.label(
                RichText::new(format!(
                    "The solver's total reaction differs from the sum of these rows by {} \
                         {force_unit}: supports that belong to no fixture (for example the axis \
                         of an axisymmetric study) carry it.",
                    reactions::size_text(units, Quantity::Force, gap)
                ))
                .weak()
                .small(),
            );
        }
        if let Some(note) = crate::results::plane2d::results_note(dimension) {
            ui.label(RichText::new(reactions::two_d_note(note)).weak().small());
        }
        ui.checkbox(&mut moments_now, "Show moments (about the origin)");
    });
    if moments_now != moments {
        app.results.reactions_mut().show_moments = moments_now;
    }
    if let Some(i) = clicked
        && let Some(row) = table.rows.get(i)
    {
        let now = ui.ctx().input(|i| i.time);
        focus_row(app, row, now);
        ui.ctx().request_repaint();
    }
}

/// Three cells of a vector. A value that is not zero is always written as it is; one that
/// is tiny next to the largest component of its row gets a hover note that it is round-off.
fn vector_cells(ui: &mut Ui, units: simplesim_core::units::DisplayUnits, q: Quantity, v: [f64; 3]) {
    let texts = reactions::vector_texts(units, q, v);
    for (i, text) in texts.into_iter().enumerate() {
        let response = ui.label(text);
        if reactions::is_round_off(v, i) {
            crate::ui_help::meta(ui, response, crate::ui_help::more::ids::RESULTS_ROUND_OFF);
        }
    }
}

/// Makes a reactions row the focus: its faces flash and its reaction is drawn as an arrow.
pub(crate) fn focus_row(app: &mut SimpleSimApp, row: &reactions::Row, now: f64) {
    let units = app.doc.project().display_units;
    let shape = app
        .results
        .results()
        .and_then(|r| reactions::focus_shape(app.doc.project(), r, row.fixture));
    let label = format!(
        "Reaction {} {}",
        reactions::size_text(units, Quantity::Force, row.force),
        units.unit_label(Quantity::Force)
    );
    app.results.reactions_mut().focus = Some(Focus {
        fixture: row.fixture,
        since: now,
        shape,
        label,
    });
}

fn hot_spots_section(app: &mut SimpleSimApp, ui: &mut Ui) {
    app.results.refresh_hot_spots();
    let plot = app.results.plots().current();
    let rows_shown = app.results.hot().rows;
    let pinned = app.results.hot().pin;
    let chosen = app.results.hot().chosen;
    let mut pick: Option<Extreme> = None;
    let mut click: Option<usize> = None;
    let mut ask: Option<usize> = None;
    let mut more = false;
    let mut fewer = false;
    let warning = crate::convergence::shown_warning(app);
    let dark = app.settings.dark;
    // "Look closer here" is for the full study's results only.
    let closer = (app.results.fine_model().is_none())
        .then(|| app.results.results())
        .flatten()
        .and_then(|r| app.doc.project().study(r.study))
        .map(|s| crate::fine::refusal(app.doc.project(), s));
    let mut look: Option<usize> = None;
    folded(
        ui,
        format!("Hot spots ({})", short_name(plot)),
        "results_hot_spots",
    )
    .show(ui, |ui| match app.results.hot_rows() {
        Err(reason) => {
            ui.label(RichText::new(reason).weak());
        }
        Ok(rows) => {
            if let Some(warning) = warning {
                ui.label(RichText::new(warning).color(crate::layout::attention_color(dark)));
            }
            let shown = hot_spots::effective_extreme(plot, chosen);
            if hot_spots::offers_choice(plot) {
                ui.horizontal(|ui| {
                    for (extreme, label, id) in [
                        (Extreme::Largest, "Largest values", ids::HOT_LARGEST),
                        (Extreme::Smallest, "Most negative values", ids::HOT_NEGATIVE),
                    ] {
                        let r = ui.selectable_label(shown == extreme, label);
                        if ui_help::meta(ui, r, id).clicked() {
                            pick = Some(extreme);
                        }
                    }
                });
            }
            let lowest = shown == Extreme::Smallest;
            ui.label(
                RichText::new(match (lowest, hot_spots::offers_choice(plot)) {
                    (true, true) => {
                        "The most negative values, kept apart. Click one to turn to it."
                    }
                    (true, false) => "The lowest values, kept apart. Click one to turn to it.",
                    (false, _) => "The highest values, kept apart. Click one to turn to it.",
                })
                .weak()
                .small(),
            );
            for row in rows {
                let text = format!("{}  {}  {}", row.rank, row.value, row.place);
                let response = ui.selectable_label(pinned == Some(row.rank), text);
                if response.clicked() {
                    click = Some(row.rank);
                }
                response.context_menu(|ui| {
                    if let Some(why) = &closer
                        && look_button(ui, why.as_deref())
                    {
                        ui.close();
                        look = Some(row.rank);
                    }
                    if closer.is_some() && ui.button(crate::agent::ask::ENTRY).clicked() {
                        ui.close();
                        ask = Some(row.rank);
                    }
                });
            }
            if let Some(why) = &closer {
                // The clicked spot, else the hottest.
                let rank = pinned.unwrap_or(1);
                ui.horizontal(|ui| {
                    if look_button(ui, why.as_deref()) {
                        look = Some(rank);
                    }
                    ui.label(RichText::new(format!("at spot {rank}")).weak());
                });
            }
            ui.horizontal(|ui| {
                let more_button = ui.add_enabled(
                    rows_shown < MAX_ROWS,
                    egui::Button::new(format!("More {}", icons::CARET_DOWN)),
                );
                if crate::ui_help::meta(
                    ui,
                    more_button,
                    crate::ui_help::more::ids::RESULTS_MORE_SPOTS,
                )
                .clicked()
                {
                    more = true;
                }
                if ui
                    .add_enabled(
                        rows_shown > hot_spots::DEFAULT_ROWS,
                        egui::Button::new(format!("Fewer {}", icons::CARET_UP)),
                    )
                    .clicked()
                {
                    fewer = true;
                }
            });
        }
    });
    if let Some(rank) = ask
        && let Some(subject) = app.hot_spot_subject(rank)
    {
        app.ask_ai(ui.ctx(), subject);
    }
    if let Some(extreme) = pick
        && app.results.hot().chosen != Some(extreme)
    {
        // Another end gives other places: the old pin would point at the wrong row.
        let hot = app.results.hot_mut();
        hot.chosen = Some(extreme);
        hot.pin = None;
    }
    if more {
        app.results.hot_mut().more();
    }
    if fewer {
        app.results.hot_mut().fewer();
    }
    if let Some(rank) = click {
        pin_and_turn(app, rank);
    }
    if let Some(rank) = look
        && let Ok(rows) = app.results.hot_rows()
        && let Some(point) = rows.iter().find(|r| r.rank == rank).map(|r| r.spot.point)
    {
        crate::fine::look_closer_point(app, point);
    }
}

/// The "Look closer here" button, grey with the reason when the study cannot have a fine
/// model.
fn look_button(ui: &mut Ui, why: Option<&str>) -> bool {
    let button = ui.add_enabled(why.is_none(), egui::Button::new(crate::fine::LOOK_CLOSER));
    let button = ui_help::meta(ui, button, ui_help::more::ids::FINE_LOOK_CLOSER);
    match why {
        Some(why) => button.on_disabled_hover_text(why).clicked(),
        None => button.clicked(),
    }
}

/// Pins the row with this number and turns the camera to it.
pub(crate) fn pin_and_turn(app: &mut SimpleSimApp, rank: usize) {
    let Ok(rows) = app.results.hot_rows() else {
        return;
    };
    let Some(row) = rows.iter().find(|r| r.rank == rank).cloned() else {
        return;
    };
    let part = app
        .results
        .results()
        .and_then(|r| app.doc.project().study(r.study))
        .and_then(|s| s.part);
    let normal = hot_spots::face_normal(app.doc.project(), part, &row.spot);
    let point = app
        .view
        .results()
        .and_then(|v| crate::results::maxmin::node_point(v, row.spot.node, app.view.drawn_scale()))
        .unwrap_or(row.spot.point);
    app.results.hot_mut().pin = Some(rank);
    // A flat 2D view stays face-on: only the target moves.
    let normal = if app.view.flat { None } else { normal };
    // "Fly to": glides there when "Smooth view changes" is on.
    app.view
        .glide_with(|camera| hot_spots::turn_to(camera, point, normal));
}

/// A short name of a plot for a section title.
fn short_name(plot: Plot) -> &'static str {
    plot.label()
}

fn picked_section(app: &mut SimpleSimApp, ui: &mut Ui) {
    let units = app.doc.project().display_units;
    let plot = app.results.plots().current();
    let criterion = app.results.criterion();
    let can_keep = app.results.probe().is_some();
    // Every kept point has a row, also when the shown plot has no value for it.
    let rows = app
        .results
        .results()
        .map(|r| {
            let fine_area = app.results.fine_area().is_some();
            picked::rows(app.results.picked(), r, plot, criterion, fine_area)
        })
        .unwrap_or_default();
    let none_kept = app.results.picked().is_empty();
    let mut keep = false;
    let mut clear = false;
    let mut copy: Option<String> = None;
    let mut export = false;
    CollapsingHeader::new("Picked points")
        .id_salt("results_picked")
        .default_open(true)
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                let keep_button = ui.add_enabled(can_keep, egui::Button::new("Keep this point"));
                let keep_button = crate::ui_help::meta(
                    ui,
                    keep_button,
                    crate::ui_help::more::ids::RESULTS_KEEP_POINT,
                );
                if keep_button
                    .on_disabled_hover_text("Click the model to read a value first")
                    .clicked()
                {
                    keep = true;
                }
            });
            if none_kept {
                ui.label(RichText::new("No points kept yet.").weak());
                return;
            }
            let rows = &rows;
            let titles = picked::titles(plot, units);
            // The note column is drawn when a row has a note, so a point just outside the
            // part or a plot with no value is explained in the table itself.
            let with_note = rows
                .iter()
                .any(|r| !picked::cells(r, plot, units)[6].is_empty());
            let shown = if with_note { 7 } else { 6 };
            egui::ScrollArea::horizontal()
                .id_salt("picked_scroll")
                .show(ui, |ui| {
                    Grid::new("picked_grid").striped(true).show(ui, |ui| {
                        for title in &titles[..shown] {
                            ui.label(RichText::new(title).strong());
                        }
                        ui.end_row();
                        for row in rows {
                            let cells = picked::cells(row, plot, units);
                            for cell in &cells[..shown] {
                                ui.label(cell);
                            }
                            ui.end_row();
                        }
                    });
                });
            ui.label(
                RichText::new("The values follow the plot shown and refresh after a run.")
                    .weak()
                    .small(),
            );
            ui.horizontal(|ui| {
                let copy_button = ui.button("Copy");
                if crate::ui_help::meta(
                    ui,
                    copy_button,
                    crate::ui_help::more::ids::RESULTS_COPY_POINTS,
                )
                .clicked()
                {
                    copy = Some(picked::copy_text(rows, plot, units));
                }
                if ui.button("Export CSV…").clicked() {
                    export = true;
                }
                if ui.button("Clear").clicked() {
                    clear = true;
                }
            });
        });
    if keep {
        app.results.keep_probe();
    }
    if clear {
        app.results.clear_picked();
    }
    if let Some(text) = copy {
        ui.ctx().copy_text(text);
        app.status_note = "Copied the picked points".into();
    }
    if export && !rows.is_empty() {
        export_csv(app, picked::csv(&rows, plot, units));
    }
}

/// Asks where to save and writes the picked points' CSV.
fn export_csv(app: &mut SimpleSimApp, text: String) {
    let Some(path) = rfd::FileDialog::new()
        .add_filter("CSV", &["csv"])
        .set_file_name("picked points.csv")
        .save_file()
    else {
        return;
    };
    match simplesim_core::export::write_file(&path, text.as_bytes()) {
        Ok(()) => app.status_note = format!("Saved {}", path.display()),
        Err(e) => app.error = Some(e.to_string()),
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use simplesim_core::Dimension;
    use simplesim_core::run::{FeMesh, FixtureReaction, RunResults, SolveChecks};
    use std::sync::Arc;

    /// A run on one tet with a strain, a reaction and a mesher note, so every section has
    /// something to draw.
    fn results() -> RunResults {
        RunResults {
            error_estimate: None,
            adaptive: None,
            assembly: None,
            thin: None,
            study: simplesim_core::StudyId(1),
            dimension: Dimension::Solid3d,
            inputs_hash: String::new(),
            mesh: Arc::new(FeMesh {
                nodes: vec![
                    [0.0, 0.0, 0.0],
                    [10.0, 0.0, 0.0],
                    [0.0, 10.0, 0.0],
                    [0.0, 0.0, 10.0],
                ],
                tets: vec![[0, 1, 2, 3]],
                notes: vec!["The mesh was kept coarser than the thin walls need.".into()],
                ..Default::default()
            }),
            displacement: vec![[0.0; 3], [1.0, 0.0, 0.0], [2.0, 0.0, 0.0], [3.0, 0.0, 0.0]],
            stress: vec![[0.0; 6]; 4],
            strain: vec![[1.0e-4, 0.0, 0.0, 0.0, 0.0, 0.0]; 4],
            reactions: vec![FixtureReaction {
                fixture: simplesim_core::FixtureId(9),
                name: "Wall".into(),
                force: [0.0, 0.0, 500.0],
                moment: [0.0; 3],
                own: None,
            }],
            von_mises: vec![0.0, 10.0, 20.0, 30.0],
            yield_strength: Some(250.0),
            ultimate_strength: None,
            compressive_strength: None,
            reaction_total: [0.0, 0.0, 500.0],
            applied_total: [0.0, 0.0, -500.0],
            checks: SolveChecks::default(),
            mesh_seconds: 0.0,
            solve_seconds: 0.0,
        }
    }

    fn app() -> SimpleSimApp {
        let mut app = SimpleSimApp::with_settings(Default::default());
        let r = results();
        app.results.set_results(r, &mut app.view);
        app
    }

    #[test]
    fn the_sections_draw_without_trouble_for_a_run_with_everything() {
        let mut app = app();
        let ctx = egui::Context::default();
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| show(&mut app, ui));
        output.textures_delta.clear();
        // The hot spots were found for the shown plot.
        assert!(app.results.hot_rows().is_ok_and(|rows| !rows.is_empty()));
    }

    #[test]
    fn clicking_a_hot_spot_pins_it_and_turns_the_camera_to_it() {
        let mut app = app();
        app.results.refresh_hot_spots();
        let first = app.results.hot_rows().unwrap()[0].clone();
        app.view.camera.radius = 100.0;
        app.view.camera.half_height = 400.0;
        pin_and_turn(&mut app, 1);
        assert_eq!(app.results.hot().pin, Some(1));
        let at = glam::Vec3::new(
            first.spot.point[0] as f32,
            first.spot.point[1] as f32,
            first.spot.point[2] as f32,
        );
        assert!((app.view.camera.target - at).length() < 1e-4);
        assert!(app.view.camera.half_height <= 50.0 + 1e-4, "zoomed in");
        // A row that is not in the list pins nothing.
        pin_and_turn(&mut app, 99);
        assert_eq!(app.results.hot().pin, Some(1));
    }

    #[test]
    fn a_new_run_clears_the_pin_and_the_clicked_fixture_but_keeps_picked_points() {
        let mut app = app();
        app.results.hot_mut().pin = Some(2);
        app.results.keep_point([1.0, 2.0, 3.0]);
        let table = reactions::table(app.results.results().unwrap());
        focus_row(&mut app, &table.rows[0], 0.0);
        assert!(app.results.reactions().focus.is_some());
        let r = results();
        app.results.set_results(r, &mut app.view);
        assert_eq!(app.results.hot().pin, None);
        assert!(app.results.reactions().focus.is_none());
        assert_eq!(app.results.picked().points().len(), 1);
    }

    #[test]
    fn a_probe_can_be_kept_as_a_picked_point() {
        let mut app = app();
        assert_eq!(app.results.keep_probe(), None, "no probe, nothing to keep");
        app.results.sync(
            app.doc.project(),
            &mut app.view,
            crate::view3d::ColorMap::Viridis,
            false,
        );
        // The synthetic run does not match the project, so nothing is shown and a probe
        // cannot be placed; keep the node directly as the app does for a probe.
        let node = app.results.results().unwrap().mesh.nodes[1];
        assert_eq!(app.results.keep_point(node), 1);
        assert_eq!(
            app.results.keep_point(node),
            1,
            "the same place twice is kept once"
        );
        app.results.clear_picked();
        assert!(app.results.picked().is_empty());
    }

    /// Every text the UI drew in one frame (after a first frame that loads the fonts).
    fn texts(app: &mut SimpleSimApp) -> String {
        let ctx = egui::Context::default();
        open_all_sections(&ctx);
        let mut out = String::new();
        for pass in 0..2 {
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| show(app, ui));
            if pass == 1 {
                for clipped in &output.shapes {
                    if let egui::epaint::Shape::Text(t) = &clipped.shape {
                        out.push_str(t.galley.text());
                        out.push('\n');
                    }
                }
            }
            output.textures_delta.clear();
        }
        out
    }

    #[test]
    fn kept_points_are_listed_when_the_shown_plot_has_no_value_for_them() {
        let mut app = app();
        app.results.keep_point([2.0, 3.0, 1.0]);
        app.results.select(Plot::MeshQuality);
        let text = texts(&mut app);
        assert!(!text.contains("No points kept yet."), "{text}");
        assert!(text.contains(picked::NO_VALUE), "{text}");
        assert!(text.contains("Displacement (mm)"), "{text}");
        // The note column is in the table, not only on hover.
        assert!(text.contains("Note"), "{text}");
    }

    #[test]
    fn no_points_kept_says_so() {
        let mut app = app();
        let text = texts(&mut app);
        assert!(text.contains("No points kept yet."), "{text}");
    }

    /// One frame of the sections with the pointer at `pointer` and `events`.
    fn frame(
        ctx: &egui::Context,
        app: &mut SimpleSimApp,
        pointer: Option<egui::Pos2>,
        events: Vec<egui::Event>,
    ) {
        let mut all = events;
        if let Some(p) = pointer {
            all.insert(0, egui::Event::PointerMoved(p));
        }
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(600.0, 900.0),
            )),
            events: all,
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| {
            crate::ui_help::set_tooltips(ui.ctx(), true);
            show(app, ui);
        });
        out.textures_delta.clear();
    }

    /// Clicks the centre of the button registered as `id` with real pointer events.
    fn click(ctx: &egui::Context, app: &mut SimpleSimApp, id: crate::ui_help::UiId) {
        let at = crate::ui_help::anchor(ctx, id)
            .expect("button drawn")
            .center();
        let button = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        frame(ctx, app, Some(at), vec![]);
        frame(ctx, app, Some(at), vec![button(true)]);
        frame(ctx, app, Some(at), vec![button(false)]);
    }

    fn values_of(app: &SimpleSimApp) -> Vec<f64> {
        app.results
            .hot_rows()
            .unwrap()
            .iter()
            .map(|r| r.spot.value)
            .collect()
    }

    #[test]
    fn the_choice_lists_the_largest_or_the_most_negative_values_through_real_clicks() {
        let mut app = app();
        // Tension at two corners, compression at the other two.
        let mut r = results();
        r.stress = vec![
            [-40.0, 0.0, 0.0, 0.0, 0.0, 0.0],
            [25.0, 0.0, 0.0, 0.0, 0.0, 0.0],
            [-10.0, 0.0, 0.0, 0.0, 0.0, 0.0],
            [60.0, 0.0, 0.0, 0.0, 0.0, 0.0],
        ];
        app.results.set_results(r, &mut app.view);
        app.results.select(Plot::StressX);
        assert_eq!(app.results.plots().current(), Plot::StressX);
        let ctx = egui::Context::default();
        open_all_sections(&ctx);
        for _ in 0..3 {
            frame(&ctx, &mut app, None, vec![]);
        }
        // As before the choice: the largest values, most positive first.
        let largest = values_of(&app);
        assert_eq!(largest.first(), Some(&60.0), "{largest:?}");
        assert!(largest.windows(2).all(|w| w[0] >= w[1]), "{largest:?}");

        click(&ctx, &mut app, crate::ui_help::ids::HOT_NEGATIVE);
        frame(&ctx, &mut app, None, vec![]);
        let negative = values_of(&app);
        assert_eq!(negative.first(), Some(&-40.0), "{negative:?}");
        assert!(negative.windows(2).all(|w| w[0] <= w[1]), "{negative:?}");
        assert_ne!(negative, largest);
        let text = texts(&mut app);
        assert!(text.contains("The most negative values"), "{text}");

        click(&ctx, &mut app, crate::ui_help::ids::HOT_LARGEST);
        frame(&ctx, &mut app, None, vec![]);
        assert_eq!(values_of(&app), largest);
    }

    #[test]
    fn a_plot_that_is_never_negative_has_no_choice_and_the_factor_of_safety_keeps_its_end() {
        let mut app = app();
        app.results.hot_mut().chosen = Some(Extreme::Smallest);
        let ctx = egui::Context::default();
        open_all_sections(&ctx);
        for _ in 0..3 {
            frame(&ctx, &mut app, None, vec![]);
        }
        // Equivalent stress: the choice is not drawn and the largest values are listed.
        assert!(crate::ui_help::anchor(&ctx, crate::ui_help::ids::HOT_NEGATIVE).is_none());
        assert_eq!(values_of(&app).first(), Some(&30.0));
        assert_eq!(
            hot_spots::effective_extreme(Plot::FactorOfSafety, Some(Extreme::Largest)),
            Extreme::Smallest
        );
        assert_eq!(
            hot_spots::effective_extreme(Plot::PrincipalP3, None),
            Extreme::Smallest,
            "P3 keeps today's default"
        );
    }
}

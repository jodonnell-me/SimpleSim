//! The Measure tool (`docs/UI.md`, "Measure tool"): pick faces, CAD edges and corners in
//! the 3D view and read off distances, angles, radii, areas, volume and mass.
//!
//! Like an editor, the panel replaces the work tree while it is open. Measuring changes
//! nothing in the project, so it is not a command; the numbers come from
//! [`simplesim_mesh::measure`], the same call the command line makes, so the app and
//! `simplesim-cli measure` always agree (CLAUDE.md rule 3).
//!
//! Reading the CAD file takes a moment, so both the edge/corner list and each measurement
//! run on a background thread. The window hooks are [`handle_action`] (toolbar button),
//! [`frame`] / [`after_editors`] (each frame), [`is_open`] and [`show`] (the panel).

pub mod overlay;

use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::Duration;

use egui::{Grid, RichText, Ui};
use egui_phosphor::regular as icons;
use glam::Vec3;
use simplesim_core::{PartId, Quantity};
use simplesim_mesh::{CadTopology, Measurement, Pick, Section};

use crate::actions::Action;
use crate::app::SimpleSimApp;
use crate::parts_scene::assembly_parts;
use crate::view3d::{DrawnFrom, ViewEvent, shown_part};

use overlay::{Overlay, PairLine};

/// The most things that can be picked at once.
pub const MAX_PICKS: usize = 8;

/// A background calculation. Poll it every frame.
struct Job<T> {
    rx: Receiver<T>,
}

impl<T: Send + 'static> Job<T> {
    /// Starts `work` on its own thread; `None` if the thread cannot start.
    fn start(name: &str, work: impl FnOnce() -> T + Send + 'static) -> Option<Self> {
        let (tx, rx) = channel();
        std::thread::Builder::new()
            .name(name.into())
            .spawn(move || {
                let _ = tx.send(work());
            })
            .ok()?;
        Some(Self { rx })
    }

    /// The answer if it is ready; `Err(())` if the thread died without one.
    fn poll(&self) -> Result<Option<T>, ()> {
        match self.rx.try_recv() {
            Ok(v) => Ok(Some(v)),
            Err(TryRecvError::Empty) => Ok(None),
            Err(TryRecvError::Disconnected) => Err(()),
        }
    }
}

/// The CAD edges and corners of the measured part.
enum Topology {
    /// Not asked for yet.
    None,
    /// Being read.
    Loading(Job<Result<CadTopology, String>>),
    /// Ready for picking.
    Ready,
    /// Could not be read (plain English); faces can still be measured.
    Failed(String),
}

/// What a measurement was asked for, to tell when the answer is out of date.
#[derive(Debug, Clone, PartialEq)]
struct Request {
    part: PartId,
    picks: Vec<Pick>,
    density_bits: Option<u64>,
}

/// A finished measurement and what it was for.
struct Shown {
    picks: Vec<Pick>,
    outcome: Result<Measurement, String>,
}

/// Everything the Measure tool keeps between frames. Lives in the app, not the project.
pub struct MeasureState {
    /// True while the Measure panel is open.
    pub open: bool,
    /// What is picked, in the order it was picked.
    pub picks: Vec<Pick>,
    /// The part whose edges are held, and the file and splits they were read from.
    part: Option<(PartId, DrawnFrom)>,
    topology: Topology,
    measuring: Option<(Request, Job<Result<Measurement, String>>)>,
    shown: Option<Shown>,
    last_request: Option<Request>,
    /// With several parts, the part being measured (`None`: the study's first).
    chosen: Option<PartId>,
    /// A pick on the part that is being changed to.
    carried: Option<Pick>,
    /// Edges and corners drawn over the 3D view; the view reads it.
    overlay: Overlay,
}

impl Default for MeasureState {
    fn default() -> Self {
        Self::new()
    }
}

impl MeasureState {
    /// A closed tool with nothing picked.
    pub fn new() -> Self {
        Self {
            open: false,
            picks: Vec::new(),
            part: None,
            topology: Topology::None,
            measuring: None,
            shown: None,
            last_request: None,
            chosen: None,
            carried: None,
            overlay: Overlay::default(),
        }
    }

    /// Forgets everything tied to the previous project and closes the panel.
    pub fn reset(&mut self) {
        *self = Self::new();
    }

    /// The latest measurement, if it is for the current picks.
    pub fn measurement(&self) -> Option<&Measurement> {
        self.shown
            .as_ref()
            .filter(|s| s.picks == self.picks)
            .and_then(|s| s.outcome.as_ref().ok())
    }

    /// Picks `pick`, or removes it if it is already picked. Returns false when the limit
    /// of [`MAX_PICKS`] stops it being added.
    pub fn toggle(&mut self, pick: Pick) -> bool {
        if let Some(i) = self.picks.iter().position(|p| *p == pick) {
            self.picks.remove(i);
            true
        } else if self.picks.len() < MAX_PICKS {
            self.picks.push(pick);
            true
        } else {
            false
        }
    }
}

/// True while the Measure panel replaces the work tree.
pub fn is_open(app: &SimpleSimApp) -> bool {
    app.measure.open
}

/// Handles the toolbar's Measure button. Returns false for any other action.
pub fn handle_action(app: &mut SimpleSimApp, action: Action) -> bool {
    if action != Action::Measure {
        return false;
    }
    if app.measure.open {
        close(app);
        return true;
    }
    if shown_part(app.doc.project(), app.doc.active_study()).is_none() {
        app.status_note = "Import a part first, then measure it".into();
        return true;
    }
    app.setup.close_editor();
    app.measure.open = true;
    app.measure.chosen = None;
    app.status_note = "Click faces, edges or corners to measure them".into();
    true
}

/// Closes the panel and takes the measuring marks off the 3D view.
pub fn close(app: &mut SimpleSimApp) {
    app.measure.open = false;
    app.measure.picks.clear();
    app.measure.chosen = None;
    app.measure.carried = None;
    // Opened again, the part's edges are read and measured anew.
    app.measure.part = None;
    app.view.measure = None;
    app.view.selected_faces.clear();
}

/// The material density of `part` in the active study (t/mm³), if it has a material.
fn density_of(app: &SimpleSimApp, part: PartId) -> Option<f64> {
    let study = app.doc.active_study()?;
    let (material, _) = app.doc.project().part_material(study, part)?;
    Some(material.density)
}

/// Measures `part` from the Measure panel's next frame on (the face menu's "Measure").
pub fn choose_part(app: &mut SimpleSimApp, part: PartId) {
    app.measure.chosen = Some(part);
}

/// The part being measured: the one chosen in an assembly, else the part shown.
fn measured_part(app: &SimpleSimApp) -> Option<PartId> {
    let (project, study) = (app.doc.project(), app.doc.active_study());
    let mut parts = assembly_parts(project, study);
    parts.retain(|p| !app.view.parts_view.hidden.contains(p));
    (app.measure.chosen)
        .filter(|p| parts.contains(p))
        .or_else(|| parts.first().copied())
        .or_else(|| shown_part(project, study))
}

/// Advances the tool one frame: background reads that finished, clicks in the 3D view and
/// new measurements. Call every frame, before [`crate::editors::frame`] (which would
/// otherwise throw the clicks away).
pub fn frame(app: &mut SimpleSimApp, ctx: &egui::Context) {
    if !app.measure.open {
        app.view.measure = None;
        return;
    }
    // An editor opened after the panel (or the part went away) ends the measuring.
    let Some(part_id) = measured_part(app) else {
        close(app);
        return;
    };
    if app.setup.editor.is_some() {
        close(app);
        return;
    }
    let Some(part) = app.doc.project().part(part_id).cloned() else {
        close(app);
        return;
    };

    // A different part, or its faces are divided in another way: start again.
    let held = |(id, from): &(PartId, DrawnFrom)| *id == part_id && from.fits(&part);
    if !app.measure.part.as_ref().is_some_and(held) {
        app.measure.part = Some((part_id, DrawnFrom::of(&part)));
        app.measure.picks = app.measure.carried.take().into_iter().collect();
        app.measure.shown = None;
        app.measure.measuring = None;
        app.measure.last_request = None;
        app.view.measure = None;
        app.measure.topology = match Job::start("measure-edges", {
            let part = part.clone();
            move || simplesim_mesh::topology(&part).map_err(|e| e.to_string())
        }) {
            Some(job) => Topology::Loading(job),
            None => Topology::Failed("Could not start reading the part's edges.".into()),
        };
    }

    // Edges and corners finished?
    if let Topology::Loading(job) = &app.measure.topology {
        match job.poll() {
            Ok(Some(Ok(topology))) => {
                let radius = app
                    .parts
                    .get(part_id)
                    .and_then(|s| match s {
                        crate::view3d::PartState::Ready(p) => Some(p.radius),
                        _ => None,
                    })
                    .unwrap_or(1.0);
                app.measure.overlay = Overlay::new(part_id, &topology, radius);
                app.measure.topology = Topology::Ready;
            }
            Ok(Some(Err(message))) => app.measure.topology = Topology::Failed(message),
            Err(()) => {
                app.measure.topology =
                    Topology::Failed("Reading the part's edges stopped unexpectedly.".into());
            }
            Ok(None) => ctx.request_repaint_after(Duration::from_millis(100)),
        }
    }

    // Clicks in the 3D view. Other events are kept for the editors.
    let mut others = Vec::new();
    for event in app.view.take_events() {
        match event {
            ViewEvent::MeasureClick { part, pick, .. } if part == part_id => {
                if let Some(pick) = pick
                    && !app.measure.toggle(pick)
                {
                    app.status_note = format!(
                        "You can measure up to {MAX_PICKS} things at once. Remove one first."
                    );
                }
            }
            // A face of another part: change to it when nothing is picked, else say why
            // the click is not taken.
            ViewEvent::FaceClick {
                part,
                face: Some(face),
                hide: false,
                ..
            } if part != part_id => {
                if app.measure.picks.is_empty() {
                    app.measure.chosen = Some(part);
                    app.measure.carried = Some(Pick::Face(face));
                    ctx.request_repaint();
                } else {
                    let name =
                        (app.doc.project().part(part)).map_or_else(String::new, |p| p.name.clone());
                    app.status_note = format!(
                        "Measure works on one part at a time. Press Clear, then click {name} again."
                    );
                }
            }
            other => others.push(other),
        }
    }
    for event in others {
        app.view.push_event(event);
    }

    // A finished measurement.
    let mut finished = None;
    if let Some((request, job)) = &app.measure.measuring {
        match job.poll() {
            Ok(Some(outcome)) => finished = Some((request.picks.clone(), outcome)),
            Err(()) => {
                finished = Some((
                    request.picks.clone(),
                    Err("The measuring stopped unexpectedly.".to_string()),
                ));
            }
            Ok(None) => ctx.request_repaint_after(Duration::from_millis(100)),
        }
    }
    if let Some((picks, outcome)) = finished {
        app.measure.measuring = None;
        app.measure.shown = Some(Shown { picks, outcome });
    }

    // Start a new measurement when the picks (or the material) changed.
    let request = Request {
        part: part_id,
        picks: app.measure.picks.clone(),
        density_bits: density_of(app, part_id).map(f64::to_bits),
    };
    if app.measure.measuring.is_none() && app.measure.last_request.as_ref() != Some(&request) {
        let density = request.density_bits.map(f64::from_bits);
        let picks = request.picks.clone();
        let job = Job::start("measure", move || {
            simplesim_mesh::measure(&part, &picks, density).map_err(|e| e.to_string())
        });
        match job {
            Some(job) => {
                app.measure.last_request = Some(request.clone());
                app.measure.measuring = Some((request, job));
                ctx.request_repaint_after(Duration::from_millis(50));
            }
            None => {
                app.measure.last_request = Some(request.clone());
                app.measure.shown = Some(Shown {
                    picks: request.picks,
                    outcome: Err("Could not start measuring.".into()),
                });
            }
        }
    }

    // What the 3D view draws.
    let units = app.doc.project().display_units;
    let pair = app
        .measure
        .measurement()
        .and_then(|m| m.pair)
        .map(|p| PairLine {
            from: Vec3::new(p.from[0] as f32, p.from[1] as f32, p.from[2] as f32),
            to: Vec3::new(p.to[0] as f32, p.to[1] as f32, p.to[2] as f32),
            label: format!(
                "{} {}",
                number(units.to_display(Quantity::Length, p.distance)),
                units.unit_label(Quantity::Length)
            ),
        });
    let overlay = &mut app.measure.overlay;
    overlay.picked = app.measure.picks.clone();
    overlay.pair = pair;
    if matches!(app.measure.topology, Topology::Ready) {
        app.view.measure = Some(overlay.clone());
    } else {
        // Faces can be picked while the edges are still being read.
        let mut o = Overlay {
            part: Some(part_id),
            ..Overlay::default()
        };
        o.picked = app.measure.picks.clone();
        app.view.measure = Some(o);
    }
}

/// Shows the picked faces in the 3D view. Call every frame after
/// [`crate::editors::frame`], which sets the selection for the editors.
pub fn after_editors(app: &mut SimpleSimApp) {
    if !app.measure.open {
        return;
    }
    app.view.face_part = measured_part(app);
    app.view.extra_selected.clear();
    app.view.selected_faces = app
        .measure
        .picks
        .iter()
        .filter_map(|p| match p {
            Pick::Face(f) => Some(*f),
            _ => None,
        })
        .collect();
}

/// A number for the 3D view's label: up to 4 decimals, no trailing zeros.
fn number(v: f64) -> String {
    let t = format!("{v:.4}");
    t.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// Plain-English name of a pick when no measurement is ready to name it.
fn pick_name(pick: Pick) -> String {
    match pick {
        Pick::Face(f) => format!("Face {}", f.0),
        Pick::Edge(e) => format!("Edge {e}"),
        Pick::Vertex(v) => format!("Corner {v}"),
    }
}

/// The text copied for a section: its heading, then "label: value" lines.
pub fn section_text(section: &Section) -> String {
    let mut text = format!("{}\n", section.heading);
    for row in &section.rows {
        text.push_str(&format!("{}: {}\n", row.label, row.value));
    }
    text
}

/// The text copied for all sections.
pub fn all_text(sections: &[Section]) -> String {
    sections
        .iter()
        .map(section_text)
        .collect::<Vec<_>>()
        .join("\n")
}

/// Draws the Measure panel in place of the work tree.
pub fn show(app: &mut SimpleSimApp, ui: &mut Ui) {
    // A fixed panel height (as the editors do), so the overlay does not jump about as
    // values come and go; the values scroll inside it.
    ui.set_min_height((ui.ctx().content_rect().height() - 380.0).clamp(260.0, 470.0));
    let mut done = false;
    ui.label(RichText::new("Measure").strong().size(15.0));
    ui.horizontal(|ui| {
        let done_button = ui.button(format!("{} Done", icons::CHECK));
        if crate::ui_help::meta(ui, done_button, crate::ui_help::more::ids::MEASURE_DONE).clicked()
        {
            done = true;
        }
        let any = !app.measure.picks.is_empty();
        let clear = ui.add_enabled(any, egui::Button::new(format!("{} Clear", icons::X)));
        if crate::ui_help::meta(ui, clear, crate::ui_help::more::ids::MEASURE_CLEAR).clicked() {
            app.measure.picks.clear();
        }
    });
    if done {
        close(app);
        return;
    }

    ui.add_space(6.0);
    if let Some(part) = measured_part(app)
        && app.doc.active_study().is_some_and(|s| s.is_assembly())
        && let Some(part) = app.doc.project().part(part)
    {
        ui.label(format!("Measuring the part {}", part.name));
    }
    ui.label(
        RichText::new(
            "Click faces, edges or corners in the 3D view. Click one again to remove it. \
             With nothing picked you see the whole part.",
        )
        .weak(),
    );
    match &app.measure.topology {
        Topology::Loading(_) => {
            ui.label(RichText::new("Reading the part's edges and corners…").weak());
        }
        Topology::Failed(message) => {
            ui.colored_label(
                crate::layout::attention_color(app.settings.dark),
                format!("Edges and corners cannot be picked: {message}"),
            );
        }
        Topology::None | Topology::Ready => {}
    }

    // The picks, each with a × to remove it.
    ui.add_space(6.0);
    ui.label(RichText::new("Picked").strong());
    if app.measure.picks.is_empty() {
        ui.label(RichText::new("Nothing picked yet.").weak());
    }
    let titles: Vec<String> = app
        .measure
        .picks
        .iter()
        .map(|p| {
            app.measure
                .measurement()
                .and_then(|m| m.items.iter().find(|i| i.pick == *p))
                .map_or_else(|| pick_name(*p), |i| i.title.clone())
        })
        .collect();
    let mut remove = None;
    for (i, title) in titles.iter().enumerate() {
        ui.horizontal(|ui| {
            ui.label(title);
            let cross = ui.small_button("×");
            if crate::ui_help::meta(ui, cross, crate::ui_help::more::ids::MEASURE_REMOVE).clicked()
            {
                remove = Some(i);
            }
        });
    }
    if let Some(i) = remove {
        app.measure.picks.remove(i);
    }

    // The values.
    ui.add_space(8.0);
    let units = app.doc.project().display_units;
    let waiting = app.measure.measuring.is_some()
        || app
            .measure
            .shown
            .as_ref()
            .is_none_or(|s| s.picks != app.measure.picks);
    let (sections, error) = match &app.measure.shown {
        Some(Shown { picks, outcome }) if *picks == app.measure.picks => match outcome {
            Ok(m) => (m.sections(units), None),
            Err(e) => (Vec::new(), Some(e.clone())),
        },
        _ => (Vec::new(), None),
    };
    if let Some(error) = error {
        ui.colored_label(crate::layout::attention_color(app.settings.dark), error);
    } else if waiting && sections.is_empty() {
        ui.label(RichText::new("Measuring…").weak());
    }
    egui::ScrollArea::vertical()
        .id_salt("measure_values")
        .auto_shrink([false, false])
        .max_height((ui.available_height() - 8.0).max(140.0))
        .show(ui, |ui| {
            for (index, section) in sections.iter().enumerate() {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(&section.heading).strong());
                    let copy = ui.small_button(icons::COPY);
                    if crate::ui_help::meta(
                        ui,
                        copy,
                        crate::ui_help::more::ids::MEASURE_COPY_SECTION,
                    )
                    .clicked()
                    {
                        ui.ctx().copy_text(section_text(section));
                    }
                });
                Grid::new(("measure_section", index))
                    .num_columns(2)
                    .spacing([16.0, 3.0])
                    .show(ui, |ui| {
                        for row in &section.rows {
                            ui.label(&row.label);
                            let value =
                                ui.add(egui::Label::new(&row.value).sense(egui::Sense::click()));
                            if crate::ui_help::meta(
                                ui,
                                value,
                                crate::ui_help::more::ids::MEASURE_COPY_VALUE,
                            )
                            .clicked()
                            {
                                ui.ctx().copy_text(row.value.clone());
                            }
                            ui.end_row();
                        }
                    });
                ui.add_space(6.0);
            }
            let copy_all = (!sections.is_empty())
                .then(|| ui.button(format!("{} Copy all values", icons::COPY)))
                .map(|b| crate::ui_help::meta(ui, b, crate::ui_help::more::ids::MEASURE_COPY_ALL));
            if copy_all.is_some_and(|b| b.clicked()) {
                ui.ctx().copy_text(all_text(&sections));
            }
        });
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use simplesim_core::FaceId;
    use simplesim_mesh::Row;

    #[test]
    fn picking_twice_removes_and_the_limit_stops_more() {
        let mut m = MeasureState::new();
        assert!(m.toggle(Pick::Face(FaceId(3))));
        assert!(m.toggle(Pick::Edge(5)));
        assert_eq!(m.picks, vec![Pick::Face(FaceId(3)), Pick::Edge(5)]);
        assert!(m.toggle(Pick::Face(FaceId(3))));
        assert_eq!(m.picks, vec![Pick::Edge(5)]);
        for i in 0..MAX_PICKS as u32 {
            m.toggle(Pick::Vertex(i + 100));
        }
        assert_eq!(m.picks.len(), MAX_PICKS);
        assert!(!m.toggle(Pick::Vertex(999)));
    }

    #[test]
    fn copied_text_has_the_heading_and_one_line_per_value() {
        let s = Section {
            heading: "Face 3 (flat)".into(),
            rows: vec![
                Row {
                    label: "Area".into(),
                    value: "200 mm²".into(),
                },
                Row {
                    label: "Perimeter".into(),
                    value: "60 mm".into(),
                },
            ],
        };
        assert_eq!(
            section_text(&s),
            "Face 3 (flat)\nArea: 200 mm²\nPerimeter: 60 mm\n"
        );
        assert_eq!(all_text(&[s.clone(), s]).matches("Face 3").count(), 2);
    }

    #[test]
    fn toolbar_button_needs_a_part() {
        let mut app = SimpleSimApp::with_settings(crate::settings::UiSettings::default());
        assert!(handle_action(&mut app, Action::Measure));
        assert!(!app.measure.open);
        assert!(app.status_note.contains("Import a part"));
        assert!(!handle_action(&mut app, Action::Run));
    }

    #[test]
    fn numbers_drop_trailing_zeros() {
        assert_eq!(number(100.0), "100");
        assert_eq!(number(12.3456789), "12.3457");
    }

    /// Runs [`frame`] until the background work has finished (at most about 30 s).
    fn settle(app: &mut SimpleSimApp, ctx: &egui::Context) {
        for _ in 0..600 {
            frame(app, ctx);
            let topology_ready = matches!(app.measure.topology, Topology::Ready);
            if topology_ready
                && app.measure.measuring.is_none()
                && app.measure.measurement().is_some()
            {
                return;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        panic!("the measurement never finished");
    }

    #[test]
    fn clicking_in_the_view_picks_and_measures_a_real_part() {
        use simplesim_mesh::{Solid, build_step, import_cad};
        if !simplesim_mesh::is_available() {
            assert!(
                std::env::var("SIMPLESIM_REQUIRE_GMSH").is_err(),
                "Gmsh is required but could not be loaded"
            );
            eprintln!("SKIPPED: the Gmsh library is not available");
            return;
        }
        let _idle = crate::testing::WaitForGmsh;
        let bytes = build_step(&Solid::cuboid([0.0; 3], [100.0, 20.0, 10.0])).unwrap();
        let imported = import_cad("block.step", &bytes).unwrap();
        let ends: Vec<FaceId> = imported
            .faces
            .iter()
            .filter(|f| (f.area - 200.0).abs() < 1e-6)
            .map(|f| f.id)
            .collect();
        assert_eq!(ends.len(), 2);
        let mut app = SimpleSimApp::with_settings(crate::settings::UiSettings::default());
        let part =
            crate::import::add_part(&mut app.doc, "block.step", bytes, imported.faces).unwrap();
        app.parts.insert_ready(
            app.doc.project(),
            part,
            std::sync::Arc::new(imported.display),
        );
        let ctx = egui::Context::default();

        assert!(handle_action(&mut app, Action::Measure));
        assert!(app.measure.open && is_open(&app));
        // Nothing picked: the whole part.
        settle(&mut app, &ctx);
        let m = app.measure.measurement().unwrap();
        assert!((m.part.volume - 20_000.0).abs() < 1e-6);
        assert!(app.view.measure.is_some());

        // Two clicks on the end faces (the second toggles nothing: different face).
        for face in &ends {
            app.view.push_event(ViewEvent::MeasureClick {
                part,
                pick: Some(Pick::Face(*face)),
                hide: false,
            });
        }
        settle(&mut app, &ctx);
        assert_eq!(app.measure.picks.len(), 2);
        let m = app.measure.measurement().unwrap();
        let pair = m.pair.unwrap();
        assert!((pair.distance - 100.0).abs() < 1e-9);
        let sections = m.sections(app.doc.project().display_units);
        assert!(
            sections
                .iter()
                .any(|s| s.rows.iter().any(|r| r.value == "100 mm"))
        );
        // The picked faces are drawn as selected.
        after_editors(&mut app);
        assert_eq!(app.view.selected_faces.len(), 2);
        // The shortest-distance line is handed to the view.
        assert!(app.view.measure.as_ref().unwrap().pair.is_some());

        // A click on the same face again removes it.
        app.view.push_event(ViewEvent::MeasureClick {
            part,
            pick: Some(Pick::Face(ends[0])),
            hide: false,
        });
        frame(&mut app, &ctx);
        assert_eq!(app.measure.picks, vec![Pick::Face(ends[1])]);
        // Let the measurement that click started finish (Gmsh must not be running when
        // the test program exits).
        settle(&mut app, &ctx);
        let m = app.measure.measurement().unwrap();
        assert!((m.items[0].area.unwrap() - 200.0).abs() < 1e-9);

        // Done closes the tool and clears the marks.
        close(&mut app);
        assert!(!app.measure.open && app.view.measure.is_none());
        assert!(app.view.selected_faces.is_empty());
    }
}

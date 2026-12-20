//! The small Iso / clip panel over the 3D view: show only where the plotted value is at or
//! above (≥) or at or below (≤) a level, or draw the iso-surface (3D studies) or the lines
//! of equal value (2D studies) at the level. A view
//! setting for this session: nothing here is a command and nothing is saved.
//!
//! The colour bar, the probe and the range of the slider are those of the whole result.
//! The clip keeps an element when any of its nodes meets the test, so a kept element may
//! also hold values on the other side of the level; the text says so.

use egui::{Align2, Area, Context, DragValue, Frame, Id, Rect, Slider, Ui};

use crate::app::SimpleSimApp;
use crate::results::plots::value_text;
use crate::view3d::iso::{IsoMode, IsoState};

/// The choices, in the order the panel lists them.
const CHOICES: [(IsoMode, &str, &str); 4] = [
    (
        IsoMode::AtOrAbove,
        "At or above the level (≥)",
        "Shows the elements that have a node at or above the level",
    ),
    (
        IsoMode::AtOrBelow,
        "At or below the level (≤)",
        "Shows the elements that have a node at or below the level",
    ),
    (
        IsoMode::Surface,
        "Iso surface at the level",
        "Draws the surface where the value equals the level (3D studies)",
    ),
    (
        IsoMode::Lines,
        "Lines at the level",
        "Draws lines where the value equals the level (2D studies)",
    ),
];

/// Opens the panel with a first choice, or closes it and shows everything again.
pub fn toggle(app: &mut SimpleSimApp) {
    if app.view.iso_open {
        close(app);
        return;
    }
    app.view.iso_open = true;
    let range = app.view.results().map(|r| r.range);
    let level = range.map_or(0.0, |r| 0.5 * (r[0] + r[1]));
    app.view.set_iso(IsoState {
        mode: IsoMode::AtOrAbove,
        level,
    });
}

/// Closes the panel and shows everything again.
pub fn close(app: &mut SimpleSimApp) {
    app.view.iso_open = false;
    app.view.set_iso(IsoState::default());
}

/// More elements than this and the slider applies when it is let go (the cut of a big
/// mesh takes a moment).
pub const BIG_MESH: usize = 200_000;

/// What the panel shows.
pub struct Model {
    /// The settings now in force.
    pub state: IsoState,
    /// The colour-bar range.
    pub range: [f64; 2],
    /// A 2D study (no iso surface).
    pub two_d: bool,
    /// Why the iso / clip could not be made, if it could not.
    pub problem: Option<String>,
    /// Elements shown and in the whole mesh, for a clip.
    pub counts: Option<(usize, usize)>,
    /// The result is big: the slider applies on release.
    pub big: bool,
    /// How many line segments are drawn, in Lines mode.
    pub lines: Option<usize>,
}

/// What the panel asks for.
pub struct Outcome {
    /// The settings to use.
    pub state: IsoState,
    /// They changed and should be applied now.
    pub apply: bool,
    /// "Turn off" was clicked.
    pub turn_off: bool,
}

/// The inside of the panel: the choices, the slider, the typed level and the notes.
/// `level_text` writes a level with its unit.
pub fn contents(ui: &mut Ui, m: &Model, level_text: &dyn Fn(f64) -> String) -> Outcome {
    let pending_id = Id::NULL.with("iso_pending_level");
    let mut state = m.state;
    if let Some(p) = ui.data(|d| d.get_temp::<f64>(pending_id)) {
        state.level = p;
    }
    ui.strong("Iso / clip");
    for (mode, label, hint) in CHOICES {
        let usable = match mode {
            IsoMode::Surface => !m.two_d,
            IsoMode::Lines => m.two_d,
            _ => true,
        };
        ui.add_enabled_ui(usable, |ui| {
            let r = ui
                .radio_value(&mut state.mode, mode, label)
                .on_hover_text(hint);
            if !usable {
                r.on_disabled_hover_text(if mode == IsoMode::Lines {
                    "2D studies only. Use the iso surface here."
                } else {
                    "3D studies only. Use ≥, ≤ or lines here."
                });
            }
        });
    }
    let (lo, hi) = (m.range[0].min(m.range[1]), m.range[0].max(m.range[1]));
    state.level = state.level.clamp(lo, hi);
    ui.label(format!("Level ({})", level_text(state.level)));
    let mut slider = ui.add(
        Slider::new(&mut state.level, lo..=hi)
            .trailing_fill(true)
            .show_value(false),
    );
    slider = slider.on_hover_text(if m.big {
        "Drag over the colour-bar range. This result is big, so the view updates when you \
         let go."
    } else {
        "Drag over the colour-bar range"
    });
    let typed = ui
        .horizontal(|ui| {
            ui.label("Type a level");
            ui.add(DragValue::new(&mut state.level).speed((hi - lo).abs() * 0.005))
                .changed()
        })
        .inner;
    let dragging = m.big && slider.dragged();
    if dragging {
        ui.data_mut(|d| d.insert_temp(pending_id, state.level));
    } else {
        ui.data_mut(|d| d.remove_temp::<f64>(pending_id));
    }
    match &m.problem {
        Some(problem) => {
            ui.label(egui::RichText::new(problem).color(ui.visuals().warn_fg_color));
        }
        None => {
            let text = match (state.mode, m.counts) {
                (IsoMode::Lines, _) => match m.lines {
                    Some(0) => "No line at this level: no place of the plot has this value. \
                        Move the level inside the colour-bar range."
                        .to_owned(),
                    _ => "The lines are drawn on the original shape (not the deformed one). \
                        The colours of the plot stay."
                        .to_owned(),
                },
                (IsoMode::Surface, _) => "The iso surface is drawn on the original shape (not \
                    the deformed one). The part is shown as an outline."
                    .to_owned(),
                (_, Some((kept, total))) => format!(
                    "{kept} of {total} elements shown. An element is shown when any of its \
                     nodes meets the test, so it can also hold values on the other side of \
                     the level. The rest of the part is the light see-through ghost."
                ),
                _ => String::new(),
            };
            ui.label(egui::RichText::new(text).weak());
        }
    }
    ui.label(
        egui::RichText::new("The colour bar and the probe still use the whole result.").weak(),
    );
    let turn_off = ui.button("Turn off").clicked();
    let _ = typed;
    Outcome {
        apply: !dragging && state != m.state,
        state,
        turn_off,
    }
}

/// Draws the panel in the top right corner of `area` while it is open.
pub fn show(app: &mut SimpleSimApp, ctx: &Context, area: Rect) {
    if !app.view.iso_open {
        return;
    }
    let plot = app.results.plots().current();
    let two_d = app.results.dimension().is_some_and(|d| d.is_2d());
    Area::new(Id::unique("iso_panel"))
        .order(super::VIEW_OVERLAY_ORDER)
        .pivot(Align2::RIGHT_TOP)
        .fixed_pos(super::top_right::iso_anchor(area, app.view.section_on))
        .show(ctx, |ui| {
            Frame::popup(ui.style()).show(ui, |ui| {
                ui.set_width(super::top_right::ISO_CONTENT);
                let Some((range, elements)) = app
                    .view
                    .results()
                    .map(|r| (r.range, r.mesh.element_count()))
                else {
                    ui.strong("Iso / clip");
                    ui.label("Available once there are results.");
                    if ui.button("Turn off").clicked() {
                        close(app);
                    }
                    return;
                };
                let model = Model {
                    state: app.view.iso(),
                    range,
                    two_d,
                    problem: app.view.iso_problem.clone(),
                    counts: app.view.iso_overlay.as_ref().map(|o| (o.kept, o.total)),
                    // The shown mesh is the clipped one; the overlay knows the whole.
                    big: app.view.iso_overlay.as_ref().map_or(elements, |o| o.total) > BIG_MESH,
                    lines: (app.view.iso().mode == IsoMode::Lines)
                        .then(|| app.view.iso_overlay.as_ref().map(|o| o.lines.len()))
                        .flatten(),
                };
                let out = contents(ui, &model, &|v| value_text(plot, v));
                if out.apply {
                    app.view.set_iso(out.state);
                }
                if out.turn_off {
                    close(app);
                }
            });
        });
}

#[cfg(test)]
#[path = "iso_panel_tests.rs"]
mod tests;

//! The formula box of the Pressure and Force per area editors (`docs/UI.md`, "0.9.2 —
//! owner decisions 2026-12-20", part 1). A plain number in the box is the same as a fixed
//! value; anything else is read as an equation of `x`, `y`, `z` and `r` (mm), for example
//! `0.1 + 0.02*z`. While the person types, a mistake shows at once as a plain message under
//! the box. The smallest and largest value on the picked faces (or edges) are shown with
//! their units, and the faces are coloured by the equation while the editor is open (see
//! [`super::preview`]).
//!
//! Plain numbers are typed in the project's display units, as before. An equation always
//! gives MPa (N/mm²) with `x`, `y`, `z` in mm, whatever the display units: its text is
//! stored exactly as typed, so the box says so.

use egui::{Color32, RichText, TextEdit, Ui};
use simplesim_core::expr::{Expr, ExprError};
use simplesim_core::{CompiledMagnitude, CsId, DisplayUnits, Magnitude, Project, Quantity, Vec3};

use super::fixture_kinds::tidy;
use super::value_of;
use crate::settings::UiMode;
use crate::view3d::colormap::ColorMap;

/// An example shown in the empty box.
pub const EXAMPLE: &str = "0.1 + 0.02*z";

/// Shown under the box: what can be typed.
pub const FORMULA_HELP: &str = "Type a number, or a formula of x, y, z and r (mm; r is the \
     distance from the Z axis), for example 0.1 + 0.02*z. You can use + - * / ^, brackets, pi, \
     sin cos tan (in radians), sqrt abs exp ln, min and max.";

/// What the reader of the box found.
#[derive(Debug, Clone, PartialEq)]
pub enum Typed {
    /// A plain number, in display units.
    Number(f64),
    /// A formula (the text, trimmed).
    Equation(String),
}

/// Reads what was typed: a number, or a formula that parses. The error is the plain
/// message to show under the box (with the place of the mistake).
pub fn read(text: &str) -> Result<Typed, String> {
    let text = text.trim();
    if text.is_empty() {
        return Err(format!("Type a number, or a formula such as {EXAMPLE}."));
    }
    if let Some(v) = value_of(text) {
        return Ok(Typed::Number(v));
    }
    match Expr::parse(text) {
        Ok(_) => Ok(Typed::Equation(text.to_owned())),
        Err(e) => Err(describe(text, &e)),
    }
}

/// The message of a formula mistake with where it is ("... (character 4)").
pub fn describe(text: &str, e: &ExprError) -> String {
    if e.position < text.chars().count() {
        format!("{} (character {})", e.message, e.position + 1)
    } else {
        e.message.clone()
    }
}

/// The magnitude a box holds, for the command: a plain number becomes a fixed value in
/// internal units, a formula an equation in the coordinate system `system`. `what` is the
/// plain name used in messages ("pressure"). A fixed value of zero is refused.
pub fn magnitude(
    text: &str,
    system: Option<CsId>,
    units: DisplayUnits,
    quantity: Quantity,
    what: &str,
) -> Result<Magnitude, String> {
    if text.trim().is_empty() {
        return Err(format!(
            "Enter a {what} in {}, or a formula such as {EXAMPLE}.",
            units.unit_label(quantity)
        ));
    }
    match read(text)? {
        Typed::Number(0.0) => Err(format!(
            "Enter a {what} in {} that is not zero, or a formula such as {EXAMPLE}.",
            units.unit_label(quantity)
        )),
        Typed::Number(v) => Ok(Magnitude::Value(units.from_display(quantity, v))),
        Typed::Equation(text) => Ok(Magnitude::Equation { text, system }),
    }
}

/// The text a box shows for a stored magnitude.
pub fn text_of(value: &Magnitude, units: DisplayUnits, quantity: Quantity) -> String {
    match value {
        Magnitude::Value(v) => tidy(units.to_display(quantity, *v)),
        Magnitude::Equation { text, .. } => text.clone(),
    }
}

/// True when the box holds a formula that uses a position word (so the value changes over
/// the faces and a colour preview makes sense).
pub fn varies(text: &str) -> bool {
    match read(text) {
        Ok(Typed::Equation(t)) => Expr::parse(&t).is_ok_and(|e| !e.is_constant()),
        _ => false,
    }
}

/// The smallest and largest value of an equation over some points.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Range {
    /// Smallest value (MPa).
    pub min: f64,
    /// Largest value (MPa).
    pub max: f64,
    /// How many points gave no number (for example a square root of a negative number).
    pub bad: usize,
}

/// The range of `field` over `points` (mm), or why there is none.
pub fn range_of(field: &CompiledMagnitude, points: impl IntoIterator<Item = Vec3>) -> RangeNote {
    let mut min = f64::INFINITY;
    let mut max = f64::NEG_INFINITY;
    let (mut seen, mut bad) = (0_usize, 0_usize);
    for p in points {
        seen += 1;
        let v = field.at(p);
        if v.is_finite() {
            min = min.min(v);
            max = max.max(v);
        } else {
            bad += 1;
        }
    }
    if seen == 0 {
        return Err(RangeProblem::NothingPicked);
    }
    if bad == seen {
        return Err(RangeProblem::NoNumber);
    }
    Ok(Range { min, max, bad })
}

/// The line under the box: "Smallest 0.1 MPa, largest 0.3 MPa."
pub fn range_text(range: &Range, unit: &str) -> String {
    let mut text = format!(
        "Smallest {} {unit}, largest {} {unit} on the picked faces or edges.",
        crate::summary::fmt_number(range.min),
        crate::summary::fmt_number(range.max),
    );
    if range.bad > 0 {
        text.push_str(" The formula gives no number at some points; they are shown grey.");
    }
    text
}

/// The colour of `value` in the preview: the Viridis scale between `min` and `max`; grey
/// where there is no number. All one colour when the range is a single value.
pub fn color_of(value: f64, min: f64, max: f64) -> [f32; 3] {
    if !value.is_finite() {
        return [0.55, 0.55, 0.55];
    }
    let t = if max > min {
        ((value - min) / (max - min)) as f32
    } else {
        0.5
    };
    ColorMap::Viridis.sample(t)
}

/// True when the coordinate-system drop-down is shown: Advanced mode only.
pub fn shows_system_choice(mode: UiMode) -> bool {
    mode == UiMode::Advanced
}

/// The unit shown for an equation: always MPa (N/mm²).
pub const EQUATION_UNIT: &str = "MPa";

/// The label above the box, with the units. Plain numbers are in the display units; a
/// formula is always in MPa.
pub fn box_label(name: &str, units: DisplayUnits, quantity: Quantity) -> String {
    let unit = units.unit_label(quantity);
    if unit == EQUATION_UNIT {
        format!("{name} ({unit})")
    } else {
        format!("{name} ({unit}, or a formula in {EQUATION_UNIT})")
    }
}

/// Draws the formula box with its message under it (a mistake while typing, or the range
/// on the faces), and the colour bar of the preview. `range` is the note from the last
/// frame ([`super::preview`] fills it in).
pub fn draw_box(ui: &mut Ui, label: &str, text: &mut String, range: Option<&RangeNote>) {
    ui.label(label);
    let response = ui.add(
        TextEdit::singleline(text)
            .hint_text(EXAMPLE)
            .desired_width(f32::INFINITY),
    );
    crate::ui_help::meta(ui, response, crate::ui_help::more::ids::EDITOR_FORMULA);
    match read(text) {
        Err(message) if !text.trim().is_empty() => {
            ui.label(RichText::new(message).color(ui.visuals().warn_fg_color));
        }
        _ => {
            ui.label(RichText::new(FORMULA_HELP).weak());
        }
    }
    if let Some(note) = range {
        match note {
            Ok(range) => {
                ui.label(range_text(range, EQUATION_UNIT));
                colour_bar(ui, range);
            }
            Err(problem) => {
                ui.label(RichText::new(problem.to_string()).color(ui.visuals().warn_fg_color));
            }
        }
    }
}

/// What the editor knows about its formula on the picked places: the range, or why there
/// is none. Set each frame by [`super::preview`]; not part of what OK saves.
pub type RangeNote = Result<Range, RangeProblem>;

/// Why a range could not be worked out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RangeProblem {
    /// Nothing is picked yet.
    NothingPicked,
    /// The formula gives no number anywhere on the picked places.
    NoNumber,
}

impl std::fmt::Display for RangeProblem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::NothingPicked => "Pick faces or edges to see the values on them.",
            Self::NoNumber => {
                "The formula gives no number on the picked faces or edges (for example a \
                 square root of a negative number, or a division by zero)."
            }
        })
    }
}

/// A small strip of the preview colours, from the smallest to the largest value.
fn colour_bar(ui: &mut Ui, range: &Range) {
    let width = ui.available_width().min(220.0);
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, 10.0), egui::Sense::hover());
    let steps = 24;
    for i in 0..steps {
        let t0 = i as f32 / steps as f32;
        let [r, g, b] = ColorMap::Viridis.sample((i as f32 + 0.5) / steps as f32);
        let part = egui::Rect::from_min_max(
            egui::pos2(rect.left() + rect.width() * t0, rect.top()),
            egui::pos2(
                rect.left() + rect.width() * (i + 1) as f32 / steps as f32,
                rect.bottom(),
            ),
        );
        ui.painter().rect_filled(
            part,
            0.0,
            Color32::from_rgb(
                (r * 255.0).round() as u8,
                (g * 255.0).round() as u8,
                (b * 255.0).round() as u8,
            ),
        );
    }
    ui.horizontal(|ui| {
        ui.label(RichText::new(crate::summary::fmt_number(range.min)).small());
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(RichText::new(crate::summary::fmt_number(range.max)).small());
        });
    });
}

/// The coordinate-system drop-down for the equation's x, y, z and r: global axes, or one
/// of the project's systems by name. Advanced mode only; in Simple mode a formula keeps
/// the system it has (shown as a line) and a new one uses the global axes.
pub fn system_choice(
    ui: &mut Ui,
    project: &Project,
    system: &mut Option<CsId>,
    mode: UiMode,
    id: &str,
) {
    let name_of = |id: Option<CsId>| match id {
        None => "Global axes".to_owned(),
        Some(cs) => project
            .coordinate_system(cs)
            .map_or_else(|| format!("Coordinate system {}", cs.0), |c| c.name.clone()),
    };
    if !shows_system_choice(mode) {
        if system.is_some() {
            ui.label(
                RichText::new(format!(
                    "x, y, z and r are measured in '{}'. Change it in Advanced mode.",
                    name_of(*system)
                ))
                .weak(),
            );
        }
        return;
    }
    ui.horizontal(|ui| {
        ui.label("x, y, z and r are measured in");
        let response = egui::ComboBox::from_id_salt(id)
            .selected_text(name_of(*system))
            .show_ui(ui, |ui| {
                ui.selectable_value(system, None, "Global axes");
                for cs in &project.coordinate_systems {
                    ui.selectable_value(system, Some(cs.id), &cs.name);
                }
            });
        crate::ui_help::meta(
            ui,
            response.response,
            crate::ui_help::more::ids::EDITOR_FORMULA_SYSTEM,
        );
    });
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn a_plain_number_is_a_fixed_value_in_internal_units() {
        let m = magnitude(
            "0.5",
            None,
            DisplayUnits::MmNMpa,
            Quantity::Stress,
            "pressure",
        );
        assert_eq!(m, Ok(Magnitude::Value(0.5)));
        // In psi the number is converted, as before.
        let psi = magnitude("100", None, DisplayUnits::Ips, Quantity::Stress, "pressure")
            .unwrap()
            .constant()
            .unwrap();
        assert!((psi - 100.0 * 0.006894757293168361).abs() < 1e-12);
    }

    #[test]
    fn a_formula_is_stored_as_typed_with_its_system() {
        let m = magnitude(
            "  0.1 + 0.02*z ",
            Some(CsId(4)),
            DisplayUnits::Ips,
            Quantity::Stress,
            "pressure",
        )
        .unwrap();
        assert_eq!(
            m,
            Magnitude::Equation {
                text: "0.1 + 0.02*z".into(),
                system: Some(CsId(4))
            }
        );
        assert_eq!(
            text_of(&m, DisplayUnits::Ips, Quantity::Stress),
            "0.1 + 0.02*z"
        );
    }

    #[test]
    fn mistakes_give_a_plain_message_with_the_place() {
        let message = read("0.1 + q").unwrap_err();
        assert!(message.starts_with("Unknown name 'q'"), "{message}");
        assert!(message.ends_with("(character 7)"), "{message}");
        assert!(read("").unwrap_err().starts_with("Type a number"));
        // An ending that is too early has no character to point at.
        let early = read("2 +").unwrap_err();
        assert!(!early.contains("character"), "{early}");
    }

    #[test]
    fn a_fixed_zero_is_refused_but_a_formula_is_not() {
        let err = magnitude(
            "0",
            None,
            DisplayUnits::MmNMpa,
            Quantity::Stress,
            "pressure",
        )
        .unwrap_err();
        assert!(
            err.starts_with("Enter a pressure in MPa that is not zero"),
            "{err}"
        );
        assert!(magnitude("z - z", None, DisplayUnits::MmNMpa, Quantity::Stress, "p").is_ok());
    }

    #[test]
    fn only_a_formula_with_a_position_word_varies() {
        assert!(varies("0.1 + 0.02*z"));
        assert!(!varies("0.5"));
        assert!(!varies("2*3"));
        assert!(!varies("0.1 +"));
    }

    #[test]
    fn the_range_is_the_smallest_and_largest_value() {
        let m = Magnitude::Equation {
            text: "0.1 + 0.02*z".into(),
            system: None,
        };
        let field = m.compile(&Project::new("t")).unwrap();
        let points = [0.0, 5.0, 10.0].map(|z| Vec3::new(1.0, 2.0, z));
        let r = range_of(&field, points).unwrap();
        assert!((r.min - 0.1).abs() < 1e-12 && (r.max - 0.3).abs() < 1e-12);
        assert_eq!(r.bad, 0);
        assert_eq!(range_of(&field, []), Err(RangeProblem::NothingPicked));
    }

    #[test]
    fn points_with_no_number_are_counted_and_all_bad_is_refused() {
        let m = Magnitude::Equation {
            text: "sqrt(z)".into(),
            system: None,
        };
        let field = m.compile(&Project::new("t")).unwrap();
        let r = range_of(&field, [-1.0, 4.0].map(|z| Vec3::new(0.0, 0.0, z))).unwrap();
        assert_eq!((r.min, r.max, r.bad), (2.0, 2.0, 1));
        assert!(range_text(&r, "MPa").contains("grey"));
        assert!(range_of(&field, [-1.0, -2.0].map(|z| Vec3::new(0.0, 0.0, z))).is_err());
    }

    #[test]
    fn preview_colours_run_from_the_low_to_the_high_end() {
        let low = color_of(0.1, 0.1, 0.3);
        let high = color_of(0.3, 0.1, 0.3);
        assert_ne!(low, high);
        assert_eq!(color_of(f64::NAN, 0.0, 1.0), [0.55, 0.55, 0.55]);
        // One value everywhere is one colour.
        assert_eq!(color_of(2.0, 2.0, 2.0), color_of(2.0, 2.0, 2.0));
    }

    #[test]
    fn the_system_drop_down_is_for_advanced_mode_only() {
        assert!(shows_system_choice(UiMode::Advanced));
        assert!(!shows_system_choice(UiMode::Simple));
    }

    #[test]
    fn the_label_names_the_units() {
        assert_eq!(
            box_label("Pressure", DisplayUnits::MmNMpa, Quantity::Stress),
            "Pressure (MPa)"
        );
        assert!(box_label("Pressure", DisplayUnits::Ips, Quantity::Stress).contains("psi"));
    }
}

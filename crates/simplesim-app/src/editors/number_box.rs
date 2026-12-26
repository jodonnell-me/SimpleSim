//! The number boxes of the shell, beam and cross-section editors (0.9.6): a box is as wide
//! as what it holds, so that the number is never cut off, and lengths are shown rounded.
//! The rounding is for the screen only: an editor that fills a box keeps the exact value
//! and gives it back while the text is unchanged ([`Kept`]).

use egui::{Response, TextEdit, TextStyle, Ui, vec2};
use simplesim_core::{DisplayUnits, Quantity};

use super::{input_text, value_of};

/// Room between the text and the edges of its box.
const PADDING: f32 = 12.0;

/// A length (mm) in the display units, rounded to about a micrometre.
pub fn length_text(units: DisplayUnits, mm: f64) -> String {
    let factor = match units {
        DisplayUnits::MmNMpa => 1e3,
        DisplayUnits::Ips => 1e5,
        DisplayUnits::Si => 1e6,
    };
    let v = units.to_display(Quantity::Length, mm);
    // "+ 0.0" turns -0 into 0.
    input_text((v * factor).round() / factor + 0.0)
}

/// A stored length as it was put in a box.
#[derive(Debug, Clone, PartialEq)]
pub struct Kept {
    /// The units the text is in.
    pub units: DisplayUnits,
    /// What the box was given.
    pub text: String,
    /// The stored value (mm).
    pub mm: f64,
}

impl Kept {
    /// The box text of a stored value.
    pub fn new(units: DisplayUnits, mm: f64) -> Self {
        Self {
            units,
            text: length_text(units, mm),
            mm,
        }
    }
}

/// The length in mm that a box stands for: the stored value while the text is the one it
/// was given, else the typed one. `None` when the text is not a number.
pub fn length_of(units: DisplayUnits, text: &str, kept: Option<&Kept>) -> Option<f64> {
    match kept {
        Some(k) if k.units == units && k.text == text => Some(k.mm),
        _ => value_of(text).map(|v| units.from_display(Quantity::Length, v)),
    }
}

/// Writes a box again when the units change while its editor is open: it stands for the
/// same length. Returns what to keep for it. A text that is no number is left alone.
pub fn follow_units(
    text: &mut String,
    kept: Option<Kept>,
    from: DisplayUnits,
    to: DisplayUnits,
) -> Option<Kept> {
    let Some(mm) = length_of(from, text, kept.as_ref()) else {
        return kept;
    };
    let new = Kept::new(to, mm);
    text.clone_from(&new.text);
    Some(new)
}

/// Why a box's text is not taken, or `None` when it is a number.
pub fn not_a_number(text: &str) -> Option<String> {
    if value_of(text).is_some() {
        None
    } else if text.trim().is_empty() {
        Some("Type a number.".to_owned())
    } else {
        Some(format!("'{}' is not a number.", text.trim()))
    }
}

/// A text box at least `min` wide, and wider when its text or hint needs it.
pub fn show(ui: &mut Ui, text: &mut String, hint: &str, min: f32) -> Response {
    let font = TextStyle::Body.resolve(ui.style());
    let width = |s: &str| {
        let colour = ui.visuals().text_color();
        let galley = ui
            .painter()
            .layout_no_wrap(s.to_owned(), font.clone(), colour);
        galley.size().x + PADDING
    };
    let needed = width(text).max(width(hint)).max(min);
    // A given size: a grid or a full row would make the box narrower than its text.
    let size = vec2(needed + PADDING, ui.spacing().interact_size.y);
    ui.add_sized(
        size,
        TextEdit::singleline(text)
            .hint_text(hint)
            .desired_width(needed),
    )
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn lengths_are_rounded_on_screen_and_an_untouched_box_keeps_the_exact_value() {
        let inch = DisplayUnits::Ips;
        assert_eq!(length_text(inch, 600.0), "23.62205");
        assert_eq!(length_text(inch, -1234.567), "-48.605");
        assert_eq!(length_text(DisplayUnits::MmNMpa, -1234.567), "-1234.567");
        assert_eq!(length_text(DisplayUnits::MmNMpa, -1e-9), "0");
        let kept = Kept::new(inch, 600.0);
        assert_eq!(length_of(inch, &kept.text, Some(&kept)), Some(600.0));
        let typed = length_of(inch, "2", Some(&kept)).unwrap();
        assert!((typed - 50.8).abs() < 1e-12);
        assert_eq!(length_of(inch, "1,5", Some(&kept)), None);
        assert_eq!(not_a_number("1,5").unwrap(), "'1,5' is not a number.");
    }
}

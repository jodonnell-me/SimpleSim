//! Alternating grey backgrounds for the material categories on the Materials tab, so it
//! is clear where each category starts and ends.

use egui::{Color32, Ui};

/// The background of the `index`-th category (0, 1, 2 ...): two greys that alternate.
pub fn band_color(dark_mode: bool, index: usize) -> Color32 {
    let odd = index % 2 == 1;
    match (dark_mode, odd) {
        (true, false) => Color32::from_gray(18),
        (true, true) => Color32::from_gray(36),
        (false, false) => Color32::from_gray(236),
        (false, true) => Color32::from_gray(222),
    }
}

/// Sets the faint ("weak") text colour inside a band to one that stays readable on both
/// greys (egui's own faint grey is too pale on the dark bands).
pub fn readable_weak_text(visuals: &mut egui::Visuals) {
    visuals.weak_text_color = Some(if visuals.dark_mode {
        Color32::from_gray(150)
    } else {
        Color32::from_gray(95)
    });
}

/// Draws `add_rows` on a full-width band of the `index`-th grey (square corners).
pub fn banded<R>(ui: &mut Ui, index: usize, add_rows: impl FnOnce(&mut Ui) -> R) -> R {
    let fill = band_color(ui.visuals().dark_mode, index);
    egui::Frame::new()
        .fill(fill)
        .inner_margin(egui::Margin::symmetric(4, 2))
        .show(ui, |ui| {
            readable_weak_text(&mut ui.style_mut().visuals);
            ui.set_width(ui.available_width());
            add_rows(ui)
        })
        .inner
}

/// WCAG relative luminance of a colour.
pub fn luminance(c: Color32) -> f64 {
    let lin = |v: u8| {
        let s = f64::from(v) / 255.0;
        if s <= 0.03928 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * lin(c.r()) + 0.7152 * lin(c.g()) + 0.0722 * lin(c.b())
}

/// WCAG contrast ratio between two colours (1 to 21).
pub fn contrast(a: Color32, b: Color32) -> f64 {
    let (la, lb) = (luminance(a), luminance(b));
    let (hi, lo) = if la > lb { (la, lb) } else { (lb, la) };
    (hi + 0.05) / (lo + 0.05)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn consecutive_groups_get_different_backgrounds() {
        for dark in [false, true] {
            for i in 0..6 {
                assert_ne!(band_color(dark, i), band_color(dark, i + 1));
            }
            assert_eq!(band_color(dark, 0), band_color(dark, 2));
        }
    }

    #[test]
    fn normal_and_weak_text_stay_readable_on_both_greys() {
        for dark in [false, true] {
            let mut visuals = if dark {
                egui::Visuals::dark()
            } else {
                egui::Visuals::light()
            };
            readable_weak_text(&mut visuals);
            for i in 0..2 {
                let bg = band_color(dark, i);
                for (name, text) in [
                    ("normal", visuals.text_color()),
                    ("strong", visuals.strong_text_color()),
                    ("weak", visuals.weak_text_color()),
                ] {
                    let c = contrast(text, bg);
                    assert!(c >= 4.5, "{name} text on band {i} (dark={dark}): {c:.2}");
                }
            }
        }
    }
}

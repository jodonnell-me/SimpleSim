//! The fonts SimpleSim ships (`crates/simplesim-app/fonts/`, with their licences).
//!
//! The window library's own default fonts are switched off in `Cargo.toml`: they include the
//! Ubuntu font, whose licence does not fit the GPL. Roboto (Apache-2.0) draws the normal text
//! and Hack (MIT) draws the monospace text. The Phosphor icon font is added on top.

use std::sync::Arc;

use egui::{FontData, FontDefinitions, FontFamily};

/// Roboto Regular 2.138, Apache-2.0.
const ROBOTO: &[u8] = include_bytes!("../fonts/Roboto-Regular.ttf");
/// Hack Regular 3.003, MIT (with Bitstream Vera and public-domain DejaVu parts).
const HACK: &[u8] = include_bytes!("../fonts/Hack-Regular.ttf");

/// The font set of the program: Roboto for text, Hack for monospace (Roboto fills any
/// character Hack lacks), and the Phosphor icons.
pub fn definitions() -> FontDefinitions {
    let mut fonts = FontDefinitions::empty();
    fonts
        .font_data
        .insert("Roboto".to_owned(), Arc::new(FontData::from_static(ROBOTO)));
    fonts
        .font_data
        .insert("Hack".to_owned(), Arc::new(FontData::from_static(HACK)));
    fonts.families.insert(
        FontFamily::Proportional,
        vec!["Roboto".to_owned(), "Hack".to_owned()],
    );
    fonts.families.insert(
        FontFamily::Monospace,
        vec!["Hack".to_owned(), "Roboto".to_owned()],
    );
    egui_phosphor::add_to_fonts(&mut fonts, egui_phosphor::Variant::Regular);
    fonts
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_text_fonts_are_roboto_and_hack_and_no_ubuntu_font_is_listed() {
        let fonts = definitions();
        assert_eq!(fonts.families[&FontFamily::Proportional][0], "Roboto");
        assert_eq!(fonts.families[&FontFamily::Monospace][0], "Hack");
        assert!(fonts.font_data.keys().all(|name| !name.contains("Ubuntu")));
    }

    #[test]
    fn the_font_files_are_the_ones_the_licence_files_name() {
        // Sizes of Roboto 2.138 and Hack 3.003 as released; a changed file needs a look at
        // its licence file and at `fonts/README.md`.
        assert_eq!(ROBOTO.len(), 349_400);
        assert_eq!(HACK.len(), 309_408);
        let licence = include_str!("../fonts/Roboto-LICENSE-Apache-2.0.txt");
        assert!(licence.contains("Apache License"));
        let hack = include_str!("../fonts/Hack-LICENSE.md");
        assert!(hack.contains("MIT License"));
    }
}

//! Characters that the window's text fonts (Roboto, Hack) do not have are drawn with the
//! matching Phosphor icon. Core texts (check lines, suggestion summaries) keep the plain
//! characters, because the command line and the AI bridge print them as they are. Every
//! place that shows such a text in the window passes it through [`glyphs`].

use egui_phosphor::regular as icons;

/// The characters that are swapped, and the icon that takes the place of each.
pub const SWAPS: &[(char, &str)] = &[
    ('\u{2713}', icons::CHECK),       // check mark
    ('\u{2717}', icons::X),           // ballot x
    ('\u{26a0}', icons::WARNING),     // warning sign
    ('\u{2192}', icons::ARROW_RIGHT), // right arrow
];

/// `text` with every character of [`SWAPS`] replaced by its icon.
pub fn glyphs(text: &str) -> String {
    text.chars()
        .map(|c| {
            SWAPS
                .iter()
                .find(|(from, _)| *from == c)
                .map_or_else(|| c.to_string(), |(_, icon)| (*icon).to_owned())
        })
        .collect()
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn each_swapped_character_becomes_its_icon_and_other_text_stays() {
        assert_eq!(
            glyphs("\u{2713} Forces balance"),
            format!("{} Forces balance", icons::CHECK)
        );
        assert_eq!(
            glyphs("\u{26a0} a \u{2192} b \u{2717}"),
            format!("{} a {} b {}", icons::WARNING, icons::ARROW_RIGHT, icons::X)
        );
        assert_eq!(
            glyphs("Shown 2\u{d7} larger, \u{3c4}xy"),
            "Shown 2\u{d7} larger, \u{3c4}xy"
        );
    }

    /// Every character the window could draw that comes from a text in the source: the
    /// non-ASCII characters and `\u{..}` escapes of the string literals of the app and the
    /// core (which makes the check lines, suggestion summaries, plot names and units), and of
    /// the help pages and tours. Comments and test code are left out.
    fn characters_in_ui_texts() -> std::collections::BTreeMap<char, String> {
        fn files(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
            for entry in std::fs::read_dir(dir).unwrap().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    files(&path, out);
                } else {
                    out.push(path);
                }
            }
        }
        let crates = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let mut all = Vec::new();
        for dir in [
            "simplesim-app/src",
            "simplesim-app/help",
            "simplesim-app/tours",
            "simplesim-core/src",
        ] {
            files(&crates.join(dir), &mut all);
        }
        let mut found = std::collections::BTreeMap::new();
        for path in all {
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            let ext = path.extension().map(|e| e.to_string_lossy().into_owned());
            if name.contains("test") || !matches!(ext.as_deref(), Some("rs" | "md" | "json")) {
                continue;
            }
            let text = std::fs::read_to_string(&path).unwrap();
            let is_rust = ext.as_deref() == Some("rs");
            // The test module is the end of a file.
            let text = if is_rust {
                text.split("#[cfg(test)]")
                    .next()
                    .unwrap_or_default()
                    .to_owned()
            } else {
                text
            };
            for line in text.lines() {
                let code = if is_rust {
                    strip_comment(line)
                } else {
                    line.to_owned()
                };
                let mut chars = code.chars().peekable();
                while let Some(c) = chars.next() {
                    let found_char = if c == '\\' && chars.peek() == Some(&'u') {
                        let rest: String =
                            chars.clone().skip(2).take_while(|c| *c != '}').collect();
                        u32::from_str_radix(&rest, 16).ok().and_then(char::from_u32)
                    } else if !c.is_ascii() {
                        Some(c)
                    } else {
                        None
                    };
                    if let Some(ch) = found_char {
                        found
                            .entry(ch)
                            .or_insert_with(|| format!("{}: {}", path.display(), line.trim()));
                    }
                }
            }
        }
        found
    }

    /// The line without its `//` comment (a `//` inside a string stays).
    fn strip_comment(line: &str) -> String {
        let mut in_string = false;
        let mut previous = ' ';
        let mut out = String::new();
        for c in line.chars() {
            if c == '"' && previous != '\\' {
                in_string = !in_string;
            }
            if c == '/' && previous == '/' && !in_string {
                out.pop();
                break;
            }
            out.push(c);
            previous = c;
        }
        out
    }

    #[test]
    fn every_character_in_a_window_text_is_in_the_font_chain_or_swapped_for_an_icon() {
        let ctx = egui::Context::default();
        ctx.set_fonts(crate::fonts::definitions());
        ctx.run_ui(egui::RawInput::default(), |_| {})
            .textures_delta
            .clear();
        let mut covered: std::collections::BTreeSet<char> = Default::default();
        for family in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
            let characters: Vec<char> =
                ctx.fonts_mut(|fonts| fonts.characters(&family).keys().copied().collect());
            if family == egui::FontFamily::Proportional {
                covered.extend(characters);
            }
        }
        let mut missing = Vec::new();
        for (c, place) in characters_in_ui_texts() {
            if covered.contains(&c) {
                continue;
            }
            // Swapped for an icon: the icon must be there.
            let swapped = SWAPS.iter().find(|(from, _)| *from == c);
            let icon_ok =
                swapped.is_some_and(|(_, icon)| icon.chars().all(|i| covered.contains(&i)));
            if !icon_ok {
                missing.push(format!("U+{:04X} {c} in {place}", c as u32));
            }
        }
        assert!(
            missing.is_empty(),
            "These characters are not in the window's fonts. Use a covered character or add a \
             swap to glyphs::SWAPS (and show the text through glyphs()):\n{}",
            missing.join("\n")
        );
    }

    #[test]
    fn the_swapped_characters_are_really_missing_from_the_text_fonts() {
        // If a font gains one of them, the swap is not needed any more.
        let ctx = egui::Context::default();
        ctx.set_fonts(crate::fonts::definitions());
        ctx.run_ui(egui::RawInput::default(), |_| {})
            .textures_delta
            .clear();
        let has = |c: char| ctx.fonts_mut(|f| f.has_glyph(&egui::FontId::proportional(14.0), c));
        for (c, icon) in SWAPS {
            // The arrow is in Hack too; it is still swapped for the nicer icon.
            if *c != '\u{2192}' {
                assert!(!has(*c), "U+{:04X} is in the fonts now", *c as u32);
            }
            assert!(
                icon.chars().all(has),
                "the icon for U+{:04X} is missing",
                *c as u32
            );
        }
    }
}

//! The report font (the bundled Roboto Regular) and its character widths, read straight
//! from the font file so that text can be wrapped before the PDF is written.

use std::sync::Arc;

/// Roboto Regular 2.138, Apache-2.0 (the same file the program's windows use).
pub const ROBOTO: &[u8] = include_bytes!("../../simplesim-app/fonts/Roboto-Regular.ttf");

/// Character widths of one font.
#[derive(Debug, Clone)]
pub struct Metrics {
    units_per_em: f32,
    /// `(first, last, glyph_for_first_or_delta_handled)` ranges are kept as a map from
    /// character to glyph id.
    cmap: Arc<std::collections::HashMap<u32, u16>>,
    advances: Arc<Vec<u16>>,
}

fn u16_at(data: &[u8], at: usize) -> Option<u16> {
    let b = data.get(at..at + 2)?;
    Some(u16::from_be_bytes([b[0], b[1]]))
}

fn i16_at(data: &[u8], at: usize) -> Option<i16> {
    u16_at(data, at).map(|v| v as i16)
}

fn u32_at(data: &[u8], at: usize) -> Option<u32> {
    let b = data.get(at..at + 4)?;
    Some(u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
}

/// The offset of table `tag` in an sfnt font.
fn table(data: &[u8], tag: &[u8; 4]) -> Option<usize> {
    let count = u16_at(data, 4)? as usize;
    (0..count).find_map(|i| {
        let rec = 12 + i * 16;
        (data.get(rec..rec + 4)? == tag)
            .then(|| u32_at(data, rec + 8).map(|o| o as usize))
            .flatten()
    })
}

impl Metrics {
    /// Reads the widths from a TrueType font file; `None` if it has no usable tables.
    pub fn parse(data: &[u8]) -> Option<Self> {
        let head = table(data, b"head")?;
        let units_per_em = f32::from(u16_at(data, head + 18)?);
        let hhea = table(data, b"hhea")?;
        let n_metrics = u16_at(data, hhea + 34)? as usize;
        let hmtx = table(data, b"hmtx")?;
        let advances: Vec<u16> = (0..n_metrics)
            .map(|i| u16_at(data, hmtx + i * 4))
            .collect::<Option<_>>()?;
        let cmap_at = table(data, b"cmap")?;
        let n_sub = u16_at(data, cmap_at + 2)? as usize;
        let mut cmap = std::collections::HashMap::new();
        for i in 0..n_sub {
            let rec = cmap_at + 4 + i * 8;
            let platform = u16_at(data, rec)?;
            let sub = cmap_at + u32_at(data, rec + 4)? as usize;
            // Unicode subtables only (platform 0, or Windows encodings 1 and 10).
            let encoding = u16_at(data, rec + 2)?;
            if !(platform == 0 || (platform == 3 && (encoding == 1 || encoding == 10))) {
                continue;
            }
            match u16_at(data, sub)? {
                4 => read_format4(data, sub, &mut cmap),
                12 => read_format12(data, sub, &mut cmap),
                _ => {}
            }
        }
        if cmap.is_empty() || advances.is_empty() {
            return None;
        }
        Some(Self {
            units_per_em,
            cmap: Arc::new(cmap),
            advances: Arc::new(advances),
        })
    }

    /// The metrics of the bundled Roboto.
    pub fn roboto() -> Self {
        // The bundled font is known to parse (a test checks it); the fallback keeps the
        // library free of unwrap.
        Self::parse(ROBOTO).unwrap_or(Self {
            units_per_em: 1000.0,
            cmap: Arc::new(Default::default()),
            advances: Arc::new(vec![500]),
        })
    }

    /// True if the font has a glyph for `c`.
    pub fn has(&self, c: char) -> bool {
        self.cmap.contains_key(&(c as u32))
    }

    /// Width of `c` in units of the font size (0.5 = half an em).
    pub fn advance(&self, c: char) -> f32 {
        let glyph = self.cmap.get(&(c as u32)).copied().unwrap_or(0) as usize;
        let adv = self
            .advances
            .get(glyph)
            .or_else(|| self.advances.last())
            .copied()
            .unwrap_or(500);
        f32::from(adv) / self.units_per_em
    }

    /// Width of `text` at `size` points.
    pub fn width(&self, text: &str, size: f32) -> f32 {
        text.chars().map(|c| self.advance(c)).sum::<f32>() * size
    }

    /// `text` with every character the font lacks replaced by `?` (and tabs by spaces),
    /// so that the PDF never shows an empty box.
    pub fn clean(&self, text: &str) -> String {
        text.chars()
            .map(|c| match c {
                '\t' => ' ',
                '\u{2212}' | '\u{2010}' | '\u{2011}' | '\u{2013}' | '\u{2014}' if !self.has(c) => {
                    '-'
                }
                c if c.is_control() => ' ',
                c if self.has(c) => c,
                _ => '?',
            })
            .collect()
    }
}

fn read_format4(data: &[u8], sub: usize, out: &mut std::collections::HashMap<u32, u16>) {
    let Some(seg_x2) = u16_at(data, sub + 6) else {
        return;
    };
    let seg = seg_x2 as usize / 2;
    let ends = sub + 14;
    let starts = ends + seg * 2 + 2;
    let deltas = starts + seg * 2;
    let offsets = deltas + seg * 2;
    for i in 0..seg {
        let (Some(end), Some(start), Some(delta), Some(offset)) = (
            u16_at(data, ends + i * 2),
            u16_at(data, starts + i * 2),
            i16_at(data, deltas + i * 2),
            u16_at(data, offsets + i * 2),
        ) else {
            return;
        };
        if start > end || start == 0xFFFF {
            continue;
        }
        for c in start..=end {
            let glyph = if offset == 0 {
                (i32::from(c) + i32::from(delta)) as u16
            } else {
                let at = offsets + i * 2 + offset as usize + (c - start) as usize * 2;
                match u16_at(data, at) {
                    Some(0) | None => 0,
                    Some(g) => (i32::from(g) + i32::from(delta)) as u16,
                }
            };
            if glyph != 0 {
                out.insert(u32::from(c), glyph);
            }
            if c == 0xFFFF {
                break;
            }
        }
    }
}

fn read_format12(data: &[u8], sub: usize, out: &mut std::collections::HashMap<u32, u16>) {
    let Some(groups) = u32_at(data, sub + 12) else {
        return;
    };
    for g in 0..groups as usize {
        let at = sub + 16 + g * 12;
        let (Some(start), Some(end), Some(glyph)) =
            (u32_at(data, at), u32_at(data, at + 4), u32_at(data, at + 8))
        else {
            return;
        };
        if end < start || end - start > 0x1_0000 {
            continue;
        }
        for c in start..=end {
            let id = glyph + (c - start);
            if let Ok(id) = u16::try_from(id)
                && id != 0
            {
                out.insert(c, id);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roboto_widths_are_read() {
        let m = Metrics::parse(ROBOTO).expect("font parses");
        assert!(m.has('A') && m.has('\u{b0}') && m.has('\u{3c3}'));
        let w = m.advance('i');
        let wide = m.advance('W');
        assert!(w > 0.1 && w < wide && wide < 1.2, "{w} {wide}");
        // "Hello" at 10 pt is about 25 to 30 pt wide.
        let hello = m.width("Hello", 10.0);
        assert!(hello > 22.0 && hello < 34.0, "{hello}");
    }

    #[test]
    fn missing_characters_become_a_question_mark() {
        let m = Metrics::roboto();
        assert_eq!(m.clean("a\u{4e2d}b"), "a?b");
        assert_eq!(m.clean("x\ty"), "x y");
    }
}

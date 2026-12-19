//! Reads the small PNG pictures that ship with the examples (the Start page cards).
//!
//! The example pictures are ordinary 8-bit RGB or RGBA PNG files without interlacing (also
//! the ones SimpleSim writes itself). This reader handles exactly that and says so in plain English for anything else, so a damaged or foreign
//! picture shows a plain card instead of a picture. It never panics on bad bytes.

/// A decoded picture: size and RGBA bytes, top row first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Picture {
    /// Width in pixels.
    pub width: usize,
    /// Height in pixels.
    pub height: usize,
    /// RGBA bytes, `width * height * 4` of them.
    pub rgba: Vec<u8>,
}

/// Reads bits of a deflate stream, least significant bit first.
struct Bits<'a> {
    data: &'a [u8],
    pos: usize,
    bit: u32,
}

impl Bits<'_> {
    fn one(&mut self) -> Result<u32, String> {
        let byte = *self
            .data
            .get(self.pos)
            .ok_or("the picture data ended early")?;
        let value = u32::from(byte >> self.bit) & 1;
        self.bit += 1;
        if self.bit == 8 {
            self.bit = 0;
            self.pos += 1;
        }
        Ok(value)
    }

    /// `n` bits, least significant first.
    fn value(&mut self, n: u32) -> Result<u32, String> {
        let mut v = 0;
        for i in 0..n {
            v |= self.one()? << i;
        }
        Ok(v)
    }

    fn align(&mut self) {
        if self.bit != 0 {
            self.bit = 0;
            self.pos += 1;
        }
    }
}

/// A canonical Huffman code: how many codes there are of each length, and the symbols in
/// code order (the method of RFC 1951 section 3.2.2).
struct Huffman {
    count: [u16; 16],
    symbol: Vec<u16>,
}

impl Huffman {
    /// Builds the code from the length of each symbol's code (0: not used).
    fn new(lengths: &[u8]) -> Result<Self, String> {
        let mut count = [0u16; 16];
        for &l in lengths {
            *count
                .get_mut(usize::from(l))
                .ok_or("the picture data is damaged")? += 1;
        }
        let mut offsets = [0u16; 16];
        for len in 1..15 {
            offsets[len + 1] = offsets[len] + count[len];
        }
        let mut symbol = vec![0u16; lengths.len()];
        for (sym, &l) in lengths.iter().enumerate() {
            if l != 0 {
                let slot = &mut offsets[usize::from(l)];
                if let Some(s) = symbol.get_mut(usize::from(*slot)) {
                    *s = sym as u16;
                }
                *slot += 1;
            }
        }
        Ok(Self { count, symbol })
    }

    /// Reads one symbol.
    fn decode(&self, bits: &mut Bits<'_>) -> Result<u32, String> {
        let (mut code, mut first, mut index) = (0i32, 0i32, 0i32);
        for len in 1..16 {
            code |= bits.one()? as i32;
            let count = i32::from(self.count[len]);
            if code - count < first {
                return self
                    .symbol
                    .get((index + (code - first)) as usize)
                    .map(|&s| u32::from(s))
                    .ok_or_else(|| "the picture data is damaged".to_string());
            }
            index += count;
            first = (first + count) << 1;
            code <<= 1;
        }
        Err("the picture data is damaged".into())
    }
}

/// The two fixed codes of RFC 1951 section 3.2.6.
fn fixed_codes() -> Result<(Huffman, Huffman), String> {
    let mut lit = [8u8; 288];
    lit[144..256].fill(9);
    lit[256..280].fill(7);
    Ok((Huffman::new(&lit)?, Huffman::new(&[5u8; 30])?))
}

/// Reads the two codes of a dynamic block (RFC 1951 section 3.2.7).
fn dynamic_codes(bits: &mut Bits<'_>) -> Result<(Huffman, Huffman), String> {
    const ORDER: [usize; 19] = [
        16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
    ];
    let nlen = bits.value(5)? as usize + 257;
    let ndist = bits.value(5)? as usize + 1;
    let ncode = bits.value(4)? as usize + 4;
    if nlen > 286 || ndist > 30 {
        return Err("the picture data is damaged".into());
    }
    let mut code_lengths = [0u8; 19];
    for &slot in ORDER.iter().take(ncode) {
        code_lengths[slot] = bits.value(3)? as u8;
    }
    let code_code = Huffman::new(&code_lengths)?;
    let mut lengths = vec![0u8; nlen + ndist];
    let mut i = 0;
    while i < nlen + ndist {
        let sym = code_code.decode(bits)?;
        let (value, repeat) = match sym {
            0..=15 => (sym as u8, 1),
            16 => {
                let previous = i
                    .checked_sub(1)
                    .and_then(|p| lengths.get(p).copied())
                    .ok_or("the picture data is damaged")?;
                (previous, 3 + bits.value(2)? as usize)
            }
            17 => (0, 3 + bits.value(3)? as usize),
            _ => (0, 11 + bits.value(7)? as usize),
        };
        if i + repeat > nlen + ndist {
            return Err("the picture data is damaged".into());
        }
        lengths[i..i + repeat].fill(value);
        i += repeat;
    }
    Ok((
        Huffman::new(&lengths[..nlen])?,
        Huffman::new(&lengths[nlen..])?,
    ))
}

/// (base, extra bits) of the length codes 257..=285 (RFC 1951 section 3.2.5).
fn length_entry(index: u32) -> (usize, u32) {
    if index == 28 {
        return (258, 0);
    }
    let mut base = 3usize;
    for i in 0..index {
        let extra = if i < 8 { 0 } else { (i - 4) / 4 };
        base += 1 << extra;
    }
    let extra = if index < 8 { 0 } else { (index - 4) / 4 };
    (base, extra)
}

/// (base, extra bits) of the distance codes 0..=29.
fn distance_entry(index: u32) -> (usize, u32) {
    let mut base = 1usize;
    for i in 0..index {
        let extra = if i < 4 { 0 } else { (i - 2) / 2 };
        base += 1 << extra;
    }
    let extra = if index < 4 { 0 } else { (index - 2) / 2 };
    (base, extra)
}

/// Inflates a zlib stream (stored, fixed and dynamic Huffman blocks).
fn inflate_zlib(z: &[u8], limit: usize) -> Result<Vec<u8>, String> {
    let body = z.get(2..).ok_or("the picture data ended early")?;
    let mut out: Vec<u8> = Vec::new();
    let mut bits = Bits {
        data: body,
        pos: 0,
        bit: 0,
    };
    loop {
        let last = bits.value(1)? == 1;
        match bits.value(2)? {
            0 => {
                bits.align();
                let p = bits.pos;
                let header = body.get(p..p + 4).ok_or("the picture data ended early")?;
                let len = usize::from(u16::from_le_bytes([header[0], header[1]]));
                let chunk = body
                    .get(p + 4..p + 4 + len)
                    .ok_or("the picture data ended early")?;
                out.extend_from_slice(chunk);
                bits.pos = p + 4 + len;
            }
            kind @ (1 | 2) => {
                let (lit, dist) = if kind == 1 {
                    fixed_codes()?
                } else {
                    dynamic_codes(&mut bits)?
                };
                loop {
                    let symbol = lit.decode(&mut bits)?;
                    match symbol {
                        0..=255 => out.push(symbol as u8),
                        256 => break,
                        257..=285 => {
                            let (base, extra) = length_entry(symbol - 257);
                            let len = base + bits.value(extra)? as usize;
                            let code = dist.decode(&mut bits)?;
                            if code > 29 {
                                return Err("the picture data is damaged".into());
                            }
                            let (dbase, dextra) = distance_entry(code);
                            let d = dbase + bits.value(dextra)? as usize;
                            if d > out.len() {
                                return Err("the picture data is damaged".into());
                            }
                            for _ in 0..len {
                                out.push(out[out.len() - d]);
                            }
                        }
                        _ => return Err("the picture data is damaged".into()),
                    }
                    if out.len() > limit {
                        return Err("the picture is too large".into());
                    }
                }
            }
            _ => return Err("this kind of PNG is not supported".into()),
        }
        if out.len() > limit {
            return Err("the picture is too large".into());
        }
        if last {
            return Ok(out);
        }
    }
}

fn paeth(a: u8, b: u8, c: u8) -> u8 {
    let p = i16::from(a) + i16::from(b) - i16::from(c);
    let (pa, pb, pc) = (
        (p - i16::from(a)).abs(),
        (p - i16::from(b)).abs(),
        (p - i16::from(c)).abs(),
    );
    if pa <= pb && pa <= pc {
        a
    } else if pb <= pc {
        b
    } else {
        c
    }
}

/// Largest picture side accepted, in pixels.
const MAX_SIDE: usize = 4096;

/// Decodes an 8-bit RGB or RGBA PNG without interlacing. Errors are plain English.
pub fn decode(bytes: &[u8]) -> Result<Picture, String> {
    const SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    if bytes.get(..8) != Some(&SIGNATURE[..]) {
        return Err("this is not a PNG picture".into());
    }
    let (mut pos, mut header, mut idat) = (8usize, None, Vec::new());
    while let Some(head) = bytes.get(pos..pos + 8) {
        let len = u32::from_be_bytes([head[0], head[1], head[2], head[3]]) as usize;
        let kind = &head[4..8];
        let data = bytes
            .get(pos + 8..pos + 8 + len)
            .ok_or("the picture data ended early")?;
        match kind {
            b"IHDR" => header = Some(data),
            b"IDAT" => idat.extend_from_slice(data),
            _ => {}
        }
        pos += 12 + len;
    }
    let h = header
        .filter(|h| h.len() >= 13)
        .ok_or("the picture has no header")?;
    let width = u32::from_be_bytes([h[0], h[1], h[2], h[3]]) as usize;
    let height = u32::from_be_bytes([h[4], h[5], h[6], h[7]]) as usize;
    if width == 0 || height == 0 || width > MAX_SIDE || height > MAX_SIDE {
        return Err("the picture has an unusable size".into());
    }
    if h[8] != 8 || h[10] != 0 || h[11] != 0 || h[12] != 0 {
        return Err("this kind of PNG is not supported".into());
    }
    let bpp = match h[9] {
        2 => 3,
        6 => 4,
        _ => return Err("this kind of PNG is not supported".into()),
    };
    let stride = width * bpp;
    let raw = inflate_zlib(&idat, (stride + 1) * height)?;
    if raw.len() != (stride + 1) * height {
        return Err("the picture data has the wrong size".into());
    }
    let mut pixels = vec![0u8; stride * height];
    for y in 0..height {
        let filter = raw[y * (stride + 1)];
        let line = &raw[y * (stride + 1) + 1..(y + 1) * (stride + 1)];
        for x in 0..stride {
            let left = if x >= bpp {
                pixels[y * stride + x - bpp]
            } else {
                0
            };
            let up = if y > 0 {
                pixels[(y - 1) * stride + x]
            } else {
                0
            };
            let corner = if x >= bpp && y > 0 {
                pixels[(y - 1) * stride + x - bpp]
            } else {
                0
            };
            let value = match filter {
                0 => line[x],
                1 => line[x].wrapping_add(left),
                2 => line[x].wrapping_add(up),
                3 => line[x].wrapping_add(((u16::from(left) + u16::from(up)) / 2) as u8),
                4 => line[x].wrapping_add(paeth(left, up, corner)),
                _ => return Err("the picture data is damaged".into()),
            };
            pixels[y * stride + x] = value;
        }
    }
    let rgba = if bpp == 4 {
        pixels
    } else {
        pixels
            .as_chunks::<3>()
            .0
            .iter()
            .flat_map(|p| [p[0], p[1], p[2], 255])
            .collect()
    };
    Ok(Picture {
        width,
        height,
        rgba,
    })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    /// A picture with flat areas, a gradient and noise, so every filter and the match
    /// codes of the writer are used.
    fn sample(width: usize, height: usize, opaque: bool) -> Vec<u8> {
        let mut rgba = Vec::new();
        for y in 0..height {
            for x in 0..width {
                let noise = ((x * 7919 + y * 104_729) % 251) as u8;
                let flat = x < width / 3;
                rgba.extend_from_slice(&[
                    if flat { 200 } else { (x * 255 / width) as u8 },
                    if flat { 30 } else { (y * 255 / height) as u8 },
                    if y % 5 == 0 { noise } else { 90 },
                    if opaque { 255 } else { (x + y) as u8 },
                ]);
            }
        }
        rgba
    }

    #[test]
    fn what_the_writer_makes_reads_back_the_same() {
        for opaque in [true, false] {
            let rgba = sample(64, 40, opaque);
            let png = simplesim_core::export::png_bytes(64, 40, &rgba).unwrap();
            let read = decode(&png).unwrap();
            assert_eq!((read.width, read.height), (64, 40));
            assert_eq!(read.rgba, rgba, "opaque = {opaque}");
        }
    }

    #[test]
    fn every_shipped_example_picture_reads() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples");
        let mut count = 0;
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().is_some_and(|e| e == "png") {
                let picture = decode(&std::fs::read(&path).unwrap()).unwrap();
                assert!(picture.width > 0 && picture.height > 0, "{path:?}");
                count += 1;
            }
        }
        assert!(count >= 7, "found {count} pictures");
    }

    /// Made once by `scripts/make_dynamic_png_fixture.py` with Python's zlib (level 9);
    /// its deflate data starts with a dynamic-Huffman block (BTYPE 2).
    const DYNAMIC: &[u8] = include_bytes!("../test_data/dynamic_64x48.png");

    #[test]
    fn a_zlib_made_png_with_dynamic_blocks_reads_with_exact_pixels() {
        // The first deflate block really is a dynamic one: the file starts with the
        // signature, IHDR (25 bytes), then IDAT length, "IDAT", 2 zlib bytes.
        let at = DYNAMIC.windows(4).position(|w| w == b"IDAT").unwrap() + 4;
        assert_eq!((DYNAMIC[at + 2] >> 1) & 3, 2, "BTYPE of the first block");
        let picture = decode(DYNAMIC).unwrap();
        assert_eq!((picture.width, picture.height), (64, 48));
        for y in 0..48usize {
            for x in 0..64usize {
                let i = (y * 64 + x) * 4;
                let expected = [
                    ((4 * x) % 256) as u8,
                    ((5 * y) % 256) as u8,
                    ((7 * x * y) % 251) as u8,
                    255,
                ];
                assert_eq!(picture.rgba[i..i + 4], expected, "pixel ({x}, {y})");
            }
        }
    }

    #[test]
    fn bad_bytes_give_a_message_and_never_a_panic() {
        assert!(decode(b"not a png").is_err());
        assert!(decode(b"").is_err());
        let writer = simplesim_core::export::png_bytes(8, 8, &sample(8, 8, true)).unwrap();
        for png in [writer.as_slice(), DYNAMIC] {
            // Every file cut inside the picture data (the last 16 bytes are the IDAT checksum and IEND, which the reader does not need) fails with a message.
            for cut in 0..png.len() - 16 {
                assert!(decode(&png[..cut]).is_err(), "cut at {cut}");
            }
            // Every single damaged byte gives a result or a message, never a panic or a hang.
            for at in 0..png.len() {
                for flip in [0xFF, 0x01, 0x80] {
                    let mut broken = png.to_vec();
                    broken[at] ^= flip;
                    let _ = decode(&broken);
                }
            }
        }
    }
}

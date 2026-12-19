//! Test-only PNG reader with a small inflater (stored and fixed-Huffman deflate blocks), to
//! check the PNG files SimpleSim writes. Written apart from the writer on purpose: its code
//! tables are worked out from the extra-bit counts of RFC 1951 section 3.2.5, not copied
//! from the writer's tables, and it is checked against a stream made by the zlib library.
//!
//! Self-contained so the app's tests can include it too (`#[path]`).
#![allow(dead_code, clippy::unwrap_used)]

/// A decoded PNG: size, colour type (2 = RGB, 6 = RGBA) and RGBA pixels, top row first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Png {
    /// Width in pixels.
    pub width: usize,
    /// Height in pixels.
    pub height: usize,
    /// PNG colour type.
    pub color_type: u8,
    /// RGBA bytes (alpha 255 for an RGB file).
    pub rgba: Vec<u8>,
    /// The filter type of each row.
    pub filters: Vec<u8>,
}

struct Bits<'a> {
    data: &'a [u8],
    pos: usize,
    bit: u32,
}

impl Bits<'_> {
    fn bit(&mut self) -> Result<u32, String> {
        let byte = *self.data.get(self.pos).ok_or("the data ended early")?;
        let b = u32::from(byte >> self.bit) & 1;
        self.bit += 1;
        if self.bit == 8 {
            self.bit = 0;
            self.pos += 1;
        }
        Ok(b)
    }

    /// `n` bits, least significant first.
    fn bits(&mut self, n: u32) -> Result<u32, String> {
        let mut v = 0;
        for i in 0..n {
            v |= self.bit()? << i;
        }
        Ok(v)
    }

    /// A Huffman code read most significant bit first, `n` bits long.
    fn code(&mut self, n: u32) -> Result<u32, String> {
        let mut v = 0;
        for _ in 0..n {
            v = (v << 1) | self.bit()?;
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

/// (base, extra bits) of the length codes 257..=285, worked out from the rule of RFC 1951
/// section 3.2.5: 8 codes with no extra bits, then 4 codes each with 1, 2, 3, 4, 5 extra
/// bits, each base following the last one's range; code 285 is 258 exactly.
fn length_table() -> Vec<(usize, u32)> {
    let mut table = Vec::new();
    let mut base = 3;
    for i in 0..28u32 {
        let extra = if i < 8 { 0 } else { (i - 4) / 4 };
        table.push((base, extra));
        base += 1 << extra;
    }
    table.push((258, 0));
    table
}

/// (base, extra bits) of the distance codes 0..=29: 4 codes with no extra bits, then two
/// codes each with 1, 2, …, 13 extra bits.
fn distance_table() -> Vec<(usize, u32)> {
    let mut table = Vec::new();
    let mut base = 1;
    for i in 0..30u32 {
        let extra = if i < 4 { 0 } else { (i - 2) / 2 };
        table.push((base, extra));
        base += 1 << extra;
    }
    table
}

/// Reads one fixed-Huffman literal/length symbol (RFC 1951 section 3.2.6).
fn fixed_symbol(bits: &mut Bits<'_>) -> Result<u32, String> {
    let mut code = bits.code(7)?;
    if code <= 0b001_0111 {
        return Ok(256 + code); // 256..=279, 7 bits
    }
    code = (code << 1) | bits.bit()?;
    if (0b0011_0000..=0b1011_1111).contains(&code) {
        return Ok(code - 0b0011_0000); // 0..=143, 8 bits
    }
    if (0b1100_0000..=0b1100_0111).contains(&code) {
        return Ok(280 + code - 0b1100_0000); // 280..=287, 8 bits
    }
    code = (code << 1) | bits.bit()?;
    if (0b1_1001_0000..=0b1_1111_1111).contains(&code) {
        return Ok(144 + code - 0b1_1001_0000); // 144..=255, 9 bits
    }
    Err(format!("bad fixed code {code:b}"))
}

/// What an inflated stream was made of.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Stats {
    /// Stored blocks.
    pub stored: usize,
    /// Fixed-Huffman blocks.
    pub fixed: usize,
    /// Which length codes (257..=285, index 0..29) were used.
    pub length_codes: Vec<bool>,
    /// Which distance codes (0..30) were used.
    pub distance_codes: Vec<bool>,
}

/// Inflates a raw deflate stream made of stored and fixed-Huffman blocks. Returns the data
/// and how many bytes of `data` it used.
pub fn inflate(data: &[u8]) -> Result<(Vec<u8>, usize), String> {
    inflate_with_stats(data).map(|(out, used, _)| (out, used))
}

/// Like [`inflate`], also saying which blocks and codes the stream used.
pub fn inflate_with_stats(data: &[u8]) -> Result<(Vec<u8>, usize, Stats), String> {
    let mut stats = Stats {
        length_codes: vec![false; 29],
        distance_codes: vec![false; 30],
        ..Stats::default()
    };
    let lengths = length_table();
    let dists = distance_table();
    let mut out: Vec<u8> = Vec::new();
    let mut bits = Bits {
        data,
        pos: 0,
        bit: 0,
    };
    loop {
        let last = bits.bits(1)? == 1;
        let kind = bits.bits(2)?;
        if kind == 1 {
            stats.fixed += 1;
        }
        match kind {
            0 => {
                stats.stored += 1;
                bits.align();
                let p = bits.pos;
                let len = u16::from_le_bytes([data[p], data[p + 1]]);
                let nlen = u16::from_le_bytes([data[p + 2], data[p + 3]]);
                if nlen != !len {
                    return Err("stored block length check failed".into());
                }
                let len = usize::from(len);
                out.extend_from_slice(
                    data.get(p + 4..p + 4 + len)
                        .ok_or("stored block ended early")?,
                );
                bits.pos = p + 4 + len;
            }
            1 => loop {
                let sym = fixed_symbol(&mut bits)?;
                match sym {
                    0..=255 => out.push(sym as u8),
                    256 => break,
                    257..=285 => {
                        stats.length_codes[(sym - 257) as usize] = true;
                        let (base, extra) = lengths[(sym - 257) as usize];
                        let len = base + bits.bits(extra)? as usize;
                        let dcode = bits.code(5)? as usize;
                        let &(dbase, dextra) = dists.get(dcode).ok_or("bad distance code")?;
                        stats.distance_codes[dcode] = true;
                        let dist = dbase + bits.bits(dextra)? as usize;
                        if dist > out.len() {
                            return Err(format!("distance {dist} before the start"));
                        }
                        let start = out.len() - dist;
                        for k in 0..len {
                            out.push(out[start + k]);
                        }
                    }
                    _ => return Err(format!("bad symbol {sym}")),
                }
            },
            t => return Err(format!("block type {t} is not supported here")),
        }
        if last {
            break;
        }
    }
    bits.align();
    Ok((out, bits.pos, stats))
}

fn adler(data: &[u8]) -> u32 {
    let (mut a, mut b) = (1u64, 0u64);
    for &x in data {
        a = (a + u64::from(x)) % 65521;
        b = (b + a) % 65521;
    }
    ((b << 16) | a) as u32
}

/// Inflates a zlib stream, checking its header and its Adler-32.
pub fn inflate_zlib(z: &[u8]) -> Result<Vec<u8>, String> {
    inflate_zlib_with_stats(z).map(|(out, _)| out)
}

/// Like [`inflate_zlib`], also saying which blocks and codes the stream used.
pub fn inflate_zlib_with_stats(z: &[u8]) -> Result<(Vec<u8>, Stats), String> {
    if z.len() < 6 || z[0] & 0x0f != 8 || (u32::from(z[0]) * 256 + u32::from(z[1])) % 31 != 0 {
        return Err("not a zlib header".into());
    }
    let (out, used, stats) = inflate_with_stats(&z[2..])?;
    let sum = z.get(2 + used..2 + used + 4).ok_or("no Adler-32")?;
    if u32::from_be_bytes([sum[0], sum[1], sum[2], sum[3]]) != adler(&out) {
        return Err("Adler-32 does not match".into());
    }
    if 2 + used + 4 != z.len() {
        return Err("bytes after the zlib stream".into());
    }
    Ok((out, stats))
}

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = !0u32;
    for &b in bytes {
        crc ^= u32::from(b);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

fn paeth(a: u8, b: u8, c: u8) -> u8 {
    let (ia, ib, ic) = (i16::from(a), i16::from(b), i16::from(c));
    let p = ia + ib - ic;
    let (pa, pb, pc) = ((p - ia).abs(), (p - ib).abs(), (p - ic).abs());
    if pa <= pb && pa <= pc {
        a
    } else if pb <= pc {
        b
    } else {
        c
    }
}

/// Reads a PNG (8-bit RGB or RGBA, no interlace), checking every chunk's CRC and the
/// zlib stream, and undoing the row filters (PNG specification section 9).
pub fn read_png(bytes: &[u8]) -> Result<Png, String> {
    if bytes.get(..8) != Some(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A][..]) {
        return Err("not a PNG signature".into());
    }
    let (mut pos, mut header, mut idat, mut ended) = (8, None, Vec::new(), false);
    while pos < bytes.len() {
        let len = u32::from_be_bytes(bytes[pos..pos + 4].try_into().unwrap()) as usize;
        let kind = &bytes[pos + 4..pos + 8];
        let data = &bytes[pos + 8..pos + 8 + len];
        let crc = u32::from_be_bytes(bytes[pos + 8 + len..pos + 12 + len].try_into().unwrap());
        if crc != crc32(&bytes[pos + 4..pos + 8 + len]) {
            return Err(format!("CRC of {} is wrong", String::from_utf8_lossy(kind)));
        }
        match kind {
            b"IHDR" => header = Some(data.to_vec()),
            b"IDAT" => idat.extend_from_slice(data),
            b"IEND" => ended = true,
            _ => {}
        }
        pos += 12 + len;
    }
    let h = header.ok_or("no IHDR")?;
    if !ended {
        return Err("no IEND".into());
    }
    let width = u32::from_be_bytes(h[0..4].try_into().unwrap()) as usize;
    let height = u32::from_be_bytes(h[4..8].try_into().unwrap()) as usize;
    let (depth, color_type) = (h[8], h[9]);
    if depth != 8 || h[10] != 0 || h[11] != 0 || h[12] != 0 {
        return Err("only 8-bit, no interlace".into());
    }
    let bpp = match color_type {
        2 => 3,
        6 => 4,
        _ => return Err(format!("colour type {color_type}")),
    };
    let raw = inflate_zlib(&idat)?;
    let stride = width * bpp;
    if raw.len() != height * (1 + stride) {
        return Err(format!(
            "{} bytes of image data, expected {}",
            raw.len(),
            height * (1 + stride)
        ));
    }
    let mut pixels = vec![0u8; height * stride];
    let mut filters = Vec::with_capacity(height);
    for y in 0..height {
        let line = &raw[y * (1 + stride)..(y + 1) * (1 + stride)];
        let filter = line[0];
        filters.push(filter);
        for x in 0..stride {
            let a = if x >= bpp {
                pixels[y * stride + x - bpp]
            } else {
                0
            };
            let b = if y > 0 {
                pixels[(y - 1) * stride + x]
            } else {
                0
            };
            let c = if x >= bpp && y > 0 {
                pixels[(y - 1) * stride + x - bpp]
            } else {
                0
            };
            let add = match filter {
                0 => 0,
                1 => a,
                2 => b,
                3 => ((u16::from(a) + u16::from(b)) / 2) as u8,
                4 => paeth(a, b, c),
                f => return Err(format!("filter {f}")),
            };
            pixels[y * stride + x] = line[1 + x].wrapping_add(add);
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
    Ok(Png {
        width,
        height,
        color_type,
        rgba,
        filters,
    })
}

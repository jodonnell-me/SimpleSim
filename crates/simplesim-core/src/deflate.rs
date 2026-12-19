//! A small zlib / deflate compressor for SimpleSim's PNG files (no library needed).
//!
//! Format: RFC 1950 (zlib: header, deflate data, Adler-32) and RFC 1951 (deflate).
//! Method: LZ77 with hash chains over the 32 KiB window, greedy matching, and one deflate
//! block with the fixed Huffman codes (RFC 1951 section 3.2.6). Data that does not get
//! smaller (random noise) is written as stored blocks instead (section 3.2.4), so the
//! output is never much larger than the input.
//!
//! The code tables below are those of RFC 1951 section 3.2.5. The tests decode the output
//! with an independent inflater whose tables are derived from the extra-bit counts, and
//! that inflater is itself checked against a stream made by the zlib library
//! (`tests/data/zlib_fixed.bin`), so a table that is off by one fails the tests.

/// Base length of length codes 257..=285 (RFC 1951 section 3.2.5).
const LENGTH_BASE: [u16; 29] = [
    3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131,
    163, 195, 227, 258,
];
/// Extra bits of length codes 257..=285.
const LENGTH_EXTRA: [u8; 29] = [
    0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
];
/// Base distance of distance codes 0..=29.
const DIST_BASE: [u16; 30] = [
    1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537,
    2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
];
/// Extra bits of distance codes 0..=29.
const DIST_EXTRA: [u8; 30] = [
    0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13,
    13,
];

const WINDOW: usize = 32 * 1024;
const MIN_MATCH: usize = 3;
const MAX_MATCH: usize = 258;
const HASH_BITS: u32 = 15;
/// How many earlier positions are tried for a match (speed against size).
const MAX_CHAIN: usize = 48;
/// A match this long is taken without looking further.
const GOOD_ENOUGH: usize = 128;

/// Bits written least significant first, as deflate needs.
struct BitWriter {
    out: Vec<u8>,
    bits: u64,
    count: u32,
}

impl BitWriter {
    fn new(capacity: usize) -> Self {
        Self {
            out: Vec::with_capacity(capacity),
            bits: 0,
            count: 0,
        }
    }

    /// Writes the low `n` bits of `value` (n ≤ 32), least significant first.
    fn put(&mut self, value: u32, n: u32) {
        self.bits |= u64::from(value) << self.count;
        self.count += n;
        while self.count >= 8 {
            self.out.push(self.bits as u8);
            self.bits >>= 8;
            self.count -= 8;
        }
    }

    /// Writes a Huffman code of `n` bits: codes go most significant bit first.
    fn put_code(&mut self, code: u32, n: u32) {
        self.put(reverse(code, n), n);
    }

    fn finish(mut self) -> Vec<u8> {
        if self.count > 0 {
            self.out.push(self.bits as u8);
        }
        self.out
    }
}

fn reverse(code: u32, n: u32) -> u32 {
    code.reverse_bits() >> (32 - n)
}

/// The fixed Huffman code of literal/length symbol `sym` (RFC 1951 section 3.2.6).
fn fixed_literal(sym: u16) -> (u32, u32) {
    let s = u32::from(sym);
    match sym {
        0..=143 => (0x30 + s, 8),
        144..=255 => (0x190 + (s - 144), 9),
        256..=279 => (s - 256, 7),
        _ => (0xC0 + (s - 280), 8),
    }
}

/// Length code index (0..29) for a match length 3..=258.
fn length_index(len: usize) -> usize {
    // The last base not above `len` (258 has its own code).
    if len == MAX_MATCH {
        return 28;
    }
    LENGTH_BASE[..28]
        .iter()
        .rposition(|&b| usize::from(b) <= len)
        .unwrap_or(0)
}

/// Distance code index (0..30) for a distance 1..=32768.
fn dist_index(dist: usize) -> usize {
    DIST_BASE
        .iter()
        .rposition(|&b| usize::from(b) <= dist)
        .unwrap_or(0)
}

fn hash3(data: &[u8], pos: usize) -> usize {
    let v = u32::from(data[pos]) | u32::from(data[pos + 1]) << 8 | u32::from(data[pos + 2]) << 16;
    (v.wrapping_mul(0x9E37_79B1) >> (32 - HASH_BITS)) as usize
}

/// One deflate block with fixed Huffman codes, marked as the last block.
fn deflate_fixed(data: &[u8]) -> Vec<u8> {
    let mut w = BitWriter::new(data.len() / 2 + 16);
    w.put(1, 1); // BFINAL
    w.put(1, 2); // BTYPE = 01, fixed codes
    let mut head = vec![usize::MAX; 1 << HASH_BITS];
    let mut prev = vec![usize::MAX; WINDOW];
    let n = data.len();
    let insert = |head: &mut Vec<usize>, prev: &mut Vec<usize>, pos: usize| {
        if pos + MIN_MATCH <= n {
            let h = hash3(data, pos);
            prev[pos % WINDOW] = head[h];
            head[h] = pos;
        }
    };
    let mut pos = 0;
    while pos < n {
        let mut best_len = 0;
        let mut best_dist = 0;
        if pos + MIN_MATCH <= n {
            let limit = (n - pos).min(MAX_MATCH);
            let mut cand = head[hash3(data, pos)];
            let mut tries = 0;
            while cand != usize::MAX && cand < pos && pos - cand <= WINDOW && tries < MAX_CHAIN {
                // Quick check on the byte that would make the match longer.
                if data[cand + best_len.min(limit - 1)] == data[pos + best_len.min(limit - 1)] {
                    let len = data[cand..cand + limit]
                        .iter()
                        .zip(&data[pos..pos + limit])
                        .take_while(|(a, b)| a == b)
                        .count();
                    if len > best_len {
                        best_len = len;
                        best_dist = pos - cand;
                        if len >= GOOD_ENOUGH.min(limit) {
                            break;
                        }
                    }
                }
                let next = prev[cand % WINDOW];
                if next == usize::MAX || next >= cand {
                    break;
                }
                cand = next;
                tries += 1;
            }
        }
        if best_len >= MIN_MATCH {
            let li = length_index(best_len);
            let (code, bits) = fixed_literal(257 + li as u16);
            w.put_code(code, bits);
            w.put(
                (best_len - usize::from(LENGTH_BASE[li])) as u32,
                u32::from(LENGTH_EXTRA[li]),
            );
            let di = dist_index(best_dist);
            w.put_code(di as u32, 5);
            w.put(
                (best_dist - usize::from(DIST_BASE[di])) as u32,
                u32::from(DIST_EXTRA[di]),
            );
            for p in pos..pos + best_len {
                insert(&mut head, &mut prev, p);
            }
            pos += best_len;
        } else {
            let (code, bits) = fixed_literal(u16::from(data[pos]));
            w.put_code(code, bits);
            insert(&mut head, &mut prev, pos);
            pos += 1;
        }
    }
    let (code, bits) = fixed_literal(256); // end of block
    w.put_code(code, bits);
    w.finish()
}

/// Stored (uncompressed) deflate blocks of at most 65535 bytes, the last one marked.
fn deflate_stored(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len() + data.len() / 65535 * 5 + 5);
    let blocks: Vec<&[u8]> = if data.is_empty() {
        vec![&[][..]]
    } else {
        data.chunks(65535).collect()
    };
    for (i, block) in blocks.iter().enumerate() {
        out.push(u8::from(i + 1 == blocks.len()));
        let len = block.len() as u16;
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&(!len).to_le_bytes());
        out.extend_from_slice(block);
    }
    out
}

/// Adler-32 checksum (RFC 1950 section 8.2).
pub fn adler32(data: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    // 5552 bytes at most between reductions keeps the sums inside u32 (zlib's NMAX).
    for chunk in data.chunks(5552) {
        for &byte in chunk {
            a += u32::from(byte);
            b += a;
        }
        a %= 65521;
        b %= 65521;
    }
    (b << 16) | a
}

/// `data` as a zlib stream: header 0x78 0x9C, deflate data (fixed Huffman codes, or stored
/// blocks when that is smaller) and the Adler-32 of `data`.
pub fn zlib_compress(data: &[u8]) -> Vec<u8> {
    let fixed = deflate_fixed(data);
    let body = if fixed.len() < data.len() + 5 {
        fixed
    } else {
        deflate_stored(data)
    };
    let mut out = Vec::with_capacity(body.len() + 6);
    out.extend_from_slice(&[0x78, 0x9C]);
    out.extend_from_slice(&body);
    out.extend_from_slice(&adler32(data).to_be_bytes());
    out
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::test_png::{inflate_zlib, inflate_zlib_with_stats};

    /// A small deterministic noise source.
    fn noise(n: usize, seed: u32) -> Vec<u8> {
        let mut x = seed;
        (0..n)
            .map(|_| {
                x = x.wrapping_mul(1_103_515_245).wrapping_add(12345);
                (x >> 16) as u8
            })
            .collect()
    }

    #[test]
    fn the_test_inflater_reads_a_stream_made_by_zlib() {
        // Made with Python's zlib (fixed Huffman codes), from `zlib_fixed_input()`:
        // see tests/data/README.md.
        let stream = include_bytes!("../tests/data/zlib_fixed.bin");
        let (out, stats) = inflate_zlib_with_stats(stream).unwrap();
        assert_eq!(out, zlib_fixed_input());
        // zlib used fixed codes only, and every length and distance code: so the
        // inflater's tables agree with zlib's for every code.
        assert_eq!(stats.stored, 0, "{stats:?}");
        assert!(stats.fixed >= 1);
        assert!(
            stats.length_codes.iter().all(|u| *u),
            "{:?}",
            stats.length_codes
        );
        assert!(
            stats.distance_codes.iter().all(|u| *u),
            "{:?}",
            stats.distance_codes
        );
    }

    /// The input of `tests/data/zlib_fixed.bin`: 33 000 bytes of noise over 64 values
    /// (so fixed codes beat stored blocks), then copies of earlier bytes for every length
    /// code and every distance code.
    pub(crate) fn zlib_fixed_input() -> Vec<u8> {
        let mut data: Vec<u8> = noise(33_000, 7).iter().map(|b| b & 63).collect();
        let lengths = [
            3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 14, 16, 18, 22, 26, 30, 34, 40, 50, 58, 66, 80, 98,
            114, 130, 160, 194, 226, 257, 258,
        ];
        let dists = [
            1, 2, 3, 4, 6, 8, 12, 16, 24, 32, 48, 64, 96, 128, 192, 256, 384, 512, 768, 1024, 1536,
            2048, 3072, 4096, 6144, 8192, 12288, 16384, 24576, 28000,
        ];
        for (i, &d) in dists.iter().enumerate() {
            let len = lengths[i % lengths.len()];
            let start = data.len() - d;
            for k in 0..len {
                data.push(data[start + k]);
            }
            // A noise byte keeps the next copy apart.
            data.push(noise(1, i as u32 + 100)[0]);
        }
        for (i, &len) in lengths.iter().enumerate() {
            let start = data.len() - 300 - i;
            for k in 0..len {
                data.push(data[start + k]);
            }
            data.push(noise(1, i as u32 + 500)[0]);
        }
        data
    }

    fn round_trip(data: &[u8]) -> usize {
        let z = zlib_compress(data);
        assert_eq!(inflate_zlib(&z).unwrap(), data);
        z.len()
    }

    #[test]
    fn every_length_and_distance_code_round_trips() {
        let data = zlib_fixed_input();
        let size = round_trip(&data);
        assert!(size < data.len(), "{size}");
        // This encoder used every length and distance code on that data too.
        let (_, stats) = inflate_zlib_with_stats(&zlib_compress(&data)).unwrap();
        assert_eq!(stats.stored, 0);
        assert!(
            stats.length_codes.iter().all(|u| *u),
            "{:?}",
            stats.length_codes
        );
        assert!(
            stats.distance_codes.iter().all(|u| *u),
            "{:?}",
            stats.distance_codes
        );
        // Every code is used: check the encoder's own tables against the data.
        for len in MIN_MATCH..=MAX_MATCH {
            let i = length_index(len);
            let base = usize::from(LENGTH_BASE[i]);
            assert!(
                len >= base && len - base < (1 << LENGTH_EXTRA[i]).max(1),
                "{len}"
            );
        }
        for dist in 1..=WINDOW {
            let i = dist_index(dist);
            let base = usize::from(DIST_BASE[i]);
            assert!(dist >= base && dist - base < 1 << DIST_EXTRA[i], "{dist}");
        }
    }

    #[test]
    fn flat_random_and_patterned_data_round_trip() {
        assert!(round_trip(&[]) <= 11);
        assert!(round_trip(b"a") <= 12);
        // Flat: long runs at distance 1.
        let flat = vec![200u8; 100_000];
        assert!(round_trip(&flat) < 1_000);
        // Noise does not compress: stored, barely larger.
        let random = noise(100_000, 1);
        let size = round_trip(&random);
        assert!(
            size <= random.len() + 6 + 5 * (random.len() / 65535 + 1),
            "{size}"
        );
        // A repeating pattern with a long period.
        let pattern: Vec<u8> = (0..200_000).map(|i| ((i * 7) % 251) as u8).collect();
        assert!(round_trip(&pattern) < 20_000);
        // Text-like data.
        let text = b"The part can move freely - add a fixture. ".repeat(500);
        assert!(round_trip(&text) < text.len() / 10);
    }

    #[test]
    fn adler32_matches_known_values() {
        // RFC 1950: the sum starts at 1, so nothing gives 1. The rest is checked against
        // the definition, computed the slow way.
        assert_eq!(adler32(b""), 1);
        let simple = |d: &[u8]| {
            let (mut a, mut b) = (1u64, 0u64);
            for &x in d {
                a = (a + u64::from(x)) % 65521;
                b = (b + a) % 65521;
            }
            ((b << 16) | a) as u32
        };
        assert_eq!(adler32(b"Wikipedia"), simple(b"Wikipedia"));
        let big = noise(1_000_000, 3);
        assert_eq!(adler32(&big), simple(&big));
        assert_eq!(
            adler32(&vec![255u8; 100_000]),
            simple(&vec![255u8; 100_000])
        );
    }
}

//! Standard base64 (RFC 4648 section 4, with `=` padding), for PNG pictures in MCP image
//! content. Written here to avoid a new dependency.

const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Encodes `bytes` as standard base64 with padding.
pub(crate) fn encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0];
        let b1 = chunk.get(1).copied().unwrap_or(0);
        let b2 = chunk.get(2).copied().unwrap_or(0);
        let n = (u32::from(b0) << 16) | (u32::from(b1) << 8) | u32::from(b2);
        let sextet = |shift: u32| char::from(ALPHABET[((n >> shift) & 0x3f) as usize]);
        out.push(sextet(18));
        out.push(sextet(12));
        out.push(if chunk.len() > 1 { sextet(6) } else { '=' });
        out.push(if chunk.len() > 2 { sextet(0) } else { '=' });
    }
    out
}

#[cfg(test)]
pub(crate) mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    /// Decodes standard padded base64 (tests only); `None` if it is not valid.
    pub(crate) fn decode(text: &str) -> Option<Vec<u8>> {
        let bytes = text.as_bytes();
        if !bytes.len().is_multiple_of(4) {
            return None;
        }
        let value = |c: u8| ALPHABET.iter().position(|a| *a == c).map(|p| p as u32);
        let mut out = Vec::new();
        for (i, quad) in bytes.chunks(4).enumerate() {
            let last = i == bytes.len() / 4 - 1;
            let pad = quad.iter().rev().take_while(|c| **c == b'=').count();
            if pad > 2 || (pad > 0 && !last) {
                return None;
            }
            let mut n = 0u32;
            for (j, c) in quad.iter().enumerate() {
                let v = if j >= 4 - pad { 0 } else { value(*c)? };
                n = (n << 6) | v;
            }
            let three = [(n >> 16) as u8, (n >> 8) as u8, n as u8];
            out.extend_from_slice(&three[..3 - pad]);
        }
        Some(out)
    }

    #[test]
    fn rfc_4648_test_vectors() {
        // RFC 4648 section 10 ("Test Vectors").
        for (plain, coded) in [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foo", "Zm9v"),
            ("foob", "Zm9vYg=="),
            ("fooba", "Zm9vYmE="),
            ("foobar", "Zm9vYmFy"),
        ] {
            assert_eq!(encode(plain.as_bytes()), coded);
            assert_eq!(decode(coded).unwrap(), plain.as_bytes());
        }
    }

    #[test]
    fn every_byte_value_round_trips() {
        let all: Vec<u8> = (0..=255u8).chain((0..=255u8).rev()).collect();
        for len in [0, 1, 2, 3, 4, 255, 511, 512] {
            let part = &all[..len];
            let coded = encode(part);
            assert!(coded.bytes().all(|c| ALPHABET.contains(&c) || c == b'='));
            assert_eq!(decode(&coded).unwrap(), part);
        }
        // The two characters after 'z' and '9' are '+' and '/', not URL-safe '-' and '_'.
        assert_eq!(encode(&[0xfb, 0xff]), "+/8=");
    }
}

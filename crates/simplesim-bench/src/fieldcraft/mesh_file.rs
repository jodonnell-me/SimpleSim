//! Reads the mesh FieldCraft saves, to find the nodes on a B-rep edge.
//!
//! FieldCraft's tet mesher tags each boundary element face with its geometry face but never
//! tags edges or vertices (`crates/engine/src/cmd/mesh.rs`, `write_body_mesh`: it calls
//! `tag_element` and `tag_element_face` only), and `model.set.create` takes only labels or
//! geometry names that resolve against those tags. So a set on an edge is "not on the mesh".
//! The nodes of an edge are exactly the nodes that two neighbouring faces share, so they are
//! found here from the saved file and handed back to FieldCraft as explicit node labels.
//!
//! Format sources (FieldCraft at the pinned commit): `.fieldcraft` is a ZIP of stored
//! (uncompressed) parts (`crates/io/src/lib.rs`); `mesh.bin` is described at the top of
//! `crates/io/src/mesh.rs` (little-endian, "MCMESH02", coordinates in metres); the local
//! node numbers of an element face are `ElementKind::faces` in `crates/model/src/mesh.rs`.

use std::collections::BTreeSet;

/// Metres to millimetres.
const M_TO_MM: f64 = 1000.0;
const HEADER: usize = 8 + 5 * 8;
const NODE_BYTES: usize = 4 + 3 * 8;
/// Element kind codes (`KIND_CODES`) and their node counts.
const NODES_OF_KIND: [(u8, usize); 15] = [
    (1, 2),
    (2, 2),
    (3, 3),
    (4, 6),
    (5, 4),
    (6, 8),
    (7, 4),
    (8, 10),
    (9, 6),
    (10, 8),
    (11, 20),
    (12, 3),
    (13, 5),
    (14, 3),
    (15, 13),
];
/// Local nodes of the faces of a Tet4 and a Tet10 (face numbers start at 1).
const TET4_FACES: [&[usize]; 4] = [&[0, 2, 1], &[0, 1, 3], &[1, 2, 3], &[0, 3, 2]];
const TET10_FACES: [&[usize]; 4] = [
    &[0, 2, 1, 6, 5, 4],
    &[0, 1, 3, 4, 8, 7],
    &[1, 2, 3, 5, 9, 8],
    &[0, 3, 2, 7, 9, 6],
];

fn u16_at(b: &[u8], i: usize) -> Result<u16, String> {
    let s = b.get(i..i + 2).ok_or("the saved file is cut short")?;
    Ok(u16::from_le_bytes([s[0], s[1]]))
}
fn u32_at(b: &[u8], i: usize) -> Result<u32, String> {
    let s = b.get(i..i + 4).ok_or("the saved file is cut short")?;
    Ok(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}
fn u64_at(b: &[u8], i: usize) -> Result<u64, String> {
    let s = b.get(i..i + 8).ok_or("the saved file is cut short")?;
    let mut a = [0u8; 8];
    a.copy_from_slice(s);
    Ok(u64::from_le_bytes(a))
}
fn f64_at(b: &[u8], i: usize) -> Result<f64, String> {
    Ok(f64::from_bits(u64_at(b, i)?))
}

/// The bytes of the stored (uncompressed) ZIP entry `name`, found through the central
/// directory.
pub fn zip_entry<'a>(zip: &'a [u8], name: &str) -> Result<&'a [u8], String> {
    let eocd = zip
        .windows(4)
        .rposition(|w| w == [0x50, 0x4b, 0x05, 0x06])
        .ok_or("the saved file is not a ZIP package")?;
    let count = usize::from(u16_at(zip, eocd + 10)?);
    let mut at = u32_at(zip, eocd + 16)? as usize;
    for _ in 0..count {
        if u32_at(zip, at)? != 0x0201_4b50 {
            return Err("the saved file's directory is damaged".into());
        }
        let method = u16_at(zip, at + 10)?;
        let size = u32_at(zip, at + 20)? as usize;
        let name_len = usize::from(u16_at(zip, at + 28)?);
        let extra_len = usize::from(u16_at(zip, at + 30)?);
        let comment_len = usize::from(u16_at(zip, at + 32)?);
        let local = u32_at(zip, at + 42)? as usize;
        let entry = zip
            .get(at + 46..at + 46 + name_len)
            .ok_or("the saved file is cut short")?;
        if entry == name.as_bytes() {
            if method != 0 {
                return Err(format!("{name} in the saved file is compressed"));
            }
            let start = local
                + 30
                + usize::from(u16_at(zip, local + 26)?)
                + usize::from(u16_at(zip, local + 28)?);
            return zip
                .get(start..start + size)
                .ok_or_else(|| "the saved file is cut short".to_string());
        }
        at += 46 + name_len + extra_len + comment_len;
    }
    Err(format!("the saved file has no {name}"))
}

/// The nodes (label and point in mm) that lie on both faces `a` and `b` of `body`: the
/// nodes of the edge where the two faces meet. A face also takes its split pieces
/// (`name#0`, `name#1`, ...). Only Tet4 and Tet10 meshes are read.
pub fn shared_face_nodes(
    zip: &[u8],
    body: &str,
    a: &str,
    b: &str,
) -> Result<Vec<(u32, [f64; 3])>, String> {
    let m = zip_entry(zip, "mesh.bin")?;
    if m.get(..8) != Some(b"MCMESH02") {
        return Err("the saved mesh is in a format this reader does not know".into());
    }
    let count = |i: usize| -> Result<usize, String> {
        usize::try_from(u64_at(m, 8 + 8 * i)?).map_err(|_| "the saved mesh is too large".into())
    };
    let (n_nodes, n_elements, n_entities, n_tagged) = (count(0)?, count(1)?, count(2)?, count(3)?);
    let nodes_end = HEADER + n_nodes * NODE_BYTES;
    // Elements: remember where each starts (labels ascend).
    let mut at = nodes_end;
    let mut elements: Vec<(u32, u8, usize)> = Vec::with_capacity(n_elements);
    for _ in 0..n_elements {
        let kind = *m.get(at + 4).ok_or("the saved file is cut short")?;
        let n = NODES_OF_KIND
            .iter()
            .find(|(k, _)| *k == kind)
            .map(|(_, n)| *n)
            .ok_or("the saved mesh has an element kind this reader does not know")?;
        elements.push((u32_at(m, at)?, kind, at + 5));
        at += 5 + 4 * n;
    }
    // Entities: the tags of the two faces.
    let (mut tags_a, mut tags_b) = (BTreeSet::new(), BTreeSet::new());
    let matches = |name: &str, face: &str| {
        name == face
            || name
                .strip_prefix(face)
                .is_some_and(|rest| rest.starts_with('#'))
    };
    for i in 0..n_entities {
        let kind = *m.get(at).ok_or("the saved file is cut short")?;
        let len = usize::from(u16_at(m, at + 1)?);
        let body_name = m
            .get(at + 3..at + 3 + len)
            .ok_or("the saved file is cut short")?;
        at += 3 + len;
        if kind == 0 {
            continue;
        }
        let len = usize::from(u16_at(m, at)?);
        let name = m
            .get(at + 2..at + 2 + len)
            .ok_or("the saved file is cut short")?;
        at += 2 + len;
        if kind == 1 && body_name == body.as_bytes() {
            let name = String::from_utf8_lossy(name);
            let tag = u32::try_from(i).map_err(|_| "too many geometry entities")?;
            if matches(&name, a) {
                tags_a.insert(tag);
            }
            if matches(&name, b) {
                tags_b.insert(tag);
            }
        }
    }
    if tags_a.is_empty() || tags_b.is_empty() {
        return Err(format!(
            "the mesh carries no element faces on {a} or {b} of {body}"
        ));
    }
    // Tagged elements: the nodes of the faces on each side.
    let (mut nodes_a, mut nodes_b) = (BTreeSet::new(), BTreeSet::new());
    for _ in 0..n_tagged {
        let label = u32_at(m, at)?;
        at += 8;
        let faces = usize::from(*m.get(at).ok_or("the saved file is cut short")?);
        at += 1;
        let first = at;
        at += 5 * faces;
        let edges = usize::from(*m.get(at).ok_or("the saved file is cut short")?);
        at += 1 + 5 * edges;
        if faces == 0 {
            continue;
        }
        let i = elements
            .binary_search_by_key(&label, |e| e.0)
            .map_err(|_| "a tagged element is not in the saved mesh")?;
        let (_, kind, start) = elements[i];
        let table: &[&[usize]] = match kind {
            7 => &TET4_FACES,
            8 => &TET10_FACES,
            _ => return Err("only Tet4 and Tet10 meshes are read".into()),
        };
        for f in 0..faces {
            let number = usize::from(*m.get(first + 5 * f).ok_or("the saved file is cut short")?);
            let tag = u32_at(m, first + 5 * f + 1)?;
            let local = number
                .checked_sub(1)
                .and_then(|k| table.get(k))
                .ok_or("an element face number is out of range")?;
            let into = if tags_a.contains(&tag) {
                &mut nodes_a
            } else if tags_b.contains(&tag) {
                &mut nodes_b
            } else {
                continue;
            };
            for &l in *local {
                into.insert(u32_at(m, start + 4 * l)?);
            }
        }
    }
    // The node table is ascending by label.
    let point = |label: u32| -> Result<[f64; 3], String> {
        let (mut lo, mut hi) = (0usize, n_nodes);
        while lo < hi {
            let mid = (lo + hi) / 2;
            let at = HEADER + mid * NODE_BYTES;
            let l = u32_at(m, at)?;
            if l == label {
                return Ok([
                    f64_at(m, at + 4)? * M_TO_MM,
                    f64_at(m, at + 12)? * M_TO_MM,
                    f64_at(m, at + 20)? * M_TO_MM,
                ]);
            }
            if l < label {
                lo = mid + 1;
            } else {
                hi = mid;
            }
        }
        Err(format!("node {label} is not in the saved mesh"))
    };
    nodes_a
        .intersection(&nodes_b)
        .map(|&n| Ok((n, point(n)?)))
        .collect()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;

    fn put32(v: &mut Vec<u8>, x: u32) {
        v.extend_from_slice(&x.to_le_bytes());
    }

    /// Two Tet4 sharing the edge between nodes 2 and 3; face "a" is on tet 1, face "b" on
    /// tet 2. Node 1 is on "a" only, node 4 on "b" only.
    fn mesh_bin() -> Vec<u8> {
        let mut m = b"MCMESH02".to_vec();
        for n in [4u64, 2, 3, 2, 0] {
            m.extend_from_slice(&n.to_le_bytes());
        }
        for (l, p) in [
            (1u32, [0.0, 0.0, 0.0]),
            (2, [0.001, 0.0, 0.0]),
            (3, [0.0, 0.002, 0.0]),
            (4, [0.0, 0.0, 0.003]),
        ] {
            put32(&mut m, l);
            for x in p {
                m.extend_from_slice(&f64::to_le_bytes(x));
            }
        }
        for (l, n) in [(1u32, [1u32, 2, 3, 4]), (2, [2, 3, 4, 1])] {
            put32(&mut m, l);
            m.push(7);
            for x in n {
                put32(&mut m, x);
            }
        }
        for (kind, body, name) in [(0u8, "B", ""), (1, "B", "a"), (1, "B", "b")] {
            m.push(kind);
            m.extend_from_slice(&(body.len() as u16).to_le_bytes());
            m.extend_from_slice(body.as_bytes());
            if kind != 0 {
                m.extend_from_slice(&(name.len() as u16).to_le_bytes());
                m.extend_from_slice(name.as_bytes());
            }
        }
        // Tet 1 face 1 (local nodes 0, 2, 1: labels 1, 3, 2) is on "a" (tag 1);
        // tet 2 face 1 (local 0, 2, 1: labels 2, 4, 3) is on "b" (tag 2).
        for (e, face, tag) in [(1u32, 1u8, 1u32), (2, 1, 2)] {
            put32(&mut m, e);
            put32(&mut m, 0);
            m.push(1);
            m.push(face);
            put32(&mut m, tag);
            m.push(0);
        }
        m
    }

    fn zip_of(name: &str, data: &[u8]) -> Vec<u8> {
        let mut z = Vec::new();
        put32(&mut z, 0x0403_4b50);
        z.extend_from_slice(&[0; 22]);
        z.extend_from_slice(&(name.len() as u16).to_le_bytes());
        z.extend_from_slice(&0u16.to_le_bytes());
        z.extend_from_slice(name.as_bytes());
        z.extend_from_slice(data);
        let cd = z.len() as u32;
        put32(&mut z, 0x0201_4b50);
        z.extend_from_slice(&[0; 16]);
        put32(&mut z, data.len() as u32);
        put32(&mut z, data.len() as u32);
        z.extend_from_slice(&(name.len() as u16).to_le_bytes());
        z.extend_from_slice(&[0; 12]);
        put32(&mut z, 0);
        z.extend_from_slice(name.as_bytes());
        let cd_len = z.len() as u32 - cd;
        put32(&mut z, 0x0605_4b50);
        z.extend_from_slice(&[0; 4]);
        z.extend_from_slice(&1u16.to_le_bytes());
        z.extend_from_slice(&1u16.to_le_bytes());
        put32(&mut z, cd_len);
        put32(&mut z, cd);
        z.extend_from_slice(&[0; 2]);
        z
    }

    #[test]
    fn the_nodes_two_faces_share_are_the_nodes_of_their_edge() {
        let zip = zip_of("mesh.bin", &mesh_bin());
        let nodes = shared_face_nodes(&zip, "B", "a", "b").unwrap();
        let labels: Vec<u32> = nodes.iter().map(|n| n.0).collect();
        assert_eq!(labels, vec![2, 3]);
        // Metres to millimetres.
        assert_eq!(nodes[0].1, [1.0, 0.0, 0.0]);
        assert_eq!(nodes[1].1, [0.0, 2.0, 0.0]);
        assert!(shared_face_nodes(&zip, "B", "a", "missing").is_err());
        assert!(shared_face_nodes(&zip, "Other", "a", "b").is_err());
        assert!(zip_entry(&zip, "nothing").is_err());
    }
}

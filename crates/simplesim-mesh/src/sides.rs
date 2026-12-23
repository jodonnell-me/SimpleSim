//! Which side of a shell is its top (0.9.6, issue #363).
//!
//! CAD files give every surface a front and a back of its own, and neighbours often disagree.
//! The stress "at the top" would then jump from one side of a sheet to the other at an edge.
//! [`consistent`] turns the faces of a connected sheet so that they agree.
//!
//! Two faces agree when their triangles run along their common edge in opposite directions.
//! The rule reads only the way that triangles meet, not their sizes, so every mesh of the
//! same shape gives the same sides. An edge where three or more faces meet says nothing.
//!
//! Of a connected sheet, the face with the lowest number keeps its front as in the CAD file.
//! When the sheet is closed (a tank), the top is the outside.

use std::collections::BTreeMap;

use crate::fit::{V, cross, dot};

/// The faces to turn over, and whether some sheet cannot have one top side (like a Möbius
/// strip).
pub(crate) struct Sides {
    /// One entry per face: turn its triangles over.
    pub turn: Vec<bool>,
    pub one_sided: bool,
}

/// `faces`: the triangles of each face (node numbers), in order of the face numbers, all
/// triangles of a face running the same way.
pub(crate) fn consistent(faces: &[Vec<[usize; 3]>], at: impl Fn(usize) -> V) -> Sides {
    // Every mesh edge: the faces there and whether each runs from the lower node to the higher.
    let mut edges: BTreeMap<(usize, usize), Vec<(usize, bool)>> = BTreeMap::new();
    for (i, tris) in faces.iter().enumerate() {
        for t in tris {
            for k in 0..3 {
                let (a, b) = (t[k], t[(k + 1) % 3]);
                (edges.entry((a.min(b), a.max(b))).or_default()).push((i, a < b));
            }
        }
    }
    // Neighbours: above zero, they agree.
    let mut agree: BTreeMap<(usize, usize), i64> = BTreeMap::new();
    for on in edges.values() {
        if let [(a, up), (b, down)] = on.as_slice()
            && a != b
        {
            let vote = if up == down { -1 } else { 1 };
            *agree.entry((*a.min(b), *a.max(b))).or_default() += vote;
        }
    }
    let mut turn = vec![false; faces.len()];
    let mut sheet: Vec<Option<usize>> = vec![None; faces.len()];
    let mut one_sided = false;
    for first in 0..faces.len() {
        if sheet[first].is_some() {
            continue;
        }
        sheet[first] = Some(first);
        let mut open = vec![first];
        let mut members = vec![first];
        while let Some(i) = open.pop() {
            for (&(a, b), votes) in &agree {
                let Some(j) = (a == i).then_some(b).or((b == i).then_some(a)) else {
                    continue;
                };
                let want = turn[i] ^ (*votes < 0);
                if sheet[j].is_none() {
                    sheet[j] = Some(first);
                    turn[j] = want;
                    open.push(j);
                    members.push(j);
                } else if turn[j] != want {
                    one_sided = true;
                }
            }
        }
        let closed = (edges.values())
            .filter(|on| on.iter().any(|(i, _)| sheet[*i] == Some(first)))
            .all(|on| on.len() == 2 && on.iter().all(|(i, _)| sheet[*i] == Some(first)));
        if closed && !one_sided {
            // Six times the volume inside (the divergence theorem on flat triangles).
            let volume: f64 = (members.iter())
                .flat_map(|i| faces[*i].iter().map(|t| (*i, t)))
                .map(|(i, t)| {
                    let [a, b, c] = t.map(&at);
                    let v = dot(a, cross(b, c));
                    if turn[i] { -v } else { v }
                })
                .sum();
            if volume < 0.0 {
                for i in members {
                    turn[i] = !turn[i];
                }
            }
        }
    }
    Sides { turn, one_sided }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(n: usize) -> V {
        [(n % 2) as f64, (n / 2 % 2) as f64, (n / 4) as f64]
    }

    #[test]
    fn neighbours_are_turned_to_agree_with_the_first_face() {
        // Two triangles of one square, the second one the wrong way round; and a loose one.
        let faces = [vec![[0, 1, 2]], vec![[1, 2, 3]], vec![[5, 6, 7]]];
        let s = consistent(&faces, at);
        assert_eq!(s.turn, [false, true, false]);
        let s = consistent(&[vec![[0, 1, 2]], vec![[1, 3, 2]]], at);
        assert_eq!(s.turn, [false, false]);
    }

    #[test]
    fn the_top_of_a_closed_sheet_is_outside() {
        // The four faces of a corner tetrahedron, all seen from inside.
        let inside = [
            vec![[0, 1, 2]],
            vec![[0, 4, 1]],
            vec![[0, 2, 4]],
            vec![[1, 4, 2]],
        ];
        // Outward normals there: −z, −y, −x and (1, 1, 1).
        let n = |t: [usize; 3]| {
            let [a, b, c] = t.map(at);
            cross(crate::fit::sub(b, a), crate::fit::sub(c, a))
        };
        assert!(n(inside[0][0])[2] > 0.0);
        let s = consistent(&inside, at);
        assert_eq!(s.turn, [true; 4]);
        assert!(!s.one_sided);
    }

    #[test]
    fn a_wall_on_a_plate_says_nothing_about_the_other_faces() {
        let faces = [vec![[0, 1, 2]], vec![[1, 2, 3]], vec![[1, 2, 6]]];
        assert_eq!(consistent(&faces, at).turn, [false; 3]);
    }
}

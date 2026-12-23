//! Which side of a shell is its top (0.9.6, issue #363).
//!
//! CAD files give every surface a front and a back of its own, and neighbours often disagree.
//! The stress "at the top" would then jump from one side of a sheet to the other at an edge.
//! [`consistent`] turns the faces of a connected sheet so that they agree.
//!
//! Two faces agree when their triangles run along their common edge in opposite directions.
//! The rule reads only the way that triangles meet, not their sizes, so every mesh of the
//! same shape gives the same sides.
//!
//! Where three or more faces meet at an edge, a sheet goes on into the face that runs straight
//! on (within about 30°), and those two must agree. A wall that stands on a plate there is a sheet
//! of its own. When no two faces at such an edge run on into each other (three plates like a
//! star), nothing says which sides belong together: [`Sides::unclear`].
//!
//! Of a connected sheet, the face with the lowest number keeps its front as in the CAD file.
//! When the sheet is closed (a tank), the top is the outside.

use std::collections::BTreeMap;

use crate::fit::{V, cross, dot, scale, sub, unit};

/// The faces to turn over, and whether some sheet cannot have one top side (like a Möbius
/// strip).
pub(crate) struct Sides {
    /// One entry per face: turn its triangles over.
    pub turn: Vec<bool>,
    pub one_sided: bool,
    /// For each face the first face of its connected sheet.
    pub sheet: Vec<usize>,
    /// Somewhere three or more faces meet without a rule for which sides belong together.
    pub unclear: bool,
}

/// Two faces run on into each other when the cosine between the ways into them, from their
/// common edge, is below this: about 150° apart or more.
const STRAIGHT_ON: f64 = -0.87;

/// The pairs of faces that run on into each other at an edge with three or more, and the rest.
/// `ways`: the unit way from the edge into each face.
fn pairs(ways: &[Option<V>]) -> (Vec<(usize, usize)>, Vec<usize>) {
    let best = |i: usize| {
        let to = |j: usize| Some((j, dot(ways[i]?, ways[j]?)));
        (0..ways.len())
            .filter(|j| *j != i)
            .filter_map(to)
            .filter(|x| x.1 < STRAIGHT_ON)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|x| x.0)
    };
    let mut out = (Vec::new(), Vec::new());
    for i in 0..ways.len() {
        match best(i).filter(|j| best(*j) == Some(i)) {
            Some(j) if i < j => out.0.push((i, j)),
            Some(_) => {}
            None => out.1.push(i),
        }
    }
    out
}

/// `faces`: the triangles of each face (node numbers), in order of the face numbers, all
/// triangles of a face running the same way.
pub(crate) fn consistent(faces: &[Vec<[usize; 3]>], at: impl Fn(usize) -> V) -> Sides {
    // Every mesh edge: the faces there, whether each runs from the lower node to the higher, and
    // its third corner.
    type There = (usize, bool, usize);
    let mut edges: BTreeMap<(usize, usize), Vec<There>> = BTreeMap::new();
    for (i, tris) in faces.iter().enumerate() {
        for t in tris {
            for k in 0..3 {
                let (a, b, c) = (t[k], t[(k + 1) % 3], t[(k + 2) % 3]);
                (edges.entry((a.min(b), a.max(b))).or_default()).push((i, a < b, c));
            }
        }
    }
    // Neighbours: above zero, they agree.
    let mut agree: BTreeMap<(usize, usize), i64> = BTreeMap::new();
    let mut alone: Vec<Vec<usize>> = Vec::new();
    for (&(p, q), on) in &edges {
        let joined = match on.len() {
            0 | 1 => continue,
            2 => vec![(0, 1)],
            _ => {
                let start = at(p);
                let along = unit(sub(at(q), start)).unwrap_or_default();
                let into = |c: usize| {
                    let to = sub(at(c), start);
                    unit(sub(to, scale(along, dot(to, along))))
                };
                let ways: Vec<Option<V>> = on.iter().map(|x| into(x.2)).collect();
                let (joined, rest) = pairs(&ways);
                if rest.len() > 1 {
                    let mut rest: Vec<usize> = rest.iter().map(|i| on[*i].0).collect();
                    rest.sort_unstable();
                    rest.dedup();
                    alone.push(rest);
                }
                joined
            }
        };
        for (i, j) in joined {
            let ((a, up, _), (b, down, _)) = (on[i], on[j]);
            if a != b {
                let vote = if up == down { -1 } else { 1 };
                *agree.entry((a.min(b), a.max(b))).or_default() += vote;
            }
        }
    }
    alone.sort();
    alone.dedup();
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
        // No free edge of this sheet; walls inside it do not count.
        let own = |on: &Vec<There>| on.iter().filter(|x| sheet[x.0] == Some(first)).count();
        let closed = edges.values().map(own).all(|n| n == 0 || n == 2);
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
    // Faces that meet at such an edge can still belong to one sheet by another way.
    let unclear = (alone.iter()).any(|on| on.iter().any(|i| sheet[*i] != sheet[on[0]]));
    Sides {
        turn,
        one_sided,
        sheet: sheet.iter().zip(0..).map(|(s, i)| s.unwrap_or(i)).collect(),
        unclear,
    }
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
    fn a_plate_in_two_halves_agrees_across_a_wall() {
        // Nodes 0 to 3 are a unit square; its halves meet at the edge 1-2 and face opposite
        // ways, and a wall stands on that edge.
        let faces = [vec![[0, 1, 2]], vec![[1, 2, 3]], vec![[1, 2, 7]]];
        let up = |n: usize| if n == 7 { [0.5, 0.5, 1.0] } else { at(n) };
        let s = consistent(&faces, up);
        assert_eq!(s.turn, [false, true, false]);
        assert!(!s.unclear && !s.one_sided);
    }

    #[test]
    fn three_plates_like_a_star_are_unclear() {
        let faces = [vec![[0, 1, 2]], vec![[0, 1, 3]], vec![[0, 1, 4]]];
        let star = |n: usize| match n {
            0 => [0.0; 3],
            1 => [0.0, 0.0, 1.0],
            n => {
                let (y, x) = (f64::from(n as u32 - 2) * 120.0).to_radians().sin_cos();
                [x, y, 0.0]
            }
        };
        let s = consistent(&faces, star);
        assert_eq!(s.turn, [false; 3]);
        assert!(s.unclear);
    }
}

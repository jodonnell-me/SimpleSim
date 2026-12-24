//! How sheets (shells) and beams are drawn (0.9.6): sheets with their thickness, beams with
//! their real cross-section. Both become ordinary [`DisplayMesh`]es, so that picking,
//! selection and highlighting work as on the faces of a solid:
//!
//! * a sheet keeps the CAD face numbers of the faces it is made of;
//! * in the drawing of a frame the "face" number is the beam's number, and [`point_face`]
//!   gives the number of a point's marker.
//!
//! Screen only: nothing here is used by the calculation.

use std::collections::{BTreeMap, BTreeSet};

use simplesim_core::cross_section::SectionShape;
use simplesim_core::run::{DisplayMesh, Point};
use simplesim_core::{BeamFrame, BeamPointId, FaceId, Project, Shell, Vec3};

/// Face numbers from here on are the markers of a frame's points.
pub const POINT_BASE: u32 = 1 << 31;

/// Points round a circle in the drawing of a round section.
const ROUND: usize = 24;

/// The "face" that stands for a point's marker.
pub fn point_face(id: BeamPointId) -> FaceId {
    FaceId(POINT_BASE + id.0)
}

/// The point a "face" of a frame's drawing stands for, or `None` for a beam.
pub fn face_point(face: FaceId) -> Option<BeamPointId> {
    face.0.checked_sub(POINT_BASE).map(BeamPointId)
}

fn add(a: Point, b: Point) -> Point {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn sub(a: Point, b: Point) -> Point {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn scale(a: Point, k: f64) -> Point {
    [a[0] * k, a[1] * k, a[2] * k]
}

fn cross(a: Point, b: Point) -> Point {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn unit(a: Point) -> Point {
    let l = (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt();
    if l > 0.0 {
        scale(a, 1.0 / l)
    } else {
        [0.0, 0.0, 1.0]
    }
}

/// One flat triangle of `face`.
fn triangle(out: &mut DisplayMesh, face: FaceId, corners: [Point; 3]) {
    let n = unit(cross(
        sub(corners[1], corners[0]),
        sub(corners[2], corners[0]),
    ));
    smooth_triangle(out, face, corners, [n; 3]);
}

fn smooth_triangle(out: &mut DisplayMesh, face: FaceId, corners: [Point; 3], normals: [Point; 3]) {
    let first = out.positions.len() as u32;
    out.positions.extend(corners);
    out.normals.extend(normals);
    out.triangles.push([first, first + 1, first + 2]);
    out.triangle_faces.push(face);
}

/// A position rounded so that the same place on two faces gives the same key.
type Key = [i64; 3];

fn key(p: Point) -> Key {
    p.map(|v| (v * 1e4).round() as i64)
}

/// The drawing of a sheet: the shell's faces moved to their top and bottom sides, with the
/// rims between them. `cad` is the drawing of the CAD faces. A face without a thickness is
/// drawn flat, where the CAD face is.
pub fn sheet_display(shell: &Shell, cad: &DisplayMesh) -> DisplayMesh {
    let mut out = DisplayMesh::default();
    // How far the two sides of each face are from the CAD face, along its normal.
    let sides: BTreeMap<FaceId, (f64, f64)> = (shell.faces.iter())
        .map(|f| {
            let t = f.thickness().unwrap_or(0.0);
            let middle = shell.position(f).middle_offset(t);
            (f.face, (middle + t / 2.0, middle - t / 2.0))
        })
        .collect();
    // Edges of the triangles of the sheet, counted by place: an edge used once is a rim.
    let mut used: BTreeMap<(Key, Key), usize> = BTreeMap::new();
    let mut kept: Vec<(FaceId, [u32; 3])> = Vec::new();
    for (i, t) in cad.triangles.iter().enumerate() {
        let Some(face) = cad.triangle_faces.get(i).copied() else {
            continue;
        };
        if !sides.contains_key(&face) || t.iter().any(|&v| v as usize >= cad.positions.len()) {
            continue;
        }
        kept.push((face, *t));
        for k in 0..3 {
            let a = key(cad.positions[t[k] as usize]);
            let b = key(cad.positions[t[(k + 1) % 3] as usize]);
            *used.entry((a.min(b), a.max(b))).or_default() += 1;
        }
    }
    // The borders of the faces (each once per face), for the lines drawn on the sheet.
    let mut borders: BTreeMap<(FaceId, Key, Key), (usize, [u32; 2])> = BTreeMap::new();
    for (face, t) in &kept {
        for k in 0..3 {
            let (i, j) = (t[k], t[(k + 1) % 3]);
            let (a, b) = (
                key(cad.positions[i as usize]),
                key(cad.positions[j as usize]),
            );
            borders
                .entry((*face, a.min(b), a.max(b)))
                .or_insert((0, [i, j]))
                .0 += 1;
        }
    }
    let at = |i: u32, off: f64| {
        let p = cad.positions[i as usize];
        let n = cad.normals.get(i as usize).copied().unwrap_or([0.0; 3]);
        add(p, scale(n, off))
    };
    for (face, t) in &kept {
        let (top, bottom) = sides[face];
        let normal = |i: u32| cad.normals.get(i as usize).copied().unwrap_or([0.0; 3]);
        smooth_triangle(&mut out, *face, t.map(|i| at(i, top)), t.map(normal));
        if top != bottom {
            let back = [t[0], t[2], t[1]];
            smooth_triangle(
                &mut out,
                *face,
                back.map(|i| at(i, bottom)),
                back.map(|i| scale(normal(i), -1.0)),
            );
        }
    }
    let mut corners: BTreeSet<Key> = BTreeSet::new();
    for ((face, a, b), (count, [i, j])) in &borders {
        if *count != 1 {
            continue;
        }
        let (top, bottom) = sides[face];
        out.edges.push(vec![at(*i, top), at(*j, top)]);
        if top == bottom {
            continue;
        }
        out.edges.push(vec![at(*i, bottom), at(*j, bottom)]);
        // A rim only where nothing else of the sheet goes on.
        if used.get(&(*a, *b)) == Some(&1) {
            let [p, q, r, s] = [at(*i, top), at(*j, top), at(*j, bottom), at(*i, bottom)];
            triangle(&mut out, *face, [p, s, r]);
            triangle(&mut out, *face, [p, r, q]);
        }
    }
    // Lines across the thickness at the CAD corners.
    for line in &cad.edges {
        for end in [line.first(), line.last()].into_iter().flatten() {
            if !corners.insert(key(*end)) {
                continue;
            }
            let found = (borders.iter())
                .filter(|(_, (count, _))| *count == 1)
                .find_map(|((face, ..), (_, ends))| {
                    let i = ends
                        .iter()
                        .find(|&&i| key(cad.positions[i as usize]) == key(*end))?;
                    Some((*face, *i))
                });
            if let Some((face, i)) = found {
                let (top, bottom) = sides[&face];
                if top != bottom {
                    out.edges.push(vec![at(i, top), at(i, bottom)]);
                }
            }
        }
    }
    out
}

/// Triangles of a simple polygon given as (y, z) corners counter-clockwise, by cutting off
/// ears.
pub(crate) fn ears(outline: &[[f64; 2]]) -> Vec<[usize; 3]> {
    let turn = |a: [f64; 2], b: [f64; 2], c: [f64; 2]| {
        (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
    };
    let mut left: Vec<usize> = (0..outline.len()).collect();
    let mut out = Vec::new();
    while left.len() > 2 {
        let n = left.len();
        let ear = (0..n).find(|&i| {
            let [a, b, c] = [left[(i + n - 1) % n], left[i], left[(i + 1) % n]];
            let [pa, pb, pc] = [outline[a], outline[b], outline[c]];
            turn(pa, pb, pc) > 0.0
                && left.iter().all(|&j| {
                    j == a
                        || j == b
                        || j == c
                        || turn(pa, pb, outline[j]) < 0.0
                        || turn(pb, pc, outline[j]) < 0.0
                        || turn(pc, pa, outline[j]) < 0.0
                })
        });
        // A polygon that is not simple has no ear: stop, rather than go round for ever.
        let Some(i) = ear else {
            break;
        };
        out.push([left[(i + n - 1) % n], left[i], left[(i + 1) % n]]);
        left.remove(i);
    }
    out
}

/// One beam with the section `shape`, from `a` to `b`, with the section's axes `y` and `z`.
fn extrude(
    out: &mut DisplayMesh,
    face: FaceId,
    shape: &SectionShape,
    (a, b): (Point, Point),
    (y, z): (Point, Point),
) {
    let outline = shape.outline(ROUND);
    let round = matches!(
        shape,
        SectionShape::RoundBar { .. } | SectionShape::RoundTube { .. }
    );
    let at = |end: Point, p: [f64; 2]| add(end, add(scale(y, p[0]), scale(z, p[1])));
    let x = unit(sub(b, a));
    let loops = std::iter::once(&outline.outer).chain(outline.inner.as_ref());
    for points in loops {
        let n = points.len();
        for i in 0..n {
            let (p, q) = (points[i], points[(i + 1) % n]);
            let [p0, q0, p1, q1] = [at(a, p), at(a, q), at(b, p), at(b, q)];
            if round {
                // Round sections are shaded as round; the hole's normals point inwards.
                let way = |p: [f64; 2]| unit(add(scale(y, p[0]), scale(z, p[1])));
                let inward = outline
                    .inner
                    .as_ref()
                    .is_some_and(|l| std::ptr::eq(l, points));
                let sign = if inward { -1.0 } else { 1.0 };
                let (np, nq) = (scale(way(p), sign), scale(way(q), sign));
                smooth_triangle(out, face, [p0, q0, q1], [np, nq, nq]);
                smooth_triangle(out, face, [p0, q1, p1], [np, nq, np]);
            } else {
                triangle(out, face, [p0, q0, q1]);
                triangle(out, face, [p0, q1, p1]);
            }
            // The outline at both ends, and the long edges of corners.
            out.edges.push(vec![p0, q0]);
            out.edges.push(vec![p1, q1]);
            if !round {
                out.edges.push(vec![p0, p1]);
            }
        }
    }
    // The end caps.
    match &outline.inner {
        None => {
            for t in ears(&outline.outer) {
                let p = t.map(|i| outline.outer[i]);
                let n = unit(cross(
                    sub(at(a, p[1]), at(a, p[0])),
                    sub(at(a, p[2]), at(a, p[0])),
                ));
                let flip = n[0] * x[0] + n[1] * x[1] + n[2] * x[2] > 0.0;
                let [u, v, w] = if flip { [p[0], p[2], p[1]] } else { p };
                triangle(out, face, [at(a, u), at(a, v), at(a, w)]);
                triangle(out, face, [at(b, u), at(b, w), at(b, v)]);
            }
        }
        Some(inner) => {
            // A ring: the two loops have as many points, the hole the other way round.
            let n = outline.outer.len().min(inner.len());
            let hole = |i: usize| inner[(n - 1 - i % n) % n];
            for i in 0..n {
                let (p, q) = (outline.outer[i], outline.outer[(i + 1) % n]);
                let (r, s) = (hole(i), hole(i + 1));
                for end in [a, b] {
                    triangle(out, face, [at(end, p), at(end, q), at(end, s)]);
                    triangle(out, face, [at(end, p), at(end, s), at(end, r)]);
                }
            }
        }
    }
}

/// A small octahedron marking a point.
fn marker(out: &mut DisplayMesh, face: FaceId, at: Point, r: f64) {
    let corner = |k: usize, s: f64| {
        let mut p = at;
        p[k] += s * r;
        p
    };
    for sx in [-1.0, 1.0] {
        for sy in [-1.0, 1.0] {
            for sz in [-1.0, 1.0] {
                let [a, mut b, mut c] = [corner(0, sx), corner(1, sy), corner(2, sz)];
                if sx * sy * sz < 0.0 {
                    std::mem::swap(&mut b, &mut c);
                }
                triangle(out, face, [a, b, c]);
            }
        }
    }
}

/// The size of a frame: the longest side of the box round its points (at least 1 mm).
pub fn frame_size(frame: &BeamFrame) -> f64 {
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for p in &frame.points {
        for (k, v) in p.position.to_array().into_iter().enumerate() {
            lo[k] = lo[k].min(v);
            hi[k] = hi[k].max(v);
        }
    }
    (0..3)
        .map(|k| hi[k] - lo[k])
        .filter(|d| d.is_finite())
        .fold(1.0, f64::max)
}

/// The drawing of a frame: every beam with its cross-section (a thin rod while it has
/// none), and with `markers` a marker on every point. A point that no beam ends at always
/// has one.
pub fn frame_display(project: &Project, frame: &BeamFrame, markers: bool) -> DisplayMesh {
    let mut out = DisplayMesh::default();
    let size = frame_size(frame);
    let mut reach: BTreeMap<BeamPointId, f64> = BTreeMap::new();
    for beam in &frame.beams {
        let (Some((a, b)), Some([_, y, z])) = (frame.ends(beam), frame.axes(beam)) else {
            continue;
        };
        let shape = beam
            .section
            .and_then(|s| project.cross_section(s))
            .map(|s| s.shape)
            .filter(|s| s.problem().is_none())
            .unwrap_or(SectionShape::RoundBar {
                diameter: size / 150.0,
            });
        let r = shape.reach();
        for end in [beam.a, beam.b] {
            let at = reach.entry(end).or_insert(0.0);
            *at = at.max(r);
        }
        let v = Vec3::to_array;
        extrude(
            &mut out,
            FaceId(beam.id.0),
            &shape,
            (v(a), v(b)),
            (v(y), v(z)),
        );
    }
    for p in &frame.points {
        let around = reach.get(&p.id).copied();
        if markers || around.is_none() {
            let r = around.map_or(0.0, |r| r * 1.25).max(size / 60.0);
            marker(&mut out, point_face(p.id), p.position.to_array(), r);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn area(outline: &[[f64; 2]], triangles: &[[usize; 3]]) -> f64 {
        triangles
            .iter()
            .map(|t| {
                let [a, b, c] = t.map(|i| outline[i]);
                0.5 * ((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]))
            })
            .sum()
    }

    #[test]
    fn the_end_of_a_beam_is_filled_exactly_for_open_sections() {
        // I, U, L and T: areas by adding up rectangles.
        let cases = [
            (
                SectionShape::ISection {
                    height: 100.0,
                    width: 60.0,
                    web: 5.0,
                    flange: 8.0,
                },
                2.0 * 60.0 * 8.0 + 84.0 * 5.0,
            ),
            (
                SectionShape::Channel {
                    height: 100.0,
                    width: 50.0,
                    web: 6.0,
                    flange: 8.0,
                },
                2.0 * 50.0 * 8.0 + 84.0 * 6.0,
            ),
            (
                SectionShape::Angle {
                    height: 60.0,
                    width: 40.0,
                    thickness: 5.0,
                },
                60.0 * 5.0 + 35.0 * 5.0,
            ),
            (
                SectionShape::TSection {
                    height: 80.0,
                    width: 60.0,
                    web: 6.0,
                    flange: 10.0,
                },
                60.0 * 10.0 + 70.0 * 6.0,
            ),
        ];
        for (shape, expected) in cases {
            let outline = shape.outline(ROUND).outer;
            let filled = area(&outline, &ears(&outline));
            assert!((filled - expected).abs() < 1e-9, "{shape:?}: {filled}");
        }
    }

    #[test]
    fn a_sheet_is_as_thick_as_it_is_typed_and_keeps_its_face_numbers() {
        // One flat square of 10 x 10 at z = 0, facing up.
        let cad = DisplayMesh {
            positions: vec![
                [0.0, 0.0, 0.0],
                [10.0, 0.0, 0.0],
                [10.0, 10.0, 0.0],
                [0.0, 10.0, 0.0],
            ],
            normals: vec![[0.0, 0.0, 1.0]; 4],
            triangles: vec![[0, 1, 2], [0, 2, 3]],
            triangle_faces: vec![FaceId(7); 2],
            edges: vec![vec![[0.0, 0.0, 0.0], [10.0, 0.0, 0.0]]],
        };
        let mut shell = Shell {
            source: simplesim_core::ShellSource::SurfaceFile,
            faces: vec![simplesim_core::ShellFace {
                typed: Some(2.0),
                ..simplesim_core::ShellFace::new(FaceId(7))
            }],
            edges: Vec::new(),
        };
        let (lo, hi) = sheet_display(&shell, &cad).bounds().unwrap();
        assert_eq!((lo[2], hi[2]), (-1.0, 1.0), "the surface is the middle");
        let drawn = sheet_display(&shell, &cad);
        assert!(drawn.triangle_faces.iter().all(|f| *f == FaceId(7)));
        // Top, bottom and four rims of two triangles each.
        assert_eq!(drawn.triangles.len(), 2 + 2 + 8);
        shell.faces[0].position = Some(simplesim_core::SurfacePosition::Top);
        let (lo, hi) = sheet_display(&shell, &cad).bounds().unwrap();
        assert_eq!((lo[2], hi[2]), (-2.0, 0.0), "the surface is the top");
    }

    #[test]
    fn a_point_marker_is_told_apart_from_a_beam() {
        assert_eq!(face_point(point_face(BeamPointId(3))), Some(BeamPointId(3)));
        assert_eq!(face_point(FaceId(3)), None);
    }
}

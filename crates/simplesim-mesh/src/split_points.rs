//! Split points on the edges of a 2D shape (issue #327): an edge divided into pieces that
//! loads, fixtures and mesh controls can use. The shape itself does not change.
//!
//! Each split point becomes a corner on its edge (`gmsh/model/occ/fragment` of the cut
//! faces with the points). A piece of a curve keeps the curve's parameters, so the pieces
//! are known beforehand as parameter ranges and are found again by them; an edge that
//! does not come out as expected is an error, never a guess. Along straight lines and
//! arcs the parameter is in proportion to the length; along other curves the place is
//! found on a polyline of 1024 chords.
//!
//! The automatic element size is worked out on the shape before it is divided, so a split
//! point does not change it.

use simplesim_core::split::{DividedSection, SectionEdgePieces, SplitPoint, SplitPointPlace};
use simplesim_core::{
    Command, EdgeId, EdgeKind, Part, Project, Section, SectionEdge, SectionId, SplitId,
};

use crate::MeshError;
use crate::fit::{V, norm, sub};
use crate::section::{Cut, CutEdge, SectionShape, curve_facts};
use crate::session::Session;
use crate::split::SAME;

/// Shortest piece of an edge, as a share of the part's diagonal.
const SHORTEST: f64 = 1e-4;
/// Chords used to find a place along a curve that is not a line or an arc.
const CHORDS: usize = 1024;

fn refuse<T>(text: impl Into<String>) -> Result<T, MeshError> {
    Err(MeshError::Input(text.into()))
}

/// One edge of the divided shape: which piece it is, and its facts.
pub(crate) struct LivePiece {
    /// The whole edge.
    pub whole: EdgeId,
    /// Its number along the whole edge, from its start (0 for an undivided edge).
    pub index: usize,
    /// Whether the whole edge is divided.
    pub divided: bool,
    /// The curve and its facts (its id is not set).
    pub edge: CutEdge,
}

/// The cut faces with their edges divided.
pub(crate) struct LiveSection {
    pub faces: Vec<i32>,
    /// In the order of the whole edges, pieces from the start of the edge to its end.
    pub edges: Vec<LivePiece>,
    /// Where each split point is (mm).
    pub points: Vec<(SplitId, V)>,
}

/// The parameter of the point at the share `f` of the length of a curve, from its start.
fn parameter_at(
    s: &mut Session,
    e: &CutEdge,
    (t0, t1): (f64, f64),
    f: f64,
) -> Result<f64, MeshError> {
    if e.edge.kind != EdgeKind::Other {
        return Ok(t0 + f * (t1 - t0));
    }
    let ts: Vec<f64> = (0..=CHORDS)
        .map(|i| t0 + (t1 - t0) * i as f64 / CHORDS as f64)
        .collect();
    let points = s.curve_points(e.tag, &ts)?;
    let mut along = vec![0.0];
    for w in points.windows(2) {
        along.push(along[along.len() - 1] + norm(sub(w[1], w[0])));
    }
    let want = f * along[along.len() - 1];
    let i = along
        .iter()
        .position(|l| *l >= want)
        .unwrap_or(CHORDS)
        .max(1);
    if i >= ts.len() || i >= along.len() {
        return refuse("SimpleSim could not find the split point on its edge.");
    }
    let share = (want - along[i - 1]) / (along[i] - along[i - 1]).max(1e-300);
    Ok(ts[i - 1] + share * (ts[i] - ts[i - 1]))
}

/// One edge as it will be: its parameter breaks, in the curve's own direction, and points
/// to recognise its pieces by.
struct Plan {
    whole: usize,
    /// Whether the edge's start is at the end of the curve's parameter range.
    backwards: bool,
    /// The parameter ranges of the pieces with their first, middle and last points.
    pieces: Vec<((f64, f64), [V; 3])>,
}

/// Divides the edges of the shape in the model by `points` (places on whole edges).
/// `None` when there are none; the model is then left alone.
pub(crate) fn divide(
    s: &mut Session,
    cut: &Cut,
    points: &[SplitPoint],
) -> Result<Option<LiveSection>, MeshError> {
    if points.is_empty() {
        return Ok(None);
    }
    let shortest = SHORTEST * cut.part_diag;
    let mut plans: Vec<Plan> = Vec::with_capacity(cut.edges.len());
    let mut tools: Vec<(i32, i32)> = Vec::new();
    let mut places: Vec<(SplitId, V)> = Vec::new();
    for (i, e) in cut.edges.iter().enumerate() {
        let range = s.curve_bounds(e.tag)?;
        let ends = s.curve_points(e.tag, &[range.0, range.1])?;
        let [first, last] = ends.as_slice() else {
            return refuse("SimpleSim could not read an edge of the 2D shape.");
        };
        let start = e.edge.start.to_array();
        let backwards = norm(sub(start, *last)) < norm(sub(start, *first));
        let mut at: Vec<(f64, &SplitPoint)> = Vec::new();
        for p in points.iter().filter(|p| p.place.edge == e.edge.id) {
            let f = p.place.fraction(e.edge.length);
            if !(f * e.edge.length >= shortest && (1.0 - f) * e.edge.length >= shortest) {
                return refuse(format!(
                    "Split point '{}' is too close to an end of edge {}.",
                    p.name, e.edge.id.0
                ));
            }
            at.push((f, p));
        }
        at.sort_by(|a, b| a.0.total_cmp(&b.0));
        for w in at.windows(2) {
            if (w[1].0 - w[0].0) * e.edge.length < shortest {
                return refuse(format!(
                    "Split points '{}' and '{}' are at the same place on edge {}, or too close \
                     together.",
                    w[0].1.name, w[1].1.name, e.edge.id.0
                ));
            }
        }
        let mut breaks = vec![range.0, range.1];
        for (f, point) in at {
            let t = parameter_at(s, e, range, if backwards { 1.0 - f } else { f })?;
            breaks.push(t);
            if let Some(p) = s.curve_points(e.tag, &[t])?.first() {
                places.push((point.id, *p));
                tools.push((0, s.occ_add_point(*p)?));
            }
        }
        breaks.sort_by(f64::total_cmp);
        let mut pieces = Vec::with_capacity(breaks.len() - 1);
        for w in breaks.windows(2) {
            let look = s.curve_points(e.tag, &[w[0], 0.5 * (w[0] + w[1]), w[1]])?;
            let [a, m, b] = look.as_slice() else {
                return refuse("SimpleSim could not read an edge of the 2D shape.");
            };
            pieces.push(((w[0], w[1]), [*a, *m, *b]));
        }
        plans.push(Plan {
            whole: i,
            backwards,
            pieces,
        });
    }

    let objects: Vec<(i32, i32)> = cut.faces.iter().map(|f| (2, *f)).collect();
    let (out, _) = s.occ_fragment(&objects, &tools)?;
    s.occ_synchronize()?;
    let mut faces: Vec<i32> = out.iter().filter(|e| e.0 == 2).map(|e| e.1).collect();
    faces.sort_unstable();
    faces.dedup();
    let mut curves: Vec<i32> = Vec::new();
    for &f in &faces {
        curves.extend(s.boundary(2, f, false)?.iter().map(|c| c.1.abs()));
    }
    curves.sort_unstable();
    curves.dedup();
    let mut found = Vec::with_capacity(curves.len());
    for tag in curves {
        let r = s.curve_bounds(tag)?;
        let look = s.curve_points(tag, &[r.0, 0.5 * (r.0 + r.1), r.1])?;
        found.push((tag, look));
    }
    let tolerance = SAME * cut.part_diag;
    let mut edges = Vec::new();
    for p in &plans {
        let whole = &cut.edges[p.whole];
        let mut mine = Vec::with_capacity(p.pieces.len());
        for (_, look) in &p.pieces {
            let mut fits = found.iter().filter(|(_, l)| {
                l.len() == 3
                    && l.iter()
                        .zip(look)
                        .all(|(a, b)| norm(sub(*a, *b)) <= tolerance)
            });
            let (Some((tag, _)), None) = (fits.next(), fits.next()) else {
                return refuse(format!(
                    "SimpleSim could not follow edge {} when it was divided. Move the split \
                     point a little.",
                    whole.edge.id.0
                ));
            };
            mine.push(*tag);
        }
        if p.backwards {
            mine.reverse();
        }
        let divided = mine.len() > 1;
        for (index, tag) in mine.into_iter().enumerate() {
            let (edge, outline) = curve_facts(s, tag, tolerance)?;
            edges.push(LivePiece {
                whole: whole.edge.id,
                index,
                divided,
                edge: CutEdge { tag, edge, outline },
            });
        }
    }
    if edges.len() != found.len() {
        return refuse("SimpleSim could not follow the edges of the 2D shape when it was divided.");
    }
    Ok(Some(LiveSection {
        faces,
        edges,
        points: places,
    }))
}

/// The ids of the edges of a divided shape, from what the section stores (one per entry
/// of `live.edges`).
pub(crate) fn stored_ids(
    section: &Section,
    live: &LiveSection,
    part_diag: f64,
) -> Result<Vec<EdgeId>, MeshError> {
    let mut out = Vec::with_capacity(live.edges.len());
    for e in &live.edges {
        let id = if e.divided {
            section
                .pieces_of(e.whole)
                .and_then(|p| p.get(e.index).copied())
        } else {
            Some(e.whole)
        };
        let stored = id.and_then(|id| section.edges.iter().find(|x| x.id == id));
        match stored {
            Some(x) if !e.divided || same_edge(x, &e.edge.edge, part_diag) => out.push(x.id),
            _ => {
                return refuse(format!(
                    "The split edges of section '{}' no longer match its 2D shape. Edit a split \
                     point and press OK to find the pieces again.",
                    section.name
                ));
            }
        }
    }
    Ok(out)
}

fn same_edge(a: &SectionEdge, b: &SectionEdge, part_diag: f64) -> bool {
    (a.length - b.length).abs() <= SAME * part_diag
        && a.midpoint.minus(b.midpoint).length() <= SAME * part_diag
}

// ---------------------------------------------------------------------------------
// Working out what a command sends.

/// The breaks of a whole edge as shares of its length, from its start: 0, points, 1.
fn breaks(edge: &SectionEdge, points: &[SplitPoint]) -> Vec<f64> {
    let mine = points.iter().filter(|p| p.place.edge == edge.id);
    let mut out: Vec<f64> = mine.map(|p| p.place.fraction(edge.length)).collect();
    out.extend([0.0, 1.0]);
    out.sort_by(f64::total_cmp);
    out
}

/// The pieces of `section`'s edges with the split points `points`, and where these are.
fn work_out(
    part: &Part,
    section: &Section,
    points: &[SplitPoint],
) -> Result<(DividedSection, Vec<(SplitId, V)>), MeshError> {
    let whole = section.whole_edges();
    if whole.is_empty() {
        return refuse(format!(
            "The edges of section '{}' are not known yet. Edit the section and press OK first.",
            section.name
        ));
    }
    for p in points {
        if let Some(why) = p.place.problem(section) {
            return refuse(format!("Split point '{}': {why}.", p.name));
        }
    }
    let (live, part_diag) = crate::section::edges_with_points(part, section, points)?;
    let mut next = whole
        .iter()
        .chain(section.edges.iter())
        .map(|e| e.id.0)
        .max()
        .unwrap_or(0)
        + 1;
    let mut edges: Vec<SectionEdge> = Vec::new();
    let mut edge_pieces: Vec<SectionEdgePieces> = Vec::new();
    let mut edge_overlaps = Vec::new();
    for w in whole {
        let mine: Vec<&LivePiece> = live
            .iter()
            .flat_map(|l| &l.edges)
            .filter(|e| e.whole == w.id && e.divided)
            .collect();
        let old = section.pieces_of(w.id);
        let mut now: Vec<EdgeId> = Vec::new();
        if mine.is_empty() {
            edges.push(w.clone());
            now.push(w.id);
        }
        for e in &mine {
            let kept = old.iter().flatten().find_map(|id| {
                let x = section.edges.iter().find(|x| x.id == *id)?;
                (same_edge(x, &e.edge.edge, part_diag) && !now.contains(id)).then_some(x)
            });
            let edge = match kept {
                Some(x) => x.clone(),
                None => {
                    next += 1;
                    SectionEdge {
                        id: EdgeId(next - 1),
                        ..e.edge.edge.clone()
                    }
                }
            };
            now.push(edge.id);
            edges.push(edge);
        }
        if !mine.is_empty() {
            edge_pieces.push(SectionEdgePieces {
                edge: w.id,
                pieces: now.clone(),
            });
        }
        // Which old piece shares length with which new one: both are known as shares of
        // the whole edge.
        let had = old.unwrap_or_else(|| vec![w.id]);
        let (a, b) = (breaks(w, &section.split_points), breaks(w, points));
        for (i, o) in had.iter().enumerate().filter(|(_, o)| !now.contains(o)) {
            for (j, n) in now.iter().enumerate().filter(|(_, n)| !had.contains(n)) {
                let (Some(p), Some(q)) = (a.get(i..i + 2), b.get(j..j + 2)) else {
                    continue;
                };
                if (p[1].min(q[1]) - p[0].max(q[0])) * w.length > SAME * part_diag {
                    edge_overlaps.push((*o, *n));
                }
            }
        }
    }
    Ok((
        DividedSection {
            edges,
            edge_pieces,
            edge_overlaps,
        },
        live.map(|l| l.points).unwrap_or_default(),
    ))
}

/// What the edges of `section` (a section of `part`) become with the split points
/// `points` (all of them): the pieces with their ids, and which old edge became which.
/// The section's own pieces keep their ids where they do not change. Errors are in plain
/// English, for example when two points are at the same place.
pub fn divide_section(
    part: &Part,
    section: &Section,
    points: &[SplitPoint],
) -> Result<DividedSection, MeshError> {
    Ok(work_out(part, section, points)?.0)
}

/// The 2D shape of a section of a project as it is now, for drawing and picking: like
/// [`section_shape`](crate::section_shape), with the pieces of divided edges under the
/// ids of `Section::edges`. The area and the triangles do not depend on the split points.
pub fn divided_section_shape(part: &Part, section: &Section) -> Result<SectionShape, MeshError> {
    let (mut shape, live, part_diag) =
        crate::section::shape_with_points(part, section, &section.split_points)?;
    if let Some(live) = live {
        let ids = stored_ids(section, &live, part_diag)?;
        shape.edges.clear();
        shape.outline.clear();
        for (e, id) in live.edges.into_iter().zip(ids) {
            shape.edges.push(SectionEdge { id, ..e.edge.edge });
            shape.outline.push(e.edge.outline);
        }
    }
    Ok(shape)
}

/// A split point that is being made or edited.
#[derive(Debug, Clone, PartialEq)]
pub struct PointPreview {
    /// The pieces of the edges with the point applied.
    pub divided: DividedSection,
    /// Where the point is (mm).
    pub at: [f64; 3],
}

/// The split point `id` used for a point that is not in the project yet.
const NEW_POINT: SplitId = SplitId(u64::MAX);

fn points_with(
    section: &Section,
    name: &str,
    place: &SplitPointPlace,
    replacing: Option<SplitId>,
) -> Result<Vec<SplitPoint>, MeshError> {
    let place = place.on_whole_edge(section);
    let mut points = section.split_points.clone();
    match replacing {
        Some(id) => match points.iter_mut().find(|p| p.id == id) {
            Some(p) => p.place = place,
            None => {
                return refuse(format!(
                    "Section '{}' has no such split point.",
                    section.name
                ));
            }
        },
        None => points.push(SplitPoint {
            id: NEW_POINT,
            name: name.to_owned(),
            place,
        }),
    }
    Ok(points)
}

/// Works out a split point without changing the project. `replacing` is the split point
/// being edited. `Err` says in plain English why the point cannot be used; [`add_point`]
/// and [`update_point`] refuse the same ones.
pub fn preview_point(
    part: &Part,
    section: &Section,
    name: &str,
    place: &SplitPointPlace,
    replacing: Option<SplitId>,
) -> Result<PointPreview, MeshError> {
    let points = points_with(section, name, place, replacing)?;
    let id = replacing.unwrap_or(NEW_POINT);
    let (divided, places) = work_out(part, section, &points)?;
    match places.iter().find(|p| p.0 == id) {
        Some((_, at)) => Ok(PointPreview { divided, at: *at }),
        None => refuse("SimpleSim could not find the split point on its edge."),
    }
}

fn find_section(project: &Project, id: SectionId) -> Result<(&Part, &Section), MeshError> {
    project
        .sections
        .iter()
        .find(|s| s.id == id)
        .and_then(|s| Some((project.part(s.part)?, s)))
        .ok_or_else(|| MeshError::Input("This section is not in the project.".into()))
}

fn point_section(project: &Project, id: SplitId) -> Result<(&Part, &Section), MeshError> {
    match project.split_point(id) {
        Some((section, _)) => find_section(project, section.id),
        None => refuse("This split point is not in the project."),
    }
}

/// The command that adds a split point to an edge of a 2D section, with the pieces worked
/// out.
pub fn add_point(
    project: &Project,
    section: SectionId,
    name: &str,
    place: SplitPointPlace,
) -> Result<Command, MeshError> {
    let (part, sec) = find_section(project, section)?;
    let points = points_with(sec, name, &place, None)?;
    Ok(Command::AddSplitPoint {
        section,
        name: name.to_owned(),
        place: place.on_whole_edge(sec),
        divided: divide_section(part, sec, &points)?,
    })
}

/// The command that moves a split point. `simplesim_core::split::plan` lists the items
/// that would then need edges.
pub fn update_point(
    project: &Project,
    id: SplitId,
    place: SplitPointPlace,
) -> Result<Command, MeshError> {
    let (part, sec) = point_section(project, id)?;
    let points = points_with(sec, "", &place, Some(id))?;
    Ok(Command::UpdateSplitPoint {
        id,
        place: place.on_whole_edge(sec),
        divided: divide_section(part, sec, &points)?,
    })
}

/// The command that deletes a split point.
pub fn delete_point(project: &Project, id: SplitId) -> Result<Command, MeshError> {
    let (part, sec) = point_section(project, id)?;
    let points = sec.split_points.iter().filter(|p| p.id != id);
    let points: Vec<SplitPoint> = points.cloned().collect();
    Ok(Command::DeleteSplitPoint {
        id,
        divided: divide_section(part, sec, &points)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use simplesim_core::split::{EdgeEnd, SplitAt};

    #[test]
    fn a_place_from_the_end_is_measured_backwards() {
        let place = |from, at| SplitPointPlace {
            edge: EdgeId(1),
            from,
            at,
        };
        let f = |p: SplitPointPlace| p.fraction(40.0);
        assert_eq!(
            f(place(EdgeEnd::Start, SplitAt::Distance { distance: 10.0 })),
            0.25
        );
        assert_eq!(
            f(place(EdgeEnd::End, SplitAt::Distance { distance: 10.0 })),
            0.75
        );
        assert_eq!(
            f(place(EdgeEnd::End, SplitAt::Percent { percent: 40.0 })),
            0.6
        );
    }
}

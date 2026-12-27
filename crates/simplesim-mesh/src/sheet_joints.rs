//! Finding where sheets and beams touch something: the joints of shells and frames (0.9.6, issue
//! #366). Joints between solids are found by [`crate::joints`], which asks this module for the
//! rest.
//!
//! # What is compared
//! The **material**, not the surfaces that are calculated. A sheet is the layer below or round its
//! CAD face, with the thickness measured on the solid where there is one (a typed thickness
//! changes the calculation, not the CAD part), else the typed one. Two sheets can touch while
//! their middles are apart; [`JointFacts::distance`] is how far, with the thickness and the position
//! that are calculated.
//!
//! Every part is meshed once by itself, coarsely, with curved triangles whose nodes and normals are
//! exact ([`simplesim_core::patches`]); that is within about 1e-5 of the radius of a curved
//! face, and says which side is the top in the same way as the calculation.
//!
//! # What is found
//! * **An edge on something** (T joint, corner, butt joint, edge on a solid). Points all along a
//!   free edge of a shell, and at [`DEPTHS`] places through the sheet: the end of the sheet there
//!   is compared with the layer of every other sheet. It counts where at least one of the places
//!   touches, so sheets that meet along a line only are not joined, as for solids. The end is
//!   the CAD edge moved through the thickness; for a sheet of a solid it is where the solid
//!   ends in that direction, so that slanted ends are right. Where the solid does **not** end
//!   within [`GOES_ON`] thicknesses, its material goes on into the next sheet: two sheets of one
//!   solid with a strip between them that no picked face covers, as below a wall.
//!   If the other sheet has a free edge there too that runs the same way, the joint is edge on
//!   edge. Of two ways to see one place the one that joins more of its edge counts ([`Search::joins_more`]).
//!   An edge that ends **inside a solid**, as that of a wall that is cast into a block, is joined to the face through which its
//!   sheet comes out ([`Search::comes_out`]). The distance is how deep it goes. Where another solid touches that face, the
//!   sheet does not come out there: it goes on in the next solid, and is joined to the face where it leaves the last one. The
//!   upright end of a wall that is cast into two blocks side by side leaves neither, so it gets no joint. If the blocks are apart,
//!   or there is one that ends below the wall, the wall does come out of their ends, and is held there as well as above.
//!   An edge that goes **through** the other sheet, as the end of a wall does at the plate that the
//!   wall stands on, touches it over that thickness only ([`CROSSES`]). That is no joint where the two
//!   sheets are joined along another edge: the end of the wall would be held by whatever holds the
//!   plate. Elsewhere it is one if at least half of the edge touches, as at the end of a narrow
//!   lug on the end of a thick plate, or if no other joints connect the two sheets.
//! * **A face on a face** (lap joint, sheet on a block): the two layers touch or lie in each
//!   other. The area is measured on triangles that get smaller along its border.
//! * **A beam along a sheet, or the end of a beam on one.** The beam's cross-section, turned
//!   as the beam is, touches the layer.
//!
//! Sheets that share an edge in the mesh are one piece there and get no joint.
//!
//! # Not found
//! A face that touches itself; a fold that lies on another sheet; a beam that goes through a sheet
//! between its ends. The run names the parts that touch without a joint. Nothing is
//! found on faces whose thickness is not typed yet; they stop a run.

use std::collections::{BTreeMap, BTreeSet};

use simplesim_core::assembly::{FoundJoint, FoundSheetJoint, JointFacts};
use simplesim_core::beams::BeamFrame;
use simplesim_core::patches::{Foot, Patch, Patches};
use simplesim_core::run::{FeMesh, RunControl};
use simplesim_core::shell::{Shell, ShellFace, ShellSource};
use simplesim_core::{
    BeamId, BeamPointId, ElementOrder, FaceId, JointId, MeshSettings, MeshSize, Part, PartEdgeId,
    PartId, Project, Study, Target,
};

use crate::MeshError;
use crate::fit::{V, add, cross, dot, norm, scale, sub, unit};
use crate::shell_mesh::mesh_shell;

/// Places through the thickness at which the end of a sheet is compared.
const DEPTHS: usize = 4;
/// Points along an edge or a beam, at least.
const ALONG: usize = 48;
/// The material of a solid goes on into the next sheet if it does not end within this many
/// thicknesses.
const GOES_ON: f64 = 3.0;
/// Faces lie on each other if the cosine between their normals is above this (about 25°), as for
/// solids.
const PARALLEL: f64 = 0.9;
/// An edge goes through a sheet, and does not run along it, if the sine of the angle between them is
/// above this (30°): it is then not longer inside the sheet than twice the thickness.
const CROSSES: f64 = 0.5;
/// An edge meets the edge of another sheet if it does so along this share of the stretch that touches. Else it stands on the
/// face, as the wall below a lid that is not centred: that ends at the wall here and goes on beyond it there.
const CORNER: f64 = 0.9;
/// Two edges run the same way if the cosine between them is above this (45°).
const SAME_WAY: f64 = 0.7;
/// A beam runs along a sheet if the sine of the angle between them is below this (30°).
const RUNS_ALONG: f64 = 0.5;
/// Elements in a full circle of the meshes that are compared.
const CIRCLE: u32 = 32;
/// Points of the outline of a round cross-section.
const ROUND: usize = 72;

/// One face of a part with its layer of material.
struct Sheet {
    face: FaceId,
    patches: Patches,
    normals: Vec<[V; 6]>,
    /// The material along the normal of the face: from `lo` to `hi` (mm); both 0 for a solid.
    lo: f64,
    hi: f64,
    /// From the face to the calculated middle along the normal (mm).
    middle: f64,
    /// Thickness of the material (mm); 0 for a solid.
    thickness: f64,
    area: f64,
    /// Its thickness is not known yet, so nothing can be said about it.
    unknown: bool,
}

/// A free edge of a shell: the elements of its one sheet along it.
struct Edge {
    id: PartEdgeId,
    /// Place of the sheet in [`Body::sheets`].
    sheet: usize,
    /// (triangle of the sheet, its edge)
    pieces: Vec<(usize, usize)>,
    length: f64,
}

struct Body {
    part: PartId,
    solid: bool,
    sheets: Vec<Sheet>,
    edges: Vec<Edge>,
    /// Pairs of sheets that share an edge.
    connected: BTreeSet<(usize, usize)>,
    /// The whole surface of the solid that the sheets were picked on.
    hull: Option<Patches>,
}

/// A place at the end of a sheet, on its CAD edge.
struct Rim {
    at: V,
    normal: V,
    /// Along the sheet, out of it.
    out: V,
    /// Along the edge.
    along: V,
    /// Length that it stands for (mm).
    length: f64,
}

/// Where a sheet whose edge is inside a solid leaves it: the place of the face in [`Body::sheets`].
#[derive(Clone, Copy, Debug, PartialEq)]
enum Exit {
    /// Into the open, and how deep the edge is below that (mm).
    Out(usize, f64),
    /// Into the next solid, which touches this one there.
    Into(usize),
}

/// (r, s) along the edges of a triangle, from corner to corner.
const EDGE_ENDS: [[[f64; 2]; 2]; 3] = [
    [[0.0, 0.0], [1.0, 0.0]],
    [[1.0, 0.0], [0.0, 1.0]],
    [[0.0, 1.0], [0.0, 0.0]],
];

fn on_edge(edge: usize, t: f64) -> ([f64; 2], [f64; 2]) {
    let [a, b] = EDGE_ENDS[edge];
    let way = [b[0] - a[0], b[1] - a[1]];
    ([a[0] + t * way[0], a[1] + t * way[1]], way)
}

impl Sheet {
    fn normal(&self, foot: &Foot) -> V {
        unit(Patch::between(&self.normals[foot.patch], foot.rs)).unwrap_or_default()
    }

    /// Where the layer is nearest to `q`: the foot on the face, its normal, the height of `q` above
    /// the face and how far it is beside it.
    fn layer(&self, q: V, reach: f64) -> Option<(Foot, V, f64, f64)> {
        let deep = self.lo.abs().max(self.hi.abs());
        let foot = self.patches.nearest(q, deep + reach)?;
        let n = self.normal(&foot);
        let d = sub(q, foot.at);
        let h = dot(d, n);
        Some((foot, n, h, norm(sub(d, scale(n, h)))))
    }

    /// The gap between `q` and the material of the layer (0 inside it), if not above `limit`.
    /// `deep`: how far inside a solid counts as at its face.
    fn gap(&self, q: V, limit: f64, deep: f64) -> Option<f64> {
        let (_, _, h, beside) = self.layer(q, limit + deep)?;
        let gap = (self.lo - deep - h).max(h - self.hi).max(beside).max(0.0);
        (gap <= limit).then_some(gap)
    }

    /// The calculated middle nearest to a point, and whether that is at the border.
    fn middle_near(&self, q: V) -> Option<(V, Foot)> {
        let foot = self.patches.nearest(q, f64::INFINITY)?;
        Some((add(foot.at, scale(self.normal(&foot), self.middle)), foot))
    }
}

impl Edge {
    /// Places all along the edge.
    fn rim(&self, sheet: &Sheet) -> Vec<Rim> {
        let each = ALONG.div_ceil(self.pieces.len().max(1));
        let mut out = Vec::new();
        for (patch, edge) in &self.pieces {
            let p = &sheet.patches.list[*patch];
            for i in 0..each {
                let (rs, way) = on_edge(*edge, (i as f64 + 0.5) / each as f64);
                let (at, [a, b]) = p.point(rs);
                let along: V = std::array::from_fn(|c| way[0] * a[c] + way[1] * b[c]);
                let foot = Foot {
                    patch: *patch,
                    rs,
                    at,
                    distance: 0.0,
                };
                let normal = sheet.normal(&foot);
                let (Some(mut way_out), Some(run)) = (unit(cross(along, normal)), unit(along))
                else {
                    continue;
                };
                // Away from the corner opposite.
                if dot(way_out, sub(p.at[(*edge + 2) % 3], at)) > 0.0 {
                    way_out = scale(way_out, -1.0);
                }
                out.push(Rim {
                    at,
                    normal,
                    out: way_out,
                    along: run,
                    length: norm(along) / each as f64,
                });
            }
        }
        out
    }
}

fn settings(size: f64, least: Option<f64>) -> MeshSettings {
    MeshSettings {
        element: ElementOrder::Quadratic,
        size: MeshSize::Value { size },
        min_size: least,
        curvature: Some(CIRCLE),
        controls: Vec::new(),
        adaptive: None,
        draft_shells: false,
    }
}

/// The size of a part, from the facts of its faces.
fn size_of(part: &Part) -> f64 {
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    let points = (part.edges.iter())
        .flat_map(|e| [e.start, e.end, e.midpoint])
        .chain(part.faces.iter().map(|f| f.centroid));
    for p in points {
        let p = p.to_array();
        for c in 0..3 {
            lo[c] = lo[c].min(p[c]);
            hi[c] = hi[c].max(p[c]);
        }
    }
    let area: f64 = part.faces.iter().map(|f| f.area).sum();
    // A part without edges, or with one point only, still has faces.
    let by_points = if lo[0] <= hi[0] {
        norm(sub(hi, lo))
    } else {
        0.0
    };
    by_points.max(area.sqrt()).max(1e-3)
}

/// The diagonal of the box around the parts and frames of a study (mm).
pub(crate) fn diagonal(project: &Project, study: &Study) -> f64 {
    let mut points: Vec<V> = Vec::new();
    for part in study.parts().into_iter().filter_map(|id| project.part(id)) {
        points.extend(
            (part.edges.iter()).flat_map(|e| [e.start, e.end, e.midpoint].map(|p| p.to_array())),
        );
        points.extend(part.faces.iter().map(|f| f.centroid.to_array()));
    }
    for f in study.frames().iter().filter_map(|id| project.frame(*id)) {
        points.extend(f.points.iter().map(|p| p.position.to_array()));
    }
    let (lo, hi) = box_of(&points);
    if points.is_empty() {
        0.0
    } else {
        norm(sub(hi, lo))
    }
}

/// The surface of a solid as sheets without thickness, its outside up.
fn skin(part: &Part) -> Result<FeMesh, MeshError> {
    let mut copy = part.clone();
    let size = size_of(part);
    let mut faces: Vec<ShellFace> = part.faces.iter().map(|f| ShellFace::new(f.id)).collect();
    for f in &mut faces {
        f.typed = Some(1e-6 * size);
    }
    copy.shell = Some(Shell {
        source: ShellSource::SolidFaces,
        faces,
        edges: Vec::new(),
    });
    let settings = settings(size / 8.0, Some(size / 1000.0));
    mesh_shell(&copy, &settings, None, &RunControl::new())
}

fn patch_of(mesh: &FeMesh, e: usize) -> Option<Patch> {
    let nodes: Vec<V> = (mesh.shells.nodes_of(e).iter())
        .map(|n| mesh.nodes[*n])
        .collect();
    Patch::new(&nodes)
}

fn six_normals(mesh: &FeMesh, e: usize) -> [V; 6] {
    let n = mesh.shells.normals_of(e);
    std::array::from_fn(|i| n.get(i).copied().unwrap_or(n[0]))
}

impl Body {
    fn read(part: &Part) -> Result<Self, MeshError> {
        let bad = || MeshError::Gmsh("the mesh of a part for its joints is not complete".into());
        let shell = part.shell.as_ref();
        let mesh = match shell {
            None => skin(part)?,
            Some(_) => {
                let settings = settings(size_of(part) / 8.0, None);
                // A face without a thickness gets one that changes nothing.
                let mut copy = part.clone();
                for f in copy.shell.iter_mut().flat_map(|s| &mut s.faces) {
                    if f.thickness().is_none() {
                        f.typed = Some(1e-6 * size_of(part));
                    }
                }
                mesh_shell(&copy, &settings, None, &RunControl::new())?
            }
        };
        let hull = match shell.map(|s| s.source) {
            Some(ShellSource::SolidFaces) => {
                let skin = skin(part)?;
                let all = (0..skin.shells.tris.len()).map(|e| patch_of(&skin, e));
                Some(Patches::new(all.collect::<Option<_>>().ok_or_else(bad)?))
            }
            _ => None,
        };
        let mut sheets = Vec::new();
        // For every element its sheet and place there.
        let mut place = vec![(0, 0); mesh.shells.tris.len()];
        for f in &mesh.shells.faces {
            let mut list = Vec::new();
            let mut normals = Vec::new();
            for e in f.elements.clone() {
                place[e] = (sheets.len(), list.len());
                list.push(patch_of(&mesh, e).ok_or_else(bad)?);
                normals.push(six_normals(&mesh, e));
            }
            let face = mesh.cad_face(f.face).1;
            let (thickness, middle) = match shell {
                None => (0.0, 0.0),
                Some(s) => {
                    let measured = s.face(face).and_then(|x| x.measured);
                    (
                        measured.unwrap_or(f.thickness),
                        f.position.middle_offset(f.thickness),
                    )
                }
            };
            let centre = f.position.middle_offset(thickness);
            let known = |s: &Shell| s.face(face).is_some_and(|x| x.thickness().is_some());
            let area = (part.faces.iter().find(|x| x.id == face)).map_or(0.0, |x| x.area);
            sheets.push(Sheet {
                face,
                patches: Patches::new(list),
                normals,
                lo: centre - thickness / 2.0,
                hi: centre + thickness / 2.0,
                middle,
                thickness,
                area,
                unknown: !shell.is_none_or(known),
            });
        }
        // The elements at every edge of the mesh.
        let mut at: BTreeMap<[usize; 2], Vec<(usize, usize)>> = BTreeMap::new();
        for (e, t) in mesh.shells.tris.iter().enumerate() {
            for k in 0..3 {
                let (a, b) = (t[k], t[(k + 1) % 3]);
                at.entry([a.min(b), a.max(b)]).or_default().push((e, k));
            }
        }
        let mut edges = Vec::new();
        let mut connected = BTreeSet::new();
        for (key, lines) in &mesh.edge_lines {
            let there: Vec<&Vec<(usize, usize)>> = (lines.iter())
                .filter_map(|[a, b]| at.get(&[*a.min(b), *a.max(b)]))
                .collect();
            for list in &there {
                for (e, _) in list.iter() {
                    for (g, _) in list.iter() {
                        connected.insert((place[*e].0, place[*g].0));
                    }
                }
            }
            if shell.is_none() || there.iter().any(|x| x.len() != 1) || there.is_empty() {
                continue;
            }
            let pieces: Vec<(usize, usize)> =
                there.iter().map(|x| (place[x[0].0].1, x[0].1)).collect();
            let sheet = place[there[0][0].0].0;
            let mut edge = Edge {
                id: mesh.cad_edge(*key).1,
                sheet,
                pieces,
                length: 0.0,
            };
            edge.length = edge.rim(&sheets[sheet]).iter().map(|r| r.length).sum();
            edges.push(edge);
        }
        Ok(Self {
            part: part.id,
            solid: shell.is_none(),
            sheets,
            edges,
            connected,
            hull,
        })
    }

    fn sheet(&self, face: FaceId) -> Option<usize> {
        self.sheets.iter().position(|s| s.face == face)
    }

    fn edge(&self, id: PartEdgeId) -> Option<&Edge> {
        self.edges.iter().find(|e| e.id == id)
    }
}

/// What was measured on a stretch.
#[derive(Clone, Copy, Default)]
struct Seen {
    /// Length or area.
    amount: f64,
    gap: f64,
    distance: f64,
}

impl Seen {
    fn add(&mut self, other: Seen) {
        self.amount += other.amount;
        self.gap = self.gap.max(other.gap);
        self.distance = self.distance.max(other.distance);
    }

    fn facts(&self, along: bool) -> JointFacts {
        JointFacts {
            area: if along { 0.0 } else { self.amount },
            gap: self.gap,
            overlap: 0.0,
            length: along.then_some(self.amount),
            distance: Some(self.distance),
        }
    }
}

/// The search in one study.
pub(crate) struct Search<'a> {
    project: &'a Project,
    study: &'a Study,
    /// The gap that counts as touching, and the least width of a contact.
    limit: f64,
    strip: f64,
    bodies: Vec<Body>,
    frames: Vec<&'a BeamFrame>,
}

/// One pick of a joint, to find its own gap limit.
#[derive(Clone, Copy, PartialEq)]
enum Pick {
    Face(PartId, FaceId),
    Edge(PartId, PartEdgeId),
}

fn picks(t: &Target, p: Pick) -> bool {
    match (t, p) {
        (Target::Faces { part, faces }, Pick::Face(on, f)) => *part == on && faces.contains(&f),
        (Target::PartEdges { part, edges }, Pick::Edge(on, e)) => *part == on && edges.contains(&e),
        _ => false,
    }
}

/// The parts whose joints this module finds, meshed: every part of a study with shells or frames.
fn bodies(project: &Project, study: &Study) -> Result<Vec<Body>, MeshError> {
    (study.parts().into_iter())
        .filter_map(|id| project.part(id))
        .map(|part| {
            Body::read(part).map_err(|e| match e {
                MeshError::Input(why) => MeshError::Input(why),
                e => MeshError::Input(format!("Part '{}': {e}", part.name)),
            })
        })
        .collect()
}

impl<'a> Search<'a> {
    /// `limit`: the study's gap limit; `strip`: the limit at the start
    /// ([`simplesim_core::assembly::default_gap_limit`]).
    pub fn new(
        project: &'a Project,
        study: &'a Study,
        limit: f64,
        strip: f64,
    ) -> Result<Self, MeshError> {
        Ok(Self {
            project,
            study,
            limit,
            strip,
            bodies: bodies(project, study)?,
            frames: (study.frames().iter())
                .filter_map(|id| project.frame(*id))
                .collect(),
        })
    }

    /// The gap limit for two picks: that of a joint that has both, else the study's.
    fn limit_for(&self, a: Pick, b: Pick) -> f64 {
        let own = (self.study.active_joints())
            .filter(|j| picks(&j.a, a) && picks(&j.b, b) || picks(&j.a, b) && picks(&j.b, a))
            .filter_map(|j| j.gap_limit);
        own.reduce(f64::max).unwrap_or(self.limit)
    }

    /// Room for the triangles, which are not exactly on curved faces.
    fn room(&self) -> f64 {
        0.1 * self.strip
    }

    /// Where the end of a sheet of body `a` at `rim` touches the sheet `on` of body `b`.
    fn end_touches(
        &self,
        (a, own): (&Body, &Sheet),
        rim: &Rim,
        (b, on): (&Body, &Sheet),
        limit: f64,
    ) -> Option<Seen> {
        let limit = limit + self.room();
        let deep = if b.solid { own.thickness } else { 0.0 };
        let mut best: Option<f64> = None;
        let mut offer = |gap: Option<f64>| {
            if let Some(g) = gap {
                best = Some(best.map_or(g, |x| x.min(g)));
            }
        };
        for i in 0..DEPTHS {
            let z = own.lo + (own.hi - own.lo) * (i as f64 + 0.5) / DEPTHS as f64;
            let p = add(rim.at, scale(rim.normal, z));
            let Some(hull) = &a.hull else {
                offer(on.gap(p, limit, deep));
                continue;
            };
            // Where the solid ends, from a place well inside the sheet.
            let inside = 1.5 * own.thickness;
            let from = sub(p, scale(rim.out, inside));
            let far = inside + GOES_ON * own.thickness;
            let end = hull.first_crossing(from, rim.out, far).map(|x| x.0);
            if let Some(end) = end {
                offer(on.gap(add(from, scale(rim.out, end)), limit, deep));
            }
            if a.part == b.part {
                // The material goes on into the other sheet.
                let step = on.thickness.min(own.thickness) / 4.0;
                let until = end.unwrap_or(far);
                let count = (until / step).ceil() as usize;
                let hit = (0..=count).any(|k| {
                    let s = (k as f64 * step).min(until);
                    // Not back in its own layer, where another sheet may cross it.
                    s >= inside - step
                        && on
                            .gap(add(from, scale(rim.out, s)), self.room(), 0.0)
                            .is_some()
                });
                offer(hit.then_some(0.0));
            }
        }
        let gap = best?;
        let middle = add(rim.at, scale(rim.normal, own.middle));
        let (other, _) = on.middle_near(middle)?;
        Some(Seen {
            amount: rim.length,
            gap: if gap > self.room() { gap } else { 0.0 },
            distance: norm(sub(middle, other)),
        })
    }

    /// The nearest face of a solid along the line from `from`, how far that is, and its normal there. Not a side of the
    /// solid that `from` just lies on.
    fn next_face(&self, b: &Body, from: V, into: V, far: f64) -> Option<(usize, f64, V)> {
        let room = self.room();
        let hits = b.sheets.iter().enumerate().filter_map(|(i, s)| {
            let (depth, _) = s.patches.first_crossing(from, into, far)?;
            let at = add(from, scale(into, depth));
            let normal = s.normal(&s.patches.nearest(at, room)?);
            (depth > 2.0 * room || dot(normal, into) > 0.0).then_some((i, depth, normal))
        });
        hits.min_by(|x, y| x.1.total_cmp(&y.1))
    }

    /// For every place of [`Edge::rim`] of an edge that ends inside material: what becomes of its sheet at the solid `b`,
    /// see the module notes. Nothing where the edge is outside, or the sheet ends inside too.
    fn comes_out(&self, a: &Body, edge: &Edge, b: &Body) -> Vec<Option<Exit>> {
        if !b.solid {
            return Vec::new();
        }
        let own = &a.sheets[edge.sheet];
        let far = own
            .patches
            .bounds()
            .map_or(0.0, |(lo, hi)| norm(sub(hi, lo)));
        let room = self.room();
        let solids = || self.bodies.iter().filter(|s| s.solid);
        let one = |rim: Rim| {
            let into = scale(rim.out, -1.0);
            let from = add(
                add(rim.at, scale(rim.normal, own.middle)),
                scale(into, -room),
            );
            // From inside to outside of a solid.
            let leaves = |s: &Body, by: f64| {
                let from = add(from, scale(into, by));
                (self.next_face(s, from, into, far)).filter(|(.., normal)| dot(*normal, into) > 0.0)
            };
            for start in solids().filter(|s| leaves(s, 0.0).is_some()) {
                // Through the solids that touch each other there, one after the other.
                let mut seen = vec![start.part];
                let (mut last, mut by) = (start, 0.0);
                let (face, depth, normal) = loop {
                    let Some((face, depth, normal)) = leaves(last, by) else {
                        break None;
                    };
                    let next = by + depth + self.limit + 2.0 * room;
                    let more = |s: &&Body| !seen.contains(&s.part) && leaves(s, next).is_some();
                    let Some(more) = solids().find(more) else {
                        break Some((face, by + depth, normal));
                    };
                    if last.part == b.part {
                        return Some(Exit::Into(face));
                    }
                    seen.push(more.part);
                    (last, by) = (more, next);
                }?;
                if last.part != b.part {
                    continue;
                }
                let at = add(from, scale(into, depth));
                // The sheet goes on there.
                let beyond = add(at, scale(into, own.thickness));
                let beyond = add(beyond, scale(rim.normal, -own.middle));
                let goes_on = || own.patches.nearest(beyond, 0.2 * own.thickness).is_some();
                return (dot(normal, into) > CROSSES && goes_on())
                    .then_some(Exit::Out(face, (depth - room).max(0.0)));
            }
            None
        };
        edge.rim(own).into_iter().map(one).collect()
    }

    /// The stretch of a free edge that touches a sheet, and the free edges of that sheet that it
    /// runs along there (when it does so along nearly all of the stretch). `through`: only the places where
    /// the edge goes through the sheet or only those where it runs along it; all if `None`.
    fn seam(
        &self,
        (a, edge): (&Body, &Edge),
        (b, on): (&Body, usize),
        limit: f64,
        through: Option<bool>,
        comes_out: &[Option<Exit>],
    ) -> Option<(Seen, Vec<PartEdgeId>)> {
        let own = &a.sheets[edge.sheet];
        let other = &b.sheets[on];
        let mut out = Seen::default();
        let mut at_edge: BTreeMap<PartEdgeId, f64> = BTreeMap::new();
        for (i, rim) in edge.rim(own).into_iter().enumerate() {
            match comes_out.get(i).copied().flatten() {
                // Inside the solid. It is joined where it comes out and nowhere else.
                Some(Exit::Out(face, depth)) => {
                    if face == on && through != Some(true) {
                        out.add(Seen {
                            amount: rim.length,
                            gap: 0.0,
                            distance: depth,
                        });
                    }
                    continue;
                }
                Some(Exit::Into(face)) if face == on => continue,
                _ => {}
            }
            let Some(seen) = self.end_touches((a, own), &rim, (b, other), limit) else {
                continue;
            };
            let middle = add(rim.at, scale(rim.normal, own.middle));
            let Some((_, foot)) = other.middle_near(middle) else {
                continue;
            };
            let normal = other.normal(&foot);
            // Not to the side of a solid that is behind the end of the sheet.
            if b.solid && dot(rim.out, normal) > CROSSES {
                continue;
            }
            let crosses = dot(rim.along, normal).abs() > CROSSES;
            if through.is_some_and(|t| t != crosses) {
                continue;
            }
            out.add(seen);
            // Beside which free edge of the other sheet, if any.
            for e in b.edges.iter().filter(|e| e.sheet == on) {
                let near = e.pieces.iter().any(|(patch, k)| {
                    let line = [on_edge(*k, 0.0).0, on_edge(*k, 1.0).0];
                    let patch = &other.patches.list[*patch];
                    // An edge is not farther than twice its length from its own ends.
                    let [p, q] = [patch.at[*k], patch.at[(*k + 1) % 3]];
                    let size = norm(sub(p, q)) + limit;
                    let way = unit(sub(q, p)).unwrap_or_default();
                    norm(sub(foot.at, p)) <= 2.0 * size
                        && dot(way, rim.along).abs() > SAME_WAY
                        && nearest_on(patch, line, foot.at) <= limit + self.room()
                });
                if near {
                    *at_edge.entry(e.id).or_default() += rim.length;
                }
            }
        }
        if out.amount <= 0.0 {
            return None;
        }
        let met: f64 = at_edge.values().sum();
        let edges = if met >= CORNER * out.amount {
            let least = 0.05 * out.amount;
            (at_edge.into_iter().filter(|(_, l)| *l > least))
                .map(|(e, _)| e)
                .collect()
        } else {
            Vec::new()
        };
        Some((out, edges))
    }

    /// Whether two layers touch at a point `x` of the first with the normal `n`: the gap and the
    /// distance of the middles. A face of a solid counts as a layer as deep as the other one is
    /// thick, for a sheet that is drawn on it; the sheet must not go deeper than that.
    fn layers_touch(
        &self,
        (x, n): (V, V),
        (a, own): (&Body, &Sheet),
        (b, on): (&Body, &Sheet),
        limit: f64,
    ) -> Option<Seen> {
        let limit = limit + self.room();
        let deep = |solid: bool, other: &Sheet| if solid { other.thickness } else { 0.0 };
        let (own_lo, on_lo) = (own.lo - deep(a.solid, on), on.lo - deep(b.solid, own));
        let reach = limit + own_lo.abs().max(own.hi.abs());
        let (_, m, h, beside) = on.layer(x, reach)?;
        let c = dot(n, m);
        if c.abs() < PARALLEL || beside > limit {
            return None;
        }
        let c = c.signum();
        let (p, q) = (h + c * own_lo, h + c * own.hi);
        let (lo, hi) = (p.min(q), p.max(q));
        let gap = (lo - on.hi).max(on_lo - hi).max(0.0);
        // The bottom of the layer in the solid, and the sheet against it.
        let too_deep = b.solid && lo < on_lo - limit
            || a.solid
                && (if c > 0.0 {
                    on.lo < p - limit
                } else {
                    on.hi > p + limit
                });
        if gap > limit || too_deep {
            return None;
        }
        Some(Seen {
            amount: 0.0,
            gap: if gap > self.room() { gap } else { 0.0 },
            distance: (h + c * own.middle - on.middle).abs(),
        })
    }

    /// The area where two sheets lie on each other.
    fn lap(&self, (a, x): (&Body, usize), (b, y): (&Body, usize), limit: f64) -> Option<Seen> {
        // Over the smaller one.
        let (sx, sy) = (&a.sheets[x], &b.sheets[y]);
        let ((body, own), (other, on)) = if sx.area <= sy.area {
            ((a, sx), (b, sy))
        } else {
            ((b, sy), (a, sx))
        };
        let (lo, hi) = own.patches.bounds()?;
        let size = norm(sub(hi, lo));
        let coarse = size / 40.0;
        let thick = own.thickness.max(on.thickness);
        let fine = (thick / 2.0).max(size / 400.0).min(coarse);
        let deep = 2.0 * (own.thickness + on.thickness);
        let mut out = Seen::default();
        for (i, patch) in own.patches.list.iter().enumerate() {
            let look = |rs: [f64; 2]| {
                let at = patch.point(rs).0;
                let n = unit(Patch::between(&own.normals[i], rs)).unwrap_or_default();
                self.layers_touch((at, n), (body, own), (other, on), limit)
            };
            let mut open = vec![[[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]]];
            while let Some([p, q, r]) = open.pop() {
                let mean = |a: [f64; 2], b: [f64; 2]| [0.5 * (a[0] + b[0]), 0.5 * (a[1] + b[1])];
                let c = [(p[0] + q[0] + r[0]) / 3.0, (p[1] + q[1] + r[1]) / 3.0];
                let (centre, [du, dv]) = patch.point(c);
                let far = [p, q, r]
                    .map(|k| norm(sub(patch.point(k).0, centre)))
                    .into_iter()
                    .fold(0.0, f64::max);
                if on
                    .patches
                    .nearest(centre, 1.1 * far + deep + limit + self.room())
                    .is_none()
                {
                    continue;
                }
                let middles = [mean(p, q), mean(q, r), mean(r, p)];
                let split = |open: &mut Vec<[[f64; 2]; 3]>| {
                    let [u, v, w] = middles;
                    open.extend([[p, u, w], [u, q, v], [w, v, r], [u, v, w]]);
                };
                if far > coarse {
                    split(&mut open);
                    continue;
                }
                let here = look(c);
                if far > fine {
                    // Places a little inside, so that a border along a side does not count.
                    let inside = |k: [f64; 2]| mean(mean(k, c), k);
                    let all = [p, q, r].into_iter().chain(middles).map(inside);
                    if all.into_iter().any(|k| look(k).is_some() != here.is_some()) {
                        split(&mut open);
                        continue;
                    }
                }
                if let Some(mut seen) = here {
                    let part = (q[0] - p[0]) * (r[1] - p[1]) - (q[1] - p[1]) * (r[0] - p[0]);
                    seen.amount = 0.5 * part.abs() * norm(cross(du, dv));
                    out.add(seen);
                }
            }
        }
        (out.amount > 0.0).then_some(out)
    }

    fn body(&self, part: PartId) -> Option<&Body> {
        self.bodies.iter().find(|b| b.part == part)
    }

    /// Everything that touches: faces on faces of two parts, and the rest.
    pub fn found(&self) -> (Vec<FoundJoint>, Vec<FoundSheetJoint>) {
        let mut pairs = Vec::new();
        let mut sheets = Vec::new();
        // Sheets that lie on each other: their edges are then no joints.
        let mut laps: BTreeSet<(PartId, FaceId, PartId, FaceId)> = BTreeSet::new();
        for (i, a) in self.bodies.iter().enumerate() {
            for b in &self.bodies[i..] {
                if a.solid && b.solid {
                    continue;
                }
                self.laps_of(a, b, &mut laps, &mut pairs, &mut sheets);
            }
        }
        self.seams(&laps, &mut sheets);
        for f in &self.frames {
            self.beams_of(f, &mut sheets);
        }
        (pairs, sheets)
    }

    fn laps_of(
        &self,
        a: &Body,
        b: &Body,
        laps: &mut BTreeSet<(PartId, FaceId, PartId, FaceId)>,
        pairs: &mut Vec<FoundJoint>,
        sheets: &mut Vec<FoundSheetJoint>,
    ) {
        let same = a.part == b.part;
        let mut all = Seen::default();
        let (mut on_a, mut on_b): (Vec<FaceId>, Vec<FaceId>) = Default::default();
        for (x, sx) in a.sheets.iter().enumerate() {
            for (y, sy) in b.sheets.iter().enumerate() {
                if sx.unknown || sy.unknown || same && (y <= x || a.connected.contains(&(x, y))) {
                    continue;
                }
                let limit =
                    self.limit_for(Pick::Face(a.part, sx.face), Pick::Face(b.part, sy.face));
                let grow = limit + sx.thickness + sy.thickness;
                if !near(sx.patches.bounds(), sy.patches.bounds(), grow) {
                    continue;
                }
                let Some(seen) = self.lap((a, x), (b, y), limit) else {
                    continue;
                };
                if seen.amount <= self.strip * seen.amount.sqrt() {
                    continue;
                }
                // The two sides of one wall, both picked.
                let thin = sx.thickness.min(sy.thickness);
                if same && a.hull.is_some() && seen.distance < 0.5 * thin {
                    continue;
                }
                laps.insert((a.part, sx.face, b.part, sy.face));
                laps.insert((b.part, sy.face, a.part, sx.face));
                if same {
                    sheets.push(FoundSheetJoint {
                        a: faces(a.part, vec![sx.face]),
                        b: faces(b.part, vec![sy.face]),
                        facts: seen.facts(false),
                    });
                    continue;
                }
                all.add(seen);
                for (list, id) in [(&mut on_a, sx.face), (&mut on_b, sy.face)] {
                    if !list.contains(&id) {
                        list.push(id);
                    }
                }
            }
        }
        if !on_a.is_empty() {
            pairs.push(FoundJoint {
                a: a.part,
                a_faces: on_a,
                b: b.part,
                b_faces: on_b,
                facts: all.facts(false),
            });
        }
    }

    /// The joints at free edges.
    fn seams(
        &self,
        laps: &BTreeSet<(PartId, FaceId, PartId, FaceId)>,
        out: &mut Vec<FoundSheetJoint>,
    ) {
        // Of every edge the faces of another part that it touches, or the edges it meets.
        let mut on_faces: Vec<Seam> = Vec::new();
        let mut on_edges: Vec<Seam> = Vec::new();
        // Edges that go through a sheet, see the module notes.
        let mut through: Vec<Seam> = Vec::new();
        // Those of them that touch with less than half of their length.
        let mut short: BTreeSet<(PartId, PartEdgeId)> = BTreeSet::new();
        // Sheets that go on from this solid into the next one, see `Exit::Into`.
        let mut passes: BTreeSet<(PartId, FaceId, PartId)> = BTreeSet::new();
        for a in self.bodies.iter().filter(|b| !b.solid) {
            for edge in &a.edges {
                let own = &a.sheets[edge.sheet];
                let ends = edge_box(edge, own);
                for b in &self.bodies {
                    let same = a.part == b.part;
                    let out_of = self.comes_out(a, edge, b);
                    if (out_of.iter().flatten()).any(|x| matches!(x, Exit::Into(_))) {
                        passes.insert((a.part, own.face, b.part));
                    }
                    let mut faces: Vec<(FaceId, Seen)> = Vec::new();
                    for (y, on) in b.sheets.iter().enumerate() {
                        if own.unknown
                            || on.unknown
                            || same && (y == edge.sheet || a.connected.contains(&(edge.sheet, y)))
                            || laps.contains(&(a.part, own.face, b.part, on.face))
                        {
                            continue;
                        }
                        let me = Pick::Edge(a.part, edge.id);
                        let mut limit = self.limit_for(me, Pick::Face(b.part, on.face));
                        for e in b.edges.iter().filter(|e| e.sheet == y) {
                            limit = limit.max(self.limit_for(me, Pick::Edge(b.part, e.id)));
                        }
                        let reach = (1.0 + GOES_ON) * own.thickness + on.thickness + limit;
                        let here = (out_of.iter().flatten())
                            .any(|x| matches!(x, Exit::Out(f, _) if *f == y));
                        if !here && !near(ends, on.patches.bounds(), reach) {
                            continue;
                        }
                        let seam =
                            |through| self.seam((a, edge), (b, y), limit, Some(through), &out_of);
                        let least = own.thickness.max(on.thickness).max(self.strip);
                        // Else it is only the corner of a sheet beside another one.
                        let enough = |s: &Seen| s.amount > least.min(0.9 * edge.length);
                        let Some((seen, met)) = seam(false).filter(|s| enough(&s.0)) else {
                            let half = |s: &Seen| s.amount > 0.5 * edge.length;
                            let some = |s: &Seen| half(s) || enough(s);
                            if let Some((seen, _)) = seam(true).filter(|s| some(&s.0)) {
                                if !half(&seen) {
                                    short.insert((a.part, edge.id));
                                }
                                let here = |s: &&mut Seam| {
                                    (s.part, s.edge, s.other) == (a.part, edge.id, b.part)
                                };
                                match through.last_mut().filter(here) {
                                    // Two faces side by side, at the same place.
                                    Some(s) => s.faces.push(on.face),
                                    None => through.push(Seam {
                                        part: a.part,
                                        edge: edge.id,
                                        owner: own.face,
                                        other: b.part,
                                        faces: vec![on.face],
                                        edges: Vec::new(),
                                        seen,
                                    }),
                                }
                            }
                            continue;
                        };
                        if met.is_empty() {
                            faces.push((on.face, seen));
                        } else {
                            on_edges.push(Seam {
                                part: a.part,
                                edge: edge.id,
                                owner: own.face,
                                other: b.part,
                                faces: vec![on.face],
                                edges: met,
                                seen,
                            });
                        }
                    }
                    if !faces.is_empty() {
                        let mut seen = Seen::default();
                        faces.iter().for_each(|f| seen.add(f.1));
                        on_faces.push(Seam {
                            part: a.part,
                            edge: edge.id,
                            owner: own.face,
                            other: b.part,
                            faces: faces.into_iter().map(|f| f.0).collect(),
                            edges: Vec::new(),
                            seen,
                        });
                    }
                }
            }
        }
        // Not where the same two sheets, or this edge and the part, are joined along an edge, nor where the sheet is
        // joined to the next solid instead.
        let joined = |a: &Seam| {
            (on_faces.iter().chain(&on_edges)).any(|s| {
                let of = |s: &Seam, part, face| s.part == part && s.owner == face;
                let on = |s: &Seam, part, face| s.other == part && s.faces.contains(&face);
                let edge = (s.part, s.edge, s.other) == (a.part, a.edge, a.other);
                edge || (a.faces.iter()).any(|f| {
                    of(s, a.part, a.owner) && on(s, a.other, *f)
                        || of(s, a.other, *f) && on(s, a.part, a.owner)
                })
            })
        };
        let groups = self.groups(laps, on_faces.iter().chain(&on_edges));
        let group = |part: PartId, face: FaceId| groups.get(&(part, face));
        through.retain(|s| {
            let own = group(s.part, s.owner);
            let held = || s.faces.iter().any(|f| group(s.other, *f) == own);
            let passes = passes.contains(&(s.part, s.owner, s.other));
            !passes && !joined(s) && !(short.contains(&(s.part, s.edge)) && held())
        });
        on_faces.extend(through);
        // Two edges find each other twice.
        let mut kept: Vec<Seam> = Vec::new();
        for s in on_edges {
            let twin = |k: &Seam| {
                k.part == s.other
                    && k.other == s.part
                    && s.edges.contains(&k.edge)
                    && k.edges.contains(&s.edge)
            };
            match kept.iter_mut().find(|k| twin(k)) {
                Some(k) if self.joins_more(&s, k) => *k = s,
                Some(_) => {}
                None => kept.push(s),
            }
        }
        // A corner where each sheet ends on the face of the other is one joint: the one that joins more, or the
        // closer one.
        let across = |a: &Seam, b: &Seam| {
            a.part == b.other
                && a.other == b.part
                && a.faces.contains(&b.owner)
                && b.faces.contains(&a.owner)
                && self.same_place(a, b)
        };
        kept.retain(|t| {
            !(on_faces.iter()).any(|s| {
                t.part == s.other && s.part == t.other && across(s, t) && self.joins_more(s, t)
            })
        });
        let drop: Vec<bool> = (on_faces.iter().enumerate())
            .map(|(i, s)| {
                (on_faces.iter().enumerate()).any(|(j, t)| {
                    let closer = (t.seen.distance, j) < (s.seen.distance, i);
                    let better = self.joins_more(t, s) || closer && !self.joins_more(s, t);
                    i != j && better && across(s, t)
                }) || kept
                    .iter()
                    .any(|t| t.part == s.other && s.part == t.other && across(s, t))
            })
            .collect();
        let mut drop = drop.into_iter();
        on_faces.retain(|_| !drop.next().unwrap_or(false));
        // One joint for all edges of a sheet on the same faces at the same distance.
        let alike = |a: &Seam, b: &Seam| {
            (a.part, a.owner, a.other) == (b.part, b.owner, b.other)
                && a.faces == b.faces
                && a.edges.is_empty() == b.edges.is_empty()
                && (a.seen.distance - b.seen.distance).abs()
                    <= self.strip + 0.05 * a.seen.distance.max(b.seen.distance)
        };
        let mut joints: Vec<(Seam, Vec<PartEdgeId>)> = Vec::new();
        for s in on_faces.into_iter().chain(kept) {
            match joints.iter_mut().find(|(j, _)| alike(j, &s)) {
                Some((j, edges)) => {
                    j.seen.add(s.seen);
                    edges.push(s.edge);
                    for e in s.edges {
                        if !j.edges.contains(&e) {
                            j.edges.push(e);
                        }
                    }
                }
                None => {
                    let edge = s.edge;
                    joints.push((s, vec![edge]));
                }
            }
        }
        out.extend(joints.into_iter().map(|(s, edges)| FoundSheetJoint {
            a: Target::PartEdges {
                part: s.part,
                edges,
            },
            b: if s.edges.is_empty() {
                faces(s.other, s.faces)
            } else {
                Target::PartEdges {
                    part: s.other,
                    edges: s.edges,
                }
            },
            facts: s.seen.facts(true),
        }));
    }

    /// Which sheets and solids are connected, by their meshes and by these joints: for every face the number of its
    /// group.
    fn groups<'s>(
        &self,
        laps: &BTreeSet<(PartId, FaceId, PartId, FaceId)>,
        seams: impl Iterator<Item = &'s Seam>,
    ) -> BTreeMap<(PartId, FaceId), usize> {
        let mut out = BTreeMap::new();
        let mut links: Vec<[(PartId, FaceId); 2]> = Vec::new();
        for b in &self.bodies {
            for s in &b.sheets {
                let number = out.len();
                out.insert((b.part, s.face), number);
            }
            if b.solid {
                let faces = b.sheets.windows(2);
                links.extend(faces.map(|w| [0, 1].map(|k| (b.part, w[k].face))));
            }
            let pairs = b.connected.iter();
            links.extend(pairs.map(|(x, y)| [*x, *y].map(|k| (b.part, b.sheets[k].face))));
        }
        links.extend(laps.iter().map(|(p, f, q, g)| [(*p, *f), (*q, *g)]));
        for s in seams {
            links.extend((s.faces.iter()).map(|f| [(s.part, s.owner), (s.other, *f)]));
        }
        for [a, b] in links {
            let (Some(&x), Some(&y)) = (out.get(&a), out.get(&b)) else {
                continue;
            };
            if x != y {
                out.values_mut().filter(|v| **v == y).for_each(|v| *v = x);
            }
        }
        out
    }

    /// Whether the edge of `a` is joined on clearly more than that of `b`, for two ways to see the same place: by more than
    /// a tenth in length, or about the same length but a larger share of the edge, if that of `b` is not nearly all of it:
    /// the rim of a square lid goes on a little beyond the ends of the walls.
    fn joins_more(&self, a: &Seam, b: &Seam) -> bool {
        let (x, y) = (a.seen.amount, b.seen.amount);
        if x > 1.1 * y || y > 1.1 * x {
            return x > y;
        }
        let share = |s: &Seam| {
            let edge = self.body(s.part).and_then(|body| body.edge(s.edge));
            s.seen.amount / edge.map_or(f64::INFINITY, |e| e.length)
        };
        share(b) < CORNER && share(a) > share(b) + 0.01
    }

    /// Whether two edges run beside each other, not farther apart than their sheets are thick.
    fn same_place(&self, a: &Seam, b: &Seam) -> bool {
        let points = |s: &Seam| -> Option<(Vec<V>, f64)> {
            let body = self.body(s.part)?;
            let edge = body.edge(s.edge)?;
            let sheet = &body.sheets[edge.sheet];
            let at = edge.rim(sheet).iter().map(|r| r.at).collect();
            Some((at, sheet.thickness))
        };
        let (Some((p, t)), Some((q, u))) = (points(a), points(b)) else {
            return false;
        };
        let close = |x: &&V| q.iter().any(|y| norm(sub(**x, *y)) <= 1.5 * (t + u));
        2 * p.iter().filter(close).count() > p.len()
    }

    // ------------------------------------------------------------------------------- beams

    /// Where a beam touches a sheet at a place of its line. `ends`: the point is an end.
    fn beam_touches(&self, x: V, axes: [V; 3], outline: &[[f64; 2]], on: &Sheet) -> Option<Seen> {
        let limit = self.limit + self.room();
        let far = outline.iter().map(|p| p[0].hypot(p[1])).fold(0.0, f64::max);
        let (foot, n, h, beside) = on.layer(x, far + limit)?;
        let [_, y, z] = axes;
        let reach = |d: V| {
            let (dy, dz) = (dot(d, y), dot(d, z));
            (outline.iter().map(|p| p[0] * dy + p[1] * dz)).fold(f64::NEG_INFINITY, f64::max)
        };
        // Beside the border of the sheet the section must still be over it.
        if beside > limit {
            let d = sub(sub(foot.at, x), scale(n, -h));
            let over = unit(d).map_or(0.0, reach);
            if beside > 0.99 * over {
                return None;
            }
        }
        let (lo, hi) = (h - reach(scale(n, -1.0)), h + reach(n));
        let gap = (lo - on.hi).max(on.lo - hi).max(0.0);
        if gap > limit {
            return None;
        }
        let other = add(foot.at, scale(n, on.middle));
        Some(Seen {
            amount: 0.0,
            gap: if gap > self.room() { gap } else { 0.0 },
            distance: norm(sub(x, other)),
        })
    }

    fn outline_of(&self, frame: &BeamFrame, beam: BeamId) -> Option<Drawn> {
        let b = frame.beam(beam)?;
        let shape = self.project.cross_section(b.section?)?.shape;
        let (p, q) = frame.ends(b)?;
        let axes = frame.axes(b)?.map(|v| v.to_array());
        Some((
            [p.to_array(), q.to_array()],
            axes,
            shape.outline(ROUND).outer,
        ))
    }

    /// The stretch of a beam that lies along a sheet.
    fn beam_along(&self, frame: &BeamFrame, beam: BeamId, on: &Sheet) -> Option<Seen> {
        let ([p, q], axes, outline) = self.outline_of(frame, beam)?;
        let length = norm(sub(q, p));
        let mut out = Seen::default();
        for i in 0..ALONG {
            let x = add(p, scale(sub(q, p), (i as f64 + 0.5) / ALONG as f64));
            let Some(mut seen) = self.beam_touches(x, axes, &outline, on) else {
                continue;
            };
            let (_, n, _, _) = on.layer(x, f64::INFINITY)?;
            if dot(axes[0], n).abs() > RUNS_ALONG {
                continue;
            }
            seen.amount = length / ALONG as f64;
            out.add(seen);
        }
        (out.amount > 0.0).then_some(out)
    }

    fn beams_of(&self, frame: &BeamFrame, out: &mut Vec<FoundSheetJoint>) {
        for b in self.bodies.iter().filter(|b| !b.solid) {
            // Every beam that lies on faces of this part, in groups that are one joint each.
            let mut along: Vec<Vec<Lying>> = Vec::new();
            let mut lying: BTreeSet<BeamPointId> = BTreeSet::new();
            for beam in &frame.beams {
                let Some((ends, _, outline)) = self.outline_of(frame, beam.id) else {
                    continue;
                };
                let far = outline.iter().map(|p| p[0].hypot(p[1])).fold(0.0, f64::max);
                let mut seen = Seen::default();
                let mut on: Vec<FaceId> = Vec::new();
                for sheet in b.sheets.iter().filter(|s| !s.unknown) {
                    let box_ = Some(box_of(&ends));
                    if !near(
                        box_,
                        sheet.patches.bounds(),
                        far + sheet.thickness + self.limit,
                    ) {
                        continue;
                    }
                    if let Some(s) = self.beam_along(frame, beam.id, sheet) {
                        // Two faces side by side do not make the stretch longer than the beam.
                        seen.add(s);
                        on.push(sheet.face);
                    }
                }
                let length = norm(sub(ends[1], ends[0]));
                seen.amount = seen.amount.min(length);
                // Shorter than its section is wide: only an end of it.
                if seen.amount <= far.min(0.5 * length) {
                    continue;
                }
                lying.extend([beam.a, beam.b]);
                // All groups that it is connected to become one, so the order of the beams does not matter.
                let new = Lying {
                    beam: beam.id,
                    ends: [beam.a, beam.b],
                    on,
                    seen,
                };
                let linked =
                    |group: &mut Vec<Lying>| group.iter().any(|x| x.goes_on_in(&new, self.strip));
                let mut group: Vec<Lying> = along.extract_if(.., linked).flatten().collect();
                group.push(new);
                along.push(group);
            }
            for group in &mut along {
                group.sort_by_key(|x| x.beam);
            }
            along.sort_by_key(|group| group.first().map(|x| x.beam));
            for group in along {
                let mut seen = Seen::default();
                group.iter().for_each(|x| seen.add(x.seen));
                let on = group.first().map(|x| x.on.clone()).unwrap_or_default();
                out.push(FoundSheetJoint {
                    a: Target::Beams {
                        frame: frame.id,
                        beams: group.into_iter().map(|x| x.beam).collect(),
                    },
                    b: faces(b.part, on),
                    facts: seen.facts(true),
                });
            }
            // Ends of the others.
            for point in &frame.points {
                if lying.contains(&point.id) {
                    continue;
                }
                if let Some((on, seen)) = self.point_on(frame, point.id, b, |f| {
                    b.sheets.iter().any(|s| s.face == f && !s.unknown)
                }) {
                    out.push(FoundSheetJoint {
                        a: Target::BeamPoints {
                            frame: frame.id,
                            points: vec![point.id],
                        },
                        b: faces(b.part, on),
                        facts: seen.facts(false),
                    });
                }
            }
        }
    }

    /// The faces of a part that the ends of the beams at a point touch.
    fn point_on(
        &self,
        frame: &BeamFrame,
        point: BeamPointId,
        b: &Body,
        wanted: impl Fn(FaceId) -> bool,
    ) -> Option<(Vec<FaceId>, Seen)> {
        let mut out = Seen::default();
        let mut on = Vec::new();
        for beam in frame.beams.iter().filter(|x| x.a == point || x.b == point) {
            let Some((ends, axes, outline)) = self.outline_of(frame, beam.id) else {
                continue;
            };
            let x = ends[usize::from(beam.b == point)];
            for sheet in b.sheets.iter().filter(|s| wanted(s.face)) {
                if let Some(seen) = self.beam_touches(x, axes, &outline, sheet) {
                    out.add(seen);
                    if !on.contains(&sheet.face) {
                        on.push(sheet.face);
                    }
                }
            }
        }
        (!on.is_empty()).then_some((on, out))
    }

    // ---------------------------------------------------------------------- joints by hand

    /// Measures every joint made by hand that has a shell or a frame on a side.
    pub fn by_hand(&self) -> Vec<(JointId, Option<JointFacts>)> {
        (self.study.active_joints())
            .filter(|j| j.by_hand)
            .filter(|j| {
                [&j.a, &j.b].into_iter().any(|t| match t {
                    Target::Faces { part, .. } | Target::PartEdges { part, .. } => {
                        self.project.is_shell(*part)
                    }
                    _ => true,
                })
            })
            .map(|j| {
                let limit = j.gap_limit.unwrap_or(self.limit);
                (j.id, self.measured(&j.a, &j.b, limit))
            })
            .collect()
    }

    fn measured(&self, a: &Target, b: &Target, limit: f64) -> Option<JointFacts> {
        let mut out = Seen::default();
        let mut any = false;
        let mut add = |seen: Option<Seen>| {
            if let Some(s) = seen {
                out.add(s);
                any = true;
            }
        };
        let along = match (a, b) {
            (Target::Faces { part: p, faces: x }, Target::Faces { part: q, faces: y }) => {
                let (p, q) = (self.body(*p)?, self.body(*q)?);
                for x in x.iter().filter_map(|f| p.sheet(*f)) {
                    for y in y.iter().filter_map(|f| q.sheet(*f)) {
                        add(self.lap((p, x), (q, y), limit));
                    }
                }
                false
            }
            (Target::PartEdges { part: p, edges }, other) => {
                let p = self.body(*p)?;
                for edge in edges.iter().filter_map(|e| p.edge(*e)) {
                    match other {
                        Target::Faces { part, faces } => {
                            let q = self.body(*part)?;
                            for y in faces.iter().filter_map(|f| q.sheet(*f)) {
                                add(self
                                    .seam(
                                        (p, edge),
                                        (q, y),
                                        limit,
                                        None,
                                        &self.comes_out(p, edge, q),
                                    )
                                    .map(|x| x.0));
                            }
                        }
                        Target::PartEdges { part, edges } => {
                            let q = self.body(*part)?;
                            let on: BTreeSet<usize> = (edges.iter())
                                .filter_map(|e| Some(q.edge(*e)?.sheet))
                                .collect();
                            for y in on {
                                add(self
                                    .seam(
                                        (p, edge),
                                        (q, y),
                                        limit,
                                        None,
                                        &self.comes_out(p, edge, q),
                                    )
                                    .map(|x| x.0));
                            }
                        }
                        _ => return None,
                    }
                }
                true
            }
            (Target::Faces { .. }, Target::PartEdges { .. } | Target::Beams { .. })
            | (_, Target::BeamPoints { .. }) => return self.measured(b, a, limit),
            (Target::Beams { frame, beams }, Target::Faces { part, faces }) => {
                let frame = self.frames.iter().find(|f| f.id == *frame)?;
                let q = self.body(*part)?;
                for beam in beams {
                    for y in faces.iter().filter_map(|f| q.sheet(*f)) {
                        add(self.beam_along(frame, *beam, &q.sheets[y]));
                    }
                }
                true
            }
            (Target::BeamPoints { frame, points }, Target::Faces { part, faces }) => {
                let frame = self.frames.iter().find(|f| f.id == *frame)?;
                let q = self.body(*part)?;
                for point in points {
                    let on = self.point_on(frame, *point, q, |f| faces.contains(&f));
                    add(on.map(|x| x.1));
                }
                false
            }
            _ => return None,
        };
        any.then(|| out.facts(along))
    }
}

/// The ends of a beam, its axes and the outline of its section.
type Drawn = ([V; 2], [V; 3], Vec<[f64; 2]>);

/// A beam that lies along faces of a part.
struct Lying {
    beam: BeamId,
    ends: [BeamPointId; 2],
    on: Vec<FaceId>,
    seen: Seen,
}

impl Lying {
    /// Whether they are one joint: they share a point and lie on the same faces at the same distance.
    fn goes_on_in(&self, other: &Self, strip: f64) -> bool {
        let (d, e) = (self.seen.distance, other.seen.distance);
        self.on == other.on
            && self.ends.iter().any(|p| other.ends.contains(p))
            && (d - e).abs() <= strip + 0.05 * d.max(e)
    }
}

/// An edge of a sheet that touches faces of another, or meets their edges.
struct Seam {
    part: PartId,
    edge: PartEdgeId,
    /// The face of the edge.
    owner: FaceId,
    other: PartId,
    faces: Vec<FaceId>,
    edges: Vec<PartEdgeId>,
    seen: Seen,
}

fn faces(part: PartId, faces: Vec<FaceId>) -> Target {
    Target::Faces { part, faces }
}

type Bounds = (V, V);

fn near(a: Option<Bounds>, b: Option<Bounds>, by: f64) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => (0..3).all(|k| a.0[k] - by <= b.1[k] && b.0[k] - by <= a.1[k]),
        _ => false,
    }
}

fn box_of(points: &[V]) -> Bounds {
    let start = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    points.iter().fold(start, |(lo, hi), p| {
        (
            std::array::from_fn(|k| lo[k].min(p[k])),
            std::array::from_fn(|k| hi[k].max(p[k])),
        )
    })
}

fn edge_box(edge: &Edge, sheet: &Sheet) -> Option<Bounds> {
    let nodes: Vec<V> = (edge.pieces.iter())
        .flat_map(|(p, _)| sheet.patches.list[*p].at)
        .collect();
    (!nodes.is_empty()).then(|| box_of(&nodes))
}

/// The distance of `x` from the edge of a triangle between two of its corners.
fn nearest_on(patch: &Patch, [a, b]: [[f64; 2]; 2], x: V) -> f64 {
    let at = |t: f64| {
        patch
            .point([a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1])])
            .0
    };
    let far = |t: f64| norm(sub(at(t), x));
    // The distance has one lowest place on an edge that turns by far less than 180°.
    let (mut lo, mut hi) = (0.0_f64, 1.0_f64);
    for _ in 0..60 {
        let (p, q) = (lo + (hi - lo) / 3.0, hi - (hi - lo) / 3.0);
        if far(p) < far(q) {
            hi = q;
        } else {
            lo = p;
        }
    }
    far(0.5 * (lo + hi))
}

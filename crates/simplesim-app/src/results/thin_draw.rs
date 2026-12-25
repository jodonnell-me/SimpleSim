//! What the 3D view draws for the results of a study with shells or beams (0.9.6, issue
//! #372): sheets with their thickness, beams with their real cross-section, and solids as
//! before. Both sides of a sheet and the whole outline of a beam get the values of the
//! calculation; the deformed shape moves every corner by u + θ × r, with r its place beside
//! the middle of the sheet or the beam's line.
//!
//! The corners drawn are **extra nodes after the nodes of the mesh**, so that the plot, the
//! probe, the highest and lowest pins and the section view work on them as on a solid. The
//! nodes of the mesh that are only those of sheets and beams are not drawn and have no value.
//! Nothing here changes a result.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;

use simplesim_core::beam_runs::forces_between;
use simplesim_core::report::ComponentQuantity;
use simplesim_core::run::{FeMesh, Point, RunResults, von_mises};
use simplesim_core::stress::{FosCriterion, Strengths, principal_stresses};
use simplesim_core::thin_results::{
    BeamResult, BeamStation, FrameResult, SheetSide, ShellResult, ThinResults,
};
use simplesim_core::{BeamId, DisplayUnits, FaceId, FrameId, PartId, Project, StudyItem};

use super::component::ComponentPlot;
use super::plots::{self, FOS_CAP, Plot, PlotData, QUALITY_CAP, clamp_fos};
use crate::view3d::thin::ears;
use crate::view3d::{ColorMap, ResultsView};

/// How much thinner each of five neighbouring beams is drawn than the one before (a share).
const SLIMMER: f64 = 5e-4;

/// Which stress of a sheet is shown (docs/UI.md, 0.9.6, "Results").
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SideShown {
    /// At each point the side with the higher von Mises stress.
    #[default]
    Highest,
    /// The side the normal points to.
    Top,
    /// Half-way through the thickness.
    Middle,
    /// The other side.
    Bottom,
}

impl SideShown {
    /// All, in the order of the list.
    pub const ALL: [Self; 4] = [Self::Highest, Self::Top, Self::Middle, Self::Bottom];

    /// The entry of the list.
    pub fn label(self) -> &'static str {
        match self {
            Self::Highest => "Highest of both sides",
            Self::Top => "Top",
            Self::Middle => "Middle",
            Self::Bottom => "Bottom",
        }
    }

    /// The words after the colour bar's title.
    pub fn title_words(self) -> &'static str {
        match self {
            Self::Highest => "highest of both sides",
            Self::Top => "top side",
            Self::Middle => "middle",
            Self::Bottom => "bottom side",
        }
    }
}

/// True for the plots whose values differ between the sides of a sheet.
pub fn has_sides(plot: Plot) -> bool {
    !matches!(
        plot,
        Plot::Displacement
            | Plot::DisplacementX
            | Plot::DisplacementY
            | Plot::DisplacementZ
            | Plot::MeshQuality
            | Plot::ErrorEstimate
    )
}

/// What a drawn node is on.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum DrawnOn {
    /// A node of the mesh (of a solid, or one that is not drawn).
    Mesh,
    /// A sheet: its part and CAD face.
    Sheet(PartId, FaceId),
    /// A beam: its frame, the beam and the distance from its end `a` (mm).
    Beam(FrameId, BeamId, f64),
}

/// What the drawing needs from the project: the elastic constants of each part and frame
/// (for the strain plots) and the display units. Kept apart from the project so that no
/// drawing can be made without saying where these come from.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Materials {
    elastic: Vec<(StudyItem, (f64, f64))>,
    /// The display units of the project.
    pub units: DisplayUnits,
}

impl Materials {
    /// Those of the study of `results` in `project`.
    pub fn of(project: &Project, results: &RunResults) -> Self {
        let items = results.thin.as_ref().map(|t| t.items.as_slice());
        let study = project.study(results.study);
        let elastic = (items.unwrap_or_default().iter())
            .filter_map(|i| {
                let study = study?;
                let material = match i.item {
                    StudyItem::Part(id) => project.part_material(study, id)?.0,
                    StudyItem::Frame(id) => project.frame_material(study, id)?,
                };
                Some((i.item, (material.youngs_modulus, material.poisson_ratio)))
            })
            .collect();
        Self {
            elastic,
            units: project.display_units,
        }
    }

    fn elastic(&self, item: StudyItem) -> Elastic {
        (self.elastic.iter())
            .find(|(i, _)| *i == item)
            .map(|(_, e)| *e)
    }
}

/// A sheet triangle of the drawing: its CAD face and whether it is the top side. `None`
/// for the rim and for everything that is not a sheet.
pub type SheetTri = Option<(PartId, FaceId, bool)>;

/// The drawing of one plot.
#[derive(Debug, Clone)]
pub struct Drawn {
    /// What the 3D view draws.
    pub view: ResultsView,
    /// The values of the plot, one per drawn node (NaN where there is nothing), with the
    /// range of what is drawn.
    pub data: PlotData,
    /// The node of the mesh each drawn node stands for.
    pub node_of: Arc<Vec<usize>>,
    /// What each drawn node is on.
    pub on: Arc<Vec<DrawnOn>>,
    /// The faces of `view.mesh` without a value in a plot per element (beams, and sheets for
    /// the mesh quality).
    pub plain_faces: BTreeSet<FaceId>,
    /// The display units of the project, for the places in the Hot spots list.
    pub units: DisplayUnits,
    /// For every triangle of `view.mesh.shells`, which side of which sheet it is.
    pub sheet_tris: Arc<Vec<SheetTri>>,
    /// The size of the movement (mm) that each drawn node shows: that of the middle of the
    /// sheet or of the beam's line.
    pub moved: Arc<Vec<f64>>,
}

/// Which parts are drawn and how far they are moved (the hidden parts and exploded view).
pub struct Shown<'a> {
    /// "Show results for": only this part.
    pub only: Option<PartId>,
    /// Whether the part of a node of the mesh is drawn.
    pub draws: &'a dyn Fn(usize) -> bool,
    /// How far a node of the mesh is drawn from its place (mm).
    pub offset: &'a dyn Fn(usize) -> Point,
}

impl Shown<'_> {
    /// Everything, where it is.
    pub fn all() -> Shown<'static> {
        Shown {
            only: None,
            draws: &|_| true,
            offset: &|_| [0.0; 3],
        }
    }
}

/// Face numbers from here down stand for sheets and frames in the drawing.
const DRAWN_FACES: u32 = u32::MAX - 16;

fn add(a: Point, b: Point) -> Point {
    std::array::from_fn(|k| a[k] + b[k])
}

fn scale(a: Point, s: f64) -> Point {
    a.map(|v| v * s)
}

fn cross(a: Point, b: Point) -> Point {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

/// The elastic constants of an item's material: E and ν.
type Elastic = Option<(f64, f64)>;

/// A state of stress at a drawn corner.
#[derive(Debug, Clone, Copy)]
struct State {
    stress: [f64; 6],
}

/// One drawn corner beyond the nodes of the mesh.
struct Corner {
    node: usize,
    on: DrawnOn,
    place: Point,
    /// How it moves, for the deformed shape.
    moves: Point,
    /// The movement of the middle or line there: the displacement that is shown.
    value_u: Point,
    /// The state shown, and for both sides of a sheet the other one.
    main: State,
    other: Option<State>,
    strengths: Strengths,
    elastic: Elastic,
}

/// The surfaces being built.
#[derive(Default)]
struct Build {
    corners: Vec<Corner>,
    faces: BTreeMap<FaceId, Vec<[usize; 3]>>,
    /// Every drawn triangle with the shell element it belongs to.
    tris: Vec<([usize; 3], Option<usize>)>,
    beam_faces: BTreeSet<FaceId>,
    sheet_tris: Vec<SheetTri>,
}

impl Build {
    fn triangle(&mut self, face: FaceId, t: [usize; 3], element: Option<usize>) {
        self.faces.entry(face).or_default().push(t);
        self.tris.push((t, element));
        self.sheet_tris.push(None);
    }

    fn side_of_sheet(&mut self, part: PartId, face: FaceId, top: bool) {
        if let Some(last) = self.sheet_tris.last_mut() {
            *last = Some((part, face, top));
        }
    }
}

/// The strain of a stress in an isotropic material (Hooke's law), with engineering shears.
fn strain_of((e, nu): (f64, f64), s: &[f64; 6]) -> [f64; 6] {
    let sum = s[0] + s[1] + s[2];
    std::array::from_fn(|i| {
        if i < 3 {
            ((1.0 + nu) * s[i] - nu * sum) / e
        } else {
            2.0 * (1.0 + nu) / e * s[i]
        }
    })
}

#[allow(clippy::too_many_arguments)]
fn sheet(
    build: &mut Build,
    results: &RunResults,
    thin: &ThinResults,
    shell: &ShellResult,
    side: SideShown,
    shown: &Shown<'_>,
    materials: &Materials,
    face: FaceId,
) {
    let mesh = &results.mesh;
    let shells = &mesh.shells;
    let item = StudyItem::Part(shell.part);
    let strengths = thin.item(item).map(|i| i.strengths).unwrap_or_default();
    let elastic = materials.elastic(item);
    let first = results.mesh.nodes.len();
    let per = shell.value_of.len() / shell.elements.len().max(1);
    // One drawn corner per value of the sheet and side.
    let mut made: HashMap<(u32, bool), usize> = HashMap::new();
    let mut corner = |build: &mut Build, v: u32, top: bool, thickness: f64, middle: f64| {
        if let Some(i) = made.get(&(v, top)) {
            return Some(*i);
        }
        let value = shell.values.get(v as usize)?;
        let node = value.node;
        let z = if top { 0.5 } else { -0.5 } * thickness;
        let u = *results.displacement.get(node)?;
        let turn = thin.rotation.get(node).copied().unwrap_or([0.0; 3]);
        let place = add(
            add(*mesh.nodes.get(node)?, (shown.offset)(node)),
            scale(value.normal, middle + z),
        );
        let at = |s: SheetSide| State {
            stress: *value.stress(s),
        };
        let (main, other) = match side {
            SideShown::Highest => match value.highest().0 {
                SheetSide::Bottom => (at(SheetSide::Bottom), Some(at(SheetSide::Top))),
                _ => (at(SheetSide::Top), Some(at(SheetSide::Bottom))),
            },
            SideShown::Top => (at(SheetSide::Top), None),
            SideShown::Middle => (at(SheetSide::Middle), None),
            SideShown::Bottom => (at(SheetSide::Bottom), None),
        };
        let index = first + build.corners.len();
        build.corners.push(Corner {
            node,
            on: DrawnOn::Sheet(shell.part, value.face),
            place,
            moves: add(u, cross(turn, scale(value.normal, z))),
            value_u: u,
            main,
            other,
            strengths,
            elastic,
        });
        made.insert((v, top), index);
        Some(index)
    };
    // Edges of elements used once are the rim of the sheet.
    let mut used: HashMap<(usize, usize), usize> = HashMap::new();
    for e in shell.elements.clone() {
        let Some(t) = shells.tris.get(e) else {
            continue;
        };
        for k in 0..3 {
            let (a, b) = (t[k], t[(k + 1) % 3]);
            *used.entry((a.min(b), a.max(b))).or_default() += 1;
        }
    }
    for e in shell.elements.clone() {
        let Some(f) = shells.face_of(e) else {
            continue;
        };
        let middle = f.position.middle_offset(f.thickness);
        let start = (e - shell.elements.start) * per;
        let Some(values) = shell.value_of.get(start..start + per) else {
            continue;
        };
        if !(shown.draws)(shells.tris[e][0]) {
            continue;
        }
        let mut side_of = |build: &mut Build, top: bool| -> Option<Vec<usize>> {
            (values.iter())
                .map(|v| corner(build, *v, top, f.thickness, middle))
                .collect()
        };
        let (Some(top), Some(bottom)) = (side_of(build, true), side_of(build, false)) else {
            continue;
        };
        // Six-node elements are drawn as four triangles.
        let pieces: &[[usize; 3]] = if per == 6 {
            &[[0, 3, 5], [3, 1, 4], [5, 4, 2], [3, 4, 5]]
        } else {
            &[[0, 1, 2]]
        };
        for p in pieces {
            build.triangle(face, p.map(|i| top[i]), Some(e));
            build.side_of_sheet(shell.part, f.face, true);
            build.triangle(face, [p[0], p[2], p[1]].map(|i| bottom[i]), Some(e));
            build.side_of_sheet(shell.part, f.face, false);
        }
        let t = shells.tris[e];
        for k in 0..3 {
            let (a, b) = (t[k], t[(k + 1) % 3]);
            if used.get(&(a.min(b), a.max(b))) != Some(&1) {
                continue;
            }
            let row = if per == 6 {
                vec![k, 3 + k, (k + 1) % 3]
            } else {
                vec![k, (k + 1) % 3]
            };
            for w in row.windows(2) {
                let [p, q, r, s] = [top[w[0]], top[w[1]], bottom[w[1]], bottom[w[0]]];
                build.triangle(face, [p, s, r], Some(e));
                build.triangle(face, [p, r, q], Some(e));
            }
        }
    }
}

/// The movement and turn of a beam's line at `at`, from the mesh nodes on both sides of it:
/// the cubic curve that the movements and turns at those nodes give, which is how a beam
/// bends between them.
fn line_movement(
    results: &RunResults,
    thin: &ThinResults,
    beam: &BeamResult,
    at: f64,
) -> (Point, Point) {
    let nodes = (beam.stations.iter()).filter_map(|s| Some((s.at, s.node?)));
    let before = nodes.clone().take_while(|(x, _)| *x <= at).last();
    let after = nodes.clone().find(|(x, _)| *x >= at);
    let get = |n: usize| {
        (
            results.displacement.get(n).copied().unwrap_or([0.0; 3]),
            thin.rotation.get(n).copied().unwrap_or([0.0; 3]),
        )
    };
    match (before, after) {
        (Some((x0, a)), Some((x1, b))) if x1 > x0 => {
            let (length, t) = (x1 - x0, (at - x0) / (x1 - x0));
            let (ua, ta) = get(a);
            let (ub, tb) = get(b);
            let axis = beam.axes[0];
            // The slope of the line: the turn crossed with its direction.
            let (ma, mb) = (cross(ta, axis), cross(tb, axis));
            let along = |v: Point| v[0] * axis[0] + v[1] * axis[1] + v[2] * axis[2];
            let (t2, t3) = (t * t, t * t * t);
            let h = [
                2.0 * t3 - 3.0 * t2 + 1.0,
                (t3 - 2.0 * t2 + t) * length,
                -2.0 * t3 + 3.0 * t2,
                (t3 - t2) * length,
            ];
            let cubic: Point =
                std::array::from_fn(|k| h[0] * ua[k] + h[1] * ma[k] + h[2] * ub[k] + h[3] * mb[k]);
            // Along the beam the movement is linear.
            let pull = (1.0 - t) * along(ua) + t * along(ub);
            let u = add(cubic, scale(axis, pull - along(cubic)));
            let turn = std::array::from_fn(|k| (1.0 - t) * ta[k] + t * tb[k]);
            (u, turn)
        }
        (Some((_, n)), _) | (_, Some((_, n))) => get(n),
        _ => ([0.0; 3], [0.0; 3]),
    }
}

/// The stress of a point of a section as a tensor in world axes, from the stress along the
/// beam and the two shear stresses.
fn beam_stress(axes: &[Point; 3], along: f64, shear: [f64; 2]) -> [f64; 6] {
    let [t, y, z] = axes;
    let pair = |i: usize, j: usize| {
        along * t[i] * t[j]
            + shear[0] * (t[i] * y[j] + y[i] * t[j])
            + shear[1] * (t[i] * z[j] + z[i] * t[j])
    };
    [(0, 0), (1, 1), (2, 2), (0, 1), (1, 2), (2, 0)].map(|(i, j)| pair(i, j))
}

/// Triangles that close the end of a section: between the two loops of a tube, strips across a
/// round bar or a rectangle, and ears for the open shapes. Indices into the loops one after
/// the other.
pub(crate) fn cap(loops: &[Vec<[f64; 2]>]) -> Vec<[usize; 3]> {
    let Some(outer) = loops.first() else {
        return Vec::new();
    };
    if let Some(inner) = loops.get(1) {
        // Both loops by their angle round the middle, then walked together.
        let middle = |l: &[[f64; 2]]| {
            let n = l.len().max(1) as f64;
            l.iter()
                .fold([0.0, 0.0], |a, p| [a[0] + p[0] / n, a[1] + p[1] / n])
        };
        let c = middle(outer);
        let sorted = |l: &[[f64; 2]], from: usize| {
            let mut out: Vec<(f64, usize)> = (l.iter().enumerate())
                .map(|(i, p)| ((p[1] - c[1]).atan2(p[0] - c[0]), from + i))
                .collect();
            out.sort_by(|a, b| a.0.total_cmp(&b.0));
            out
        };
        let (a, b) = (sorted(outer, 0), sorted(inner, outer.len()));
        let (mut i, mut j) = (0, 0);
        let mut out = Vec::new();
        while i < a.len() || j < b.len() {
            let next_a = a.get(i + 1).map_or(a[0].0 + std::f64::consts::TAU, |p| p.0);
            let next_b = b.get(j + 1).map_or(b[0].0 + std::f64::consts::TAU, |p| p.0);
            let (here_a, here_b) = (a[i % a.len()].1, b[j % b.len()].1);
            if j >= b.len() || (i < a.len() && next_a <= next_b) {
                out.push([here_a, a[(i + 1) % a.len()].1, here_b]);
                i += 1;
            } else {
                out.push([here_a, b[(j + 1) % b.len()].1, here_b]);
                j += 1;
            }
        }
        return out;
    }
    ears(outer)
}

fn frame(
    build: &mut Build,
    results: &RunResults,
    thin: &ThinResults,
    f: &FrameResult,
    materials: &Materials,
    face: FaceId,
) {
    let item = StudyItem::Frame(f.frame);
    let strengths = thin.item(item).map(|i| i.strengths).unwrap_or_default();
    let elastic = materials.elastic(item);
    let first = results.mesh.nodes.len();
    build.beam_faces.insert(face);
    for (index, beam) in f.beams.iter().enumerate() {
        // Beams that overlap at a corner have faces in the same plane, which the picture
        // cannot tell apart (speckles). Each is drawn a hair thinner than the one before:
        // at most 0.2 % of its section, which no one can see. Only the drawing.
        let slim = 1.0 - SLIMMER * (index % 5) as f64;
        let Some(section) = f.sections.get(beam.section) else {
            continue;
        };
        let loops: Vec<Vec<[f64; 2]>> = (section.loops.iter())
            .map(|l| l.iter().map(|p| p.at).collect())
            .collect();
        let count: usize = loops.iter().map(Vec::len).sum();
        let Some(node) = beam.stations.iter().find_map(|s| s.node) else {
            continue;
        };
        // The stations, with more between them so that the bent shape and the colours are
        // smooth.
        let mut places: Vec<BeamStation> = Vec::new();
        for pair in beam.stations.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            places.push(a);
            // Two stations at one place are the two sides of a step: nothing between them.
            if b.at <= a.at {
                continue;
            }
            let mid = (a.at + b.at) / 2.0;
            places.push(BeamStation {
                at: mid,
                node: None,
                forces: forces_between(&a, &b, mid),
                von_mises: 0.0,
            });
        }
        places.extend(beam.stations.last().copied());
        let [_, y, z] = beam.axes;
        let peak = &beam.highest_stress;
        // The station and the outline point of the beam's highest stress: that corner shows
        // exactly that value.
        let peak_point = (section.loops.iter().flatten().enumerate())
            .min_by(|a, b| {
                let d = |p: [f64; 2]| (p[0] - peak.section[0]).hypot(p[1] - peak.section[1]);
                d(a.1.at).total_cmp(&d(b.1.at))
            })
            .map(|(i, _)| i);
        // Where a joint acts there are two stations at one place: the peak belongs to the
        // side whose forces give the higher stress there.
        let nearest = (places.iter())
            .map(|s| (s.at - peak.at).abs())
            .fold(f64::INFINITY, f64::min);
        let there = |s: &BeamStation| {
            peak_point
                .and_then(|k| section.loops.iter().flatten().nth(k))
                .map_or(0.0, |p| p.von_mises(&s.forces))
        };
        let peak_station = (places.iter().enumerate())
            .filter(|(_, s)| (s.at - peak.at).abs() <= nearest + 1e-9 * beam.length)
            .max_by(|a, b| there(a.1).total_cmp(&there(b.1)))
            .map(|(i, _)| i);
        let base = first + build.corners.len();
        for (i, station) in places.iter().enumerate() {
            let line = beam.position(station.at);
            let (u, turn) = line_movement(results, thin, beam, station.at);
            for (k, p) in section.loops.iter().flatten().enumerate() {
                let r = scale(add(scale(y, p.at[0]), scale(z, p.at[1])), slim);
                let (along, shear) = if Some(i) == peak_station && Some(k) == peak_point {
                    (peak.along, peak.shear)
                } else {
                    p.stress(&station.forces)
                };
                build.corners.push(Corner {
                    node,
                    on: DrawnOn::Beam(f.frame, beam.beam, station.at),
                    place: add(line, r),
                    moves: add(u, cross(turn, r)),
                    value_u: u,
                    main: State {
                        stress: beam_stress(&beam.axes, along, shear),
                    },
                    other: None,
                    strengths,
                    elastic,
                });
            }
        }
        for i in 1..places.len() {
            let (from, to) = (base + (i - 1) * count, base + i * count);
            let mut at = 0;
            for l in &loops {
                for k in 0..l.len() {
                    let n = (k + 1) % l.len();
                    let [p, q, r, s] = [from + at + k, from + at + n, to + at + n, to + at + k];
                    build.triangle(face, [p, q, r], None);
                    build.triangle(face, [p, r, s], None);
                }
                at += l.len();
            }
        }
        // The two ends, each facing out of the beam.
        let last = base + (places.len().max(1) - 1) * count;
        let flat: Vec<[f64; 2]> = loops.iter().flatten().copied().collect();
        for t in cap(&loops) {
            let [a, b, c] = t.map(|i| flat[i]);
            let turn = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
            // Counter-clockwise in (y, z) faces along +x.
            let [u, v, w] = if turn > 0.0 { t } else { [t[0], t[2], t[1]] };
            build.triangle(face, [u, w, v].map(|i| base + i), None);
            build.triangle(face, [u, v, w].map(|i| last + i), None);
        }
    }
}

/// The value of a plot at a state, for the plots that compare the two sides of a sheet.
fn reduced(plot: Plot, criterion: FosCriterion, c: &Corner) -> Option<f64> {
    let states = std::iter::once(&c.main).chain(c.other.as_ref());
    let principal = |s: &State| principal_stresses(&s.stress);
    match plot {
        Plot::VonMises => states.map(|s| von_mises(&s.stress)).reduce(f64::max),
        Plot::PrincipalP1 => states.map(|s| principal(s)[0]).reduce(f64::max),
        Plot::PrincipalP3 => states.map(|s| principal(s)[2]).reduce(f64::min),
        Plot::Tresca => states
            .map(|s| principal(s)[0] - principal(s)[2])
            .reduce(f64::max),
        Plot::FactorOfSafety => states
            .filter_map(|s| {
                criterion
                    .factor_of_safety_from(principal(s), von_mises(&s.stress), &c.strengths)
                    .ok()
            })
            .reduce(f64::min)
            .map(clamp_fos),
        _ => None,
    }
}

/// A value this far below the largest one of the plot is what is left of the arithmetic.
pub const NOISE: f64 = 1e-9;

/// Shows rounding noise as 0: "2.29e-17 MPa" beside 45 MPa is nothing.
pub(super) fn drop_noise(values: &mut [f64]) {
    let largest = (values.iter().filter(|v| v.is_finite())).fold(0.0_f64, |m, v| m.max(v.abs()));
    for v in values.iter_mut() {
        if v.abs() <= NOISE * largest {
            *v = 0.0;
        }
    }
}

/// The same for a stress of a beam, against the highest stress of the beams. It is coarser:
/// a beam's stress is its forces times what the calculation of the cross-section gives at a
/// point, and where the exact stress is nothing (the corner of a rectangle under shear, the
/// end of a beam without moment) a few millionths of a millionth more than rounding are left.
/// Showing 0 changes a value by at most a millionth of the highest, far below the last digit
/// shown of the highest and below what beam theory itself is exact to. Sheets and solids keep
/// the finer limit.
pub const BEAM_NOISE: f64 = 1e-6;

pub(super) fn drop_beam_noise(values: &mut [f64], beams: &[usize]) {
    let largest = (beams.iter().filter_map(|i| values.get(*i)))
        .filter(|v| v.is_finite())
        .fold(0.0_f64, |m, v| m.max(v.abs()));
    for i in beams {
        if let Some(v) = values.get_mut(*i)
            && v.abs() <= BEAM_NOISE * largest
        {
            *v = 0.0;
        }
    }
}

/// The plot's values at the drawn corners.
fn corner_values(
    results: &RunResults,
    mesh: &Arc<FeMesh>,
    corners: &[Corner],
    plot: Plot,
    criterion: FosCriterion,
    component: Option<&ComponentPlot>,
) -> Option<Vec<f64>> {
    if matches!(
        plot,
        Plot::VonMises
            | Plot::PrincipalP1
            | Plot::PrincipalP3
            | Plot::Tresca
            | Plot::FactorOfSafety
    ) {
        return corners
            .iter()
            .map(|c| reduced(plot, criterion, c))
            .collect();
    }
    let first = results.mesh.nodes.len();
    // A strain needs the material of its sheet or beam: without it there is no value.
    if plot.is_strain() && corners.iter().any(|c| c.elastic.is_none()) {
        return None;
    }
    // The other plots are worked out as for any run, over the drawn corners.
    let mut all = results.clone();
    all.mesh = Arc::clone(mesh);
    all.thin = None;
    all.assembly = None;
    all.error_estimate = None;
    all.displacement.resize(first, [0.0; 3]);
    all.stress.resize(first, [0.0; 6]);
    all.von_mises.resize(first, 0.0);
    all.strain.resize(first, [0.0; 6]);
    for c in corners {
        let s = c.main.stress;
        all.displacement.push(c.value_u);
        all.stress.push(s);
        all.von_mises.push(von_mises(&s));
        let strain = (c.elastic).map_or([0.0; 6], |e| strain_of(e, &s));
        all.strain.push(strain);
    }
    let data = plots::plot_data_with(&all, plot, criterion, component)?;
    data.values.get(first..).map(<[f64]>::to_vec)
}

/// The drawing of `plot` for a run with shells or beams; `None` for a run without them, or
/// when the plot is not available.
#[allow(clippy::too_many_arguments)]
pub fn draw(
    results: &RunResults,
    materials: &Materials,
    plot: Plot,
    criterion: FosCriterion,
    color_map: ColorMap,
    component: Option<&ComponentPlot>,
    side: SideShown,
    shown: &Shown<'_>,
) -> Option<Drawn> {
    let thin = results.thin.as_deref()?;
    let mesh = &results.mesh;
    let of_mesh = plots::plot_data_with(results, plot, criterion, component)?;
    let mut build = Build::default();
    // The solids: the faces of the mesh that are not those of sheets.
    let sheet_faces: BTreeSet<FaceId> = mesh.shells.faces.iter().map(|f| f.face).collect();
    let mut drawn_nodes: BTreeSet<usize> = BTreeSet::new();
    for (face, tris) in &mesh.face_tris {
        if sheet_faces.contains(face) {
            continue;
        }
        let tris: Vec<[usize; 3]> = (tris.iter().copied())
            .filter(|t| (shown.draws)(t[0]))
            .collect();
        drawn_nodes.extend(tris.iter().flatten());
        build.faces.insert(*face, tris);
    }
    let mut next = DRAWN_FACES;
    // Sheets have no mesh quality: with solids beside them they are grey in that plot.
    let mut plain = BTreeSet::new();
    for shell in &thin.shells {
        if plot == Plot::MeshQuality {
            plain.insert(FaceId(next));
        }
        sheet(
            &mut build,
            results,
            thin,
            shell,
            side,
            shown,
            materials,
            FaceId(next),
        );
        next -= 1;
    }
    if shown.only.is_none() {
        for f in &thin.frames {
            frame(&mut build, results, thin, f, materials, FaceId(next));
            next -= 1;
        }
    }

    let first = mesh.nodes.len();
    let kept: Vec<bool> = mesh.tets.iter().map(|t| (shown.draws)(t[0])).collect();
    let mut drawn = FeMesh {
        nodes: mesh.nodes.clone(),
        tets: Vec::new(),
        ..FeMesh::default()
    };
    for (i, t) in mesh.tets.iter().enumerate() {
        if kept[i] {
            drawn.tets.push(*t);
            drawn.mid.extend(mesh.mid.get(i).copied());
        }
    }
    for (i, p) in drawn.nodes.iter_mut().enumerate() {
        *p = add(*p, (shown.offset)(i));
    }
    drawn.nodes.extend(build.corners.iter().map(|c| c.place));
    drawn.face_tris = std::mem::take(&mut build.faces);
    drawn.shells.tris = build.tris.iter().map(|t| t.0).collect();
    let drawn = Arc::new(drawn);

    let element_plot = of_mesh.element_values.is_some();
    let corner = if element_plot {
        // Sheets show the values of their elements; beams have none.
        (build.corners.iter())
            .map(|c| match c.on {
                DrawnOn::Sheet(..) => of_mesh.values.get(c.node).copied().unwrap_or(f64::NAN),
                _ => f64::NAN,
            })
            .collect()
    } else {
        corner_values(results, &drawn, &build.corners, plot, criterion, component)?
    };
    let mut values: Vec<f64> = (0..first)
        .map(|i| {
            if drawn_nodes.contains(&i) {
                of_mesh.values.get(i).copied().unwrap_or(f64::NAN)
            } else {
                f64::NAN
            }
        })
        .collect();
    values.extend(corner);
    if !element_plot && plot != Plot::FactorOfSafety {
        drop_noise(&mut values);
        let displacement_component = plot == Plot::Component
            && component.is_some_and(|c| c.rc.quantity == ComponentQuantity::Displacement);
        if has_sides(plot) && !plot.is_strain() && !displacement_component {
            let beams: Vec<usize> = (build.corners.iter().enumerate())
                .filter(|(_, c)| matches!(c.on, DrawnOn::Beam(..)))
                .map(|(i, _)| first + i)
                .collect();
            drop_beam_noise(&mut values, &beams);
        }
    }

    // For a plot per element: the tetrahedra drawn, then one value per drawn triangle.
    let element_values = of_mesh.element_values.as_ref().map(|all| {
        let tets = (0..mesh.tets.len())
            .filter(|i| kept[*i])
            .filter_map(|i| all.get(i).copied());
        let tris = (build.tris.iter()).map(|(_, e)| {
            e.and_then(|e| all.get(mesh.shell_number(e)).copied())
                .unwrap_or(of_mesh.range[0])
        });
        tets.chain(tris).collect::<Vec<f64>>()
    });

    let finite = values.iter().copied().filter(|v| v.is_finite());
    let (min, max) = finite.fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), v| {
        (a.min(v), b.max(v))
    });
    let (min, max) = if min <= max { (min, max) } else { (0.0, 0.0) };
    let range = match plot {
        Plot::FactorOfSafety => [0.0, FOS_CAP],
        Plot::MeshQuality => [1.0, max.clamp(2.0, QUALITY_CAP)],
        Plot::ErrorEstimate => [0.0, max],
        _ => [min, max],
    };
    let data = PlotData {
        values: values.clone(),
        range,
        min,
        max,
        element_values: element_values.clone(),
    };

    let mut displacement = results.displacement.clone();
    displacement.resize(first, [0.0; 3]);
    displacement.extend(build.corners.iter().map(|c| c.moves));
    let mut node_of: Vec<usize> = (0..first).collect();
    node_of.extend(build.corners.iter().map(|c| c.node));
    let mut on = vec![DrawnOn::Mesh; first];
    on.extend(build.corners.iter().map(|c| c.on));
    let size = |u: &Point| u.iter().map(|c| c * c).sum::<f64>().sqrt();
    let mut moved: Vec<f64> = results.displacement.iter().map(size).collect();
    moved.resize(first, 0.0);
    moved.extend(build.corners.iter().map(|c| size(&c.value_u)));
    Some(Drawn {
        view: ResultsView {
            mesh: drawn,
            displacement,
            values,
            range,
            color_map,
            bands: 0,
            element_values,
            reverse: plot == Plot::FactorOfSafety,
        },
        data,
        node_of: Arc::new(node_of),
        on: Arc::new(on),
        plain_faces: {
            plain.extend(build.beam_faces);
            plain
        },
        units: materials.units,
        sheet_tris: Arc::new(build.sheet_tris),
        moved: Arc::new(moved),
    })
}

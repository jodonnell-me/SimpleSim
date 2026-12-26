//! From the solved equations to what the user sees of shells and beams
//! ([`simplesim_core::thin_results`]).

use super::draft_folds::draft_folds;
use super::frames::{Frame, Rod};
use super::limits::Limits;
use super::linked::Linked;
use super::push::add_across;
use super::{Groups, SheetTie, Thin};
use crate::assembly_report::{highest, volume_of};
use crate::beam::Forces;
use crate::element2d::TRI_EDGES;
use crate::section_values::Highest;
use crate::shell::{NodeResult, Shell, Side};
use crate::solve::SolvedFields;
use crate::surface::{add_scaled, dot, norm, sub};
use simplesim_core::run::{FeMesh, Point, von_mises};
use simplesim_core::stress::Strengths;
use simplesim_core::thin_results::*;
use simplesim_core::units::Quantity;
use simplesim_core::{
    Beam, BeamId, BeamPointId, FaceId, Material, PartId, Project, Study, StudyItem,
};
use std::collections::{BTreeMap, HashMap};

/// Two elements are of one smooth sheet where their normals differ by less than this (degrees).
/// The normals are those of the CAD faces: rounded faces meet their neighbours far more exactly.
const SMOOTH: f64 = 1.0;
/// Largest cosine-angle (degrees) by which a curve of beams goes on from one to the next: curved
/// CAD lines are cut into pieces of up to 7.5°.
const GOES_ON: f64 = 15.0;
/// Forces on both sides of a node of a beam that differ by less than this share of the largest in the beam are the
/// same: the solver's round-off.
const STEP: f64 = 1e-6;
/// A member whose radius is below this many times the height of its section is strongly curved.
const STRONGLY_CURVED: f64 = 10.0;
/// A solid bar less than this many times as wide as thick has no warning about held warping.
const FLAT: f64 = 3.0;
/// A stress that adds less than this share to the highest one is not worth a word.
const NOT_WORTH: f64 = 0.01;
/// Below this share of the highest stress of the study a frame has none.
const NOTHING: f64 = 1e-6;

/// The averaged values of the sheets, and what else is summed up over the elements.
pub(crate) struct Sheets {
    pub(super) nodes: usize,
    /// For every node of every element the place of its value.
    pub(super) value_of: Vec<u32>,
    sums: Vec<(SheetValue, f64)>,
    /// For every value the push on its top and bottom, summed up like the value itself; see
    /// [`super::push`].
    pushes: Vec<[f64; 2]>,
    /// Area in the middle and volume of every element.
    sizes: Vec<(f64, f64)>,
    /// The work of bending, pulling and shearing every element (N·mm).
    pub(super) work: Vec<f64>,
    /// For every element the first one of its smooth sheet.
    pub(super) region: Vec<usize>,
}

impl Sheets {
    /// Finds which elements belong to the same smooth sheet: they share an edge that no third
    /// element has, with the same thickness and position, and their normals agree there.
    pub fn new(thin: &Thin) -> Self {
        let mesh = thin.mesh;
        let shells = &mesh.shells;
        let count = shells.tris.len();
        let nodes = if shells.tri_mid.is_empty() { 3 } else { 6 };
        // In the order of the nodes, so that every run adds up in the same order.
        let mut at: BTreeMap<(usize, usize), Vec<(usize, usize)>> = BTreeMap::new();
        for (e, t) in shells.tris.iter().enumerate() {
            for (k, [a, b]) in TRI_EDGES.into_iter().enumerate() {
                let key = (t[a].min(t[b]), t[a].max(t[b]));
                at.entry(key).or_default().push((e, k));
            }
        }
        let mut same = Groups::new(nodes * count);
        let mut region = Groups::new(count);
        let least = SMOOTH.to_radians().cos();
        for there in at.values() {
            if let [(e, k), (g, l)] = there.as_slice() {
                let sheet = |e: usize| shells.face_of(e).map(|f| (f.thickness, f.position));
                let alike = match (sheet(*e), sheet(*g)) {
                    (Some((t, a)), Some((s, b))) => a == b && (t - s).abs() <= 1e-9 * t,
                    _ => false,
                };
                if alike {
                    let (en, gn) = (shells.nodes_of(*e), shells.nodes_of(*g));
                    let (ev, gv) = (shells.normals_of(*e), shells.normals_of(*g));
                    let on = |k: usize| {
                        let [a, b] = TRI_EDGES[k];
                        [a, b, 3 + k]
                            .into_iter()
                            .take(if nodes == 6 { 3 } else { 2 })
                    };
                    let mut smooth = true;
                    for i in on(*k) {
                        let Some(j) = on(*l).find(|j| gn[*j] == en[i]) else {
                            smooth = false;
                            continue;
                        };
                        if dot(ev[i], gv[j]) >= least {
                            same.join(nodes * e + i, nodes * g + j);
                        } else {
                            smooth = false;
                        }
                    }
                    if smooth {
                        region.join(*e, *g);
                    }
                }
            }
        }
        let mut place: HashMap<usize, u32> = HashMap::new();
        let mut sums = Vec::new();
        let mut value_of = Vec::with_capacity(nodes * count);
        for e in 0..count {
            let (ids, normals) = (shells.nodes_of(e), shells.normals_of(e));
            let face = shells.face_of(e);
            for i in 0..nodes {
                let root = same.root(nodes * e + i);
                let next = sums.len() as u32;
                let v = *place.entry(root).or_insert(next);
                if v == next {
                    let empty = SheetValue {
                        node: ids[i],
                        face: face.map_or(FaceId(0), |f| mesh.cad_face(f.face).1),
                        normal: normals[i],
                        thickness: face.map_or(0.0, |f| f.thickness),
                        top: [0.0; 6],
                        middle: [0.0; 6],
                        bottom: [0.0; 6],
                        membrane: [0.0; 6],
                        moment: [0.0; 6],
                        shear: [0.0; 3],
                    };
                    sums.push((empty, 0.0));
                }
                value_of.push(v);
            }
        }
        let region: Vec<usize> = (0..count).map(|e| region.root(e)).collect();
        Self {
            nodes,
            value_of,
            pushes: vec![[0.0; 2]; sums.len()],
            sums,
            sizes: vec![(0.0, 0.0); count],
            work: vec![0.0; count],
            region,
        }
    }

    /// Adds the results of element `e`.
    pub fn add(&mut self, e: usize, shell: &Shell, state: &[f64], results: &[NodeResult]) {
        let forces = shell.end_forces(state);
        self.work[e] = 0.5 * forces.iter().zip(state).map(|(f, u)| f * u).sum::<f64>();
        self.sizes[e] = (
            shell.over_area(Side::Middle, |_| 1.0),
            shell.over_volume(|_| 1.0),
        );
        for (v, r) in self.value_of[self.nodes * e..].iter().zip(results) {
            let (to, count) = &mut self.sums[*v as usize];
            *count += 1.0;
            let add = |to: &mut [f64], v: &[f64]| to.iter_mut().zip(v).for_each(|(a, b)| *a += b);
            add(&mut to.top, &r.top);
            add(&mut to.middle, &r.middle);
            add(&mut to.bottom, &r.bottom);
            add(&mut to.membrane, &r.membrane);
            add(&mut to.moment, &r.moment);
            add(&mut to.shear, &r.shear);
        }
    }

    /// Adds how the loads push on the sides of the sheets; `u`: the movements of all nodes.
    pub fn add_pushes(&mut self, thin: &Thin, u: &[f64]) {
        for (e, at) in thin.pushes(u) {
            for (v, push) in self.value_of[self.nodes * e..]
                .iter()
                .zip(&at[..self.nodes])
            {
                let to = &mut self.pushes[*v as usize];
                (0..2).for_each(|side| to[side] += push[side]);
            }
        }
    }

    /// For every value the mean of the middles of the elements round it. With three nodes an element has one value of the moment, that
    /// of its middle, so this is where the moment of the value is.
    pub(super) fn middles(&self, mesh: &FeMesh) -> Vec<Point> {
        let mut sums = vec![([0.0; 3], 0.0_f64); self.sums.len()];
        for (k, v) in self.value_of.iter().enumerate() {
            let corners = mesh.shells.tris[k / self.nodes].map(|n| mesh.nodes[n]);
            let (sum, count) = &mut sums[*v as usize];
            corners
                .iter()
                .for_each(|c| *sum = add_scaled(*sum, 1.0 / 3.0, *c));
            *count += 1.0;
        }
        sums.iter()
            .map(|(s, n)| s.map(|c| c / n.max(1.0)))
            .collect()
    }

    pub(super) fn values(&self) -> Vec<SheetValue> {
        let mean = |((v, count), push): (&(SheetValue, f64), &[f64; 2])| {
            let c = count.max(1.0);
            let mut out = SheetValue {
                top: v.top.map(|x| x / c),
                middle: v.middle.map(|x| x / c),
                bottom: v.bottom.map(|x| x / c),
                membrane: v.membrane.map(|x| x / c),
                moment: v.moment.map(|x| x / c),
                shear: v.shear.map(|x| x / c),
                ..*v
            };
            let [top, bottom] = push.map(|x| x / c);
            add_across(&mut out.top, top, v.normal);
            add_across(&mut out.middle, 0.5 * (top + bottom), v.normal);
            add_across(&mut out.bottom, bottom, v.normal);
            out
        };
        self.sums.iter().zip(&self.pushes).map(mean).collect()
    }
}

/// The strain that goes with a stress in an isotropic material (Hooke's law), with engineering
/// shears.
fn strain(m: &Material, s: &[f64; 6]) -> [f64; 6] {
    let (e, nu) = (m.youngs_modulus, m.poisson_ratio);
    let sum = s[0] + s[1] + s[2];
    std::array::from_fn(|i| {
        if i < 3 {
            ((1.0 + nu) * s[i] - nu * sum) / e
        } else {
            2.0 * (1.0 + nu) / e * s[i]
        }
    })
}

/// Puts a stress at a node into the fields if it is higher than what is there.
struct Fill<'f> {
    fields: &'f mut SolvedFields,
}

impl Fill<'_> {
    fn offer(&mut self, node: usize, m: &Material, s: &[f64; 6]) {
        let value = von_mises(s);
        if value > self.fields.von_mises[node] {
            self.fields.von_mises[node] = value;
            self.fields.stress[node] = *s;
            self.fields.strain[node] = strain(m, s);
        }
    }
}

fn beam_forces(f: &Forces) -> BeamForces {
    BeamForces::from_list(f.list())
}

/// What the solution of the equations gives for the report.
pub(crate) struct Solution<'a> {
    /// The movements and turns of all nodes.
    pub u: &'a [f64],
    /// What the joints along beams need at the nodes.
    pub along: &'a [f64],
    pub ties: &'a [&'a SheetTie],
}

/// Everything about the shells and beams of a solved study; also fills in the stress and strain of
/// their nodes in `fields`.
pub(crate) fn report(
    project: &Project,
    study: &Study,
    thin: &Thin,
    sheets: &Sheets,
    limits: &Limits,
    Solution { u, along, ties }: Solution,
    fields: &mut SolvedFields,
) -> ThinResults {
    let mesh = thin.mesh;
    let mut rotation = vec![[0.0; 3]; mesh.nodes.len()];
    for (i, n) in thin.turning.iter().enumerate() {
        let t = 3 * (mesh.nodes.len() + i);
        rotation[*n] = [u[t], u[t + 1], u[t + 2]];
    }
    let mut out = ThinResults {
        units: Some(project.display_units),
        rotation,
        ..ThinResults::default()
    };
    let mut fill = Fill { fields };

    // Shells.
    let values = sheets.values();
    for (s, part) in thin.shells.iter().zip(&mesh.shells.parts) {
        let own = &sheets.value_of[sheets.nodes * s.elements.start..sheets.nodes * s.elements.end];
        // The values of a part follow each other: they were numbered element by element.
        let (first, last) = (own.iter()).fold((u32::MAX, 0), |(a, b), v| (a.min(*v), b.max(v + 1)));
        let first = first.min(last);
        let own_values = values[first as usize..last as usize].to_vec();
        for v in &own_values {
            fill.offer(v.node, s.material, v.stress(v.highest().0));
        }
        let sum = |f: fn(&(f64, f64)) -> f64| sheets.sizes[s.elements.clone()].iter().map(f).sum();
        let (area, volume): (f64, f64) = (sum(|x| x.0), sum(|x| x.1));
        let shell = ShellResult {
            part: s.id,
            elements: s.elements.clone(),
            area,
            value_of: own.iter().map(|v| v - first).collect(),
            values: own_values,
        };
        let place = shell.highest().map(|v| StressPlace {
            position: thin.points[v.node],
            ..sheet_place(mesh, s.id, v)
        });
        let middle = (shell.values.iter())
            .map(|v| v.von_mises(SheetSide::Middle))
            .fold(0.0, f64::max);
        if place.is_some_and(|p| middle > p.value) {
            out.notes.push(format!(
                "Part '{}': the highest stress is in the middle of the sheet and not at its sides \
                 ({}). It comes from the shear force across the sheet. Look at the middle too.",
                s.name,
                project.display_units.value_text(Quantity::Stress, middle)
            ));
        }
        out.items.push(item(
            StudyItem::Part(s.id),
            s.name,
            s.material,
            volume,
            part.nodes.clone(),
            place,
        ));
        out.shells.push(shell);
    }

    // Frames.
    for f in &thin.frames {
        let rods = &thin.rods[f.rods.clone()];
        let (result, volume) = frame_result(thin, f, rods, [u, along], &mut fill);
        let place = result.highest().map(|b| {
            let s = &b.highest_stress;
            let [_, y, z] = b.axes;
            let at = add_scaled(b.position(s.at), s.section[0], y);
            StressPlace {
                value: s.von_mises,
                position: add_scaled(at, s.section[1], z),
                on: PlaceOn::Beam {
                    frame: f.frame.id,
                    beam: b.beam,
                    at: s.at,
                    section: s.section,
                },
            }
        });
        out.items.push(item(
            StudyItem::Frame(f.frame.id),
            &f.frame.name,
            f.material,
            volume,
            f.mesh.nodes.clone(),
            place,
        ));
        for s in &result.sections {
            if let Some(r) = s.corner_rounding {
                out.notes.push(format!(
                    "'{}': the inside corners of cross-section '{}' are calculated with a \
                     rounding of {}, as large as the thinner wall. A sharper corner has a higher \
                     stress when the beam is twisted or sheared.",
                    f.frame.name,
                    s.name,
                    project.display_units.value_text(Quantity::Length, r)
                ));
            }
        }
        out.notes.extend(mirrored(f));
        out.warnings
            .extend(held_warping(project, thin, f, rods, u, &result));
        out.frames.push(result);
    }

    // Solids beside them.
    let fields = fill.fields;
    for p in &mesh.parts {
        if project.is_shell(p.keys.part) {
            continue;
        }
        let Some((part, (material, _))) =
            (project.part(p.keys.part)).zip(project.part_material(study, p.keys.part))
        else {
            continue;
        };
        let place = highest(mesh, p.nodes.clone(), |n| fields.von_mises[n]).map(|a| StressPlace {
            value: a.value,
            position: a.position,
            on: PlaceOn::Solid {
                part: part.id,
                node: a.node,
            },
        });
        let volume: f64 = p.elements.clone().map(|e| volume_of(mesh, e)).sum();
        out.items.push(item(
            StudyItem::Part(part.id),
            &part.name,
            material,
            volume,
            p.nodes.clone(),
            place,
        ));
    }
    for i in &mut out.items {
        i.largest_displacement = highest(mesh, i.nodes.clone(), |n| norm(fields.displacement[n]));
    }
    // A frame that carries next to nothing against the rest has only the rounding of the solution in it.
    let highest = |i: &ItemResult| i.highest_stress.map_or(0.0, |s| s.value);
    let most = out.items.iter().map(highest).fold(0.0, f64::max);
    out.warnings.retain(|w| {
        // Against its own frame and material, not the study: a weak part beside a highly stressed one still
        // needs the warning.
        let own = (out.items.iter()).find(|i| i.item == StudyItem::Frame(w.frame));
        let shown = own.map_or(0.0, highest);
        let strength = own.and_then(|i| i.strengths.yield_strength);
        let share = |of: f64| w.extra > NOT_WORTH * of;
        shown > NOTHING * most && (share(shown) || strength.is_some_and(share))
    });
    let linked = Linked::of(project, study);
    for f in &thin.frames {
        let own = (out.items.iter()).find(|i| i.item == StudyItem::Frame(f.frame.id));
        if own.is_some_and(|i| highest(i) > NOTHING * most) {
            let moved = linked.moved(StudyItem::Frame(f.frame.id));
            out.soft_corners.extend(thin.soft_corners(f, u, moved));
        }
    }
    let name = |i: usize| thin.shells[i].name.to_owned();
    out.draft_folds = draft_folds(mesh, sheets, &out.shells, name, project.display_units);
    out.sheet_corners = thin.sheet_corners(sheets, ties, u, &linked);
    let order = study.items();
    (out.items).sort_by_key(|i| order.iter().position(|x| *x == i.item));
    out.coarse_edges = limits.coarse_edges;
    out.slenderness.clone_from(&limits.slenderness);
    out.pushed_sides.clone_from(&limits.pushed_sides);
    out.covered.clone_from(&limits.covered);
    out.notes.extend(thin.side_by_side.iter().cloned());
    out.notes.extend(thin.folds_too_near(project));
    out.notes.extend(thin.unknown_folds(project));
    out.notes
        .extend(out.slenderness.iter().filter_map(|s| s.warning.clone()));
    out.notes
        .extend(out.pushed_sides.iter().map(|d| d.text.clone()));
    out.notes.extend(out.covered.iter().map(|c| c.text.clone()));
    out.notes.extend(limits.notes.iter().cloned());
    out.notes
        .extend(out.draft_folds.iter().map(|c| c.text.clone()));
    out.notes
        .extend(out.sheet_corners.iter().map(|c| c.text.clone()));
    out.notes
        .extend(out.soft_corners.iter().map(|c| c.text.clone()));
    out.notes
        .extend(out.warnings.iter().map(|w| w.text.clone()));
    out
}

/// Sets [`ItemResult::highest_stress_elsewhere`]; `near`: the nodes near joints and connectors.
pub(crate) fn away_from_joints(
    out: &mut ThinResults,
    mesh: &FeMesh,
    von_mises: &[f64],
    near: &[bool],
) {
    let away = |n: &usize| !near.get(*n).copied().unwrap_or(false);
    for i in &mut out.items {
        let StudyItem::Part(part) = i.item else {
            continue;
        };
        i.highest_stress_elsewhere = match out.shells.iter().find(|s| s.part == part) {
            Some(shell) => (shell.values.iter())
                .filter(|v| away(&v.node))
                .max_by(|a, b| a.highest().1.total_cmp(&b.highest().1))
                .map(|v| sheet_place(mesh, part, v)),
            None => {
                highest(mesh, i.nodes.clone().filter(away), |n| von_mises[n]).map(|a| StressPlace {
                    value: a.value,
                    position: a.position,
                    on: PlaceOn::Solid { part, node: a.node },
                })
            }
        };
    }
}

fn sheet_place(mesh: &FeMesh, part: PartId, v: &SheetValue) -> StressPlace {
    let (side, value) = v.highest();
    StressPlace {
        value,
        position: mesh.nodes[v.node],
        on: PlaceOn::Sheet {
            part,
            face: v.face,
            node: v.node,
            side,
        },
    }
}

fn item(
    item: StudyItem,
    name: &str,
    material: &Material,
    volume: f64,
    nodes: std::ops::Range<usize>,
    highest_stress: Option<StressPlace>,
) -> ItemResult {
    let strengths = Strengths::of(material);
    ItemResult {
        item,
        name: name.to_string(),
        material: material.name.clone(),
        strengths,
        mass: volume * material.density,
        volume,
        nodes,
        lowest_factor_of_safety: highest_stress
            .and_then(|s| factor(strengths.yield_strength, s.value)),
        highest_stress,
        highest_stress_elsewhere: highest_stress,
        largest_displacement: None,
    }
}

fn factor(yield_strength: Option<f64>, stress: f64) -> Option<f64> {
    yield_strength.filter(|_| stress > 0.0).map(|y| y / stress)
}

/// The movements of an element and the forces at its ends. A beam that is fixed along its length
/// carries nothing inside.
pub(super) fn end_forces(thin: &Thin, r: &Rod, u: &[f64]) -> [Forces; 2] {
    let state = thin.state(u, &thin.below, &r.nodes);
    let state: [f64; 12] = std::array::from_fn(|i| state[i]);
    r.beam.end_forces(&state, r.line)
}

/// The results of a frame, and its volume.
fn frame_result(
    thin: &Thin,
    f: &Frame,
    rods: &[Rod],
    [u, along]: [&[f64]; 2],
    fill: &mut Fill,
) -> (FrameResult, f64) {
    let yield_strength = Strengths::of(f.material).yield_strength;
    let sections: Vec<SectionStress> = (f.sections.iter())
        .map(|s| SectionStress {
            cross_section: s.section.id,
            name: s.section.name.clone(),
            shape: s.section.shape,
            corner_rounding: s.values.corner_wall,
            loops: (s.values.outline(&s.section.shape).into_iter())
                .map(|l| {
                    (l.into_iter())
                        .map(|p| SectionPoint {
                            at: p.at,
                            along: p.along,
                            shear: p.shear,
                        })
                        .collect()
                })
                .collect(),
        })
        .collect();
    let mut volume = 0.0;
    let mut beams: Vec<BeamResult> = Vec::new();
    for (i, r) in rods.iter().enumerate() {
        let values = &f.sections[r.section].values;
        volume += values.area * r.beam.length;
        if beams.last().is_none_or(|b| b.beam != r.id) {
            beams.push(BeamResult {
                beam: r.id,
                cross_section: f.sections[r.section].section.id,
                section: r.section,
                length: 0.0,
                start: thin.points[r.nodes[0]],
                axes: r.beam.axes,
                stations: Vec::new(),
                ranges: [ForceRange {
                    smallest: f64::INFINITY,
                    smallest_at: 0.0,
                    largest: f64::NEG_INFINITY,
                    largest_at: 0.0,
                }; 6],
                highest_stress: BeamStress {
                    von_mises: -1.0,
                    at: 0.0,
                    section: [0.0; 2],
                    along: 0.0,
                    shear: [0.0; 2],
                    in_corner: false,
                },
                lowest_factor_of_safety: None,
            });
        }
        let Some(to) = beams.last_mut() else { continue };
        let from = to.length;
        to.length += r.beam.length;
        let [start, end] = end_forces(thin, r, u);
        let extremes = r.beam.extremes(&start, r.line);
        for (range, e) in to.ranges.iter_mut().zip(&extremes) {
            if e.smallest < range.smallest {
                (range.smallest, range.smallest_at) = (e.smallest, from + e.smallest_at);
            }
            if e.largest > range.largest {
                (range.largest, range.largest_at) = (e.largest, from + e.largest_at);
            }
        }
        // The ends, the middle, and where a bending moment has its extreme.
        let mut places = vec![r.beam.length / 2.0];
        places.extend(
            extremes[4..]
                .iter()
                .flat_map(|e| [e.smallest_at, e.largest_at]),
        );
        places.retain(|x| *x > 0.0 && *x < r.beam.length);
        places.sort_by(f64::total_cmp);
        places.dedup();
        let inside = places
            .iter()
            .map(|x| (*x, None, r.beam.forces_at(&start, r.line, *x)));
        let same_beam = |o: Option<&Rod>| o.is_some_and(|o| o.id == r.id);
        let first = !same_beam(i.checked_sub(1).and_then(|k| rods.get(k)));
        let last = !same_beam(rods.get(i + 1));
        let before = first.then(|| outside(thin, r, 0, &start, along)).flatten();
        let after = last.then(|| outside(thin, r, 1, &end, along)).flatten();
        for (x, forces) in [(0.0, before), (r.beam.length, after)] {
            let Some(forces) = forces else { continue };
            for (range, v) in to.ranges.iter_mut().zip(forces.list()) {
                if v < range.smallest {
                    (range.smallest, range.smallest_at) = (v, from + x);
                }
                if v > range.largest {
                    (range.largest, range.largest_at) = (v, from + x);
                }
            }
        }
        let [a, b] = r.nodes.map(Some);
        let all: Vec<_> = (before.map(|f| (0.0, a, f)).into_iter())
            .chain([(0.0, a, start)])
            .chain(inside)
            .chain([(r.beam.length, b, end)])
            .chain(after.map(|f| (r.beam.length, b, f)))
            .collect();
        for (x, node, forces) in all {
            let Highest { stress, in_corner } = values.highest_with_corners(&forces, 0.0);
            let vm = stress.von_mises();
            if vm > to.highest_stress.von_mises {
                to.highest_stress = BeamStress {
                    von_mises: vm,
                    at: from + x,
                    section: stress.at,
                    along: stress.along,
                    shear: stress.shear,
                    in_corner,
                };
            }
            if let Some(n) = node {
                let [t, y, z] = r.beam.axes;
                let pair = |i: usize, j: usize| {
                    stress.along * t[i] * t[j]
                        + stress.shear[0] * (t[i] * y[j] + y[i] * t[j])
                        + stress.shear[1] * (t[i] * z[j] + z[i] * t[j])
                };
                let s = [(0, 0), (1, 1), (2, 2), (0, 1), (1, 2), (2, 0)].map(|(i, j)| pair(i, j));
                fill.offer(n, f.material, &s);
            }
            let station = BeamStation {
                at: from + x,
                node,
                forces: beam_forces(&forces),
                von_mises: vm,
            };
            to.stations.push(station);
        }
    }
    for b in &mut beams {
        b.stations = one_or_two(std::mem::take(&mut b.stations));
        b.highest_stress.von_mises = b.highest_stress.von_mises.max(0.0);
        b.lowest_factor_of_safety = factor(yield_strength, b.highest_stress.von_mises);
    }
    let result = FrameResult {
        frame: f.frame.id,
        beams,
        sections,
    };
    (result, volume)
}

/// The forces just outside an end (0 or 1) of a beam that a joint along it holds, where no other beam ends: what a
/// fixture or a load takes or gives there, and nothing at a free end. The joint acts on the nodes, on that at the
/// end too, so the forces inside the last element are not these. `None` elsewhere.
///
/// With F what the part beyond a place puts on the part before it, and J what the joint needs at the node,
/// the balance of the node gives F − J before the start and F + J after the end.
fn outside(thin: &Thin, r: &Rod, end: usize, inside: &Forces, along: &[f64]) -> Option<Forces> {
    let n = r.nodes[end];
    let ends_here = (thin.rods.iter()).filter(|o| o.nodes.contains(&n)).count();
    let at = |place: usize| -> Point { std::array::from_fn(|k| along[3 * place + k]) };
    let joint = [at(n), at(thin.turn(n))];
    if ends_here != 1 || joint.iter().flatten().all(|v| *v == 0.0) {
        return None;
    }
    let sign = if end == 0 { -1.0 } else { 1.0 };
    let share = |i: usize| sign * dot(joint[i / 3], r.beam.axes[i % 3]);
    Some(Forces {
        axial: inside.axial + share(0),
        shear_y: inside.shear_y + share(1),
        shear_z: inside.shear_z + share(2),
        torque: inside.torque + share(3),
        moment_y: inside.moment_y + share(4),
        moment_z: inside.moment_z + share(5),
    })
}

/// The end of an element is the start of the next. One station is kept where the forces on both sides are
/// the same but for round-off, that with the higher stress, and both where something acts on the beam there:
/// a joint along it.
fn one_or_two(stations: Vec<BeamStation>) -> Vec<BeamStation> {
    let largest = |which: std::ops::Range<usize>| {
        (stations.iter())
            .flat_map(|s| s.forces.list()[which.clone()].to_vec())
            .fold(0.0, |m: f64, v| m.max(v.abs()))
    };
    let length = stations.last().map_or(0.0, |s| s.at);
    let force = largest(0..3);
    let moment = largest(3..6).max(force * length);
    let same = |a: &BeamStation, b: &BeamStation| {
        let (a, b) = (a.forces.list(), b.forces.list());
        (0..6).all(|i| (a[i] - b[i]).abs() <= STEP * if i < 3 { force } else { moment })
    };
    let mut out: Vec<BeamStation> = Vec::with_capacity(stations.len());
    for s in &stations {
        match out.last_mut() {
            Some(last) if s.node.is_some() && last.node == s.node && same(last, s) => {
                if s.von_mises > last.von_mises {
                    *last = *s;
                }
            }
            _ => out.push(*s),
        }
    }
    out
}

/// The note on beams that go on in one line with the same cross-section, but on different sides of it:
/// a channel or an angle is mirrored when the beam is drawn the other way round.
fn mirrored(f: &Frame) -> Option<String> {
    use simplesim_core::cross_section::SectionShape::{Angle, Channel};
    let least = GOES_ON.to_radians().cos();
    let axes = |b: &Beam| (f.frame.axes(b)).map(|a| a.map(|v| v.to_array()));
    let shape = |b: &Beam| (f.sections.iter()).find(|s| Some(s.section.id) == b.section);
    let mut pairs: Vec<String> = Vec::new();
    let mut name = "";
    for (i, a) in f.frame.beams.iter().enumerate() {
        let Some(section) = shape(a) else { continue };
        let angle = match section.section.shape {
            Channel { .. } => false,
            Angle { .. } => true,
            _ => continue,
        };
        for b in f.frame.beams[i + 1..]
            .iter()
            .filter(|b| b.section == a.section)
        {
            // Both start or both end at the point, so they run against each other.
            if a.a != b.a && a.b != b.b {
                continue;
            }
            let (Some([x, y, z]), Some([u, v, w])) = (axes(a), axes(b)) else {
                continue;
            };
            let other_side = dot(z, w) < -least || angle && dot(y, v) < -least;
            if dot(x, u) < -least && other_side {
                pairs.push(format!("{} and {}", a.id.0, b.id.0));
                name = &section.section.name;
            }
        }
    }
    let more = pairs.len().saturating_sub(5);
    pairs.truncate(5);
    let mut list = pairs.join(", ");
    if more > 0 {
        list += &format!(" and {more} more pairs");
    }
    (!pairs.is_empty()).then(|| {
        format!(
            "'{}': beams {list} go on in one line but are drawn in opposite directions, so \
             cross-section '{name}' points to opposite sides in them. If you do not want that, draw \
             one of them the other way round.",
            f.frame.name
        )
    })
}

/// Beams that go on from one to the next, each with whether it runs against the chain: at a
/// stiff point, with the same cross-section, by at most [`GOES_ON`]. `alone`: only where no other
/// beam ends. Every beam is in one chain.
///
/// `one_sided`: which beams have a section that is not its own mirror image across its width.
pub(super) fn chains(
    frame: &simplesim_core::BeamFrame,
    alone: bool,
    one_sided: impl Fn(&Beam) -> bool,
) -> Vec<Vec<(&Beam, bool)>> {
    let axes = |b: &Beam| frame.axes(b).map(|a| a.map(|v| v.to_array()));
    let next = |b: &Beam, against: bool| -> Option<(&Beam, bool)> {
        let (p, hinge) = if against {
            (b.a, b.hinge_a)
        } else {
            (b.b, b.hinge_b)
        };
        if hinge {
            return None;
        }
        let there: Vec<&Beam> = (frame.beams.iter())
            .filter(|o| o.id != b.id && (o.a == p || o.b == p))
            .collect();
        if alone && there.len() != 1 {
            return None;
        }
        let way = |b: &Beam, against: bool| {
            axes(b).map(|[x, y, _]| (x.map(|c| if against { -c } else { c }), y))
        };
        let (x, y) = way(b, against)?;
        let least = GOES_ON.to_radians().cos();
        let one_sided = one_sided(b);
        (there.into_iter())
            .filter_map(|o| {
                let back = o.a != p;
                let hinge = if back { o.hinge_b } else { o.hinge_a };
                let (ox, oy) = way(o, back)?;
                // Run through the other way, a channel or an angle is mirrored.
                let mirrored = back != against && one_sided;
                let fits = !hinge && !mirrored && o.section == b.section && dot(x, ox) >= least;
                // The section must not be turned about the beam either.
                (fits && dot(y, oy) >= least).then_some((dot(x, ox), o, back))
            })
            .max_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, o, back)| (o, back))
    };
    let mut done: Vec<BeamId> = Vec::new();
    let mut out = Vec::new();
    for b in &frame.beams {
        if done.contains(&b.id) {
            continue;
        }
        done.push(b.id);
        let mut chain = std::collections::VecDeque::from([(b, false)]);
        for forward in [true, false] {
            loop {
                let end = if forward { chain.back() } else { chain.front() };
                let Some(&(e, against)) = end else { break };
                // Going backwards, every beam is looked at from its other end.
                let Some((o, back)) = next(e, against != !forward) else {
                    break;
                };
                if done.contains(&o.id) {
                    break;
                }
                done.push(o.id);
                if forward {
                    chain.push_back((o, back));
                } else {
                    chain.push_front((o, !back));
                }
            }
        }
        out.push(chain.into_iter().collect());
    }
    out
}

/// The forces inside a beam as vectors in global axes, seen along a chain that runs with the beam or
/// `against` it.
fn as_vectors(axes: &[Point; 3], against: bool, f: &Forces) -> [Point; 2] {
    let sign = if against { -1.0 } else { 1.0 };
    let sum = |v: Point| -> Point {
        std::array::from_fn(|c| sign * (0..3).map(|k| v[k] * axes[k][c]).sum::<f64>())
    };
    [
        sum([f.axial, f.shear_y, f.shear_z]),
        sum([f.torque, f.moment_y, f.moment_z]),
    ]
}

/// Warnings about held warping (owner decision 2026-12-23), see "ends that cannot warp" in
/// [`crate::section_values`].
///
/// A member goes on through bends of up to [`GOES_ON`] (a curved CAD line comes in pieces), and
/// past other beams. Its section cannot warp freely where a fixture stops turning, where other beams
/// are joined stiffly to its ends, and where something twists it at a point, because each side holds
/// the other. It can at a free end, in a fixture that only holds the place, and at a hinge. The
/// estimate is that for the largest torque about the shear centre along the member and its whole
/// length.
///
/// **At a bend** the torque changes although nothing twists the beam there: part of the bending
/// moment becomes torque. So the forces on both sides are compared as vectors, along the axes of
/// one side; without a load they are the same.
///
/// **Curved members.** With κ the twist per length, T = G J κ − E C_w κ'' holds for a curved member
/// too, as long as the section is small against the radius R; the bending moment changes T along the
/// member and κ is no longer the slope of the turn alone. The bound of
/// [`crate::section_values::SectionValues::held_warping_stress`] uses only this equation and the largest T, so
/// it holds as well. Left out are effects of the order h/R of a section of height h, so for
/// R below [`STRONGLY_CURVED`] h the warning says that the estimate is rough.
fn held_warping(
    project: &Project,
    thin: &Thin,
    f: &Frame,
    rods: &[Rod],
    u: &[f64],
    result: &FrameResult,
) -> Vec<StressWarning> {
    let units = project.display_units;
    let mut out = Vec::new();
    let one_sided = |b: &Beam| {
        (result.beam(b.id)).is_some_and(|r| {
            use simplesim_core::cross_section::SectionShape::{Angle, Channel};
            matches!(
                f.sections[r.section].section.shape,
                Angle { .. } | Channel { .. }
            )
        })
    };
    for chain in chains(f.frame, false, one_sided) {
        let Some(section) = result
            .beam(chain[0].0.id)
            .map(|b| &f.sections[b.section].values)
        else {
            continue;
        };
        if section.warping_constant == 0.0 {
            continue;
        }
        // The stress along the beam is highest at the corners, where the twist gives none, and in a solid bar
        // that is not flat it is gone within a tenth of its thickness: never above the highest stress
        // shown (docs/BENCHMARKS.md, section 16).
        if let Some(b) = result.beam(chain[0].0.id)
            && let simplesim_core::cross_section::SectionShape::Rectangle { height, width } =
                f.sections[b.section].section.shape
            && height.max(width) < FLAT * height.min(width)
        {
            continue;
        }
        // The forces at the start and end of every beam, in the direction of the chain.
        let mut torque = 0.0_f64;
        let mut ends: Vec<[Forces; 2]> = Vec::new();
        for (b, against) in &chain {
            let own: Vec<[Forces; 2]> = (rods.iter())
                .filter(|r| r.id == b.id)
                .map(|r| end_forces(thin, r, u))
                .collect();
            for x in own.iter().flatten() {
                torque = torque.max(section.torque_at_shear_centre(x).abs());
            }
            if let (Some(first), Some(last)) = (own.first(), own.last()) {
                let pair = [first[0], last[1]];
                ends.push(if *against { [pair[1], pair[0]] } else { pair });
            }
        }
        if ends.len() != chain.len() {
            continue;
        }
        let ids: Vec<BeamId> = chain.iter().map(|(b, _)| b.id).collect();
        let point = |i: usize, end: usize| {
            let (b, against) = chain[i];
            if (end == 1) != against { b.b } else { b.a }
        };
        let fixed = |p: BeamPointId| f.mesh.points.get(&p).is_some_and(|n| thin.turns_held[*n]);
        // Beams outside the member that are joined stiffly at a point.
        let joined = |p: BeamPointId| {
            (f.frame.beams.iter())
                .filter(|b| !ids.contains(&b.id))
                .any(|b| (b.a == p && !b.hinge_a) || (b.b == p && !b.hinge_b))
        };
        let hinged = |i: usize, end: usize| {
            let (b, against) = chain[i];
            if (end == 1) != against {
                b.hinge_b
            } else {
                b.hinge_a
            }
        };
        let last = chain.len() - 1;
        let mut held: Vec<(BeamPointId, Vec<Forces>)> = Vec::new();
        for (i, end) in [(0, 0), (last, 1)] {
            let p = point(i, end);
            if !hinged(i, end) && (fixed(p) || joined(p)) {
                held.push((p, vec![ends[i][end]]));
            }
        }
        for i in 0..last {
            let sides = [ends[i][1], ends[i + 1][0]];
            // What is put on the beams at this point, along the axes of the first.
            let twisted = (|| {
                let axes = [i, i + 1].map(|k| Some(result.beam(chain[k].0.id)?.axes));
                let [Some(first), Some(second)] = axes else {
                    return true;
                };
                let one = as_vectors(&first, chain[i].1, &sides[0]);
                let two = as_vectors(&second, chain[i + 1].1, &sides[1]);
                let along = |k: usize| first.map(|a| dot(a, sub(two[k], one[k])));
                let ([axial, shear_y, shear_z], [t, moment_y, moment_z]) = (along(0), along(1));
                let put = Forces {
                    axial,
                    shear_y,
                    shear_z,
                    torque: t,
                    moment_y,
                    moment_z,
                };
                section.torque_at_shear_centre(&put).abs() > 1e-6 * torque
            })();
            if fixed(point(i, 1)) || twisted {
                held.push((point(i, 1), sides.to_vec()));
            }
        }
        if held.is_empty() {
            continue;
        }
        let length: f64 = ids
            .iter()
            .filter_map(|id| result.beam(*id))
            .map(|b| b.length)
            .sum();
        // How far it turns in all, for its mean radius.
        let bends: f64 = (chain.windows(2))
            .filter_map(|w| {
                let x = |k: usize| {
                    let sign = if w[k].1 { -1.0 } else { 1.0 };
                    Some(result.beam(w[k].0.id)?.axes[0].map(|c| sign * c))
                };
                let (a, b) = (x(0)?, x(1)?);
                Some(norm(crate::coupling::cross(a, b)).atan2(dot(a, b)))
            })
            .sum();
        let height = f.sections[result.beam(ids[0]).map_or(0, |b| b.section)].height();
        let rough = bends > 0.0 && length / bends < STRONGLY_CURVED * height;
        let extra = section.held_warping_stress(torque, &f.elastic, Some(length));
        let shown = (ids.iter().filter_map(|id| result.beam(*id)))
            .map(|b| b.highest_stress.von_mises)
            .fold(0.0, f64::max);
        if extra.is_nan() || extra <= NOT_WORTH * shown {
            continue;
        }
        let with_it = (held.iter().flat_map(|(_, sides)| sides))
            .map(|x| section.highest_with_corners(x, extra).stress.von_mises())
            .fold(0.0, f64::max);
        let list = |all: Vec<u32>, one: &str| {
            let names: Vec<String> = all.iter().map(u32::to_string).collect();
            match names.as_slice() {
                [only] => format!("{one} {only}"),
                [rest @ .., last] => format!("{one}s {} and {last}", rest.join(", ")),
                [] => String::new(),
            }
        };
        let points = list(held.iter().map(|(p, _)| p.0).collect(), "point");
        let beams = list(ids.iter().map(|b| b.0).collect(), "Beam");
        let stress = |v| units.value_text(Quantity::Stress, v);
        let text = format!(
            "{beams} of '{}' {} twisted, and at {points} the cross-section cannot warp freely. \
             The stress there is about {} more than shown. This is an estimate, and not in the \
             results: the highest stress shown for {} is {}, and with it there can be up to {}.{}",
            f.frame.name,
            if ids.len() == 1 { "is" } else { "are" },
            stress(extra),
            if ids.len() == 1 {
                "this beam"
            } else {
                "these beams"
            },
            stress(shown),
            stress(with_it.max(shown)),
            if rough {
                " The member is strongly curved, so the estimate is rough: the stress can be higher."
            } else {
                ""
            },
        );
        out.push(StressWarning {
            frame: f.frame.id,
            beams: ids,
            cause: StressCause::HeldWarping {
                at: held.iter().map(|(p, _)| *p).collect(),
            },
            extra,
            with_it,
            shown,
            text,
        });
    }
    out
}

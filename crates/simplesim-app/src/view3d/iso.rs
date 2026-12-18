//! Iso / clip: show only where the plotted value is at or above (or at or below) a level,
//! or draw the iso-surface at the level. A view setting for this session: nothing here is
//! a command and nothing is saved.
//!
//! The clip is made from [`simplesim_core::iso::clip_mask`], which is **conservative**: an
//! element is kept when any of its corner or mid-edge nodes meets the test. A kept element
//! may therefore hold values on the other side of the level as well; no text calls the kept
//! elements "all above the level". The elements that are left out are drawn as a light
//! ghost so the shape of the part stays readable. The colour bar, the probe and the value
//! range are those of the whole result.
//!
//! In **iso surface** mode the iso-surface is drawn at the level's colour and the part is
//! shown only as light outline lines (the surface is inside the solid and would otherwise
//! be hidden). The iso-surface is drawn on the original shape (not the deformed one).

use std::collections::HashMap;

use glam::Vec3;
use simplesim_core::iso::{ClipSide, clip_mask, iso_surface};
use simplesim_core::run::{FeMesh, Point};

use super::scene::{LineVertex, NO_TINT, ResultsView, Vertex};

/// The tint of the ghost (the part of the part that is left out): a light grey. An alpha
/// above 1 makes the shader draw it see-through (every second pixel, so what is behind it
/// shows).
pub const GHOST_TINT: [f32; 4] = [0.86, 0.87, 0.90, 2.0];

/// What the iso / clip button does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum IsoMode {
    /// Everything is shown.
    #[default]
    Off,
    /// Show where the value is at or above the level (≥).
    AtOrAbove,
    /// Show where the value is at or below the level (≤).
    AtOrBelow,
    /// Draw the iso-surface at the level (3D studies).
    Surface,
}

/// The iso / clip settings.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct IsoState {
    /// What is shown.
    pub mode: IsoMode,
    /// The level, in the plot's units.
    pub level: f64,
}

impl IsoState {
    /// Reads the `SIMPLESIM_ISO` screenshot hook: `ge:120` (at or above 120), `le:120` (at or
    /// below) or `surface:120` (iso-surface), levels in the plot's units.
    pub fn from_text(text: &str) -> Result<Self, String> {
        let bad =
            || format!("'{text}' is not understood. Use ge:120, le:120 or surface:120 (a level).");
        let (mode, level) = text.trim().split_once(':').ok_or_else(bad)?;
        let mode = match mode.trim() {
            "ge" => IsoMode::AtOrAbove,
            "le" => IsoMode::AtOrBelow,
            "surface" => IsoMode::Surface,
            _ => return Err(bad()),
        };
        let level = level.trim().parse::<f64>().map_err(|_| bad())?;
        Ok(Self { mode, level })
    }
}

/// What the clip or iso-surface adds to the picture besides the (filtered) results.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct IsoOverlay {
    /// Boundary triangles of the elements that are left out (indices into the nodes), drawn
    /// as a light ghost. Not pickable.
    pub ghost_tris: Vec<[usize; 3]>,
    /// Light outline lines of the part (indices into the nodes), for the iso-surface.
    pub ghost_lines: Vec<[usize; 2]>,
    /// The iso-surface triangles (mm).
    pub surface: Vec<[Point; 3]>,
    /// The level (the colour of the iso-surface).
    pub level: f64,
    /// Elements kept by the clip.
    pub kept: usize,
    /// Elements in the whole mesh.
    pub total: usize,
}

impl IsoOverlay {
    /// The ghost as triangles at the drawn node positions.
    pub fn ghost_vertices(&self, pos: &[Vec3]) -> Vec<Vertex> {
        let mut out = Vec::with_capacity(self.ghost_tris.len() * 3);
        for t in &self.ghost_tris {
            let [Some(a), Some(b), Some(c)] = t.map(|n| pos.get(n).copied()) else {
                continue;
            };
            let normal = (b - a).cross(c - a).normalize_or_zero().to_array();
            for p in [a, b, c] {
                out.push(Vertex {
                    pos: p.to_array(),
                    normal,
                    value: 0.0,
                    tint: GHOST_TINT,
                });
            }
        }
        out
    }

    /// The outline lines at the drawn node positions.
    pub fn line_vertices(&self, pos: &[Vec3]) -> Vec<LineVertex> {
        let mut out = Vec::with_capacity(self.ghost_lines.len() * 2);
        for l in &self.ghost_lines {
            if let [Some(a), Some(b)] = l.map(|n| pos.get(n).copied()) {
                out.push(LineVertex { pos: a.to_array() });
                out.push(LineVertex { pos: b.to_array() });
            }
        }
        out
    }

    /// The iso-surface triangles, coloured by the level.
    pub fn surface_vertices(&self) -> Vec<Vertex> {
        let mut out = Vec::with_capacity(self.surface.len() * 3);
        for t in &self.surface {
            let [a, b, c] = t.map(|p| Vec3::new(p[0] as f32, p[1] as f32, p[2] as f32));
            let normal = (b - a).cross(c - a).normalize_or_zero().to_array();
            for p in [a, b, c] {
                out.push(Vertex {
                    pos: p.to_array(),
                    normal,
                    value: self.level as f32,
                    tint: NO_TINT,
                });
            }
        }
        out
    }
}

/// The faces of a tetrahedron, outward for a positively oriented one.
const TET_FACES: [[usize; 3]; 4] = [[0, 2, 1], [0, 1, 3], [0, 3, 2], [1, 2, 3]];

/// One face of the mesh: the triangle (outward from `first`) and the elements either side.
#[derive(Debug, Clone, Copy)]
struct Face {
    tri: [usize; 3],
    first: usize,
    second: Option<usize>,
}

/// Every face of a 3D mesh once, with the elements either side. Built once per mesh and
/// kept while the level moves.
#[derive(Debug, Clone, Default)]
pub struct FaceIndex {
    faces: Vec<Face>,
}

impl FaceIndex {
    /// Builds the index of a 3D mesh.
    pub fn new(mesh: &FeMesh) -> Self {
        let mut map: HashMap<[usize; 3], usize> = HashMap::with_capacity(mesh.tets.len() * 2);
        let mut faces: Vec<Face> = Vec::with_capacity(mesh.tets.len() * 2);
        for (e, tet) in mesh.tets.iter().enumerate() {
            for f in TET_FACES {
                let tri = f.map(|k| tet[k]);
                let mut key = tri;
                key.sort_unstable();
                match map.get(&key) {
                    Some(&i) => faces[i].second = Some(e),
                    None => {
                        map.insert(key, faces.len());
                        faces.push(Face {
                            tri,
                            first: e,
                            second: None,
                        });
                    }
                }
            }
        }
        Self { faces }
    }
}

/// A mesh with only the elements that `keep` says true for.
fn filtered_mesh(mesh: &FeMesh, keep: &[bool]) -> FeMesh {
    let mut out = mesh.clone();
    if mesh.is_2d() {
        out.tris = pick(&mesh.tris, keep);
        out.tri_mid = pick(&mesh.tri_mid, keep);
    } else {
        out.tets = pick(&mesh.tets, keep);
        out.mid = pick(&mesh.mid, keep);
    }
    out
}

fn pick<T: Copy>(items: &[T], keep: &[bool]) -> Vec<T> {
    items
        .iter()
        .zip(keep)
        .filter(|(_, k)| **k)
        .map(|(i, _)| *i)
        .collect()
}

/// The outline edges of the CAD faces of a mesh (edges used by one triangle of a face).
fn outline(mesh: &FeMesh) -> Vec<[usize; 2]> {
    let mut out = Vec::new();
    for tris in mesh.face_tris.values() {
        let mut count: HashMap<(usize, usize), u32> = HashMap::new();
        for t in tris {
            for k in 0..3 {
                let (a, b) = (t[k], t[(k + 1) % 3]);
                *count.entry((a.min(b), a.max(b))).or_default() += 1;
            }
        }
        out.extend(
            count
                .into_iter()
                .filter(|(_, n)| *n == 1)
                .map(|((a, b), _)| [a, b]),
        );
    }
    out
}

/// The view with the clip or iso-surface applied, and what to draw besides it. `index` is
/// the face index of the mesh (3D), built when `None`. With the mode off the view is
/// returned as it is.
pub fn apply(
    base: &ResultsView,
    state: IsoState,
    index: &mut Option<FaceIndex>,
) -> Result<(ResultsView, Option<IsoOverlay>), String> {
    if state.mode == IsoMode::Off {
        return Ok((base.clone(), None));
    }
    if !state.level.is_finite() {
        return Err("The level is not a number.".into());
    }
    let mesh = &base.mesh;
    let total = mesh.element_count();
    let side = match state.mode {
        IsoMode::AtOrAbove => ClipSide::AtOrAbove,
        IsoMode::AtOrBelow => ClipSide::AtOrBelow,
        IsoMode::Surface => {
            if mesh.is_2d() {
                return Err("The iso-surface is for 3D studies. Use ≥ or ≤ here.".into());
            }
            let surface = iso_surface(mesh, &base.values, state.level)?;
            let triangles = surface
                .triangles
                .iter()
                .filter_map(|t| {
                    let p = |i: u32| surface.positions.get(i as usize).copied();
                    Some([p(t[0])?, p(t[1])?, p(t[2])?])
                })
                .collect();
            let mut hidden = (**mesh).clone();
            hidden.face_tris.clear();
            let view = ResultsView {
                mesh: std::sync::Arc::new(hidden),
                ..base.clone()
            };
            return Ok((
                view,
                Some(IsoOverlay {
                    ghost_tris: Vec::new(),
                    ghost_lines: outline(mesh),
                    surface: triangles,
                    level: state.level,
                    kept: total,
                    total,
                }),
            ));
        }
        IsoMode::Off => return Ok((base.clone(), None)),
    };
    let mask = clip_mask(mesh, &base.values, state.level, side);
    let kept = mask.iter().filter(|k| **k).count();
    let mut clipped = filtered_mesh(mesh, &mask);
    let mut ghost = Vec::new();
    if mesh.is_2d() {
        ghost = mesh
            .tris
            .iter()
            .zip(&mask)
            .filter(|(_, k)| !**k)
            .map(|(t, _)| *t)
            .collect();
    } else {
        let faces = index.get_or_insert_with(|| FaceIndex::new(mesh));
        let mut boundary = Vec::new();
        for f in &faces.faces {
            let first = mask.get(f.first).copied().unwrap_or(false);
            match f.second {
                None => {
                    if first {
                        boundary.push(f.tri);
                    } else {
                        ghost.push(f.tri);
                    }
                }
                Some(second) => {
                    let other = mask.get(second).copied().unwrap_or(false);
                    // A face between a kept and a left-out element is the cut face; it
                    // faces away from the kept element.
                    if first && !other {
                        boundary.push(f.tri);
                    } else if other && !first {
                        boundary.push([f.tri[0], f.tri[2], f.tri[1]]);
                    }
                }
            }
        }
        clipped.face_tris.clear();
        clipped
            .face_tris
            .insert(simplesim_core::FaceId(0), boundary);
    }
    let element_values = base.element_values.as_ref().map(|v| pick(v, &mask));
    let view = ResultsView {
        mesh: std::sync::Arc::new(clipped),
        element_values,
        ..base.clone()
    };
    Ok((
        view,
        Some(IsoOverlay {
            ghost_tris: ghost,
            ghost_lines: Vec::new(),
            surface: Vec::new(),
            level: state.level,
            kept,
            total,
        }),
    ))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::view3d::ColorMap;
    use crate::view3d::scene::test_data::two_tets;

    fn view(values: Vec<f64>) -> ResultsView {
        let mesh = two_tets();
        ResultsView {
            displacement: vec![[0.0; 3]; mesh.nodes.len()],
            mesh: std::sync::Arc::new(mesh),
            values,
            range: [0.0, 10.0],
            color_map: ColorMap::Viridis,
            bands: 0,
            reverse: false,
            element_values: None,
        }
    }

    #[test]
    fn the_hook_text_is_read() {
        let s = IsoState::from_text("ge:120").unwrap();
        assert_eq!((s.mode, s.level), (IsoMode::AtOrAbove, 120.0));
        assert_eq!(
            IsoState::from_text("le: 2.5").unwrap().mode,
            IsoMode::AtOrBelow
        );
        assert_eq!(
            IsoState::from_text("surface:1").unwrap().mode,
            IsoMode::Surface
        );
        assert!(
            IsoState::from_text("above:1")
                .unwrap_err()
                .contains("ge:120")
        );
        assert!(IsoState::from_text("ge:high").is_err());
    }

    #[test]
    fn off_changes_nothing() {
        let base = view(vec![0.0, 1.0, 2.0, 3.0, 4.0]);
        let (v, o) = apply(&base, IsoState::default(), &mut None).unwrap();
        assert!(o.is_none());
        assert_eq!(v.mesh.tets, base.mesh.tets);
    }

    #[test]
    fn a_clip_keeps_elements_with_a_node_that_meets_the_test_and_ghosts_the_rest() {
        let base = view(vec![0.0, 0.0, 0.0, 0.0, 9.0]);
        let mut index = None;
        let (v, o) = apply(
            &base,
            IsoState {
                mode: IsoMode::AtOrAbove,
                level: 5.0,
            },
            &mut index,
        )
        .unwrap();
        let o = o.unwrap();
        // Node 4 belongs to the second tetrahedron only.
        assert_eq!((o.kept, o.total), (1, 2));
        assert_eq!(v.mesh.tets.len(), 1);
        // The kept element's four faces are all on its boundary now; the left-out one
        // shows 3 outer faces as ghost (its 4th is shared with the kept one).
        let drawn: usize = v.mesh.face_tris.values().map(Vec::len).sum();
        assert_eq!(drawn, 4);
        assert_eq!(o.ghost_tris.len(), 3);
        // The colour range and values are those of the whole result.
        assert_eq!(v.range, base.range);
        assert_eq!(v.values, base.values);
    }

    #[test]
    fn at_or_below_keeps_the_other_side() {
        let base = view(vec![0.0, 0.0, 0.0, 0.0, 9.0]);
        let (v, _) = apply(
            &base,
            IsoState {
                mode: IsoMode::AtOrBelow,
                level: 5.0,
            },
            &mut None,
        )
        .unwrap();
        // Both elements have a node at 0, so both are kept (conservative mask).
        assert_eq!(v.mesh.tets.len(), 2);
    }

    #[test]
    fn the_iso_surface_is_drawn_at_the_level_and_the_part_is_an_outline() {
        let base = view(vec![0.0, 0.0, 0.0, 10.0, 10.0]);
        let (v, o) = apply(
            &base,
            IsoState {
                mode: IsoMode::Surface,
                level: 5.0,
            },
            &mut None,
        )
        .unwrap();
        let o = o.unwrap();
        assert!(!o.surface.is_empty());
        assert!(v.mesh.face_tris.is_empty());
        assert_eq!(o.level, 5.0);
        let verts = o.surface_vertices();
        assert!(verts.iter().all(|x| x.value == 5.0));
        assert!(verts.iter().all(|x| x.pos.iter().all(|c| c.is_finite())));
    }

    #[test]
    fn the_view_keeps_the_whole_result_and_turning_iso_off_restores_it() {
        let mut v = crate::view3d::ViewState::new();
        let whole = view(vec![0.0, 0.0, 0.0, 0.0, 9.0]);
        v.set_results(Some(whole.clone()));
        v.set_iso(IsoState {
            mode: IsoMode::AtOrAbove,
            level: 5.0,
        });
        assert_eq!(v.results().unwrap().mesh.tets.len(), 1);
        assert!(v.iso_overlay.is_some());
        // The level moves: the cut follows, from the whole result each time.
        v.set_iso(IsoState {
            mode: IsoMode::AtOrAbove,
            level: -1.0,
        });
        assert_eq!(v.results().unwrap().mesh.tets.len(), 2);
        // New results arrive while iso is on: they are cut too.
        v.set_results(Some(whole.clone()));
        v.set_iso(IsoState {
            mode: IsoMode::AtOrAbove,
            level: 5.0,
        });
        assert_eq!(v.results().unwrap().mesh.tets.len(), 1);
        // The colour range is that of the whole result.
        assert_eq!(v.results().unwrap().range, whole.range);
        v.set_iso(IsoState::default());
        assert_eq!(v.results().unwrap().mesh.tets.len(), 2);
        assert!(v.iso_overlay.is_none());
        // The iso-surface is drawn on the original shape.
        v.show_deformed = true;
        v.deform_scale = 3.0;
        assert_eq!(v.drawn_scale(), Some(3.0));
        v.set_iso(IsoState {
            mode: IsoMode::Surface,
            level: 5.0,
        });
        assert_eq!(v.drawn_scale(), None);
    }

    #[test]
    fn a_level_that_is_not_a_number_is_refused() {
        let base = view(vec![0.0; 5]);
        let err = apply(
            &base,
            IsoState {
                mode: IsoMode::AtOrAbove,
                level: f64::NAN,
            },
            &mut None,
        )
        .unwrap_err();
        assert!(err.contains("not a number"));
    }
}

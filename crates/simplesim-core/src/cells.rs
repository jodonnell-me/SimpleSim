//! Rules for sharing the cells of a study (geometry, material, mesh, fixtures, loads)
//! with another study, and one-line summaries for the study manager.
//!
//! Owner decision (2026-12-18): the material can be linked or copied between any two
//! studies. Geometry, mesh, fixtures and loads only between studies of the same kind,
//! both 3D or both 2D (plane stress, plane strain and axisymmetric count as 2D). 2D
//! fixtures and loads also need the same section, because their targets are edges of
//! that section.

use crate::command::CellKind;
use crate::ids::{SectionId, StudyId};
use crate::model::{Dimension, ElementOrder, MeshSize, Project, Study, Target};
use crate::units::Quantity;

/// Why a link or copy of `cell` from study `from` to study `to` is not allowed, in plain
/// English, or `Ok(())` if it is. The same check serves link and copy. Nothing is changed.
pub fn link_check(p: &Project, from: StudyId, to: StudyId, cell: CellKind) -> Result<(), String> {
    let (Some(src), Some(dst)) = (p.study(from), p.study(to)) else {
        return Err("One of the studies does not exist.".into());
    };
    if from == to {
        return Err("Choose two different studies.".into());
    }
    if cell == CellKind::Material {
        return Ok(());
    }
    let (src_2d, dst_2d) = (src.dimension.is_2d(), dst.dimension.is_2d());
    if src_2d != dst_2d {
        return Err(kind_mismatch(cell, src_2d));
    }
    if dst_2d {
        check_2d(p, src, dst, cell)?;
        // Catch anything the rules above do not name: link on a copy of the project and
        // refuse if that makes a problem that was not there before.
        let before = p.validate();
        let mut trial = p.clone();
        apply_link(&mut trial, from, to, cell);
        if let Some(new) = trial.validate().into_iter().find(|x| !before.contains(x)) {
            return Err(new.message);
        }
    }
    Ok(())
}

/// The refusal for a 3D study and a 2D study.
fn kind_mismatch(cell: CellKind, from_is_2d: bool) -> String {
    match (cell, from_is_2d) {
        (CellKind::Fixtures | CellKind::Loads, false) => format!(
            "{} on faces cannot go to a 2D study \u{2014} 2D studies use edges.",
            capitalise(noun(cell))
        ),
        (CellKind::Fixtures | CellKind::Loads, true) => format!(
            "{} on edges cannot go to a 3D study \u{2014} 3D studies use faces.",
            capitalise(noun(cell))
        ),
        _ => "Only the material can be shared between a 3D study and a 2D study.".into(),
    }
}

fn noun(cell: CellKind) -> &'static str {
    match cell {
        CellKind::Geometry => "geometry",
        CellKind::Material => "material",
        CellKind::Mesh => "mesh settings",
        CellKind::Fixtures => "fixtures",
        CellKind::Loads => "loads",
    }
}

fn capitalise(s: &str) -> String {
    let mut c = s.chars();
    c.next()
        .map_or_else(String::new, |f| f.to_uppercase().chain(c).collect())
}

/// The rules for two 2D studies.
fn check_2d(p: &Project, src: &Study, dst: &Study, cell: CellKind) -> Result<(), String> {
    match cell {
        CellKind::Geometry => {
            let Some(section) = src.section.and_then(|id| p.section(id)) else {
                return Err(format!(
                    "'{}' has no 2D shape to share. Give it one first.",
                    src.name
                ));
            };
            if matches!(dst.dimension, Dimension::Axisymmetric) && section.axis.is_none() {
                return Err(format!(
                    "The 2D shape '{}' has no symmetry axis, which '{}' (axisymmetric) needs.",
                    section.name, dst.name
                ));
            }
            Ok(())
        }
        CellKind::Fixtures | CellKind::Loads | CellKind::Mesh => {
            if src.section != dst.section {
                let what = match cell {
                    CellKind::Fixtures => "These fixtures are",
                    CellKind::Loads => "These loads are",
                    _ => "These mesh settings are",
                };
                if cell == CellKind::Mesh && !uses_edges_of_other_section(p, src, dst) {
                    return Ok(());
                }
                return Err(format!(
                    "{what} on another 2D shape. Link the Geometry first."
                ));
            }
            Ok(())
        }
        CellKind::Material => Ok(()),
    }
}

/// True if the source's mesh controls point at edges of a section other than the target's.
fn uses_edges_of_other_section(p: &Project, src: &Study, dst: &Study) -> bool {
    let Some(cell) = p.mesh_cell(src.mesh_cell) else {
        return false;
    };
    cell.settings.controls.iter().any(|c| match &c.region {
        crate::model::MeshRegion::Target {
            target: Target::Edges { section, .. },
        } => Some(*section) != dst.section,
        crate::model::MeshRegion::Target {
            target: Target::EdgeGroup { group },
        } => p.edge_group(*group).map(|g| g.section) != dst.section,
        _ => false,
    })
}

/// Points `to` at `from`'s cell (for geometry, also at its section). No pruning.
pub(crate) fn apply_link(p: &mut Project, from: StudyId, to: StudyId, cell: CellKind) {
    let Some(src) = p.study(from).cloned() else {
        return;
    };
    let Some(dst) = p.study_mut(to) else { return };
    match cell {
        CellKind::Geometry => {
            dst.part = src.part;
            if dst.dimension.is_2d() && src.dimension.is_2d() {
                dst.section = src.section;
            }
        }
        CellKind::Material => dst.material_cell = src.material_cell,
        CellKind::Mesh => dst.mesh_cell = src.mesh_cell,
        CellKind::Fixtures => dst.fixture_cell = src.fixture_cell,
        CellKind::Loads => dst.load_cell = src.load_cell,
    }
}

/// The identity of a study's cell: the part (and section) for geometry, else the cell id.
fn identity(s: &Study, cell: CellKind) -> (Option<u64>, Option<SectionId>) {
    match cell {
        CellKind::Geometry => (s.part.map(|x| x.0), s.section),
        CellKind::Material => (Some(s.material_cell.0), None),
        CellKind::Mesh => (Some(s.mesh_cell.0), None),
        CellKind::Fixtures => (Some(s.fixture_cell.0), None),
        CellKind::Loads => (Some(s.load_cell.0), None),
    }
}

/// The other studies that share this cell of `study` (empty: not linked). Geometry is
/// shared when the part and the 2D shape are the same.
pub fn shared_with(p: &Project, study: StudyId, cell: CellKind) -> Vec<StudyId> {
    let Some(me) = p.study(study) else {
        return Vec::new();
    };
    let mine = identity(me, cell);
    if mine.0.is_none() {
        return Vec::new();
    }
    p.studies
        .iter()
        .filter(|s| s.id != study && identity(s, cell) == mine)
        .map(|s| s.id)
        .collect()
}

/// A number in display units, short: at most four decimals, no trailing zeros.
fn number(v: f64) -> String {
    let s = format!("{v:.4}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

fn count(n: usize, one: &str, many: &str) -> String {
    match n {
        0 => format!("No {many}"),
        1 => format!("1 {one}"),
        n => format!("{n} {many}"),
    }
}

/// One line describing a cell of a study, for the study manager: "Steel AISI 1020",
/// "No material", "Draft (Tet4)", "High (Tri6), 0.2 in", "2 fixtures", "1 load",
/// "bracket.step", "tube.step + 2D shape". Numbers use the project's display units.
pub fn cell_summary(p: &Project, study: StudyId, cell: CellKind) -> String {
    let Some(s) = p.study(study) else {
        return String::new();
    };
    match cell {
        CellKind::Geometry => match s.part.and_then(|id| p.part(id)) {
            None => "No geometry".into(),
            Some(part) if s.dimension.is_2d() => format!("{} + 2D shape", part.step.file_name),
            Some(part) => part.step.file_name.clone(),
        },
        CellKind::Material => p
            .material_cell(s.material_cell)
            .and_then(|c| c.material)
            .and_then(|id| p.material(id))
            .map_or_else(|| "No material".into(), |m| m.name.clone()),
        CellKind::Mesh => {
            let Some(c) = p.mesh_cell(s.mesh_cell) else {
                return "No mesh settings".into();
            };
            let two_d = s.dimension.is_2d();
            let (quality, element) = match (c.settings.element, two_d) {
                (ElementOrder::Linear, false) => ("Draft", "Tet4"),
                (ElementOrder::Linear, true) => ("Draft", "Tri3"),
                (ElementOrder::Quadratic, false) => ("High", "Tet10"),
                (ElementOrder::Quadratic, true) => ("High", "Tri6"),
            };
            match c.settings.size {
                MeshSize::Auto => format!("{quality} ({element})"),
                MeshSize::Value { size } => {
                    let u = p.display_units;
                    format!(
                        "{quality} ({element}), {} {}",
                        number(u.to_display(Quantity::Length, size)),
                        u.unit_label(Quantity::Length)
                    )
                }
            }
        }
        CellKind::Fixtures => count(
            p.fixture_cell(s.fixture_cell)
                .map_or(0, |c| c.fixtures.len()),
            "fixture",
            "fixtures",
        ),
        CellKind::Loads => count(
            p.load_cell(s.load_cell).map_or(0, |c| c.loads.len()),
            "load",
            "loads",
        ),
    }
}

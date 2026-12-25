//! Rules for sharing the cells of a study (geometry, material, mesh, fixtures, loads)
//! with another study, and one-line summaries for the study manager.
//!
//! Owner decision (2026-12-18): the material can be linked or copied between any two
//! studies. Geometry, mesh, fixtures and loads only between studies of the same kind,
//! both 3D or both 2D (plane stress, plane strain and axisymmetric count as 2D). 2D
//! fixtures and loads also need the same section, because their targets are edges of
//! that section.

use crate::assembly::StudyItem;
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
    if !dst_2d {
        check_3d(p, src, dst, cell)?;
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

/// Descriptions of the fixtures, loads or mesh controls of `study`'s `cell` that sit on a
/// part or frame other than `items`.
fn on_other_item(
    p: &Project,
    study: &Study,
    cell: CellKind,
    items: &[StudyItem],
) -> Vec<(String, StudyItem)> {
    let mut out = Vec::new();
    let mut check = |what: String, t: &Target| {
        if let Some(on) = p.target_item(t)
            && !items.contains(&on)
        {
            out.push((what, on));
        }
    };
    match cell {
        CellKind::Fixtures => {
            for f in p
                .fixture_cell(study.fixture_cell)
                .map_or(&[][..], |c| &c.fixtures)
            {
                check(format!("Fixture '{}'", f.name), &f.target);
            }
        }
        CellKind::Loads => {
            for l in p.load_cell(study.load_cell).map_or(&[][..], |c| &c.loads) {
                check(format!("Load '{}'", l.name), &l.target);
            }
        }
        CellKind::Mesh => {
            for c in p
                .mesh_cell(study.mesh_cell)
                .map_or(&[][..], |c| &c.settings.controls[..])
            {
                if let crate::model::MeshRegion::Target { target } = &c.region {
                    check("A mesh control".to_string(), target);
                }
            }
        }
        _ => {}
    }
    out
}

/// Plain-English problems for a 3D study whose fixtures, loads or mesh controls sit on
/// faces of a part (or beams of a frame) other than the study's own. The solver would apply them to the faces
/// of the study's part with the same numbers, so a run refuses instead.
pub fn foreign_part_problems(p: &Project, study: StudyId) -> Vec<String> {
    let Some(s) = p.study(study) else {
        return Vec::new();
    };
    let (parts, items) = (s.parts(), s.items());
    if items.is_empty() {
        return Vec::new();
    }
    let names: Vec<String> = parts
        .iter()
        .map(|id| format!("'{}'", p.part(*id).map_or("", |x| x.name.as_str())))
        .collect();
    let own = crate::command::join_and(&names);
    let word = if parts.len() == 1 { "part" } else { "parts" };
    let on_own = if parts.len() == 1 {
        format!("part {own}")
    } else {
        "one of these parts".to_string()
    };
    let mut out = Vec::new();
    for kind in [CellKind::Fixtures, CellKind::Loads, CellKind::Mesh] {
        let item = match kind {
            CellKind::Fixtures => "fixture",
            CellKind::Loads => "load",
            _ => "mesh control",
        };
        for (what, on) in on_other_item(p, s, kind, &items) {
            let other = p.item_name(on);
            if parts.is_empty() || matches!(on, StudyItem::Frame(_)) {
                let noun = match on {
                    StudyItem::Part(_) => "part",
                    StudyItem::Frame(_) => "beams",
                };
                out.push(format!(
                    "{what} is on {noun} '{other}', which is not in this study. Add the {noun} to \
                     the study, or change, switch off or delete the {item}."
                ));
                continue;
            }
            out.push(format!(
                "{what} is on part '{other}', but this study analyses {word} {own}. \
                 Open the {item} and pick the faces on {on_own} again."
            ));
        }
    }
    for c in s.assembly.connectors.iter().filter(|c| !c.suppressed) {
        for on in c.kind.parts(p).into_iter().filter(|x| !s.has_part(*x)) {
            out.push(format!(
                "Connector '{}' is on part '{}', which is not in this study. Add the part to the \
                 study, or change, switch off or delete the connector.",
                c.name,
                p.part_name(on)
            ));
        }
    }
    out
}

/// The rules for two 3D studies: face targets must belong to the target's part.
fn check_3d(p: &Project, src: &Study, dst: &Study, cell: CellKind) -> Result<(), String> {
    match cell {
        CellKind::Fixtures | CellKind::Loads | CellKind::Mesh => {
            let items = dst.items();
            if !items.is_empty() && !on_other_item(p, src, cell, &items).is_empty() {
                let what = match cell {
                    CellKind::Fixtures => "These fixtures are",
                    CellKind::Loads => "These loads are",
                    _ => "These mesh settings are",
                };
                return Err(format!("{what} on another part. Link the Geometry first."));
            }
        }
        CellKind::Geometry => {
            if !src.items().is_empty() {
                let (parts, items) = (src.parts(), src.items());
                let mut kinds = Vec::new();
                for (kind, name) in [
                    (CellKind::Fixtures, "fixtures"),
                    (CellKind::Loads, "loads"),
                    (CellKind::Mesh, "mesh controls"),
                ] {
                    if !on_other_item(p, dst, kind, &items).is_empty() {
                        kinds.push(name);
                    }
                }
                if src.is_assembly() && !dst.fine_models.is_empty() {
                    return Err(format!(
                        "'{}' has fine models, which only work with one part. Delete them first.",
                        dst.name
                    ));
                }
                let connectors = &dst.assembly.connectors;
                if (connectors.iter()).any(|c| c.kind.parts(p).iter().any(|x| !parts.contains(x))) {
                    return Err(format!(
                        "'{}' has connectors on its own parts. Delete them first.",
                        dst.name
                    ));
                }
                if !kinds.is_empty() {
                    return Err(format!(
                        "'{}' has {} on faces of its own part. Link or copy its Fixtures, Loads and Mesh after the Geometry, or delete them first.",
                        dst.name,
                        kinds.join(" and ")
                    ));
                }
            }
        }
        CellKind::Material => {}
    }
    Ok(())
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
            let mut kinds = Vec::new();
            let on_old = |t: &Target| match t {
                Target::Edges { section, .. } => Some(*section) != src.section,
                Target::EdgeGroup { group } => {
                    p.edge_group(*group).map(|g| g.section) != src.section
                }
                _ => false,
            };
            if p.fixture_cell(dst.fixture_cell)
                .is_some_and(|c| c.fixtures.iter().any(|f| on_old(&f.target)))
            {
                kinds.push("fixtures");
            }
            if p.load_cell(dst.load_cell)
                .is_some_and(|c| c.loads.iter().any(|l| on_old(&l.target)))
            {
                kinds.push("loads");
            }
            if p.mesh_cell(dst.mesh_cell).is_some_and(|c| {
                c.settings.controls.iter().any(|m| {
                    matches!(&m.region, crate::model::MeshRegion::Target { target } if on_old(target))
                })
            }) {
                kinds.push("mesh controls");
            }
            if !kinds.is_empty() {
                return Err(format!(
                    "'{}' has {} on edges of its own 2D shape. Link or copy its Fixtures, Loads and Mesh after the Geometry, or delete them first.",
                    dst.name,
                    kinds.join(" and ")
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
            dst.assembly.more_parts = src.assembly.more_parts.clone();
            dst.assembly.frames = src.assembly.frames.clone();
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

/// The identity of a study's cell: the parts and frames in any order (and section) for geometry, else
/// the cell id.
fn identity(s: &Study, cell: CellKind) -> (Vec<u64>, Option<SectionId>) {
    match cell {
        CellKind::Geometry => {
            // Ids are unique across the project, so a part and a frame never share one.
            let mut parts: Vec<u64> = s.parts().iter().map(|x| x.0).collect();
            parts.extend(s.frames().iter().map(|x| x.0));
            parts.sort_unstable();
            (parts, s.section)
        }
        CellKind::Material => (vec![s.material_cell.0], None),
        CellKind::Mesh => (vec![s.mesh_cell.0], None),
        CellKind::Fixtures => (vec![s.fixture_cell.0], None),
        CellKind::Loads => (vec![s.load_cell.0], None),
    }
}

/// The other studies that share this cell of `study` (empty: not linked). Geometry is
/// shared when the parts and the 2D shape are the same.
pub fn shared_with(p: &Project, study: StudyId, cell: CellKind) -> Vec<StudyId> {
    let Some(me) = p.study(study) else {
        return Vec::new();
    };
    let mine = identity(me, cell);
    if mine.0.is_empty() {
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
/// "Pine (orthotropic), direction 1 along X, layers stacked in Z", "No material", "Draft (Tet4)", "High (Tri6), 0.2 in", "2 fixtures", "1 load",
/// "bracket.step", "tube.step + 2D shape". Numbers use the project's display units.
pub fn cell_summary(p: &Project, study: StudyId, cell: CellKind) -> String {
    let Some(s) = p.study(study) else {
        return String::new();
    };
    match cell {
        CellKind::Geometry if !s.frames().is_empty() => {
            let count = |n: usize, one: &str| match n {
                1 => format!("1 {one}"),
                n => format!("{n} {one}s"),
            };
            let frames = match s.frames().len() {
                1 => "1 set of beams".to_owned(),
                n => format!("{n} sets of beams"),
            };
            match s.parts().len() {
                0 => frames,
                n => format!("{}, {frames}", count(n, "part")),
            }
        }
        CellKind::Geometry => match s.part.and_then(|id| p.part(id)) {
            None => "No geometry".into(),
            Some(_) if s.is_assembly() => format!("{} parts", s.parts().len()),
            Some(part) if s.dimension.is_2d() => format!("{} + 2D shape", part.step.file_name),
            Some(part) => part.step.file_name.clone(),
        },
        CellKind::Material => {
            if s.is_assembly() || !s.frames().is_empty() {
                let mut names: Vec<&str> = Vec::new();
                for item in s.items() {
                    let material = match item {
                        StudyItem::Part(id) => p.part_material(s, id).map(|(m, _)| m),
                        StudyItem::Frame(id) => p.frame_material(s, id),
                    };
                    let name = material.map_or("No material", |m| &m.name);
                    if !names.contains(&name) {
                        names.push(name);
                    }
                }
                return names.join("; ");
            }
            if let Some((m, _)) = s.part.and_then(|part| p.part_material(s, part))
                && m.orthotropic.is_none()
            {
                return m.name.clone();
            }
            let cell = p.material_cell(s.material_cell);
            match cell.and_then(|c| c.material).and_then(|id| p.material(id)) {
                None => "No material".into(),
                Some(m) => match (m.orthotropic.is_some(), cell) {
                    (true, Some(c)) => format!(
                        "{} (orthotropic), {}",
                        m.name,
                        crate::orthotropic::describe_orientation_on(
                            &c.orientation,
                            s.part.and_then(|part| p.part(part))
                        )
                    ),
                    _ => m.name.clone(),
                },
            }
        }
        CellKind::Mesh => {
            let Some(c) = p.mesh_cell(s.mesh_cell) else {
                return "No mesh settings".into();
            };
            let two_d = s.dimension.is_2d();
            let has_solids = s.parts().iter().any(|id| !p.is_shell(*id));
            let has_shells = s.parts().iter().any(|id| p.is_shell(*id));
            // Only what the study has: solids, else the shells' own choice, else beams.
            let shells_only = !two_d && !has_solids && has_shells;
            let (quality, element) = match (c.settings.element, two_d) {
                _ if shells_only && c.settings.draft_shells => ("Draft", "Tri3"),
                _ if shells_only => ("High", "Tri6"),
                (ElementOrder::Linear, false) => ("Draft", "Tet4"),
                (ElementOrder::Linear, true) => ("Draft", "Tri3"),
                (ElementOrder::Quadratic, false) => ("High", "Tet10"),
                (ElementOrder::Quadratic, true) => ("High", "Tri6"),
            };
            let what = if !has_solids && !has_shells && !s.frames().is_empty() {
                "Beam elements".to_owned()
            } else if !two_d && has_solids && has_shells {
                // Shells have their own choice: both are said.
                let shells = if c.settings.draft_shells {
                    "Draft (Tri3)"
                } else {
                    "High (Tri6)"
                };
                format!("Solids: {quality} ({element}); shells: {shells}")
            } else {
                format!("{quality} ({element})")
            };
            match c.settings.size {
                MeshSize::Auto => what,
                MeshSize::Value { size } => {
                    let u = p.display_units;
                    format!(
                        "{what}, {} {}",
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

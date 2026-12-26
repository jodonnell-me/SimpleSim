//! The "Joints" and "Connectors" folders of the work tree (0.9.4). They show when a 3D
//! study has several parts or a connector; with one part the tree is as before.

use egui_phosphor::regular as icons;
use simplesim_core::assembly::{JointKind, connector_problems, joints_current};
use simplesim_core::{Project, Study};

use crate::status::{Health, TreeChild, TreeRow};

/// The title of the joints folder.
pub const JOINTS: &str = "Joints";
/// The title of the connectors folder.
pub const CONNECTORS: &str = "Connectors";

/// The folders of the study, none for a one-part study without connectors.
pub fn rows(project: &Project, study: Option<&Study>) -> Vec<TreeRow> {
    let Some(study) = study.filter(|s| !s.dimension.is_2d()) else {
        return Vec::new();
    };
    let connectors = &study.assembly.connectors;
    // Joints also join the sheets of one shell and beams to sheets.
    let sheets = study.active_joints().next().is_some()
        || (crate::thin_scene::has_shell(project, study) && !study.frames().is_empty());
    if !study.is_assembly() && connectors.is_empty() && !sheets {
        return Vec::new();
    }
    let joints: Vec<TreeChild> = study
        .active_joints()
        .map(|j| {
            let mut name = j.name.clone();
            if j.kind != JointKind::Bonded {
                name = format!("{name} · {}", j.kind.label());
            }
            if j.suppressed {
                name = format!("{name} (off)");
            }
            let how = if j.by_hand {
                "added by hand"
            } else {
                "found automatically"
            };
            TreeChild {
                id: Some(j.id.0),
                icon: Some(icons::LINK_SIMPLE),
                name,
                summary: format!("{}, {how}", j.kind.label()),
            }
        })
        .collect();
    let mut bad = false;
    let children: Vec<TreeChild> = connectors
        .iter()
        .map(|c| {
            let problems = if c.suppressed {
                Vec::new()
            } else {
                connector_problems(project, &c.kind)
            };
            bad |= !problems.is_empty();
            let name = if c.suppressed {
                format!("{} (off)", c.name)
            } else {
                c.name.clone()
            };
            let summary = if problems.is_empty() {
                c.kind.noun().to_string()
            } else {
                format!("{}: {}", c.kind.noun(), problems.join("; "))
            };
            TreeChild {
                id: Some(c.id.0),
                icon: Some(icons::PUSH_PIN),
                name,
                summary,
            }
        })
        .collect();
    let mut out = Vec::new();
    let overlaps = study
        .assembly
        .search
        .as_ref()
        .map_or(0, |s| s.overlaps.len());
    out.push(TreeRow {
        title: JOINTS,
        health: Health::from_bool(overlaps == 0 && joints_current(project, study.id)),
        summary: match (overlaps, joints.len()) {
            (0, 0) => "No joints".to_string(),
            (0, n) => format!("{n} joints"),
            _ => "Some parts go into each other".to_string(),
        },
        children: joints,
    });
    if !study.is_assembly() && !sheets {
        out.clear();
    }
    // A shell with beams has joints but no connectors.
    if !study.is_assembly() && connectors.is_empty() {
        return out;
    }
    out.push(TreeRow {
        title: CONNECTORS,
        health: Health::from_bool(!bad),
        summary: if children.is_empty() {
            "No connectors. Right-click to add one.".to_string()
        } else {
            format!("{} connectors", children.len())
        },
        children,
    });
    out
}

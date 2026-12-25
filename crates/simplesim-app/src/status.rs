//! Statuses for the work tree and the study manager: is each part of the study ready
//! (✓) or does it need attention (⚠). Pure functions of the project and the study.

use simplesim_core::run::{RunResults, study_inputs_hash};
use simplesim_core::split::{EdgeEnd, SplitAt, SplitLineKind};
use simplesim_core::{ElementOrder, MeshSize, Project, Quantity, Study, StudyId};

use crate::results::ResultsStore;
use crate::run::RunWorker;
use crate::summary::{fixture_summary, fmt_number, load_summary, needs_faces};

/// Whether an item is ready or needs attention.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Health {
    /// Ready (✓).
    Ready,
    /// Needs attention (⚠).
    NeedsAttention,
}

impl Health {
    /// Ready when `ok` is true.
    pub fn from_bool(ok: bool) -> Self {
        if ok {
            Self::Ready
        } else {
            Self::NeedsAttention
        }
    }
}

/// One item listed under a work tree row (a fixture, a load, a face group).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TreeChild {
    /// Global id of the fixture, load or face group, if the item can be edited from the tree.
    pub id: Option<u64>,
    /// The toolbar icon of the item's kind (fixtures and loads only).
    pub icon: Option<&'static str>,
    /// The item's name.
    pub name: String,
    /// One-line summary, shown on hover.
    pub summary: String,
}

/// One row of the work tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TreeRow {
    /// Row title, for example "Fixtures".
    pub title: &'static str,
    /// ✓ or ⚠.
    pub health: Health,
    /// One-line summary, shown on hover.
    pub summary: String,
    /// Items listed under the row.
    pub children: Vec<TreeChild>,
}

/// The status of a study as the window shows it. Derived from the run and the results in
/// the window; nothing is written into the project.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiStudyStatus {
    /// The results match the study as it is now.
    UpToDate,
    /// The study changed since its results, or it has never run.
    NeedsReRun,
    /// The study is being run now.
    Running,
    /// The last run of this study failed.
    Failed,
}

/// Plain-English study status.
pub fn ui_status_text(status: UiStudyStatus) -> &'static str {
    match status {
        UiStudyStatus::UpToDate => "Results up to date",
        UiStudyStatus::NeedsReRun => "Needs re-run",
        UiStudyStatus::Running => "Running",
        UiStudyStatus::Failed => "Last run failed",
    }
}

/// The status of `study` from what is known about runs: which study is running, which
/// study's last run failed, and the latest results (with the study they belong to).
/// Running wins over Failed, Failed over up to date, and anything else needs a re-run.
pub fn ui_status(
    project: &Project,
    study: &Study,
    running: Option<StudyId>,
    failed: Option<StudyId>,
    results: Option<&RunResults>,
) -> UiStudyStatus {
    if running == Some(study.id) {
        return UiStudyStatus::Running;
    }
    if failed == Some(study.id) {
        return UiStudyStatus::Failed;
    }
    let up_to_date = results
        .filter(|r| r.study == study.id)
        .zip(study_inputs_hash(project, study.id))
        .is_some_and(|(r, now)| r.inputs_hash == now);
    if up_to_date {
        UiStudyStatus::UpToDate
    } else {
        UiStudyStatus::NeedsReRun
    }
}

/// [`ui_status`] for the window's current run and results.
pub fn derived_status(
    project: &Project,
    study: &Study,
    run: &RunWorker,
    results: &ResultsStore,
) -> UiStudyStatus {
    ui_status(
        project,
        study,
        run.running_study(),
        run.failed_study(),
        results.get(study.id).map(|r| &*r.results),
    )
}

/// The three lines of "Part info" in the viewport: part, material and study status.
pub fn part_info(
    project: &Project,
    study: Option<&Study>,
    run: &RunWorker,
    results: &ResultsStore,
) -> [String; 3] {
    let part = study
        .and_then(|s| s.part)
        .and_then(|id| project.part(id))
        .map_or_else(|| "none yet".to_owned(), |p| p.name.clone());
    let material = material_name(project, study).unwrap_or_else(|| "none chosen".to_owned());
    let status = study
        .map(|s| ui_status_text(derived_status(project, s, run, results)).to_owned())
        .unwrap_or_else(|| "no study".to_owned());
    let several = crate::parts_scene::assembly_parts(project, study).len();
    let beams_only = study.is_some_and(|s| s.parts().is_empty() && !s.frames().is_empty());
    let part = if beams_only { "beams".to_owned() } else { part };
    let part = match several {
        0 => format!("Part: {part}"),
        n => format!("Parts: {n}"),
    };
    [
        part,
        format!("Material: {material}"),
        format!("Study: {status}"),
    ]
}

/// True if the study has a part or beams.
pub fn part_health(project: &Project, study: Option<&Study>) -> Health {
    let beams = study.is_some_and(|s| s.frames().iter().any(|f| project.frame(*f).is_some()));
    let ok = beams
        || study
            .and_then(|s| s.part)
            .and_then(|id| project.part(id))
            .is_some();
    Health::from_bool(ok)
}

/// The material of the study's parts: its name, or "several" when the parts differ.
/// `None` when a part has none (or, without a part, the study has none).
fn material_name(project: &Project, study: Option<&Study>) -> Option<String> {
    let study = study?;
    let parts = study.parts();
    if parts.is_empty() && study.frames().is_empty() {
        let id = project.material_cell(study.material_cell)?.material?;
        return project.material(id).map(|m| m.name.clone());
    }
    let mut names = Vec::new();
    for part in parts {
        names.push(project.part_material(study, part)?.0.name.as_str());
    }
    for frame in study.frames() {
        names.push(project.frame_material(study, *frame)?.name.as_str());
    }
    names.dedup();
    match names.as_slice() {
        [one] => Some((*one).to_owned()),
        _ => Some("several".to_owned()),
    }
}

/// True if every part of the study has a material.
pub fn material_health(project: &Project, study: Option<&Study>) -> Health {
    Health::from_bool(material_name(project, study).is_some())
}

/// True if the study has at least one fixture that is not switched off, and none that
/// is switched on needs faces.
pub fn fixtures_health(project: &Project, study: Option<&Study>) -> Health {
    let ok = study
        .and_then(|s| project.fixture_cell(s.fixture_cell))
        .is_some_and(|c| {
            let on = || c.fixtures.iter().filter(|f| !f.suppressed);
            on().next().is_some() && !on().any(|f| needs_faces(project, &f.target))
        });
    Health::from_bool(ok)
}

/// True if the study has at least one load that is not switched off, and none that is
/// switched on needs faces.
pub fn loads_health(project: &Project, study: Option<&Study>) -> Health {
    let ok = study
        .and_then(|s| project.load_cell(s.load_cell))
        .is_some_and(|c| {
            let on = || c.loads.iter().filter(|l| !l.suppressed);
            on().next().is_some() && !on().any(|l| needs_faces(project, &l.target))
        });
    Health::from_bool(ok)
}

/// The mesh always has a default, so it is always ready.
pub fn mesh_health(_project: &Project, _study: Option<&Study>) -> Health {
    Health::Ready
}

/// True when the results match the set-up.
pub fn results_health(
    project: &Project,
    study: Option<&Study>,
    run: &RunWorker,
    results: &ResultsStore,
) -> Health {
    Health::from_bool(
        study.is_some_and(|s| derived_status(project, s, run, results) == UiStudyStatus::UpToDate),
    )
}

/// The rows of the work tree for the active study, in display order.
pub fn tree_rows(
    project: &Project,
    study: Option<&Study>,
    run: &RunWorker,
    results: &ResultsStore,
) -> Vec<TreeRow> {
    let part_name = study
        .and_then(|s| s.part)
        .and_then(|id| project.part(id))
        .map(|p| p.name.clone());
    let material_name = material_name(project, study);

    let fixtures: Vec<TreeChild> = study
        .and_then(|s| project.fixture_cell(s.fixture_cell))
        .map(|c| {
            c.fixtures
                .iter()
                .map(|f| TreeChild {
                    id: Some(f.id.0),
                    icon: Some(crate::layout::kind_icons::fixture_icon(&f.kind)),
                    name: f.name.clone(),
                    summary: fixture_summary(project, f),
                })
                .collect()
        })
        .unwrap_or_default();
    let loads: Vec<TreeChild> = study
        .and_then(|s| project.load_cell(s.load_cell))
        .map(|c| {
            c.loads
                .iter()
                .map(|l| TreeChild {
                    id: Some(l.id.0),
                    icon: Some(crate::layout::kind_icons::load_icon(&l.kind)),
                    name: l.name.clone(),
                    summary: load_summary(project, l),
                })
                .collect()
        })
        .unwrap_or_default();
    let mesh_summary = study
        .and_then(|s| project.mesh_cell(s.mesh_cell))
        .map(|c| {
            let size = match c.settings.size {
                MeshSize::Auto => "Automatic size".to_owned(),
                MeshSize::Value { size } => format!("Element size {} mm", fmt_number(size)),
            };
            // Only what the study has: solids, else the shells' own choice, else beams.
            let kind = match study {
                Some(s)
                    if s.parts().iter().all(|p| project.is_shell(*p))
                        && !(s.parts().is_empty() && s.frames().is_empty()) =>
                {
                    match (s.parts().is_empty(), c.settings.draft_shells) {
                        (true, _) => "beam elements",
                        (false, true) => "draft",
                        (false, false) => "high quality",
                    }
                }
                _ => match c.settings.element {
                    ElementOrder::Linear => "draft",
                    ElementOrder::Quadratic => "high quality",
                },
            };
            // Solids and shells in one study have a choice each.
            let both = study.is_some_and(|s| {
                !s.dimension.is_2d()
                    && s.parts().iter().any(|p| project.is_shell(*p))
                    && s.parts().iter().any(|p| !project.is_shell(*p))
            });
            if both {
                let shells = if c.settings.draft_shells {
                    "draft"
                } else {
                    "high quality"
                };
                format!("{size}, solids {kind}, shells {shells}")
            } else {
                format!("{size}, {kind}")
            }
        })
        .unwrap_or_else(|| "Automatic size, draft".into());
    let face_groups: Vec<TreeChild> = project
        .face_groups
        .iter()
        .map(|g| TreeChild {
            id: Some(g.id.0),
            icon: None,
            name: g.name.clone(),
            summary: if g.faces.is_empty() {
                "No faces (needs faces: pick them again)".to_owned()
            } else {
                format!("{} faces", g.faces.len())
            },
        })
        .collect();
    // A 2D study has edge groups (of its own section) instead of face groups.
    let two_d_section = study.filter(|s| s.dimension.is_2d()).map(|s| s.section);
    let edge_groups: Vec<TreeChild> = project
        .edge_groups
        .iter()
        .filter(|g| two_d_section.is_some_and(|s| s == Some(g.section)))
        .map(|g| TreeChild {
            id: Some(g.id.0),
            icon: None,
            name: g.name.clone(),
            summary: format!("{} edges", g.edges.len()),
        })
        .collect();

    // Several parts: a "Parts" folder instead of the "Part" row.
    let several = crate::parts_scene::assembly_parts(project, study);
    let mut rows = vec![
        TreeRow {
            title: "Part",
            health: part_health(project, study),
            summary: part_name.unwrap_or_else(|| {
                if study.is_some_and(|s| !s.frames().is_empty()) {
                    "No part (beams only)".into()
                } else {
                    "No part yet".into()
                }
            }),
            children: Vec::new(),
        },
        TreeRow {
            title: "Material",
            health: material_health(project, study),
            summary: material_name.unwrap_or_else(|| "No material chosen".into()),
            children: Vec::new(),
        },
        TreeRow {
            title: "Fixtures",
            health: fixtures_health(project, study),
            summary: if fixtures.is_empty() {
                "No fixtures yet".into()
            } else {
                format!("{} fixtures", fixtures.len())
            },
            children: fixtures,
        },
        TreeRow {
            title: "External loads",
            health: loads_health(project, study),
            summary: if loads.is_empty() {
                "No loads yet".into()
            } else {
                format!("{} loads", loads.len())
            },
            children: loads,
        },
        TreeRow {
            title: "Mesh",
            health: mesh_health(project, study),
            summary: mesh_summary,
            children: Vec::new(),
        },
        TreeRow {
            title: "Results",
            health: results_health(project, study, run, results),
            summary: study
                .map(|s| ui_status_text(derived_status(project, s, run, results)).to_owned())
                .unwrap_or_else(|| "No study yet".into()),
            children: Vec::new(),
        },
        if two_d_section.is_some() {
            TreeRow {
                title: "Edge groups",
                health: Health::Ready,
                summary: if edge_groups.is_empty() {
                    "No edge groups yet".into()
                } else {
                    format!("{} edge groups", edge_groups.len())
                },
                children: edge_groups,
            }
        } else {
            TreeRow {
                title: "Face groups",
                health: Health::Ready,
                summary: if face_groups.is_empty() {
                    "No face groups yet".into()
                } else {
                    format!("{} face groups", face_groups.len())
                },
                children: face_groups,
            }
        },
        TreeRow {
            title: "Diagrams and probes",
            health: Health::Ready,
            summary: "None yet".into(),
            children: Vec::new(),
        },
    ];
    if !several.is_empty() {
        rows[0] = TreeRow {
            title: crate::layout::parts_tree::FOLDER,
            health: Health::Ready,
            summary: format!("{} parts in this study", several.len()),
            children: Vec::new(),
        };
    }
    // Below the material: what holds the parts together.
    for (i, row) in crate::status_assembly::rows(project, study)
        .into_iter()
        .enumerate()
    {
        rows.insert(2 + i, row);
    }
    if let Some(row) = shape_row(project, study) {
        rows.insert(1, row);
    }
    // Below the part (and below the 2D shape of a 2D study), only when there is a split.
    let after = if study.is_some_and(|s| s.dimension.is_2d()) {
        2
    } else {
        1
    };
    if let Some(row) = split_row(project, study) {
        rows.insert(after.min(rows.len()), row);
    }
    rows
}

/// The "Split lines" row: the split lines of the study's part (3D) or the split points of
/// its 2D shape. `None` when there is none.
fn split_row(project: &Project, study: Option<&Study>) -> Option<TreeRow> {
    let study = study?;
    let units = project.display_units;
    let unit = units.unit_label(Quantity::Length);
    let show = |mm: f64| fmt_number(units.to_display(Quantity::Length, mm));
    let child = |id: u64, name: &str, summary: String| TreeChild {
        id: Some(id),
        icon: Some(crate::layout::kind_icons::SPLIT),
        name: name.to_owned(),
        summary: format!("{summary} Double-click to change."),
    };
    let children: Vec<TreeChild> = if study.dimension.is_2d() {
        let section = study.section.and_then(|id| project.section(id))?;
        section
            .split_points
            .iter()
            .map(|p| {
                let from = match p.place.from {
                    EdgeEnd::Start => "start",
                    EdgeEnd::End => "end",
                };
                let at = match p.place.at {
                    SplitAt::Percent { percent } => format!("{}%", fmt_number(percent)),
                    SplitAt::Distance { distance } => format!("{} {unit}", show(distance)),
                };
                let text = format!("Edge {}, {at} from the {from}.", p.place.edge.0);
                child(p.id.0, &p.name, text)
            })
            .collect()
    } else {
        let part = study.part.and_then(|id| project.part(id))?;
        part.split_lines
            .iter()
            .map(|l| {
                let text = match &l.kind {
                    SplitLineKind::Plane { .. } => "Plane cut.".to_owned(),
                    SplitLineKind::Circle { diameter, .. } => {
                        format!("Circle, diameter {} {unit}.", show(*diameter))
                    }
                    SplitLineKind::Line { .. } => "Line between two points.".to_owned(),
                    SplitLineKind::Offset { distance, .. } => {
                        format!("{} {unit} from an edge.", show(*distance))
                    }
                };
                child(l.id.0, &l.name, text)
            })
            .collect()
    };
    (!children.is_empty()).then(|| TreeRow {
        title: crate::editors::splits::FOLDER,
        health: Health::Ready,
        summary: format!("{} splits", children.len()),
        children,
    })
}

/// The "Coordinate systems" row (Advanced mode only; the caller leaves it out in Simple
/// mode): one child per system, with its icon. Double-clicking the row itself makes a new one.
pub fn coordinate_systems_row(project: &Project) -> TreeRow {
    let children: Vec<TreeChild> = project
        .coordinate_systems
        .iter()
        .map(|c| TreeChild {
            id: Some(c.id.0),
            icon: Some(crate::layout::kind_icons::COORDINATE_SYSTEM),
            name: c.name.clone(),
            summary: coordinate_system_summary(project, c),
        })
        .collect();
    TreeRow {
        title: crate::editors::coord_system::FOLDER,
        health: Health::Ready,
        summary: if children.is_empty() {
            "None yet. Double-click to make one.".into()
        } else {
            format!("{} coordinate systems", children.len())
        },
        children,
    }
}

/// One line about a coordinate system: how it was made, and what it is used by.
fn coordinate_system_summary(
    project: &Project,
    c: &simplesim_core::coords::CoordinateSystem,
) -> String {
    use simplesim_core::coords::CsDefinition;
    let made = match c.definition {
        CsDefinition::ThreePoints { .. } => "Made from three points",
        CsDefinition::FaceEdge { .. } => "Made from a face and an edge",
        CsDefinition::Typed { .. } => "Typed origin and angles",
    };
    let units = project.display_units;
    let unit = units.unit_label(Quantity::Length);
    let o = c.frame.origin;
    format!(
        "{made}. Origin ({}, {}, {}) {unit}. Double-click to change.",
        fmt_number(units.to_display(Quantity::Length, o.x)),
        fmt_number(units.to_display(Quantity::Length, o.y)),
        fmt_number(units.to_display(Quantity::Length, o.z)),
    )
}

/// The "2D shape" row of a 2D study: its section, which opens the 2D shape panel when
/// double-clicked. `None` for a 3D study.
fn shape_row(project: &Project, study: Option<&Study>) -> Option<TreeRow> {
    let study = study.filter(|s| s.dimension.is_2d())?;
    let section = study.section.and_then(|id| project.section(id));
    let children: Vec<TreeChild> = section
        .map(|s| TreeChild {
            id: Some(s.id.0),
            icon: None,
            name: s.name.clone(),
            summary: shape_summary(s),
        })
        .into_iter()
        .collect();
    Some(TreeRow {
        title: "2D shape",
        health: Health::from_bool(section.is_some()),
        summary: match section {
            Some(s) => shape_summary(s),
            None => "Pick the 2D shape for this study".into(),
        },
        children,
    })
}

/// One line about a section for the work tree: where it comes from and how many edges.
fn shape_summary(section: &simplesim_core::Section) -> String {
    let from = match &section.source {
        simplesim_core::SectionSource::Plane { .. } => "A plane through the part",
        simplesim_core::SectionSource::FlatFace { .. } => "A flat face",
    };
    let edges = section.edges.len();
    if edges == 0 {
        format!("{from}. Double-click to change.")
    } else {
        format!("{from}, {edges} edges. Double-click to change.")
    }
}

/// The cells of a study column in the study manager: name and status.
pub fn study_cells(
    project: &Project,
    study: &Study,
    run: &RunWorker,
    results: &ResultsStore,
) -> Vec<(&'static str, Health)> {
    vec![
        ("Geometry", part_health(project, Some(study))),
        ("Material", material_health(project, Some(study))),
        ("Mesh", mesh_health(project, Some(study))),
        ("Fixtures", fixtures_health(project, Some(study))),
        ("Loads", loads_health(project, Some(study))),
        (
            "Results",
            results_health(project, Some(study), run, results),
        ),
    ]
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use simplesim_core::{
        Command, Dimension, Face, FaceId, FaceKind, FixtureKind, Material, MaterialId,
        MaterialSource, PartId, Session, StepFile, Target, Vec3,
    };

    fn face(id: u32) -> Face {
        Face {
            id: FaceId(id),
            kind: FaceKind::Plane,
            area: 10.0,
            centroid: Vec3::new(0.0, 0.0, 0.0),
            normal: Some(Vec3::new(0.0, 0.0, 1.0)),
            axis: None,
            radius: None,
            fingerprint: format!("plane {id}"),
        }
    }

    fn statuses(project: &Project) -> Vec<(&'static str, Health)> {
        let study = project.studies.first();
        tree_rows(project, study, &RunWorker::new(), &ResultsStore::new())
            .into_iter()
            .map(|r| (r.title, r.health))
            .collect()
    }

    fn health_of(list: &[(&'static str, Health)], title: &str) -> Health {
        list.iter().find(|(t, _)| *t == title).unwrap().1
    }

    #[test]
    fn tree_has_the_eight_rows_in_order() {
        let project = Project::new("p");
        let titles: Vec<&str> = tree_rows(&project, None, &RunWorker::new(), &ResultsStore::new())
            .iter()
            .map(|r| r.title)
            .collect();
        assert_eq!(
            titles,
            vec![
                "Part",
                "Material",
                "Fixtures",
                "External loads",
                "Mesh",
                "Results",
                "Face groups",
                "Diagrams and probes",
            ]
        );
    }

    #[test]
    fn part_info_says_none_yet_for_an_empty_study() {
        let project = Project::new("p");
        let lines = part_info(&project, None, &RunWorker::new(), &ResultsStore::new());
        assert_eq!(lines[0], "Part: none yet");
        assert_eq!(lines[1], "Material: none chosen");
        assert_eq!(lines[2], "Study: no study");
    }

    #[test]
    fn empty_project_needs_attention_except_mesh() {
        let mut session = Session::new(Project::new("p"));
        session
            .apply(Command::NewStudy {
                name: "Study 1".into(),
                dimension: Dimension::Solid3d,
                part: None,
                section: None,
            })
            .unwrap();
        let list = statuses(session.project());
        assert_eq!(health_of(&list, "Part"), Health::NeedsAttention);
        assert_eq!(health_of(&list, "Material"), Health::NeedsAttention);
        assert_eq!(health_of(&list, "Fixtures"), Health::NeedsAttention);
        assert_eq!(health_of(&list, "External loads"), Health::NeedsAttention);
        assert_eq!(health_of(&list, "Mesh"), Health::Ready);
        assert_eq!(health_of(&list, "Results"), Health::NeedsAttention);
    }

    #[test]
    fn full_set_up_is_ready_except_results_until_run() {
        let mut session = Session::new(Project::new("p"));
        session
            .apply(Command::NewStudy {
                name: "Study 1".into(),
                dimension: Dimension::Solid3d,
                part: None,
                section: None,
            })
            .unwrap();
        let study = session.project().studies[0].id;
        let part = session
            .apply(Command::AddPart {
                name: "Bracket".into(),
                step: StepFile::new("b.step", b"x".to_vec()),
                faces: vec![face(1), face(2)],
                edges: Vec::new(),
            })
            .unwrap()
            .created[0];
        session
            .apply(Command::SetStudyPart {
                study,
                part: Some(PartId(part)),
            })
            .unwrap();
        let material = session
            .apply(Command::AddMaterial {
                material: Material {
                    orthotropic: None,
                    id: MaterialId(0),
                    name: "Steel".into(),
                    youngs_modulus: 200_000.0,
                    poisson_ratio: 0.3,
                    density: 7.85e-9,
                    yield_strength: Some(250.0),
                    ultimate_strength: None,
                    compressive_strength: None,
                    notes: String::new(),
                    source: MaterialSource::User,
                },
            })
            .unwrap()
            .created[0];
        session
            .apply(Command::SetStudyMaterial {
                study,
                material: Some(MaterialId(material)),
            })
            .unwrap();
        session
            .apply(Command::AddFixture {
                study,
                name: "Base".into(),
                target: Target::Faces {
                    part: PartId(part),
                    faces: vec![FaceId(1)],
                },
                kind: FixtureKind::Fixed,
            })
            .unwrap();
        session
            .apply(Command::AddLoad {
                study,
                name: "Push".into(),
                target: Target::Faces {
                    part: PartId(part),
                    faces: vec![FaceId(2)],
                },
                kind: simplesim_core::LoadKind::Pressure {
                    value: simplesim_core::Magnitude::Value(1.0),
                },
            })
            .unwrap();

        let list = statuses(session.project());
        assert_eq!(health_of(&list, "Part"), Health::Ready);
        assert_eq!(health_of(&list, "Material"), Health::Ready);
        assert_eq!(health_of(&list, "Fixtures"), Health::Ready);
        assert_eq!(health_of(&list, "External loads"), Health::Ready);
        assert_eq!(health_of(&list, "Mesh"), Health::Ready);
        assert_eq!(health_of(&list, "Results"), Health::NeedsAttention);

        let rows = tree_rows(
            session.project(),
            session.project().studies.first(),
            &RunWorker::new(),
            &ResultsStore::new(),
        );
        let fixtures = rows.iter().find(|r| r.title == "Fixtures").unwrap();
        assert_eq!(fixtures.children[0].summary, "Fixed on 1 face");
        let loads = rows.iter().find(|r| r.title == "External loads").unwrap();
        assert_eq!(loads.children[0].summary, "Pressure 1 MPa on 1 face");
    }

    #[test]
    fn switching_off_the_only_fixture_needs_attention() {
        let mut session = Session::new(Project::new("p"));
        session
            .apply(Command::NewStudy {
                name: "Study 1".into(),
                dimension: Dimension::Solid3d,
                part: None,
                section: None,
            })
            .unwrap();
        let study = session.project().studies[0].id;
        let fixture = session
            .apply(Command::AddFixture {
                study,
                name: "Base".into(),
                target: Target::Body,
                kind: FixtureKind::Fixed,
            })
            .unwrap()
            .created[0];
        let project = session.project().clone();
        assert_eq!(
            fixtures_health(&project, project.studies.first()),
            Health::Ready
        );
        session
            .apply(Command::SetSuppressed {
                id: fixture,
                suppressed: true,
            })
            .unwrap();
        let project = session.project().clone();
        assert_eq!(
            fixtures_health(&project, project.studies.first()),
            Health::NeedsAttention
        );
    }
}

#[cfg(test)]
mod derived_tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::document::Document;
    use simplesim_core::run::FeMesh;
    use simplesim_core::{Command, ElementOrder, MeshSettings};
    use std::sync::Arc;

    fn results_for(study: StudyId, hash: &str) -> RunResults {
        RunResults {
            error_estimate: None,
            adaptive: None,
            assembly: None,
            thin: None,
            strain: Vec::new(),
            reactions: Vec::new(),
            dimension: simplesim_core::Dimension::Solid3d,
            study,
            inputs_hash: hash.to_string(),
            mesh: Arc::new(FeMesh::default()),
            displacement: vec![],
            stress: vec![],
            von_mises: vec![],
            yield_strength: None,
            ultimate_strength: None,
            compressive_strength: None,
            reaction_total: [0.0; 3],
            applied_total: [0.0; 3],
            checks: Default::default(),
            mesh_seconds: 0.0,
            solve_seconds: 0.0,
        }
    }

    #[test]
    fn the_four_states() {
        let doc = Document::new();
        let project = doc.project();
        let study = doc.active_study().unwrap();
        let hash = study_inputs_hash(project, study.id).unwrap();
        let results = results_for(study.id, &hash);

        assert_eq!(
            ui_status(project, study, None, None, None),
            UiStudyStatus::NeedsReRun
        );
        assert_eq!(
            ui_status(project, study, Some(study.id), None, None),
            UiStudyStatus::Running
        );
        assert_eq!(
            ui_status(project, study, None, Some(study.id), None),
            UiStudyStatus::Failed
        );
        assert_eq!(
            ui_status(project, study, None, None, Some(&results)),
            UiStudyStatus::UpToDate
        );
    }

    #[test]
    fn results_of_another_study_do_not_count() {
        let doc = Document::new();
        let project = doc.project();
        let study = doc.active_study().unwrap();
        let hash = study_inputs_hash(project, study.id).unwrap();
        let other = results_for(StudyId(study.id.0 + 100), &hash);
        assert_eq!(
            ui_status(project, study, None, None, Some(&other)),
            UiStudyStatus::NeedsReRun
        );
    }

    #[test]
    fn edit_then_undo_moves_between_needs_re_run_and_up_to_date() {
        let mut doc = Document::new();
        let id = doc.active_study().unwrap().id;
        let hash = study_inputs_hash(doc.project(), id).unwrap();
        let results = results_for(id, &hash);
        let state = |doc: &Document| {
            let study = doc.project().study(id).unwrap();
            ui_status(doc.project(), study, None, None, Some(&results))
        };
        assert_eq!(state(&doc), UiStudyStatus::UpToDate);

        doc.apply(Command::SetMeshSettings {
            study: id,
            settings: MeshSettings {
                element: ElementOrder::Quadratic,
                ..MeshSettings::default()
            },
        })
        .unwrap();
        assert_eq!(state(&doc), UiStudyStatus::NeedsReRun);

        assert!(doc.undo().is_some());
        assert_eq!(state(&doc), UiStudyStatus::UpToDate);
    }

    #[test]
    fn status_text_is_plain_english() {
        assert_eq!(
            ui_status_text(UiStudyStatus::UpToDate),
            "Results up to date"
        );
        assert_eq!(ui_status_text(UiStudyStatus::NeedsReRun), "Needs re-run");
        assert_eq!(ui_status_text(UiStudyStatus::Running), "Running");
        assert_eq!(ui_status_text(UiStudyStatus::Failed), "Last run failed");
    }
}

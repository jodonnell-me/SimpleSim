//! New section edges for a re-imported part (issue #121).
//!
//! `Command::ReplacePartGeometry` takes the new edges of the part's sections from the
//! caller, because the core never calls Gmsh. [`reimport_sections`] works them out:
//! for each section of the part it finds where the section will be cut
//! (`simplesim_core::reimport::section_source_after`), cuts the new part there with
//! [`section_shape`], and checks the new edges with the `UpdateSection` rules
//! (`simplesim_core::reimport::check_section_edges`). A section that fails any step is
//! left out, so it keeps its old 2D shape, and the reason is given in plain English.

use std::sync::Arc;

use simplesim_core::reimport::{check_section_edges, section_source_after};
use simplesim_core::{Face, Part, PartBody, PartId, Project, SectionEdges, StepFile};

use crate::section::section_shape;

/// The section edges to send with `ReplacePartGeometry`, and the sections left out.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SectionUpdates {
    /// New edges for each section that could be updated.
    pub edges: Vec<SectionEdges>,
    /// One plain-English line per section that keeps its old 2D shape, with the reason.
    pub kept: Vec<String>,
    /// The section and reason of each line of `kept`.
    pub kept_of: Vec<(simplesim_core::SectionId, String)>,
}

impl SectionUpdates {
    /// The ids of the sections that get new edges (for `reimport::plan`).
    pub fn updated(&self) -> Vec<simplesim_core::SectionId> {
        self.edges.iter().map(|e| e.section).collect()
    }
}

/// Works out the new edges of every section of `part` once the part's file becomes
/// `step` with faces `faces`. Uses Gmsh (one cut per section).
pub fn reimport_sections(
    project: &Project,
    part: PartId,
    step: &StepFile,
    faces: &[Face],
) -> SectionUpdates {
    reimport_body_sections(project, part, step, None, faces)
}

/// [`reimport_sections`] for a part that becomes `body` of the new file.
pub(crate) fn reimport_body_sections(
    project: &Project,
    part: PartId,
    step: &StepFile,
    body: Option<&PartBody>,
    faces: &[Face],
) -> SectionUpdates {
    let mut out = SectionUpdates::default();
    let Some(old) = project.part(part) else {
        return out;
    };
    let new_part = Part {
        body: body.cloned(),
        placement: None,
        file_geometry: None,
        shell: None,
        id: old.id,
        name: old.name.clone(),
        step: step.clone(),
        faces: Arc::new(faces.to_vec()),
        edges: Default::default(),
        division: None,
        split_lines: Vec::new(),
    };
    for s in project.sections.iter().filter(|s| s.part == part) {
        let result = section_source_after(project, s.id, faces)
            .and_then(|source| {
                section_shape(&new_part, &source, &s.axes, s.axis.as_ref())
                    .map_err(|e| e.to_string())
            })
            .and_then(|shape| {
                let update = SectionEdges {
                    section: s.id,
                    edges: shape.edges,
                };
                check_section_edges(project, &update).map(|()| update)
            });
        match result {
            Ok(update) => out.edges.push(update),
            Err(reason) => {
                let line = format!("Section '{}' keeps its old 2D shape: {reason}", s.name);
                out.kept_of.push((s.id, line.clone()));
                out.kept.push(line);
            }
        }
    }
    out
}

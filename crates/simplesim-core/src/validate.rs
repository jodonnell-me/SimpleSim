//! Project checks. Messages are plain English for the user.
//!
//! Material rules: E > 0, 0 <= nu < 0.5 (strictly incompressible 0.5 is rejected
//! because the solver would divide by zero), density > 0.

use crate::model::*;
use std::collections::HashSet;

/// A problem found in a project.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    /// What is wrong, in plain English.
    pub message: String,
}

impl Project {
    /// Checks the whole project and lists every problem found (empty = fine).
    pub fn validate(&self) -> Vec<Problem> {
        let mut out: Vec<String> = Vec::new();
        self.check_ids(&mut out);
        self.check_references(&mut out);
        self.check_materials(&mut out);
        for s in &self.studies {
            self.check_study(s, &mut out);
        }
        out.into_iter().map(|message| Problem { message }).collect()
    }

    fn check_ids(&self, out: &mut Vec<String>) {
        let mut all: Vec<(u64, &str)> = Vec::new();
        macro_rules! add {
            ($($f:ident),*) => {$(
                all.extend(self.$f.iter().map(|o| (o.id.0, o.name.as_str())));
            )*};
        }
        add!(
            parts,
            face_groups,
            materials,
            material_cells,
            mesh_cells,
            fixture_cells,
            load_cells,
            sections,
            edge_groups,
            studies
        );
        for c in &self.fixture_cells {
            all.extend(c.fixtures.iter().map(|f| (f.id.0, f.name.as_str())));
        }
        for c in &self.load_cells {
            all.extend(c.loads.iter().map(|l| (l.id.0, l.name.as_str())));
        }
        let mut seen = HashSet::new();
        for (id, name) in all {
            if !seen.insert(id) {
                out.push(format!(
                    "'{name}' reuses id {id}, which another item already has."
                ));
            }
            if id >= self.next_id {
                out.push(format!(
                    "'{name}' has id {id}, which is not below the project's next free id ({}).",
                    self.next_id
                ));
            }
        }
    }

    fn check_references(&self, out: &mut Vec<String>) {
        for g in &self.face_groups {
            match self.part(g.part) {
                None => out.push(format!(
                    "Face group '{}' uses part {}, which does not exist.",
                    g.name, g.part
                )),
                Some(p) if !p.faces.is_empty() => {
                    for f in &g.faces {
                        if !p.faces.iter().any(|x| x.id == *f) {
                            out.push(format!(
                                "Face group '{}' includes face {}, which is not on part '{}'.",
                                g.name, f.0, p.name
                            ));
                        }
                    }
                }
                Some(_) => {}
            }
        }
        for c in &self.material_cells {
            if let Some(m) = c.material
                && self.material(m).is_none()
            {
                out.push(format!(
                    "Material cell '{}' uses material {m}, which does not exist.",
                    c.name
                ));
            }
        }
        for e in &self.edge_groups {
            if self.section(e.section).is_none() {
                out.push(format!(
                    "Edge group '{}' uses section {}, which does not exist.",
                    e.name, e.section
                ));
            }
        }
        for s in &self.sections {
            match self.part(s.part) {
                None => out.push(format!(
                    "Section '{}' uses part {}, which does not exist.",
                    s.name, s.part
                )),
                Some(p) => {
                    if let SectionSource::FlatFace { face } = &s.source
                        && !p.faces.is_empty()
                        && !p.faces.iter().any(|f| f.id == *face)
                    {
                        out.push(format!(
                            "Section '{}' uses face {}, which is not on part '{}'.",
                            s.name, face.0, p.name
                        ));
                    }
                }
            }
        }
        for c in &self.mesh_cells {
            for m in &c.settings.controls {
                if let MeshRegion::Target { target } = &m.region {
                    self.check_target(target, &format!("A mesh control in '{}'", c.name), out);
                }
            }
        }
        for c in &self.fixture_cells {
            for f in &c.fixtures {
                self.check_target(&f.target, &format!("Fixture '{}'", f.name), out);
            }
        }
        for c in &self.load_cells {
            for l in &c.loads {
                self.check_target(&l.target, &format!("Load '{}'", l.name), out);
            }
        }
    }

    fn check_target(&self, t: &Target, who: &str, out: &mut Vec<String>) {
        match t {
            Target::Faces { part, faces } => match self.part(*part) {
                None => out.push(format!("{who} uses part {part}, which does not exist.")),
                Some(p) if !p.faces.is_empty() => {
                    for f in faces {
                        if !p.faces.iter().any(|x| x.id == *f) {
                            out.push(format!(
                                "{who} uses face {}, which is not on part '{}'.",
                                f.0, p.name
                            ));
                        }
                    }
                }
                Some(_) => {}
            },
            Target::FaceGroup { group } => {
                if self.face_group(*group).is_none() {
                    out.push(format!(
                        "{who} uses face group {group}, which does not exist."
                    ));
                }
            }
            Target::Edges { section, .. } => {
                if self.section(*section).is_none() {
                    out.push(format!(
                        "{who} uses section {section}, which does not exist."
                    ));
                }
            }
            Target::EdgeGroup { group } => {
                if self.edge_group(*group).is_none() {
                    out.push(format!(
                        "{who} uses edge group {group}, which does not exist."
                    ));
                }
            }
            Target::Body => {}
        }
    }

    fn check_materials(&self, out: &mut Vec<String>) {
        for m in &self.materials {
            if !positive(m.youngs_modulus) {
                out.push(format!(
                    "Material '{}' needs a stiffness (E) above zero.",
                    m.name
                ));
            }
            if !(0.0..0.5).contains(&m.poisson_ratio) {
                out.push(format!(
                    "Material '{}' needs a Poisson's ratio from 0 up to (but not including) 0.5.",
                    m.name
                ));
            }
            if !positive(m.density) {
                out.push(format!("Material '{}' needs a density above zero.", m.name));
            }
        }
    }

    fn check_study(&self, s: &Study, out: &mut Vec<String>) {
        let name = &s.name;
        if let Some(p) = s.part
            && self.part(p).is_none()
        {
            out.push(format!(
                "Study '{name}' uses part {p}, which does not exist."
            ));
        }
        if self.material_cell(s.material_cell).is_none() {
            out.push(format!(
                "Study '{name}' uses material cell {}, which does not exist.",
                s.material_cell
            ));
        }
        if self.mesh_cell(s.mesh_cell).is_none() {
            out.push(format!(
                "Study '{name}' uses mesh cell {}, which does not exist.",
                s.mesh_cell
            ));
        }
        let fixtures = self.fixture_cell(s.fixture_cell);
        if fixtures.is_none() {
            out.push(format!(
                "Study '{name}' uses fixture cell {}, which does not exist.",
                s.fixture_cell
            ));
        }
        let loads = self.load_cell(s.load_cell);
        if loads.is_none() {
            out.push(format!(
                "Study '{name}' uses load cell {}, which does not exist.",
                s.load_cell
            ));
        }
        let two_d = s.dimension.is_2d();
        let section = s.section.and_then(|id| {
            let found = self.section(id);
            if found.is_none() {
                out.push(format!(
                    "Study '{name}' uses section {id}, which does not exist."
                ));
            }
            found
        });
        if !two_d && s.section.is_some() {
            out.push(format!(
                "Study '{name}' is 3D, so it must not have a section."
            ));
        }
        if two_d {
            match (s.section, section) {
                (None, _) => out.push(format!("Study '{name}' is 2D, so it needs a section.")),
                (Some(_), Some(sec)) if s.part != Some(sec.part) => out.push(format!(
                    "Study '{name}' and its section '{}' are on different parts.",
                    sec.name
                )),
                _ => {}
            }
            if matches!(s.dimension, Dimension::Axisymmetric)
                && let Some(sec) = section
                && sec.axis.is_none()
            {
                out.push(format!(
                    "Study '{name}' is axisymmetric, but its section '{}' has no symmetry axis.",
                    sec.name
                ));
            }
        }
        if let Dimension::PlaneStress { thickness } = s.dimension
            && !positive(thickness)
        {
            out.push(format!("Study '{name}' needs a thickness above zero."));
        }
        let kind = if two_d { "2D" } else { "3D" };
        if let Some(c) = fixtures {
            for f in &c.fixtures {
                self.check_dimension(&f.target, &f.name, "Fixture", name, two_d, kind, out);
                if two_d && matches!(f.kind, FixtureKind::Hinge) {
                    out.push(format!(
                        "Fixture '{}' is a hinge, which only works in 3D, but study '{name}' is 2D.",
                        f.name
                    ));
                }
            }
        }
        if let Some(c) = loads {
            for l in &c.loads {
                self.check_dimension(&l.target, &l.name, "Load", name, two_d, kind, out);
                if two_d
                    && matches!(
                        l.kind,
                        LoadKind::Torque { .. }
                            | LoadKind::Bearing { .. }
                            | LoadKind::Remote { .. }
                    )
                {
                    out.push(format!(
                        "Load '{}' only works in 3D, but study '{name}' is 2D.",
                        l.name
                    ));
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn check_dimension(
        &self,
        t: &Target,
        item: &str,
        what: &str,
        study: &str,
        two_d: bool,
        kind: &str,
        out: &mut Vec<String>,
    ) {
        let bad = match t {
            Target::Faces { .. } | Target::FaceGroup { .. } => two_d,
            Target::Edges { .. } | Target::EdgeGroup { .. } => !two_d,
            Target::Body => false,
        };
        if bad {
            let (is, wants) = if two_d {
                ("faces", "edges")
            } else {
                ("edges", "faces")
            };
            out.push(format!(
                "{what} '{item}' is set on {is}, but study '{study}' is {kind} and needs {wants}."
            ));
        }
    }
}

/// True for a finite number above zero (rejects NaN and infinity too).
fn positive(x: f64) -> bool {
    x.is_finite() && x > 0.0
}

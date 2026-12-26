//! Project checks. Messages are plain English for the user.
//!
//! Material rules: E > 0, 0 <= nu < 0.5 (strictly incompressible 0.5 is rejected
//! because the solver would divide by zero), density > 0. An orthotropic material
//! instead needs E1..E3 and G12..G23 above zero, a positive definite compliance, and
//! `youngs_modulus` / `poisson_ratio` equal to E1 / ν12 (see `crate::orthotropic`).
//! Material directions of a material cell must be unit, at right angles and
//! right-handed.
//!
//! Section rules (see `docs/DATA_MODEL.md`, "2D and axisymmetric"): `axes.u` and
//! `axes.v` are unit vectors at right angles in the section plane; a symmetry axis
//! is parallel to `axes.v` (either sign) and lies in the section plane. Directions are compared to
//! [`DIRECTION_TOLERANCE`]. Edges named by targets and edge groups must be edges of the
//! section, when the section's edges are known (a section from a version 1 file has
//! none until it is updated). Likewise edges of a 3D part (`Target::PartEdges`) must be
//! CAD edges of the part when its edges are known (a part from a version 4 file has
//! none), and only fixed supports and prescribed movements may hold them (see
//! [`edge_kind_problem`]); loads and mesh controls go on faces. On a part calculated as a
//! shell a load may go on edges too, and beams and points of a frame take some fixtures and
//! loads: see [`load_target_problem`] and [`beam_fixture_problem`].
//!
//! [`Project::warnings`] lists things that leave the project valid (it can still be
//! saved and changed) but must be fixed before a study runs: a face group or a face
//! target with no faces "needs faces" (a re-imported CAD file can leave one like that;
//! it is kept, never deleted); a fixture on edges of a 3D part with no edges "needs
//! edges" likewise. A material cell whose material direction came from a
//! face that a re-import lost keeps its direction, and is listed too.

use crate::geom::Vec3;
use crate::ids::EdgeId;
use crate::model::*;
use std::collections::HashSet;

/// How far (as a length or a cosine) a unit direction may be off and still count as
/// unit, at right angles, parallel or in the plane.
pub const DIRECTION_TOLERANCE: f64 = 1e-6;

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
        for c in &self.mesh_cells {
            out.extend(crate::mesh_controls::mesh_control_problems(
                &c.settings,
                &format!("Mesh settings '{}'", c.name),
            ));
        }
        for s in &self.studies {
            self.check_study(s, &mut out);
        }
        self.check_format7(&mut out);
        crate::assembly::check(self, &mut out);
        crate::shell::check(self, &mut out);
        crate::beams::check(self, &mut out);
        crate::split::check_splits(self, &mut out);
        crate::fine_model::check(self, &mut out);
        out.into_iter().map(|message| Problem { message }).collect()
    }

    /// Lists things that do not make the project invalid but must be fixed before a
    /// study that uses them can run (empty = none). Today: every face group, fixture,
    /// load and mesh control whose face list is empty "needs faces" (for example after a
    /// re-imported CAD file lost all its faces; see `crate::reimport`; or after a split
    /// line it was on only one side of is changed; see `crate::split`). An item or edge
    /// group with an empty edge list "needs edges" likewise. Suppressed
    /// fixtures and loads are skipped, as in the app's checks before a run. Also every
    /// material cell whose material direction came from a face that is gone (its
    /// direction is kept as it was).
    pub fn warnings(&self) -> Vec<Problem> {
        let mut out: Vec<String> = Vec::new();
        for g in &self.face_groups {
            if g.faces.is_empty() {
                out.push(needs_faces(&format!("Face group '{}'", g.name)));
            }
        }
        for g in &self.edge_groups {
            if g.edges.is_empty() {
                out.push(needs_edges(&format!("Edge group '{}'", g.name)));
            }
        }
        for p in &self.parts {
            out.extend(crate::shell::problems(p));
        }
        for f in &self.frames {
            out.extend(crate::beams::problems(f));
            out.extend(crate::beams::double_points(f));
        }
        let empty = |t: &Target| matches!(t, Target::Faces { faces, .. } if faces.is_empty());
        let no_edges = |t: &Target| match t {
            Target::PartEdges { edges, .. } => edges.is_empty(),
            Target::Edges { edges, .. } => edges.is_empty(),
            _ => false,
        };
        let no_beams = |who: &str, t: &Target| match t {
            Target::Beams { beams, .. } if beams.is_empty() => Some(needs(who, "beams")),
            Target::BeamPoints { points, .. } if points.is_empty() => Some(needs(who, "points")),
            _ => None,
        };
        for c in &self.fixture_cells {
            for f in c.fixtures.iter().filter(|f| !f.suppressed) {
                if empty(&f.target) {
                    out.push(needs_faces(&format!("Fixture '{}'", f.name)));
                } else if no_edges(&f.target) {
                    out.push(needs_edges(&format!("Fixture '{}'", f.name)));
                }
                out.extend(no_beams(&format!("Fixture '{}'", f.name), &f.target));
            }
        }
        for study in &self.studies {
            out.extend(crate::axis_support::unheld_axis_warnings(self, study));
            out.extend(crate::assembly::warnings(self, study));
        }
        for c in &self.load_cells {
            for l in c.loads.iter().filter(|l| !l.suppressed) {
                if empty(&l.target) {
                    out.push(needs_faces(&format!("Load '{}'", l.name)));
                } else if no_edges(&l.target) {
                    out.push(needs_edges(&format!("Load '{}'", l.name)));
                }
                out.extend(no_beams(&format!("Load '{}'", l.name), &l.target));
            }
        }
        for c in &self.mesh_cells {
            for m in &c.settings.controls {
                if let MeshRegion::Target { target } = &m.region {
                    let who = format!("A mesh control in '{}'", c.name);
                    if empty(target) {
                        out.push(needs_faces(&who));
                    } else if no_edges(target) {
                        out.push(needs_edges(&who));
                    }
                }
            }
        }
        for c in &self.fixture_cells {
            for f in c.fixtures.iter().filter(|f| !f.suppressed) {
                if let FixtureKind::Cylindrical {
                    radial: Movement::Free,
                    tangential: Movement::Free,
                    axial: Movement::Free,
                } = f.kind
                {
                    out.push(format!(
                        "Fixture '{}' holds nothing: every direction is free. Set at least one \
                         direction to Fixed or a movement, or delete it.",
                        f.name
                    ));
                }
            }
        }
        for d in &self.design_studies {
            out.extend(crate::design::warnings(self, d));
        }
        for c in &self.material_cells {
            let gone = |o: &MaterialOrientation| {
                matches!(o.source, OrientationSource::Face { face: None, .. })
            };
            if c.orientations().any(gone) {
                out.push(format!(
                    "Material cell '{}': the face that set the material direction is gone \
                     (the CAD file was replaced). The direction is kept as it was; pick a \
                     face again to change it.",
                    c.name
                ));
            }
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
            studies,
            coordinate_systems,
            design_studies,
            frames,
            cross_sections
        );
        for c in &self.fixture_cells {
            all.extend(c.fixtures.iter().map(|f| (f.id.0, f.name.as_str())));
        }
        for c in &self.load_cells {
            all.extend(c.loads.iter().map(|l| (l.id.0, l.name.as_str())));
        }
        for a in self.studies.iter().map(|s| &s.assembly) {
            all.extend(a.joints.iter().map(|j| (j.id.0, j.name.as_str())));
            all.extend(a.connectors.iter().map(|c| (c.id.0, c.name.as_str())));
        }
        for s in &self.studies {
            all.extend(s.fine_models.iter().map(|f| (f.id.0, f.name.as_str())));
        }
        all.extend(self.split_names().into_iter().map(|(id, n)| (id.0, n)));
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
            match self.section(e.section) {
                None => out.push(format!(
                    "Edge group '{}' uses section {}, which does not exist.",
                    e.name, e.section
                )),
                Some(sec) => {
                    for id in unknown_edges(sec, &e.edges) {
                        out.push(format!(
                            "Edge group '{}' includes edge {id}, which is not on section '{}'.",
                            e.name, sec.name
                        ));
                    }
                }
            }
        }
        for s in &self.sections {
            self.check_section(s, out);
            match self.part(s.part) {
                None => out.push(format!(
                    "Section '{}' uses part {}, which does not exist.",
                    s.name, s.part
                )),
                Some(p) => {
                    if let SectionSource::FlatFace { face } = &s.source
                        && !p.faces.is_empty()
                        && p.find_face(*face).is_none()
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
                    if matches!(target, Target::Beams { .. } | Target::BeamPoints { .. }) {
                        out.push(format!(
                            "A mesh control in '{}' is on beams. Mesh controls go on faces.",
                            c.name
                        ));
                    }
                }
            }
        }
        for c in &self.fixture_cells {
            for f in &c.fixtures {
                self.check_target(&f.target, &format!("Fixture '{}'", f.name), out);
                if matches!(f.target, Target::PartEdges { .. })
                    && let Some(why) = edge_kind_problem(&f.kind)
                {
                    out.push(format!("Fixture '{}' is on edges, but {why}", f.name));
                }
                if matches!(f.target, Target::Beams { .. } | Target::BeamPoints { .. })
                    && let Some(why) = beam_fixture_problem(&f.kind)
                {
                    out.push(format!("Fixture '{}' is on beams, but {why}", f.name));
                }
            }
        }
        for c in &self.load_cells {
            for l in &c.loads {
                self.check_target(&l.target, &format!("Load '{}'", l.name), out);
                if let Some(why) = load_target_problem(self, &l.kind, &l.target) {
                    out.push(format!("Load '{}' {why}", l.name));
                }
            }
        }
    }

    pub(crate) fn check_target(&self, t: &Target, who: &str, out: &mut Vec<String>) {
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
                        } else if p.shell.as_ref().is_some_and(|s| s.face(*f).is_none()) {
                            out.push(crate::shell::not_in_shell(who, "face", f.0, &p.name));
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
            Target::Edges { section, edges } => match self.section(*section) {
                None => out.push(format!(
                    "{who} uses section {section}, which does not exist."
                )),
                Some(sec) => {
                    for id in unknown_edges(sec, edges) {
                        out.push(format!(
                            "{who} uses edge {id}, which is not on section '{}'.",
                            sec.name
                        ));
                    }
                }
            },
            Target::EdgeGroup { group } => {
                if self.edge_group(*group).is_none() {
                    out.push(format!(
                        "{who} uses edge group {group}, which does not exist."
                    ));
                }
            }
            Target::Body => {}
            Target::PartEdges { part, edges } => match self.part(*part) {
                None => out.push(format!("{who} uses part {part}, which does not exist.")),
                Some(p) if !p.edges.is_empty() => {
                    for e in edges {
                        if p.edge(*e).is_none() {
                            out.push(format!(
                                "{who} uses edge {}, which is not on part '{}'.",
                                e.0, p.name
                            ));
                        } else if p.shell.as_ref().is_some_and(|s| !s.has_edge(*e)) {
                            out.push(crate::shell::not_in_shell(who, "edge", e.0, &p.name));
                        }
                    }
                }
                Some(_) => {}
            },
            Target::Beams { frame, beams } => match self.frame(*frame) {
                None => out.push(format!("{who} uses frame {frame}, which does not exist.")),
                Some(f) => {
                    for b in beams.iter().filter(|b| f.beam(**b).is_none()) {
                        out.push(format!(
                            "{who} uses beam {}, which is not in frame '{}'.",
                            b.0, f.name
                        ));
                    }
                }
            },
            Target::BeamPoints { frame, points } => match self.frame(*frame) {
                None => out.push(format!("{who} uses frame {frame}, which does not exist.")),
                Some(f) => {
                    for x in points.iter().filter(|x| f.point(**x).is_none()) {
                        out.push(format!(
                            "{who} uses point {}, which is not in frame '{}'.",
                            x.0, f.name
                        ));
                    }
                }
            },
        }
    }

    /// The plane a section lies in, as (a point on it, unit normal): the cutting plane,
    /// or the flat face's centre and normal. `None` if the normal is zero or the face is
    /// not known.
    pub fn section_plane(&self, s: &Section) -> Option<(Vec3, Vec3)> {
        match &s.source {
            SectionSource::Plane { origin, normal } => Some((*origin, normal.normalized()?)),
            SectionSource::FlatFace { face } => {
                let f = self.part(s.part)?.find_face(*face)?;
                Some((f.centroid, f.normal?.normalized()?))
            }
        }
    }

    fn check_section(&self, s: &Section, out: &mut Vec<String>) {
        let name = &s.name;
        if let SectionSource::Plane { normal, .. } = &s.source
            && normal.normalized().is_none()
        {
            out.push(format!(
                "Section '{name}': the cutting plane needs a direction (its normal is zero)."
            ));
        }
        let (u, v) = (s.axes.u, s.axes.v);
        let unit = |w: Vec3| (w.length() - 1.0).abs() <= DIRECTION_TOLERANCE;
        if !unit(u) || !unit(v) {
            out.push(format!(
                "Section '{name}': its in-plane directions (u and v) must each be 1 long."
            ));
            return;
        }
        if u.dot(v).abs() > DIRECTION_TOLERANCE {
            out.push(format!(
                "Section '{name}': its in-plane directions (u and v) must be at right angles."
            ));
        }
        let plane = self.section_plane(s);
        if let Some((_, n)) = plane
            && (u.dot(n).abs() > DIRECTION_TOLERANCE || v.dot(n).abs() > DIRECTION_TOLERANCE)
        {
            out.push(format!(
                "Section '{name}': its in-plane directions (u and v) must lie in the section plane."
            ));
        }
        if let Some(axis) = s.axis {
            match axis.direction.normalized() {
                None => out.push(format!(
                    "Section '{name}': the symmetry axis needs a direction (it is zero)."
                )),
                Some(d) => {
                    if d.cross(v).length() > DIRECTION_TOLERANCE {
                        out.push(format!(
                            "Section '{name}': the symmetry axis must point along the second in-plane direction (v)."
                        ));
                    }
                    if let Some((p0, n)) = plane {
                        let scale = 1f64.max(
                            axis.origin
                                .to_array()
                                .into_iter()
                                .chain(p0.to_array())
                                .fold(0.0, |m: f64, c| m.max(c.abs())),
                        );
                        let off = axis.origin.minus(p0).dot(n).abs();
                        if off > DIRECTION_TOLERANCE * scale || d.dot(n).abs() > DIRECTION_TOLERANCE
                        {
                            out.push(format!(
                                "Section '{name}': the symmetry axis must lie in the section plane."
                            ));
                        }
                    }
                }
            }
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
            if m.orthotropic.is_none() && !(0.0..0.5).contains(&m.poisson_ratio) {
                out.push(format!(
                    "Material '{}' needs a Poisson's ratio from 0 up to (but not including) 0.5.",
                    m.name
                ));
            }
            if !positive(m.density) {
                out.push(format!("Material '{}' needs a density above zero.", m.name));
            }
            if m.compressive_strength.is_some_and(|v| !positive(v)) {
                out.push(format!(
                    "Material '{}': the compressive strength must be above zero (enter it as a positive number).",
                    m.name
                ));
            }
            out.extend(crate::orthotropic::material_problems(m));
        }
        for c in &self.material_cells {
            for o in c.orientations() {
                out.extend(crate::orthotropic::orientation_problems(self, &c.name, o));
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
        let study_section = if two_d { section } else { None };
        if let Some(c) = fixtures {
            for f in &c.fixtures {
                self.check_dimension(&f.target, &f.name, "Fixture", name, two_d, kind, out);
                self.check_target_section(&f.target, &f.name, "Fixture", name, study_section, out);
                if two_d && matches!(f.kind, FixtureKind::Hinge) {
                    out.push(format!(
                        "Fixture '{}' is a hinge, which only works in 3D, but study '{name}' is 2D.",
                        f.name
                    ));
                }
                if two_d && matches!(f.kind, FixtureKind::Cylindrical { .. }) {
                    out.push(format!(
                        "Fixture '{}' is a cylindrical fixture, which only works in 3D, but study '{name}' is 2D.",
                        f.name
                    ));
                }
            }
        }
        if let Some(c) = loads {
            for l in &c.loads {
                self.check_dimension(&l.target, &l.name, "Load", name, two_d, kind, out);
                self.check_target_section(&l.target, &l.name, "Load", name, study_section, out);
                if let Some(sec) = study_section {
                    check_2d_load(self, l, sec, name, s.dimension, out);
                }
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

    /// In a 2D study, an edge target must be on the study's own section.
    fn check_target_section(
        &self,
        t: &Target,
        item: &str,
        what: &str,
        study: &str,
        section: Option<&Section>,
        out: &mut Vec<String>,
    ) {
        let Some(sec) = section else { return };
        let on = match t {
            Target::Edges { section, .. } => Some(*section),
            Target::EdgeGroup { group } => self.edge_group(*group).map(|g| g.section),
            _ => None,
        };
        if let Some(on) = on
            && on != sec.id
        {
            let other = self.section(on).map_or_else(
                || format!("section {on}"),
                |o| format!("section '{}'", o.name),
            );
            out.push(format!(
                "{what} '{item}' is on {other}, but study '{study}' uses section '{}'.",
                sec.name
            ));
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
            Target::Faces { .. }
            | Target::FaceGroup { .. }
            | Target::PartEdges { .. }
            | Target::Beams { .. }
            | Target::BeamPoints { .. } => two_d,
            Target::Edges { .. } | Target::EdgeGroup { .. } => !two_d,
            Target::Body => false,
        };
        if bad {
            let (is, wants) = match (two_d, t) {
                (true, Target::PartEdges { .. }) => ("edges of the 3D part", "edges"),
                (true, Target::Beams { .. } | Target::BeamPoints { .. }) => ("beams", "edges"),
                (true, _) => ("faces", "edges"),
                (false, _) => ("edges", "faces"),
            };
            out.push(format!(
                "{what} '{item}' is set on {is}, but study '{study}' is {kind} and needs {wants}."
            ));
        }
    }
}

/// Why a fixture of `kind` cannot hold edges of a 3D part, or `None` when it can. Only
/// a fixed support and a prescribed movement act on single points of a line; a roller
/// slides in a face's plane, a hinge turns about a round face's axis and an elastic
/// support has a stiffness per area, so those three need faces.
pub fn edge_kind_problem(kind: &FixtureKind) -> Option<&'static str> {
    match kind {
        FixtureKind::Fixed | FixtureKind::Displacement { .. } => None,
        FixtureKind::Roller => Some(
            "a roller slides along a face, so it needs faces. On edges use Fixed or Set movement.",
        ),
        FixtureKind::Hinge => Some(
            "a hinge turns about the axis of a round face, so it needs faces. On edges use Fixed or Set movement.",
        ),
        FixtureKind::Elastic { .. } => Some(
            "an elastic support has a stiffness per area, so it needs faces. On edges use Fixed or Set movement.",
        ),
        FixtureKind::Cylindrical { .. } => Some(
            "a cylindrical fixture holds a round face about its axis, so it needs faces. On edges use Fixed or Set movement.",
        ),
    }
}

/// Why a fixture of `kind` cannot hold beams or points of a frame, or `None` when it can.
/// Fixed stops moving and turning; a set movement never stops turning, so 0 in all three
/// directions holds a point in place and leaves it free to turn.
pub fn beam_fixture_problem(kind: &FixtureKind) -> Option<&'static str> {
    match kind {
        FixtureKind::Fixed | FixtureKind::Displacement { .. } => None,
        FixtureKind::Roller => Some(
            "a roller slides along a face, so it needs faces. On beams use Fixed or Set movement.",
        ),
        FixtureKind::Hinge => Some(
            "a hinge turns about the axis of a round face, so it needs faces. On beams use Set movement with 0 in every direction, which leaves the beam free to turn.",
        ),
        FixtureKind::Elastic { .. } => Some(
            "an elastic support has a stiffness per area, so it needs faces. On beams use Fixed or Set movement.",
        ),
        FixtureKind::Cylindrical { .. } => Some(
            "a cylindrical fixture holds a round face about its axis, so it needs faces. On beams use Fixed or Set movement.",
        ),
    }
}

/// Why a load of `kind` cannot act on `target`, as the rest of a sentence that starts with
/// the load, or `None` when it can. This decides for edges of a part, beams and points of a
/// frame (faces and the whole model are as before):
///
/// | Target | Loads |
/// |---|---|
/// | edges of a solid | none |
/// | edges of a shell | a force with a direction, a torque |
/// | beams, along their length | a force with a direction |
/// | points of a frame | a force with a direction, a torque (a moment at the point) |
pub fn load_target_problem(p: &Project, kind: &LoadKind, target: &Target) -> Option<String> {
    let (on, one, torque) = match target {
        Target::PartEdges { part, .. } if p.is_shell(*part) => ("edges", "edge", true),
        Target::PartEdges { .. } => {
            return Some("is on edges of the part. Loads go on faces: pick faces instead.".into());
        }
        Target::Beams { .. } => ("beams", "beam", false),
        Target::BeamPoints { .. } => ("points of a frame", "point", true),
        _ => return None,
    };
    let why = match kind {
        LoadKind::Force {
            direction: ForceDirection::Vector { .. },
            ..
        } => return None,
        LoadKind::Torque { .. } if torque => return None,
        LoadKind::Force { .. } => {
            return Some(format!(
                "is on {on}, and a force square to a face needs a face. Give the force a \
                 direction."
            ));
        }
        LoadKind::Torque { .. } => {
            return Some(
                "is a torque on beams. Put a torque on points of the frame instead.".into(),
            );
        }
        LoadKind::Pressure { .. } | LoadKind::ForcePerArea { .. } => {
            format!(
                "acts on an area, and {} {one} has none",
                if one == "edge" { "an" } else { "a" }
            )
        }
        LoadKind::Bearing { .. } => "presses on a round face".into(),
        LoadKind::Remote { .. } => "is joined to faces".into(),
        LoadKind::Gravity { .. } | LoadKind::Centrifugal { .. } => {
            return Some(format!(
                "is on {on}, but it acts on the whole model. Do not pick anything for it."
            ));
        }
    };
    Some(format!("is on {on}, but it {why}. Use a force there."))
}

/// The "needs beams" and "needs points" messages (as [`needs_faces`]).
fn needs(who: &str, what: &str) -> String {
    format!("{who} needs {what}: it has none. Pick its {what} again, or delete it.")
}

/// The "needs faces" message for an item with an empty face list (for example after a
/// re-imported CAD file lost all its faces; see `crate::reimport`).
fn needs_faces(who: &str) -> String {
    format!("{who} needs faces: it has none. Pick its faces again, or delete it.")
}

/// The "needs edges" message, likewise.
fn needs_edges(who: &str) -> String {
    format!("{who} needs edges: it has none. Pick its edges again, or delete it.")
}

/// Edge ids in `edges` that are not edges of `sec`. Empty when the section's edges are
/// not known.
fn unknown_edges(sec: &Section, edges: &[EdgeId]) -> Vec<u32> {
    if sec.edges.is_empty() {
        return Vec::new();
    }
    edges
        .iter()
        .filter(|e| sec.edge(**e).is_none())
        .map(|e| e.0)
        .collect()
}

/// 2D load rules: a force vector lies in the section plane; in axisymmetric studies
/// gravity acts along the symmetry axis (`axes.v`).
fn check_2d_load(
    p: &Project,
    l: &Load,
    sec: &Section,
    study: &str,
    dim: Dimension,
    out: &mut Vec<String>,
) {
    let Some(n) = sec.axes.u.cross(sec.axes.v).normalized() else {
        return;
    };
    // A force given along a local system's axes, in global components (an unknown
    // system is reported elsewhere).
    let global_force = |force: &Vec3, system: &Option<crate::ids::CsId>| {
        crate::coords::frame_of(p, *system).map(|f| f.vector_to_global(*force))
    };
    match &l.kind {
        LoadKind::Force {
            direction: ForceDirection::Vector { force, system },
            ..
        } if global_force(force, system)
            .is_some_and(|g| g.dot(n).abs() > DIRECTION_TOLERANCE * g.length()) =>
        {
            out.push(format!(
                "Load '{}' points out of the section plane. In 2D study '{study}' a force must lie in the section plane.",
                l.name
            ));
        }
        LoadKind::Gravity { acceleration }
            if matches!(dim, Dimension::Axisymmetric)
                && sec.axes.v.normalized().is_some_and(|v| {
                    acceleration.cross(v).length() > DIRECTION_TOLERANCE * acceleration.length()
                }) =>
        {
            out.push(format!(
                "Load '{}' is gravity, which in axisymmetric study '{study}' can only act along the symmetry axis.",
                l.name
            ));
        }
        _ => {}
    }
}

/// True for a finite number above zero (rejects NaN and infinity too).
fn positive(x: f64) -> bool {
    x.is_finite() && x > 0.0
}

impl Project {
    /// Checks of the parts added in file format version 7: coordinate systems, the
    /// equations and coordinate systems named by loads and fixtures, centrifugal loads,
    /// cylindrical fixtures, design studies and the report's plots.
    fn check_format7(&self, out: &mut Vec<String>) {
        for c in &self.coordinate_systems {
            for why in c.frame.problems() {
                out.push(format!("Coordinate system '{}': {why}.", c.name));
            }
            if let crate::coords::CsDefinition::FaceEdge { part, face, edge } = &c.definition {
                match self.part(*part) {
                    None => out.push(format!(
                        "Coordinate system '{}' uses part {part}, which does not exist.",
                        c.name
                    )),
                    Some(p) => {
                        if !p.faces.is_empty() && p.find_face(*face).is_none() {
                            out.push(format!(
                                "Coordinate system '{}' uses face {}, which is not on part '{}'.",
                                c.name, face.0, p.name
                            ));
                        }
                        if !p.edges.is_empty() && p.find_edge(*edge).is_none() {
                            out.push(format!(
                                "Coordinate system '{}' uses edge {}, which is not on part '{}'.",
                                c.name, edge.0, p.name
                            ));
                        }
                    }
                }
            }
        }
        let system_missing = |who: &str, cs: crate::ids::CsId, out: &mut Vec<String>| {
            if self.coordinate_system(cs).is_none() {
                out.push(format!(
                    "{who} uses coordinate system {cs}, which does not exist."
                ));
            }
        };
        for c in &self.load_cells {
            for l in &c.loads {
                let who = format!("Load '{}'", l.name);
                for cs in crate::command::load_systems(&l.kind) {
                    system_missing(&who, cs, out);
                }
                self.check_load_kind(l, &who, out);
            }
        }
        for c in &self.fixture_cells {
            for f in &c.fixtures {
                let who = format!("Fixture '{}'", f.name);
                if let Some(cs) = crate::command::fixture_system(&f.kind) {
                    system_missing(&who, cs, out);
                }
                if let FixtureKind::Cylindrical {
                    radial,
                    tangential,
                    axial,
                } = &f.kind
                {
                    self.check_cylindrical(f, &who, [radial, tangential, axial], out);
                }
            }
        }
        for d in &self.design_studies {
            let who = format!("Design study '{}'", d.name);
            if self.study(d.study).is_none() {
                out.push(format!(
                    "{who} uses study {}, which does not exist.",
                    d.study
                ));
            }
            if let Some(why) = crate::design::values_problem(&d.parameter, &d.values) {
                out.push(format!("{who}: {why}."));
            } else {
                let values = crate::design::expand(&d.values);
                let same = d.table.len() == values.len()
                    && d.table.iter().zip(&values).all(|(r, v)| r.value == *v);
                if !same {
                    out.push(format!(
                        "{who}: its table does not match its values (one row per value, in order)."
                    ));
                }
            }
        }
        for plot in &self.report.plots {
            if let crate::report::ReportPlot::Component { component } = plot {
                if let Some(why) = component.problem() {
                    out.push(format!("A plot of the report is not possible: {why}."));
                }
                if let Some(cs) = component.system {
                    system_missing("A plot of the report", cs, out);
                }
            }
        }
    }

    /// Checks the values of a load kind added in format version 7 (and a pressure's
    /// equation).
    fn check_load_kind(&self, l: &Load, who: &str, out: &mut Vec<String>) {
        match &l.kind {
            LoadKind::Pressure { value } => {
                if let Err(why) = value.check() {
                    out.push(format!("{who}: {}", sentence(&why)));
                }
            }
            LoadKind::ForcePerArea { value, direction } => {
                if let Err(why) = value.check() {
                    out.push(format!("{who}: {}", sentence(&why)));
                }
                if let AreaDirection::Vector { direction, .. } = direction
                    && direction.normalized().is_none()
                {
                    out.push(format!("{who} needs a direction (it is zero)."));
                }
                if matches!(l.target, Target::Body) {
                    out.push(format!(
                        "{who} is a force per area, so it needs faces (3D) or edges (2D)."
                    ));
                }
            }
            LoadKind::Centrifugal {
                rpm,
                axis,
                angular_acceleration,
            } => {
                if !rpm.is_finite() || !angular_acceleration.is_finite() {
                    out.push(format!(
                        "{who}: the speed and the angular acceleration must be numbers."
                    ));
                }
                if !matches!(l.target, Target::Body) {
                    out.push(format!(
                        "{who} is a centrifugal load, which acts on the whole part."
                    ));
                }
                // A face or edge axis is checked when the part's faces or edges are
                // known (an older file may not know its edges).
                let known = match axis {
                    SpinAxis::Face { part, .. } => {
                        self.part(*part).is_none_or(|p| !p.faces.is_empty())
                    }
                    SpinAxis::Edge { part, .. } => {
                        self.part(*part).is_none_or(|p| !p.edges.is_empty())
                    }
                    SpinAxis::System { .. } => false, // reported as a missing system
                    SpinAxis::Global { .. } | SpinAxis::Line { .. } => true,
                };
                if known && let Err(why) = crate::coords::spin_axis(self, axis) {
                    out.push(format!("{who}: the spin axis is not right. {why}"));
                }
            }
            _ => {}
        }
    }

    /// A cylindrical fixture is on round faces (cylinders) sharing one axis, and its
    /// given movements are numbers.
    fn check_cylindrical(
        &self,
        f: &Fixture,
        who: &str,
        moves: [&Movement; 3],
        out: &mut Vec<String>,
    ) {
        if moves
            .iter()
            .any(|m| matches!(m, Movement::Given { value } if !value.is_finite()))
        {
            out.push(format!("{who}: a given movement must be a number."));
        }
        let (part, ids) = match &f.target {
            Target::Faces { part, faces } => (*part, faces.clone()),
            Target::FaceGroup { group } => match self.face_group(*group) {
                Some(g) => (g.part, g.faces.clone()),
                None => return, // reported as a missing group
            },
            // Reported by `edge_kind_problem` and `beam_fixture_problem`.
            Target::PartEdges { .. } | Target::Beams { .. } | Target::BeamPoints { .. } => return,
            _ => {
                out.push(format!(
                    "{who} is a cylindrical fixture, so it needs round faces."
                ));
                return;
            }
        };
        let Some(p) = self.part(part) else { return };
        if p.faces.is_empty() || ids.is_empty() {
            return; // faces not known, or "needs faces" (a warning)
        }
        let faces: Vec<&Face> = ids
            .iter()
            .filter_map(|id| p.faces.iter().find(|x| x.id == *id))
            .collect();
        if faces.len() != ids.len() {
            return; // an unknown face is reported elsewhere
        }
        let size = part_size(&p.faces);
        if let Err(why) = crate::coords::round_faces_axis(&faces, size) {
            out.push(format!("{who} is a cylindrical fixture. {why}"));
        }
    }
}

/// The size of a part (mm) from its faces' centres: the largest side of the box around
/// them, at least 1.
fn part_size(faces: &[Face]) -> f64 {
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for f in faces {
        for (k, c) in f.centroid.to_array().into_iter().enumerate() {
            lo[k] = lo[k].min(c);
            hi[k] = hi[k].max(c);
        }
    }
    (0..3).map(|k| hi[k] - lo[k]).fold(1.0_f64, f64::max)
}

/// `why` as a sentence: a capital first letter and a full stop.
fn sentence(why: &str) -> String {
    let mut c = why.chars();
    let mut out = match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => String::new(),
    };
    if !out.ends_with('.') {
        out.push('.');
    }
    out
}

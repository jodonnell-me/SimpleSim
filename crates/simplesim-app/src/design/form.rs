//! The set-up of a design study as the window edits it: text boxes that become a
//! [`DesignValues`] and a [`Command`] when saved.

use std::collections::BTreeSet;

use simplesim_core::design::{
    DesignParameter, DesignStudy, DesignValues, FixtureField, LoadField, MAX_RUNS,
    set_fixture_field, set_load_field,
};
use simplesim_core::design_table::{from_display, number_text, param_kind_of, to_display};
use simplesim_core::{
    Command, CrossSectionId, DesignStudyId, FaceId, MaterialId, Project, Study, StudyId,
};

/// How the values are typed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ValueMode {
    /// From, to and the number of steps.
    #[default]
    Range,
    /// A typed list ("100, 200, 450").
    List,
}

/// A design study being set up (not yet saved).
#[derive(Debug, Clone, PartialEq)]
pub struct Form {
    /// The design study being changed, or `None` for a new one.
    pub id: Option<DesignStudyId>,
    /// Name.
    pub name: String,
    /// The base study.
    pub study: Option<StudyId>,
    /// The varied setting.
    pub parameter: Option<DesignParameter>,
    /// Range or list.
    pub mode: ValueMode,
    /// From (text).
    pub from: String,
    /// To (text).
    pub to: String,
    /// Number of runs (text).
    pub steps: String,
    /// The typed list (text).
    pub list: String,
    /// The materials to run (for the material setting).
    pub materials: Vec<MaterialId>,
}

impl Form {
    /// A form for a new design study of the first study of `project`.
    pub fn new_for(project: &Project, active: Option<StudyId>) -> Self {
        let study = active.or_else(|| project.studies.first().map(|s| s.id));
        let parameter = study
            .and_then(|s| settings_for(project, s).into_iter().next())
            .map(|(_, p)| p);
        Self {
            id: None,
            name: format!("Design study {}", project.design_studies.len() + 1),
            study,
            parameter,
            mode: ValueMode::Range,
            from: String::new(),
            to: String::new(),
            steps: "5".into(),
            list: String::new(),
            materials: Vec::new(),
        }
    }

    /// A form showing the set-up of `ds`.
    /// Numbers are shown in the project's display units.
    pub fn from_design(project: &Project, ds: &DesignStudy) -> Self {
        let units = project.display_units;
        let kind = param_kind_of(project, ds.study, &ds.parameter);
        let show = |v: f64| number_text(to_display(units, kind, v));
        let mut f = Self {
            id: Some(ds.id),
            name: ds.name.clone(),
            study: Some(ds.study),
            parameter: Some(ds.parameter.clone()),
            mode: ValueMode::Range,
            from: String::new(),
            to: String::new(),
            steps: "5".into(),
            list: String::new(),
            materials: Vec::new(),
        };
        match &ds.values {
            DesignValues::Range { from, to, steps } => {
                f.from = show(*from);
                f.to = show(*to);
                f.steps = steps.to_string();
            }
            DesignValues::List { values } => {
                f.mode = ValueMode::List;
                f.list = values
                    .iter()
                    .map(|v| show(*v))
                    .collect::<Vec<_>>()
                    .join(", ");
            }
            DesignValues::Materials { materials } => f.materials = materials.clone(),
        }
        f
    }

    /// The values the boxes hold, typed in the project's display units and returned in
    /// internal units, or what is wrong in plain English.
    pub fn values(&self, project: &Project) -> Result<DesignValues, String> {
        let units = project.display_units;
        let kind = match (&self.parameter, self.study) {
            (Some(p), Some(study)) => param_kind_of(project, study, p),
            _ => simplesim_core::design_table::ParamKind::Plain(""),
        };
        if matches!(self.parameter, Some(DesignParameter::Material)) {
            return Ok(DesignValues::Materials {
                materials: self.materials.clone(),
            });
        }
        match self.mode {
            ValueMode::Range => {
                let number = |text: &str, what: &str| {
                    text.trim()
                        .replace(',', ".")
                        .parse::<f64>()
                        .map_err(|_| format!("Type a number for '{what}'."))
                };
                let steps = self
                    .steps
                    .trim()
                    .parse::<u32>()
                    .map_err(|_| "Type the number of runs as a whole number.".to_string())?;
                Ok(DesignValues::Range {
                    from: from_display(units, kind, number(&self.from, "from")?),
                    to: from_display(units, kind, number(&self.to, "to")?),
                    steps,
                })
            }
            ValueMode::List => Ok(DesignValues::List {
                values: parse_list(&self.list)?
                    .into_iter()
                    .map(|v| from_display(units, kind, v))
                    .collect(),
            }),
        }
    }

    /// The command that saves the form: a new design study, or the new set-up of the
    /// one being changed (its table starts again), plus the rename when the name changed.
    pub fn command(&self, project: &Project) -> Result<Command, String> {
        let study = self.study.ok_or("Pick the study to vary.")?;
        let parameter = self.parameter.clone().ok_or("Pick the setting to vary.")?;
        let values = self.values(project)?;
        if self.name.trim().is_empty() {
            return Err("Give the design study a name.".into());
        }
        Ok(match self.id {
            None => Command::AddDesignStudy {
                name: self.name.trim().to_string(),
                study,
                parameter,
                values,
            },
            Some(id) => Command::UpdateDesignStudy {
                id,
                study,
                parameter,
                values,
            },
        })
    }
}

/// Reads "100, 200; 450" (commas, semicolons or spaces between numbers).
pub fn parse_list(text: &str) -> Result<Vec<f64>, String> {
    let mut out = Vec::new();
    for part in text
        .split(|c: char| c == ';' || c.is_whitespace() || c == ',')
        .filter(|p| !p.is_empty())
    {
        let v = part
            .parse::<f64>()
            .map_err(|_| format!("'{part}' is not a number."))?;
        out.push(v);
    }
    if out.is_empty() {
        return Err("Type at least one value, for example 100, 200, 450.".into());
    }
    if out.len() > MAX_RUNS {
        return Err(format!("A design study can have at most {MAX_RUNS} runs."));
    }
    Ok(out)
}

/// Every setting of `study` that a design study can vary, with its name for the menu.
pub fn settings_for(project: &Project, study: StudyId) -> Vec<(String, DesignParameter)> {
    let mut out = Vec::new();
    let Some(s) = project.study(study) else {
        return out;
    };
    if let Some(cell) = project.load_cell(s.load_cell) {
        for l in &cell.loads {
            for (field, what) in [
                (LoadField::Size, "size"),
                (LoadField::AngularAcceleration, "angular acceleration"),
            ] {
                if set_load_field(&mut l.kind.clone(), field, 1.0).is_ok() {
                    out.push((
                        format!("Load '{}': {what}", l.name),
                        DesignParameter::Load { load: l.id, field },
                    ));
                }
            }
        }
    }
    if let Some(cell) = project.fixture_cell(s.fixture_cell) {
        for f in &cell.fixtures {
            for (field, what) in [
                (FixtureField::X, "movement X"),
                (FixtureField::Y, "movement Y"),
                (FixtureField::Z, "movement Z"),
                (FixtureField::Stiffness, "stiffness"),
                (FixtureField::Radial, "radial movement"),
                (FixtureField::Tangential, "movement round the axis"),
                (FixtureField::Axial, "axial movement"),
            ] {
                if set_fixture_field(&mut f.kind.clone(), field, 1.0).is_ok() {
                    out.push((
                        format!("Fixture '{}': {what}", f.name),
                        DesignParameter::Fixture {
                            fixture: f.id,
                            field,
                        },
                    ));
                }
            }
        }
    }
    thickness_settings(project, s, &mut out);
    section_settings(project, s, &mut out);
    out.push(("Material".into(), DesignParameter::Material));
    out.push(("Mesh size".into(), DesignParameter::MeshSize));
    out
}

/// With more faces than this, single faces are not listed (faces of one thickness still are).
const MOST_SINGLE_FACES: usize = 12;

/// The thicknesses of the study's shells: all faces, the faces that share a thickness, and
/// single faces.
fn thickness_settings(project: &Project, study: &Study, out: &mut Vec<(String, DesignParameter)>) {
    for part in study.parts().into_iter().filter_map(|id| project.part(id)) {
        let Some(shell) = &part.shell else { continue };
        let mut setting = |what: String, faces: Option<Vec<FaceId>>| {
            out.push((
                format!("Part '{}': {what}", part.name),
                DesignParameter::Thickness {
                    part: part.id,
                    faces,
                },
            ));
        };
        setting("thickness".into(), None);
        let mut same: Vec<(Option<f64>, Vec<FaceId>)> = Vec::new();
        for f in &shell.faces {
            match same.iter_mut().find(|(t, _)| *t == f.thickness()) {
                Some((_, faces)) => faces.push(f.face),
                None => same.push((f.thickness(), vec![f.face])),
            }
        }
        if same.len() > 1 {
            for (_, faces) in same.iter().filter(|(_, faces)| faces.len() > 1) {
                let list: Vec<String> = faces.iter().map(|f| f.0.to_string()).collect();
                setting(
                    format!("thickness of faces {}", list.join(", ")),
                    Some(faces.clone()),
                );
            }
        }
        if (2..=MOST_SINGLE_FACES).contains(&shell.faces.len()) {
            for f in &shell.faces {
                setting(
                    format!("thickness of face {}", f.face.0),
                    Some(vec![f.face]),
                );
            }
        }
    }
}

/// The sizes of the cross-sections that beams of the study have.
fn section_settings(project: &Project, study: &Study, out: &mut Vec<(String, DesignParameter)>) {
    let beams = (study.frames().iter())
        .filter_map(|f| project.frame(*f))
        .flat_map(|f| &f.beams);
    let used: BTreeSet<CrossSectionId> = beams.filter_map(|b| b.section).collect();
    for section in project
        .cross_sections
        .iter()
        .filter(|c| used.contains(&c.id))
    {
        for size in section.shape.sizes() {
            out.push((
                format!("Cross-section '{}': {}", section.name, size.label()),
                DesignParameter::CrossSection {
                    cross_section: section.id,
                    size,
                },
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn a_list_is_read_with_commas_semicolons_or_spaces() {
        assert_eq!(
            parse_list("100, 200;450 500").unwrap(),
            [100.0, 200.0, 450.0, 500.0]
        );
        assert!(parse_list("1, x").unwrap_err().contains("'x'"));
        assert!(parse_list("  ").is_err());
    }

    #[test]
    fn a_range_form_becomes_a_range() {
        let mut f = Form::new_for(&Project::new("T"), None);
        f.mode = ValueMode::Range;
        f.from = "100".into();
        f.to = "500,5".into();
        f.steps = "5".into();
        assert_eq!(
            f.values(&Project::new("T")).unwrap(),
            DesignValues::Range {
                from: 100.0,
                to: 500.5,
                steps: 5
            }
        );
        f.steps = "many".into();
        assert!(f.values(&Project::new("T")).is_err());
    }

    #[test]
    fn a_form_needs_a_study_and_a_setting() {
        let f = Form::new_for(&Project::new("T"), None);
        assert!(f.command(&Project::new("T")).is_err());
    }
}

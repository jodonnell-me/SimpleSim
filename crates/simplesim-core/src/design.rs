//! Design studies (file format 7): run one setting of a study over a range of values
//! and compare the results in a table.
//!
//! Only the set-up and the table are saved. The runs themselves (issue #306) apply each
//! value to a scratch copy of the project with [`apply`] (never to the user's project),
//! run the base study there, and record the outcome with the undoable
//! [`crate::Command::RecordDesignRow`].
//!
//! Values are in internal units: N for a force, MPa for a pressure or force per area,
//! N·mm for a torque, multiples of standard gravity for gravity, rpm for a centrifugal
//! speed, rad/s² for an angular acceleration, mm for a movement or a mesh size, degrees
//! for a movement round an axis, N/mm³ for a spring stiffness per area, mm for the
//! thickness of a sheet or a size of a cross-section.
//!
//! # Joints
//! Another thickness or cross-section changes where parts touch, so the joints of the study have to be
//! found again in the scratch copy before it runs. [`apply`] does not do that, as it needs the
//! CAD kernel: `simplesim_solver::design_run` does, with the search the caller gives it.

use crate::assembly::StudyItem;
use crate::cross_section::SectionSize;
use crate::geom::{STANDARD_GRAVITY, Vec3};
use crate::ids::{
    CrossSectionId, DesignStudyId, FaceId, FixtureId, LoadId, MaterialId, PartId, StudyId,
};
use crate::model::{
    FixtureKind, ForceDirection, LoadKind, Magnitude, MeshSize, Movement, Project, Study,
};
use serde::{Deserialize, Serialize};

/// The most runs one design study may have.
pub const MAX_RUNS: usize = 50;

/// Which number of a load is varied.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LoadField {
    /// The load's main size: a force's size (its direction is kept), a pressure, a force
    /// per area, a torque, a bearing or remote force's size, gravity as a multiple of g,
    /// or a centrifugal speed (rpm).
    Size,
    /// A centrifugal load's angular acceleration (rad/s²).
    AngularAcceleration,
}

/// Which number of a fixture is varied.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FixtureField {
    /// A prescribed movement along X (mm), or the local x of its coordinate system.
    X,
    /// A prescribed movement along Y (mm).
    Y,
    /// A prescribed movement along Z (mm).
    Z,
    /// An elastic support's stiffness per area (N/mm³).
    Stiffness,
    /// A cylindrical fixture's given radial movement (mm).
    Radial,
    /// A cylindrical fixture's given movement round the axis (degrees).
    Tangential,
    /// A cylindrical fixture's given movement along the axis (mm).
    Axial,
}

/// The setting a design study varies (one per design study).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum DesignParameter {
    /// A number of a load of the base study.
    Load {
        /// The load.
        load: LoadId,
        /// Which number.
        field: LoadField,
    },
    /// A number of a fixture of the base study.
    Fixture {
        /// The fixture.
        fixture: FixtureId,
        /// Which number.
        field: FixtureField,
    },
    /// The material of the base study (the values are [`DesignValues::Materials`]).
    Material,
    /// The global element size of the base study's mesh (mm).
    MeshSize,
    /// The thickness of a part calculated as a shell (mm; file format version 12). It is
    /// set like a typed thickness, so it wins over the measured one.
    Thickness {
        /// The part.
        part: PartId,
        /// The faces that get it; absent: all faces of the shell, which then have the same
        /// thickness. An empty list (all its faces went with a changed CAD file) must be
        /// picked again.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        faces: Option<Vec<FaceId>>,
    },
    /// A size of a cross-section of beams (mm; file format version 12).
    CrossSection {
        /// The cross-section.
        cross_section: CrossSectionId,
        /// Which of its sizes.
        size: SectionSize,
    },
}

impl DesignParameter {
    /// Whether another value can change what touches what, or how the parts are joined.
    pub fn moves_joints(&self) -> bool {
        matches!(self, Self::Thickness { .. } | Self::CrossSection { .. })
    }
}

/// The values a design study runs.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum DesignValues {
    /// `steps` values evenly spaced from `from` to `to`, both included (`steps` is the
    /// number of runs, at least 2).
    Range {
        /// First value.
        from: f64,
        /// Last value.
        to: f64,
        /// Number of values (runs), 2 to [`MAX_RUNS`].
        steps: u32,
    },
    /// A typed list ("100, 200, 450").
    List {
        /// The values, in run order.
        values: Vec<f64>,
    },
    /// A list of materials (only for [`DesignParameter::Material`]).
    Materials {
        /// The materials, in run order.
        materials: Vec<MaterialId>,
    },
}

/// One value of a design study.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum DesignValue {
    /// A number (units in the module documentation).
    Number {
        /// The value.
        value: f64,
    },
    /// A material.
    Material {
        /// The material.
        material: MaterialId,
    },
}

/// Where one run of a design study stands.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum RowState {
    /// Not run yet (or the set-up changed since).
    #[default]
    NotRun,
    /// Finished; the numbers are filled in.
    Done,
    /// The run failed.
    Failed {
        /// Why, in plain English.
        message: String,
    },
    /// The run was cancelled.
    Cancelled,
}

/// One row of a design study's table: one run.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DesignRow {
    /// The value this run used.
    pub value: DesignValue,
    /// Where the run stands.
    pub state: RowState,
    /// Largest von Mises stress (MPa).
    #[serde(default)]
    pub max_von_mises: Option<f64>,
    /// Largest displacement (mm).
    #[serde(default)]
    pub max_displacement: Option<f64>,
    /// Smallest factor of safety (no unit).
    #[serde(default)]
    pub min_factor_of_safety: Option<f64>,
    /// Whether the run passed (the runner decides, e.g. factor of safety at least 1).
    #[serde(default)]
    pub pass: Option<bool>,
    /// The largest stress is at a sharp corner, where it does not settle, so that stress,
    /// the factor of safety and the pass are not reliable
    /// ([`crate::adaptive::AdaptiveOutcome::maximum_is_unreliable`]). File format 9; left
    /// out of the file when not set.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub stress_unreliable: bool,
    /// What this run has or misses beside the value, in plain English without a full stop: joints
    /// that are gone or new because the parts touch elsewhere with this value. File format
    /// 12; left out of the file when there is nothing to say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// Fingerprint (`run::study_inputs_hash`) of the BASE study's inputs, hashed on the
    /// user's project before the varied value was applied to the scratch copy. A table
    /// whose rows differ from the study's current fingerprint, or have none (file format
    /// 7), is out of date. File format 8.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inputs_hash: Option<String>,
}

impl DesignRow {
    /// A row for `value` that has not been run.
    pub fn not_run(value: DesignValue) -> Self {
        Self {
            value,
            state: RowState::NotRun,
            max_von_mises: None,
            max_displacement: None,
            min_factor_of_safety: None,
            pass: None,
            stress_unreliable: false,
            note: None,
            inputs_hash: None,
        }
    }
}

/// A design study: one setting of a base study run over a list of values.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DesignStudy {
    /// Id.
    pub id: DesignStudyId,
    /// Name.
    pub name: String,
    /// The study whose setting is varied.
    pub study: StudyId,
    /// The setting.
    pub parameter: DesignParameter,
    /// The values.
    pub values: DesignValues,
    /// One row per value, in the order of [`expand`].
    pub table: Vec<DesignRow>,
    /// Use adaptive meshing in each run, when the study uses it (file format version 9;
    /// on unless turned off, and left out of the file while on). Off: each run uses the
    /// study's starting mesh.
    #[serde(default = "yes", skip_serializing_if = "is_yes")]
    pub adaptive_in_each_run: bool,
}

fn yes() -> bool {
    true
}

fn is_yes(on: &bool) -> bool {
    *on
}

/// The values of a design study, in run order. A range gives `steps` evenly spaced
/// values with the last exactly `to`. Not checked (see [`values_problem`]).
pub fn expand(values: &DesignValues) -> Vec<DesignValue> {
    match values {
        DesignValues::Range { from, to, steps } => {
            let n = (*steps).min(MAX_RUNS as u32) as usize;
            (0..n)
                .map(|i| {
                    let value = if i + 1 == n {
                        *to
                    } else {
                        from + (to - from) * i as f64 / (n.max(2) - 1) as f64
                    };
                    DesignValue::Number { value }
                })
                .collect()
        }
        DesignValues::List { values } => values
            .iter()
            .map(|v| DesignValue::Number { value: *v })
            .collect(),
        DesignValues::Materials { materials } => materials
            .iter()
            .map(|m| DesignValue::Material { material: *m })
            .collect(),
    }
}

/// A fresh table (every row not run) for `values`.
pub fn empty_table(values: &DesignValues) -> Vec<DesignRow> {
    expand(values).into_iter().map(DesignRow::not_run).collect()
}

/// What is wrong with the values for this parameter, in plain English, or `None`.
pub fn values_problem(parameter: &DesignParameter, values: &DesignValues) -> Option<String> {
    let materials = matches!(parameter, DesignParameter::Material);
    match values {
        DesignValues::Materials { .. } if !materials => {
            return Some("only a material design study takes a list of materials".into());
        }
        DesignValues::Range { .. } | DesignValues::List { .. } if materials => {
            return Some("a material design study needs a list of materials".into());
        }
        _ => {}
    }
    match values {
        DesignValues::Range { from, to, steps } => {
            if !from.is_finite() || !to.is_finite() {
                return Some("its from and to values must be numbers".into());
            }
            if *steps < 2 || *steps as usize > MAX_RUNS {
                return Some(format!("it needs from 2 to {MAX_RUNS} steps"));
            }
            if from == to {
                return Some("its from and to values must differ".into());
            }
        }
        DesignValues::List { values } => {
            if values.is_empty() || values.len() > MAX_RUNS {
                return Some(format!("it needs from 1 to {MAX_RUNS} values"));
            }
            if values.iter().any(|v| !v.is_finite()) {
                return Some("its values must be numbers".into());
            }
        }
        DesignValues::Materials { materials } => {
            if materials.is_empty() || materials.len() > MAX_RUNS {
                return Some(format!("it needs from 1 to {MAX_RUNS} materials"));
            }
        }
    }
    if matches!(parameter, DesignParameter::MeshSize)
        && expand(values)
            .iter()
            .any(|v| matches!(v, DesignValue::Number { value } if value.is_nan() || *value <= 0.0))
    {
        return Some("a mesh size must be above zero".into());
    }
    // Sizes that make no section are left to the run: one failed row says why.
    let above_zero = |v: &DesignValue| matches!(v, DesignValue::Number { value } if *value > 0.0);
    if parameter.moves_joints() && !expand(values).iter().all(above_zero) {
        return Some(
            match parameter {
                DesignParameter::Thickness { .. } => "a thickness must be above zero",
                _ => "a size of a cross-section must be above zero",
            }
            .into(),
        );
    }
    None
}

/// Why the thickness cannot be varied in `study`, in plain English without a full stop.
fn thickness_problem(
    p: &Project,
    study: &Study,
    part: PartId,
    faces: Option<&[FaceId]>,
) -> Option<String> {
    let name = p.part_name(part);
    if !study.has_part(part) {
        return Some(format!(
            "part '{name}', whose thickness it varies, is not in study '{}'. Pick the setting \
             again",
            study.name
        ));
    }
    let Some(shell) = p.part(part).and_then(|x| x.shell.as_ref()) else {
        return Some(format!(
            "part '{name}' is a solid, so it has no thickness to vary. Calculate it as a shell \
             or pick another setting"
        ));
    };
    let faces = faces?;
    if faces.is_empty() {
        return Some(format!(
            "the faces of part '{name}' whose thickness it varies are gone. Pick the setting \
             again"
        ));
    }
    let gone = faces.iter().find(|f| shell.face(**f).is_none())?;
    Some(format!(
        "face {} of part '{name}', whose thickness it varies, is not in the shell. Pick the \
         setting again",
        gone.0
    ))
}

/// Why the size cannot be varied in `study`, in plain English without a full stop.
fn cross_section_problem(
    p: &Project,
    study: &Study,
    id: CrossSectionId,
    size: SectionSize,
) -> Option<String> {
    let Some(section) = p.cross_section(id) else {
        return Some("the cross-section it varies is gone. Pick the setting again".into());
    };
    let used = (study.frames().iter())
        .filter_map(|f| p.frame(*f))
        .any(|f| f.beams.iter().any(|b| b.section == Some(id)));
    if !used {
        return Some(format!(
            "no beam of study '{}' has cross-section '{}', so another size would change \
             nothing. Pick the setting again",
            study.name, section.name
        ));
    }
    section.shape.size(size).is_none().then(|| {
        format!(
            "cross-section '{}' ({}) has no {} to vary. Pick the setting again",
            section.name,
            section.shape.label().to_lowercase(),
            size.label()
        )
    })
}

/// Why another material would change nothing: everything in the study has its own.
fn material_problem(p: &Project, study: &Study) -> Option<String> {
    let cell = p.material_cell(study.material_cell)?;
    let items = study.items();
    let own = |i: &StudyItem| match i {
        StudyItem::Part(id) => cell.own.iter().any(|o| o.part == *id),
        StudyItem::Frame(id) => cell.own_frames.iter().any(|o| o.frame == *id),
    };
    (!items.is_empty() && items.iter().all(own)).then(|| {
        format!(
            "every part of study '{}' has its own material, so another material of the study \
             would change nothing",
            study.name
        )
    })
}

/// The faces whose thickness design studies vary: who has them, and the part.
pub(crate) fn thickness_faces(p: &Project) -> Vec<(String, PartId, &Vec<FaceId>)> {
    (p.design_studies.iter())
        .filter_map(|d| match &d.parameter {
            DesignParameter::Thickness {
                part,
                faces: Some(faces),
            } => Some((format!("Design study '{}'", d.name), *part, faces)),
            _ => None,
        })
        .collect()
}

/// Those of one part, in the same order.
pub(crate) fn thickness_faces_mut(p: &mut Project, part: PartId) -> Vec<&mut Vec<FaceId>> {
    (p.design_studies.iter_mut())
        .filter_map(|d| match &mut d.parameter {
            DesignParameter::Thickness {
                part: on,
                faces: Some(faces),
            } if *on == part => Some(faces),
            _ => None,
        })
        .collect()
}

/// Things to fix before the design study can run (it stays valid and can be saved):
/// the load, fixture or materials it names are gone or not in the base study, or the
/// load or fixture has no such number. Empty when it can run.
pub fn warnings(p: &Project, ds: &DesignStudy) -> Vec<String> {
    let who = format!("Design study '{}'", ds.name);
    let Some(study) = p.study(ds.study) else {
        return Vec::new(); // a validation problem, reported there
    };
    let mut out = Vec::new();
    match &ds.parameter {
        DesignParameter::Load { load, field } => {
            let in_study = p
                .load_cell(study.load_cell)
                .and_then(|c| c.loads.iter().find(|l| l.id == *load));
            match in_study {
                None => out.push(format!(
                    "{who}: the load it varies is no longer in study '{}'. Pick the setting again.",
                    study.name
                )),
                Some(l) => {
                    if let Err(e) = set_load_field(&mut l.kind.clone(), *field, 1.0) {
                        out.push(format!("{who}: load '{}': {e}", l.name));
                    }
                }
            }
        }
        DesignParameter::Fixture { fixture, field } => {
            let in_study = p
                .fixture_cell(study.fixture_cell)
                .and_then(|c| c.fixtures.iter().find(|f| f.id == *fixture));
            match in_study {
                None => out.push(format!(
                    "{who}: the fixture it varies is no longer in study '{}'. Pick the setting again.",
                    study.name
                )),
                Some(f) => {
                    if let Err(e) = set_fixture_field(&mut f.kind.clone(), *field, 1.0) {
                        out.push(format!("{who}: fixture '{}': {e}", f.name));
                    }
                }
            }
        }
        DesignParameter::Thickness { part, faces } => {
            let why = thickness_problem(p, study, *part, faces.as_deref());
            out.extend(why.map(|why| format!("{who}: {why}.")));
        }
        DesignParameter::CrossSection {
            cross_section,
            size,
        } => {
            let why = cross_section_problem(p, study, *cross_section, *size);
            out.extend(why.map(|why| format!("{who}: {why}.")));
        }
        DesignParameter::Material => {
            out.extend(material_problem(p, study).map(|why| format!("{who}: {why}.")));
            if let DesignValues::Materials { materials } = &ds.values {
                for m in materials {
                    if p.material(*m).is_none() {
                        out.push(format!(
                            "{who}: material {m} is no longer in the project. Pick the materials again."
                        ));
                    }
                }
            }
        }
        DesignParameter::MeshSize => {}
    }
    out
}

/// Sets `value` on the base study of `ds` in `project` (a scratch copy the runner made;
/// never the user's project). Cells the base study shares with other studies change
/// for them too, which does not matter in a scratch copy. Refused in plain English when
/// the setting cannot take the value (see [`warnings`]).
pub fn apply(project: &mut Project, ds: &DesignStudy, value: &DesignValue) -> Result<(), String> {
    let study = project
        .study(ds.study)
        .ok_or_else(|| format!("Design study '{}': its study is gone.", ds.name))?
        .clone();
    if !ds.adaptive_in_each_run
        && let Some(c) = project.mesh_cell_mut(study.mesh_cell)
    {
        c.settings.adaptive = None;
    }
    let number = |v: &DesignValue| match v {
        DesignValue::Number { value } => Ok(*value),
        DesignValue::Material { .. } => {
            Err("this setting takes a number, not a material".to_string())
        }
    };
    match &ds.parameter {
        DesignParameter::Load { load, field } => {
            let v = number(value)?;
            let l = project
                .load_cell_mut(study.load_cell)
                .and_then(|c| c.loads.iter_mut().find(|l| l.id == *load))
                .ok_or_else(|| format!("the load is not in study '{}'", study.name))?;
            set_load_field(&mut l.kind, *field, v)
        }
        DesignParameter::Fixture { fixture, field } => {
            let v = number(value)?;
            let f = project
                .fixture_cell_mut(study.fixture_cell)
                .and_then(|c| c.fixtures.iter_mut().find(|f| f.id == *fixture))
                .ok_or_else(|| format!("the fixture is not in study '{}'", study.name))?;
            set_fixture_field(&mut f.kind, *field, v)
        }
        DesignParameter::Material => {
            let DesignValue::Material { material } = value else {
                return Err("a material design study takes materials".into());
            };
            if project.material(*material).is_none() {
                return Err(format!("material {material} is not in the project"));
            }
            if let Some(why) = material_problem(project, &study) {
                return Err(why);
            }
            let c = project
                .material_cell_mut(study.material_cell)
                .ok_or("the study has no material cell")?;
            c.material = Some(*material);
            Ok(())
        }
        DesignParameter::MeshSize => {
            let v = number(value)?;
            if !(v > 0.0 && v.is_finite()) {
                return Err("a mesh size must be above zero".into());
            }
            let c = project
                .mesh_cell_mut(study.mesh_cell)
                .ok_or("the study has no mesh cell")?;
            c.settings.size = MeshSize::Value { size: v };
            Ok(())
        }
        DesignParameter::Thickness { part, faces } => {
            let v = number(value)?;
            if !(v > 0.0 && v.is_finite()) {
                return Err("a thickness must be above zero".into());
            }
            if let Some(why) = thickness_problem(project, &study, *part, faces.as_deref()) {
                return Err(why);
            }
            let shell = (project.part_mut(*part))
                .and_then(|p| p.shell.as_mut())
                .ok_or("the part has no shell")?;
            for f in &mut shell.faces {
                if faces.as_ref().is_none_or(|list| list.contains(&f.face)) {
                    f.typed = Some(v);
                }
            }
            Ok(())
        }
        DesignParameter::CrossSection {
            cross_section,
            size,
        } => {
            let v = number(value)?;
            if let Some(why) = cross_section_problem(project, &study, *cross_section, *size) {
                return Err(why);
            }
            let section = project
                .cross_section_mut(*cross_section)
                .ok_or("the cross-section is gone")?;
            let shape = (section.shape.with_size(*size, v)).ok_or("there is no such size")?;
            if let Some(why) = shape.problem() {
                return Err(format!("with this {}, {why}", size.label()));
            }
            section.shape = shape;
            Ok(())
        }
    }
}

/// A vector of the same direction as `v` with length `size` (a negative size turns it
/// round). Refused for a zero vector.
fn resized(v: Vec3, size: f64) -> Result<Vec3, String> {
    let u = v
        .normalized()
        .ok_or("its direction is zero, so its size cannot be set")?;
    Ok(Vec3::new(u.x * size, u.y * size, u.z * size))
}

/// Sets one number of a load kind (see [`LoadField`]).
pub fn set_load_field(kind: &mut LoadKind, field: LoadField, v: f64) -> Result<(), String> {
    let by_equation =
        || "it is given by an equation, so it cannot be varied; type a plain number".to_string();
    match (field, kind) {
        (
            LoadField::AngularAcceleration,
            LoadKind::Centrifugal {
                angular_acceleration,
                ..
            },
        ) => *angular_acceleration = v,
        (LoadField::AngularAcceleration, _) => {
            return Err("only a centrifugal load has an angular acceleration".into());
        }
        (LoadField::Size, LoadKind::Force { direction, .. }) => match direction {
            ForceDirection::Vector { force, .. } => *force = resized(*force, v)?,
            ForceDirection::Normal { magnitude } => *magnitude = v,
        },
        (LoadField::Size, LoadKind::Pressure { value })
        | (LoadField::Size, LoadKind::ForcePerArea { value, .. }) => match value {
            Magnitude::Value(x) => *x = v,
            Magnitude::Equation { .. } => return Err(by_equation()),
        },
        (LoadField::Size, LoadKind::Gravity { acceleration }) => {
            *acceleration = resized(*acceleration, v * STANDARD_GRAVITY.length())?;
        }
        (LoadField::Size, LoadKind::Torque { value, .. }) => *value = v,
        (LoadField::Size, LoadKind::Bearing { force }) => *force = resized(*force, v)?,
        (LoadField::Size, LoadKind::Remote { force, .. }) => *force = resized(*force, v)?,
        (LoadField::Size, LoadKind::Centrifugal { rpm, .. }) => *rpm = v,
    }
    Ok(())
}

/// Sets one number of a fixture kind (see [`FixtureField`]).
pub fn set_fixture_field(
    kind: &mut FixtureKind,
    field: FixtureField,
    v: f64,
) -> Result<(), String> {
    match (field, kind) {
        (FixtureField::X, FixtureKind::Displacement { x, .. }) => *x = Some(v),
        (FixtureField::Y, FixtureKind::Displacement { y, .. }) => *y = Some(v),
        (FixtureField::Z, FixtureKind::Displacement { z, .. }) => *z = Some(v),
        (FixtureField::Stiffness, FixtureKind::Elastic { stiffness_per_area }) => {
            *stiffness_per_area = v;
        }
        (FixtureField::Radial, FixtureKind::Cylindrical { radial, .. }) => {
            *radial = Movement::Given { value: v };
        }
        (FixtureField::Tangential, FixtureKind::Cylindrical { tangential, .. }) => {
            *tangential = Movement::Given { value: v };
        }
        (FixtureField::Axial, FixtureKind::Cylindrical { axial, .. }) => {
            *axial = Movement::Given { value: v };
        }
        (FixtureField::X | FixtureField::Y | FixtureField::Z, _) => {
            return Err("only a set movement has an X, Y or Z movement".into());
        }
        (FixtureField::Stiffness, _) => {
            return Err("only an elastic support has a stiffness".into());
        }
        (FixtureField::Radial | FixtureField::Tangential | FixtureField::Axial, _) => {
            return Err(
                "only a cylindrical fixture has radial, round-the-axis and axial movements".into(),
            );
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn numbers(values: &DesignValues) -> Vec<f64> {
        expand(values)
            .into_iter()
            .map(|v| match v {
                DesignValue::Number { value } => value,
                DesignValue::Material { .. } => f64::NAN,
            })
            .collect()
    }

    #[test]
    fn a_range_gives_evenly_spaced_values_ending_exactly_at_to() {
        let r = DesignValues::Range {
            from: 100.0,
            to: 500.0,
            steps: 5,
        };
        assert_eq!(numbers(&r), [100.0, 200.0, 300.0, 400.0, 500.0]);
        let r = DesignValues::Range {
            from: 0.1,
            to: 0.7,
            steps: 7,
        };
        let v = numbers(&r);
        assert_eq!(v.len(), 7);
        assert_eq!(v[6], 0.7);
        assert_eq!(v[0], 0.1);
        let down = DesignValues::Range {
            from: 3.0,
            to: 1.0,
            steps: 3,
        };
        assert_eq!(numbers(&down), [3.0, 2.0, 1.0]);
        assert_eq!(empty_table(&down).len(), 3);
    }

    #[test]
    fn value_problems_are_plain() {
        let load = DesignParameter::Load {
            load: LoadId(1),
            field: LoadField::Size,
        };
        let range = |steps| DesignValues::Range {
            from: 1.0,
            to: 2.0,
            steps,
        };
        assert!(values_problem(&load, &range(2)).is_none());
        assert!(values_problem(&load, &range(1)).unwrap().contains("steps"));
        assert!(values_problem(&load, &range(51)).unwrap().contains("steps"));
        let list = DesignValues::List {
            values: vec![1.0, f64::NAN],
        };
        assert!(values_problem(&load, &list).unwrap().contains("numbers"));
        let mats = DesignValues::Materials {
            materials: vec![MaterialId(3)],
        };
        assert!(values_problem(&load, &mats).is_some());
        assert!(values_problem(&DesignParameter::Material, &mats).is_none());
        assert!(values_problem(&DesignParameter::Material, &range(3)).is_some());
        let sizes = DesignValues::List {
            values: vec![2.0, 0.0],
        };
        assert!(values_problem(&DesignParameter::MeshSize, &sizes).is_some());
    }

    #[test]
    fn load_and_fixture_fields() {
        let mut force = LoadKind::Force {
            direction: ForceDirection::Vector {
                force: Vec3::new(0.0, 3.0, -4.0),
                system: None,
            },
            distribution: crate::model::ForceDistribution::Total,
        };
        set_load_field(&mut force, LoadField::Size, 10.0).unwrap();
        let LoadKind::Force {
            direction: ForceDirection::Vector { force: f, .. },
            ..
        } = force
        else {
            unreachable!()
        };
        assert!(f.minus(Vec3::new(0.0, 6.0, -8.0)).length() < 1e-12);
        let mut g = LoadKind::standard_gravity();
        set_load_field(&mut g, LoadField::Size, 2.0).unwrap();
        assert_eq!(
            g,
            LoadKind::Gravity {
                acceleration: Vec3::new(0.0, 0.0, -2.0 * 9806.65)
            }
        );
        let mut eq = LoadKind::Pressure {
            value: Magnitude::Equation {
                text: "z".into(),
                system: None,
            },
        };
        assert!(set_load_field(&mut eq, LoadField::Size, 1.0).is_err());
        assert!(set_load_field(&mut g, LoadField::AngularAcceleration, 1.0).is_err());
        let mut cyl = FixtureKind::Cylindrical {
            radial: Movement::Fixed,
            tangential: Movement::Free,
            axial: Movement::Fixed,
        };
        set_fixture_field(&mut cyl, FixtureField::Tangential, 2.5).unwrap();
        assert!(matches!(
            cyl,
            FixtureKind::Cylindrical {
                tangential: Movement::Given { value: 2.5 },
                ..
            }
        ));
        assert!(set_fixture_field(&mut cyl, FixtureField::X, 1.0).is_err());
    }
}

//! Builds the report ([`Document`]) from a project, one study's results and the pictures
//! the caller drew. Everything printed is in the project's display units.

use std::sync::Arc;

use simplesim_core::design::{
    DesignParameter, DesignRow, DesignStudy, DesignValue, FixtureField, LoadField, RowState,
};
use simplesim_core::noise;
use simplesim_core::report::{ComponentQuantity, ReportPlot};
use simplesim_core::result_components::{component_label, component_values};
use simplesim_core::run::RunResults;
use simplesim_core::stress::FosCriterion;
use simplesim_core::units::Quantity;
use simplesim_core::{
    Dimension, Fixture, FixtureId, FixtureKind, ForceDirection, Load, LoadId, LoadKind, Magnitude,
    Material, Movement, Project, Study, StudyId, Target,
};

use crate::model::{Block, Column, Document, Logo, Picture, PictureSize, TitlePage};
use crate::text::number;

/// Pictures of the 3D view the caller drew (see the app's report pictures). Any may be
/// missing; the report then has the same text without that picture.
#[derive(Debug, Clone, Default)]
pub struct Pictures {
    /// The part alone.
    pub part: Option<Arc<Picture>>,
    /// The part with one fixture's symbols.
    pub fixtures: Vec<(FixtureId, Arc<Picture>)>,
    /// The part with one load's symbols.
    pub loads: Vec<(LoadId, Arc<Picture>)>,
    /// The mesh.
    pub mesh: Option<Arc<Picture>>,
    /// One picture per plot, drawn from the current camera view.
    pub plots: Vec<(ReportPlot, Arc<Picture>)>,
}

/// What a report is made from.
pub struct ReportInput<'a> {
    /// The project (its `report` settings give the title page texts, notes and plots).
    pub project: &'a Project,
    /// The study the report is about.
    pub study: StudyId,
    /// The study's results, if it has been run.
    pub results: Option<&'a RunResults>,
    /// The pictures.
    pub pictures: Pictures,
    /// The company logo, if one is set.
    pub logo: Option<Logo>,
    /// The date shown on the title page.
    pub date: String,
    /// The factor-of-safety criterion of the plots (the app's choice; von Mises headless).
    pub criterion: FosCriterion,
    /// True when the study has results but they no longer match the study as it is now
    /// (they are then not passed in `results`).
    pub results_stale: bool,
    /// The report is made in Advanced mode: it has the graphs of the forces along beams.
    pub advanced: bool,
}

/// The name of a plot, as in the Results tab.
pub fn plot_name(plot: &ReportPlot) -> String {
    match plot {
        ReportPlot::VonMises => "Von Mises stress".into(),
        ReportPlot::Displacement => "Displacement".into(),
        ReportPlot::FactorOfSafety => "Factor of safety".into(),
        ReportPlot::Tresca => "Tresca stress".into(),
        ReportPlot::Principal1 => "First principal stress (P1)".into(),
        ReportPlot::Principal2 => "Second principal stress (P2)".into(),
        ReportPlot::Principal3 => "Third principal stress (P3)".into(),
        ReportPlot::EquivalentStrain => "Equivalent strain".into(),
        ReportPlot::ErrorEstimate => "Error estimate".into(),
        ReportPlot::Component { component } => {
            let what = match component.quantity {
                ComponentQuantity::Displacement => "Displacement",
                ComponentQuantity::Stress => "Stress",
            };
            let axes = if component.system.is_some() {
                " (local axes)"
            } else {
                ""
            };
            format!("{what}, {}{axes}", component.component.label())
        }
    }
}

/// [`plot_name`], with a component plot's coordinate system named: "Hoop stress (in
/// 'Bore')".
pub fn plot_title(project: &Project, plot: &ReportPlot) -> String {
    match plot {
        ReportPlot::Component { component } => {
            let system = component.system.map(|id| {
                project
                    .coordinate_system(id)
                    .map_or("a deleted system", |c| c.name.as_str())
            });
            component_label(component, system)
        }
        _ => plot_name(plot),
    }
}

/// The smallest and largest value of a plot, as text with its unit.
#[derive(Debug, Clone, PartialEq)]
pub struct PlotStat {
    /// The plot's name with its unit, e.g. "Von Mises stress (MPa)".
    pub title: String,
    /// Smallest value, with unit.
    pub min: String,
    /// Largest value, with unit.
    pub max: String,
}

fn range(values: impl Iterator<Item = f64>) -> Option<(f64, f64)> {
    let mut any = false;
    let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
    for v in values.filter(|v| v.is_finite()) {
        any = true;
        lo = lo.min(v);
        hi = hi.max(v);
    }
    any.then_some((lo, hi))
}

/// The smallest and largest value of `plot` in `results`, or the plain-English reason it
/// cannot be shown.
pub fn plot_stats(
    project: &Project,
    results: &RunResults,
    plot: &ReportPlot,
    criterion: FosCriterion,
) -> Result<PlotStat, String> {
    let units = project.display_units;
    let stress = |v: f64| units.to_display(Quantity::Stress, v);
    let length = |v: f64| units.to_display(Quantity::Length, v);
    let su = units.unit_label(Quantity::Stress);
    let lu = units.unit_label(Quantity::Length);
    let name = plot_title(project, plot);
    // With shells and beams, what is only rounding reads 0 as on the screens. A stress of a
    // beam has its own limit there. The factor of safety does not come this way.
    let beams = noise::beam_nodes(results);
    let stress_plot = match plot {
        ReportPlot::Displacement | ReportPlot::EquivalentStrain => false,
        ReportPlot::Component { component } => component.quantity == ComponentQuantity::Stress,
        _ => true,
    };
    let with_unit = |mut values: Vec<f64>, unit: &str| -> Result<PlotStat, String> {
        // The error estimate has a value per element, which the screens show as it is.
        if results.thin.is_some() && *plot != ReportPlot::ErrorEstimate {
            noise::drop_noise(&mut values);
            if stress_plot {
                noise::drop_beam_noise(&mut values, &beams);
            }
        }
        let (lo, hi) = range(values.into_iter()).ok_or("There are no values to show.")?;
        let fmt = number;
        Ok(PlotStat {
            title: if unit.is_empty() {
                name.clone()
            } else {
                format!("{name} ({unit})")
            },
            min: fmt(lo),
            max: fmt(hi),
        })
    };
    match plot {
        ReportPlot::VonMises => {
            let mut stat = with_unit(results.von_mises.iter().map(|&v| stress(v)).collect(), su)?;
            // A beam can have its peak between two nodes, and nodes of sheets have the value of
            // both sides already.
            if results.thin.is_some() {
                stat.max = number(stress(results.highest_von_mises()));
            }
            Ok(stat)
        }
        ReportPlot::Displacement => with_unit(
            results
                .displacement_magnitude()
                .into_iter()
                .map(length)
                .collect(),
            lu,
        ),
        ReportPlot::Tresca => with_unit(results.tresca().into_iter().map(stress).collect(), su),
        ReportPlot::Principal1 | ReportPlot::Principal2 | ReportPlot::Principal3 => {
            let k = match plot {
                ReportPlot::Principal1 => 0,
                ReportPlot::Principal2 => 1,
                _ => 2,
            };
            with_unit(
                results
                    .principal_stresses()
                    .iter()
                    .map(|p| stress(p[k]))
                    .collect(),
                su,
            )
        }
        ReportPlot::EquivalentStrain => with_unit(results.equivalent_strain(), ""),
        ReportPlot::FactorOfSafety => {
            let values = results
                .factor_of_safety_by(criterion)
                .map_err(|e| e.to_string())?;
            // The lowest between the nodes of beams counts too.
            let between = (results.thin.as_ref())
                .filter(|_| criterion == FosCriterion::VonMises)
                .and_then(|_| results.lowest_factor_of_safety());
            let (lo, hi) = range(
                values
                    .iter()
                    .copied()
                    .chain(between)
                    .map(|v| if v.is_infinite() { 10.0 } else { v }),
            )
            .ok_or("There are no values to show.")?;
            let cap = |v: f64| {
                if v >= 10.0 {
                    "10 or more".to_owned()
                } else {
                    number(v)
                }
            };
            Ok(PlotStat {
                title: format!("{name} ({})", criterion.short_name()),
                min: cap(lo),
                max: cap(hi),
            })
        }
        ReportPlot::ErrorEstimate => {
            let est = results
                .error_estimate
                .as_ref()
                .ok_or("The error estimate was not worked out for this run.")?;
            with_unit(est.element_percent.clone(), "%")
        }
        ReportPlot::Component { component } => {
            let values = component_values(project, results, component)?;
            match component.quantity {
                ComponentQuantity::Displacement => {
                    with_unit(values.into_iter().map(length).collect(), lu)
                }
                ComponentQuantity::Stress => {
                    with_unit(values.into_iter().map(stress).collect(), su)
                }
            }
        }
    }
}

/// Marks the extreme stress (or the smallest factor of safety) of a plot as not reliable
/// when a sharp corner makes it so.
fn mark_unreliable(results: &RunResults, plot: &ReportPlot, stat: &mut PlotStat) {
    if !crate::convergence::unreliable_maximum(results) {
        return;
    }
    let mark = crate::convergence::UNRELIABLE_MARK;
    match plot {
        ReportPlot::Displacement | ReportPlot::ErrorEstimate => {}
        ReportPlot::Component { component }
            if component.quantity == ComponentQuantity::Displacement => {}
        ReportPlot::FactorOfSafety => stat.min = format!("{} {mark}", stat.min),
        _ => stat.max = format!("{} {mark}", stat.max),
    }
}

/// A force whose components are rounding noise next to the largest one (below a billionth
/// of it) shows as 0, so "3.474e-11 N" does not appear beside "5000 N".
fn tidy(mut v: [f64; 3]) -> [f64; 3] {
    noise::drop_noise(&mut v);
    v
}

/// What a fixture or load acts on. With several parts (`name_part`) the part of the faces
/// or edges is named: the count alone does not say which.
fn target_text(project: &Project, target: &Target, name_part: bool) -> String {
    let text = target_words(project, target);
    (project.target_part(target).filter(|_| name_part))
        .and_then(|id| project.part(id))
        .map_or(text.clone(), |p| format!("{text} on {}", p.name))
}

fn target_words(project: &Project, target: &Target) -> String {
    let count = |n: usize, one: &str, many: &str| {
        if n == 1 {
            format!("1 {one}")
        } else {
            format!("{n} {many}")
        }
    };
    match target {
        Target::Faces { faces, .. } => count(faces.len(), "face", "faces"),
        Target::FaceGroup { group } => project
            .face_group(*group)
            .map_or("a face group".into(), |g| {
                format!("face group '{}'", g.name)
            }),
        Target::Edges { edges, .. } => count(edges.len(), "edge", "edges"),
        Target::EdgeGroup { group } => project
            .edge_group(*group)
            .map_or("an edge group".into(), |g| {
                format!("edge group '{}'", g.name)
            }),
        Target::Body => "the whole part".into(),
        Target::PartEdges { edges, .. } => count(edges.len(), "edge", "edges"),
        Target::Beams { beams, .. } => count(beams.len(), "beam", "beams"),
        Target::BeamPoints { points, .. } => count(points.len(), "point", "points"),
    }
}

fn movement_text(label: &str, m: &Movement, unit: &str) -> String {
    match m {
        Movement::Free => format!("{label} free"),
        Movement::Fixed => format!("{label} fixed"),
        Movement::Given { value } => format!("{label} {} {unit}", number(*value)),
    }
}

fn fixture_row(project: &Project, f: &Fixture, name_part: bool) -> Vec<String> {
    let units = project.display_units;
    let len = |v: f64| {
        format!(
            "{} {}",
            number(units.to_display(Quantity::Length, v)),
            units.unit_label(Quantity::Length)
        )
    };
    let (kind, detail) = match &f.kind {
        FixtureKind::Fixed => ("Fixed", "No movement".to_owned()),
        FixtureKind::Roller => ("Roller", "Slides in the face plane".to_owned()),
        FixtureKind::Hinge => ("Hinge", "Turns about the cylinder axis".to_owned()),
        FixtureKind::Displacement { x, y, z, .. } => {
            let parts: Vec<String> = [("X", x), ("Y", y), ("Z", z)]
                .into_iter()
                .filter_map(|(axis, v)| v.map(|v| format!("{axis} {}", len(v))))
                .collect();
            ("Movement given", parts.join(", "))
        }
        FixtureKind::Elastic { stiffness_per_area } => (
            "Elastic support",
            format!("{} N/mm\u{b3} per area", number(*stiffness_per_area)),
        ),
        FixtureKind::Cylindrical {
            radial,
            tangential,
            axial,
        } => (
            "Cylindrical",
            [
                movement_text("Radial", radial, "mm"),
                movement_text("round the axis", tangential, "deg"),
                movement_text("along the axis", axial, "mm"),
            ]
            .join(", "),
        ),
    };
    let mut name = f.name.clone();
    if f.suppressed {
        name.push_str(" (switched off)");
    }
    let on = target_text(project, &f.target, name_part);
    vec![name, kind.into(), on, detail]
}

fn magnitude_text(m: &Magnitude) -> String {
    match m {
        Magnitude::Value(v) => number(*v),
        Magnitude::Equation { text, .. } => format!("{text} (equation)"),
    }
}

/// How a force is spread over what it acts on: faces, edges, beams or points.
fn shared_words(target: &Target, distribution: simplesim_core::ForceDistribution) -> String {
    let (count, one, many) = match target {
        Target::PartEdges { edges, .. } => (edges.len(), "edge", "edges"),
        Target::Beams { beams, .. } => (beams.len(), "beam", "beams"),
        Target::BeamPoints { points, .. } => (points.len(), "point", "points"),
        _ => (0, "face", "faces"),
    };
    match distribution {
        simplesim_core::ForceDistribution::PerFace => format!("on each {one}"),
        simplesim_core::ForceDistribution::Total if count == 1 => format!("on the {one}"),
        simplesim_core::ForceDistribution::Total => format!("shared between the {many}"),
    }
}

/// "3D solid", or what the 3D study is made of when it has shells or beams.
fn model_text(project: &Project, study: &Study) -> String {
    let shells = (study.parts().iter())
        .filter_map(|id| project.part(*id))
        .filter(|p| p.shell.is_some())
        .count();
    let solids = study.parts().len() - shells;
    let beams = !study.frames().is_empty();
    if study.dimension != Dimension::Solid3d || (shells == 0 && !beams) {
        return dimension_text(&study.dimension, project.display_units);
    }
    let made_of: Vec<&str> = [
        (solids > 0, "solid"),
        (shells > 0, "shells"),
        (beams, "beams"),
    ]
    .into_iter()
    .filter_map(|(there, word)| there.then_some(word))
    .collect();
    match made_of.split_last() {
        Some((last, rest)) if !rest.is_empty() => {
            format!("3D {} and {last}", rest.join(", "))
        }
        _ => format!("3D {}", made_of.concat()),
    }
}

fn load_row(project: &Project, l: &Load, name_part: bool) -> Vec<String> {
    let units = project.display_units;
    let force = |n: f64| {
        format!(
            "{} {}",
            number(units.to_display(Quantity::Force, n)),
            units.unit_label(Quantity::Force)
        )
    };
    let stress_unit = units.unit_label(Quantity::Stress);
    let vec_len = |v: &simplesim_core::Vec3| (v.x * v.x + v.y * v.y + v.z * v.z).sqrt();
    let (kind, detail) = match &l.kind {
        LoadKind::Force {
            direction,
            distribution,
        } => {
            let size = match direction {
                ForceDirection::Normal { magnitude } => force(magnitude.abs()),
                ForceDirection::Vector { force: f, .. } => force(vec_len(f)),
            };
            let how = shared_words(&l.target, *distribution);
            ("Force", format!("{size}, {how}"))
        }
        LoadKind::Pressure { value } => (
            "Pressure",
            match value {
                Magnitude::Value(v) => format!(
                    "{} {stress_unit}",
                    number(units.to_display(Quantity::Stress, *v))
                ),
                eq => format!("{} MPa", magnitude_text(eq)),
            },
        ),
        LoadKind::ForcePerArea { value, .. } => (
            "Force per area",
            match value {
                Magnitude::Value(v) => format!(
                    "{} {stress_unit}",
                    number(units.to_display(Quantity::Stress, *v))
                ),
                eq => format!("{} MPa", magnitude_text(eq)),
            },
        ),
        LoadKind::Gravity { acceleration } => (
            "Gravity",
            format!(
                "{} g",
                number(vec_len(acceleration) / simplesim_core::STANDARD_GRAVITY.length())
            ),
        ),
        LoadKind::Torque { value, .. } => (
            "Torque",
            format!(
                "{} {}",
                number(units.to_display(Quantity::Moment, value.abs())),
                units.unit_label(Quantity::Moment)
            ),
        ),
        LoadKind::Bearing { force: f } => ("Bearing load", force(vec_len(f))),
        LoadKind::Remote {
            force: f, moment, ..
        } => (
            "Remote load",
            format!(
                "force {}, moment {} N\u{b7}mm",
                force(vec_len(f)),
                number(vec_len(moment))
            ),
        ),
        LoadKind::Centrifugal {
            rpm,
            angular_acceleration,
            ..
        } => {
            let mut text = format!("{} rpm", number(*rpm));
            if *angular_acceleration != 0.0 {
                text.push_str(&format!(
                    ", speeding up by {} rad/s\u{b2}",
                    number(*angular_acceleration)
                ));
            }
            ("Spinning part", text)
        }
    };
    let mut name = l.name.clone();
    if l.suppressed {
        name.push_str(" (switched off)");
    }
    let on = target_text(project, &l.target, name_part);
    vec![name, kind.into(), on, detail]
}

fn material_pairs(project: &Project, m: &Material) -> Vec<(String, String)> {
    let units = project.display_units;
    let stress = |v: f64| {
        format!(
            "{} {}",
            number(units.to_display(Quantity::Stress, v)),
            units.unit_label(Quantity::Stress)
        )
    };
    let mut out = vec![
        ("Material".into(), m.name.clone()),
        ("Young's modulus E".into(), stress(m.youngs_modulus)),
        ("Poisson's ratio".into(), number(m.poisson_ratio)),
        (
            "Density".into(),
            format!(
                "{} {}",
                number(units.to_display(Quantity::Density, m.density)),
                units.unit_label(Quantity::Density)
            ),
        ),
        (
            "Yield strength".into(),
            m.yield_strength.map_or("not given".into(), stress),
        ),
    ];
    if let Some(u) = m.ultimate_strength {
        out.push(("Ultimate strength".into(), stress(u)));
    }
    if m.orthotropic.is_some() {
        out.push((
            "Directions".into(),
            "The stiffness depends on direction (E and the Poisson's ratio shown are for direction 1)."
                .into(),
        ));
    }
    out
}

fn dimension_text(d: &Dimension, units: simplesim_core::DisplayUnits) -> String {
    match d {
        Dimension::Solid3d => "3D solid".into(),
        Dimension::PlaneStress { thickness } => {
            format!(
                "2D plane stress, thickness {} {}",
                number(units.to_display(Quantity::Length, *thickness)),
                units.unit_label(Quantity::Length)
            )
        }
        Dimension::PlaneStrain => "2D plane strain".into(),
        Dimension::Axisymmetric => "2D axisymmetric".into(),
    }
}

fn units_text(project: &Project) -> String {
    use simplesim_core::units::DisplayUnits;
    match project.display_units {
        DisplayUnits::MmNMpa => "mm, N, MPa",
        DisplayUnits::Ips => "inch, pound-force, psi",
        DisplayUnits::Si => "m, N, Pa",
    }
    .into()
}

fn all_loads(project: &Project) -> impl Iterator<Item = &Load> {
    project.load_cells.iter().flat_map(|c| c.loads.iter())
}

fn all_fixtures(project: &Project) -> impl Iterator<Item = &Fixture> {
    project.fixture_cells.iter().flat_map(|c| c.fixtures.iter())
}

/// How the values of a design study are shown: the quantity they are converted with (none
/// for rpm, g, degrees and the like) and the label that goes with them.
fn design_value_unit(project: &Project, p: &DesignParameter) -> (Option<Quantity>, String) {
    let units = project.display_units;
    let q = |q: Quantity| (Some(q), units.unit_label(q).to_owned());
    let plain = |t: &str| (None, t.to_owned());
    match p {
        DesignParameter::Load { load, field } => {
            if matches!(field, LoadField::AngularAcceleration) {
                return plain("rad/s\u{b2}");
            }
            let kind = all_loads(project).find(|l| l.id == *load).map(|l| &l.kind);
            match kind {
                Some(LoadKind::Pressure { .. } | LoadKind::ForcePerArea { .. }) => {
                    q(Quantity::Stress)
                }
                Some(LoadKind::Torque { .. }) => q(Quantity::Moment),
                Some(LoadKind::Gravity { .. }) => plain("g"),
                Some(LoadKind::Centrifugal { .. }) => plain("rpm"),
                _ => q(Quantity::Force),
            }
        }
        DesignParameter::Fixture { field, .. } => match field {
            // A stiffness per area has no display unit of its own here: it stays in N/mm\u{b3}.
            FixtureField::Stiffness => plain("N/mm\u{b3}"),
            FixtureField::Tangential => plain("deg"),
            _ => q(Quantity::Length),
        },
        DesignParameter::Material => plain(""),
        DesignParameter::MeshSize
        | DesignParameter::Thickness { .. }
        | DesignParameter::CrossSection { .. } => q(Quantity::Length),
    }
}

fn design_parameter_text(project: &Project, p: &DesignParameter) -> String {
    match p {
        DesignParameter::Load { load, field } => {
            let name = all_loads(project)
                .find(|l| l.id == *load)
                .map_or("a load".to_owned(), |l| format!("load '{}'", l.name));
            match field {
                LoadField::Size => format!("The size of {name}"),
                LoadField::AngularAcceleration => format!("The angular acceleration of {name}"),
            }
        }
        DesignParameter::Fixture { fixture, field } => {
            let name = all_fixtures(project)
                .find(|f| f.id == *fixture)
                .map_or("a fixture".to_owned(), |f| format!("fixture '{}'", f.name));
            let what = match field {
                FixtureField::X => "movement along X",
                FixtureField::Y => "movement along Y",
                FixtureField::Z => "movement along Z",
                FixtureField::Stiffness => "stiffness",
                FixtureField::Radial => "radial movement",
                FixtureField::Tangential => "movement round the axis",
                FixtureField::Axial => "movement along the axis",
            };
            format!("The {what} of {name}")
        }
        DesignParameter::Material => "The material".into(),
        DesignParameter::MeshSize => "The element size of the mesh".into(),
        DesignParameter::Thickness { part, faces } => {
            let name = project.part_name(*part);
            match faces.as_deref() {
                None => format!("The thickness of part '{name}'"),
                Some(list) => {
                    let numbers: Vec<String> = list.iter().map(|f| f.0.to_string()).collect();
                    let s = if list.len() == 1 { "" } else { "s" };
                    format!(
                        "The thickness of part '{name}' at face{s} {}",
                        numbers.join(", ")
                    )
                }
            }
        }
        DesignParameter::CrossSection {
            cross_section,
            size,
        } => {
            let name = (project.cross_section(*cross_section))
                .map_or("of the beams".to_owned(), |s| format!("'{}'", s.name));
            format!("The {} of cross-section {name}", size.label())
        }
    }
}

fn design_blocks(project: &Project, d: &DesignStudy) -> Vec<Block> {
    let units = project.display_units;
    let su = units.unit_label(Quantity::Stress);
    let lu = units.unit_label(Quantity::Length);
    let (value_quantity, unit) = design_value_unit(project, &d.parameter);
    let convert_value = |v: f64| value_quantity.map_or(v, |q| units.to_display(q, v));
    let mut blocks = vec![
        Block::SubHeading(d.name.clone()),
        Block::Text(format!(
            "{}, run over {} values.",
            design_parameter_text(project, &d.parameter),
            d.table.len()
        )),
    ];
    // Rule 6: a table from before a change is marked, never shown as current.
    let stale = simplesim_core::design_table::is_out_of_date(project, d);
    if stale {
        blocks.push(Block::Text(
            simplesim_core::design_table::OUT_OF_DATE.to_owned(),
        ));
    }
    let value_text = |row: &DesignRow| match row.value {
        DesignValue::Number { value } => number(convert_value(value)),
        DesignValue::Material { material } => project
            .material(material)
            .map_or("a material".into(), |m| m.name.clone()),
    };
    let optional = |v: Option<f64>, convert: &dyn Fn(f64) -> f64| {
        v.map_or("-".to_owned(), |v| number(convert(v)))
    };
    let rows: Vec<Vec<String>> = d
        .table
        .iter()
        .map(|row| {
            let result = match &row.state {
                RowState::NotRun => "not run".to_owned(),
                RowState::Cancelled => "cancelled".to_owned(),
                RowState::Failed { message } => format!("failed: {message}"),
                RowState::Done => match row.pass {
                    Some(true) => "pass".into(),
                    Some(false) => "fail".into(),
                    None => "done".into(),
                },
            };
            let star = |t: String| {
                if row.stress_unreliable {
                    format!("{t} *")
                } else {
                    t
                }
            };
            let result = if row.stress_unreliable {
                format!("{result} *")
            } else {
                result
            };
            let result = if stale && row.state == RowState::Done {
                format!("{result} (out of date)")
            } else {
                result
            };
            let result = match &row.note {
                Some(note) => format!("{result} ({note})"),
                None => result,
            };
            vec![
                value_text(row),
                star(optional(row.max_von_mises, &|v| {
                    units.to_display(Quantity::Stress, v)
                })),
                optional(row.max_displacement, &|v| {
                    units.to_display(Quantity::Length, v)
                }),
                star(optional(row.min_factor_of_safety, &|v| v)),
                result,
            ]
        })
        .collect();
    let value_title = if unit.is_empty() {
        "Value".to_owned()
    } else {
        format!("Value ({unit})")
    };
    blocks.push(Block::Table {
        columns: vec![
            Column::text(value_title.clone(), 2.0),
            Column::number(format!("Max von Mises ({su})"), 2.0),
            Column::number(format!("Max displacement ({lu})"), 2.0),
            Column::number("Min factor of safety (von Mises)", 2.0),
            Column::text("Result (pass = von Mises factor of safety at least 1)", 2.0),
        ],
        rows,
    });
    let unreliable = d.table.iter().any(|r| r.stress_unreliable);
    if unreliable {
        blocks.push(Block::Text(format!(
            "* {}.",
            simplesim_core::design_table::STRESS_UNRELIABLE
        )));
    }
    // The graph needs numbers on the horizontal axis (not materials).
    let points: Vec<(f64, f64)> = d
        .table
        .iter()
        .filter(|r| r.state == RowState::Done)
        .filter_map(|r| match (r.value, r.max_von_mises) {
            (DesignValue::Number { value }, Some(vm)) => {
                Some((convert_value(value), units.to_display(Quantity::Stress, vm)))
            }
            _ => None,
        })
        .collect();
    if points.len() >= 2 {
        blocks.push(Block::Chart {
            title: format!(
                "Largest von Mises stress ({su}) for each value{}{}",
                if stale { " (out of date)" } else { "" },
                if unreliable {
                    format!(" {}", crate::convergence::UNRELIABLE_MARK)
                } else {
                    String::new()
                }
            ),
            x_label: value_title,
            y_label: format!("Von Mises ({su})"),
            points,
            limit: None,
        });
    }
    blocks
}

fn picture_block(picture: &Arc<Picture>, caption: String, size: PictureSize) -> Block {
    Block::Picture {
        picture: Arc::clone(picture),
        caption,
        size,
    }
}

/// Builds the report for one study.
pub fn build(input: &ReportInput<'_>) -> Result<Document, String> {
    let project = input.project;
    let study: &Study = project
        .study(input.study)
        .ok_or("The project has no such study.")?;
    let settings = &project.report;
    let title = if settings.title.trim().is_empty() {
        format!("{} report", project.name)
    } else {
        settings.title.trim().to_owned()
    };
    let mut blocks: Vec<Block> = Vec::new();

    // 1. Set-up.
    blocks.push(Block::Heading("Set-up".into()));
    let part = study.part.and_then(|id| project.part(id));
    let mut pairs = vec![
        ("Project".to_owned(), project.name.clone()),
        ("Study".to_owned(), study.name.clone()),
        ("Study type".to_owned(), "Linear static stress".to_owned()),
        ("Model".to_owned(), model_text(project, study)),
        ("Units shown".to_owned(), units_text(project)),
    ];
    let several = crate::assembly::applies(study);
    if several && study.is_assembly() {
        pairs.push(("Parts".to_owned(), study.parts().len().to_string()));
    } else if let Some(part) = part {
        pairs.push(("Part".to_owned(), part.name.clone()));
        pairs.push(("CAD file".to_owned(), part.step.file_name.clone()));
    } else if study.frames().is_empty() {
        pairs.push(("Part".to_owned(), "none yet".to_owned()));
    }
    blocks.push(Block::Pairs(pairs));
    if let Some(picture) = &input.pictures.part {
        blocks.push(picture_block(
            picture,
            if study.is_assembly() {
                "The parts".into()
            } else {
                "The part".into()
            },
            PictureSize::Small,
        ));
    }
    let material = match study.part {
        Some(part) => project.part_material(study, part).map(|(m, _)| m),
        None => (project.material_cell(study.material_cell))
            .and_then(|c| c.material)
            .and_then(|id| project.material(id)),
    };
    if several {
        blocks.extend(crate::assembly::set_up(project, study, input.results));
    }
    blocks.extend(crate::thin::set_up(project, study));
    if study.is_assembly() {
        let used = crate::assembly::materials(project, study);
        blocks.push(Block::SubHeading("Materials".into()));
        if used.is_empty() {
            blocks.push(Block::Text("No material is chosen.".into()));
        }
        for m in used {
            blocks.push(Block::Pairs(material_pairs(project, m)));
        }
    } else {
        blocks.push(Block::SubHeading("Material".into()));
        match material {
            Some(m) => blocks.push(Block::Pairs(material_pairs(project, m))),
            None => blocks.push(Block::Text("No material is chosen.".into())),
        }
    }
    let columns = vec![
        Column::text("Name", 3.0),
        Column::text("Type", 3.0),
        Column::text("Acts on", 3.0),
        Column::text("Details", 5.0),
    ];
    let fixtures = project
        .fixture_cell(study.fixture_cell)
        .map(|c| c.fixtures.as_slice())
        .unwrap_or_default();
    blocks.push(Block::SubHeading("Fixtures".into()));
    if fixtures.is_empty() {
        blocks.push(Block::Text("There are no fixtures.".into()));
    } else {
        blocks.push(Block::Table {
            columns: columns.clone(),
            rows: (fixtures.iter())
                .map(|f| fixture_row(project, f, study.is_assembly()))
                .collect(),
        });
        for f in fixtures {
            if let Some((_, picture)) = input.pictures.fixtures.iter().find(|(id, _)| *id == f.id) {
                blocks.push(picture_block(
                    picture,
                    format!("Fixture: {}", f.name),
                    PictureSize::Small,
                ));
            }
        }
    }
    let loads = project
        .load_cell(study.load_cell)
        .map(|c| c.loads.as_slice())
        .unwrap_or_default();
    blocks.push(Block::SubHeading("Loads".into()));
    if loads.is_empty() {
        blocks.push(Block::Text("There are no loads.".into()));
    } else {
        blocks.push(Block::Table {
            columns,
            rows: (loads.iter())
                .map(|l| load_row(project, l, study.is_assembly()))
                .collect(),
        });
        for l in loads {
            if let Some((_, picture)) = input.pictures.loads.iter().find(|(id, _)| *id == l.id) {
                blocks.push(picture_block(
                    picture,
                    format!("Load: {}", l.name),
                    PictureSize::Small,
                ));
            }
        }
    }

    // 2. Mesh.
    blocks.push(Block::PageBreak);
    blocks.push(Block::Heading("Mesh".into()));
    let mesh_settings = project.mesh_cell(study.mesh_cell).map(|c| &c.settings);
    match input.results {
        Some(results) => {
            let mesh = &results.mesh;
            let elements = mesh.element_count();
            let mut pairs = vec![
                (
                    "Element type".to_owned(),
                    // A beam element is exact between its ends: it has no draft quality.
                    if mesh.element_name() == "Beam" {
                        "Beam".to_owned()
                    } else {
                        format!(
                            "{} ({})",
                            mesh.element_name(),
                            if mesh.is_quadratic() {
                                "quadratic, high quality"
                            } else {
                                "linear, draft"
                            }
                        )
                    },
                ),
                ("Elements".to_owned(), elements.to_string()),
                ("Nodes".to_owned(), mesh.nodes.len().to_string()),
            ];
            if let Some(s) = mesh_settings {
                pairs.push((
                    "Element size".to_owned(),
                    match s.size {
                        simplesim_core::MeshSize::Auto => "chosen automatically".to_owned(),
                        simplesim_core::MeshSize::Value { size } => format!(
                            "{} {}",
                            number(project.display_units.to_display(Quantity::Length, size)),
                            project.display_units.unit_label(Quantity::Length)
                        ),
                    },
                ));
                if !s.controls.is_empty() {
                    pairs.push(("Local refinements".to_owned(), s.controls.len().to_string()));
                }
            }
            // Worked out for solids and 2D shapes, not for sheets or beams.
            if mesh.is_2d() || !mesh.tets.is_empty() || !mesh.has_shells_or_beams() {
                let quality = simplesim_mesh::mesh_quality(mesh);
                let poor = quality.count_aspect_worse_than(10.0);
                let worst = quality
                    .aspect_ratio
                    .iter()
                    .copied()
                    .filter(|v| v.is_finite())
                    .fold(f64::NAN, f64::max);
                pairs.push((
                    "Element quality".to_owned(),
                    match poor {
                        0 => "No elements worse than 10:1 (aspect ratio)".to_owned(),
                        1 => "1 element worse than 10:1 (aspect ratio)".to_owned(),
                        n => format!("{n} elements worse than 10:1 (aspect ratio)"),
                    },
                ));
                if worst.is_finite() {
                    pairs.push((
                        "Worst aspect ratio".to_owned(),
                        format!("{}:1 (1 is a perfect element)", number(worst)),
                    ));
                }
            }
            if let Some(est) = &results.error_estimate {
                pairs.push((
                    "Error estimate".to_owned(),
                    format!(
                        "{}. A guide to where the mesh is too coarse; it changes no result.",
                        est.overall_line()
                    ),
                ));
            }
            pairs.push((
                "Time".to_owned(),
                format!(
                    "meshing {} s, solving {} s",
                    number(results.mesh_seconds),
                    number(results.solve_seconds)
                ),
            ));
            blocks.push(Block::Pairs(pairs));
            for note in &mesh.notes {
                blocks.push(Block::Text(note.clone()));
            }
            if let Some(line) = results.units_note(project.display_units) {
                blocks.push(Block::Text(line));
            }
            if let Some(picture) = &input.pictures.mesh {
                blocks.push(picture_block(
                    picture,
                    format!("The mesh ({elements} elements)"),
                    PictureSize::Large,
                ));
            }
        }
        None if input.results_stale => blocks.push(Block::Text(
            "Results are out of date \u{2014} run the study again to show its mesh.".into(),
        )),
        None => blocks.push(Block::Text(
            "This study has not been run, so there is no mesh to show.".into(),
        )),
    }

    // 3. Results.
    blocks.push(Block::PageBreak);
    blocks.push(Block::Heading("Results".into()));
    match input.results {
        None if input.results_stale => blocks.push(Block::Text(
            "Results are out of date \u{2014} run the study again, then write the report again."
                .into(),
        )),
        None => blocks.push(Block::Text(
            "This study has no results yet. Run the study and write the report again.".into(),
        )),
        Some(results) => {
            let units = project.display_units;
            let force = |n: f64| {
                format!(
                    "{} {}",
                    number(units.to_display(Quantity::Force, n)),
                    units.unit_label(Quantity::Force)
                )
            };
            let triple = |v: [f64; 3]| {
                let v = tidy(v);
                format!("{}, {}, {}", force(v[0]), force(v[1]), force(v[2]))
            };
            blocks.push(Block::Pairs(vec![
                (
                    "Applied load (X, Y, Z)".into(),
                    triple(results.applied_total),
                ),
                ("Reaction (X, Y, Z)".into(), triple(results.reaction_total)),
            ]));
            if crate::convergence::unreliable_maximum(results) {
                blocks.push(Block::Check {
                    ok: false,
                    text: format!(
                        "{}. See the Convergence section.",
                        crate::convergence::UNRELIABLE
                    ),
                });
            }
            let mut stats = Vec::new();
            let mut left_out = Vec::new();
            for plot in &settings.plots {
                match plot_stats(project, results, plot, input.criterion) {
                    Ok(mut s) => {
                        mark_unreliable(results, plot, &mut s);
                        stats.push((*plot, s));
                    }
                    Err(why) => left_out.push(format!("{}: {why}", plot_title(project, plot))),
                }
            }
            if !stats.is_empty() {
                blocks.push(Block::Table {
                    columns: vec![
                        Column::text("Result", 5.0),
                        Column::number("Smallest", 2.0),
                        Column::number("Largest", 2.0),
                    ],
                    rows: stats
                        .iter()
                        .map(|(_, s)| vec![s.title.clone(), s.min.clone(), s.max.clone()])
                        .collect(),
                });
            }
            if !results.reactions.is_empty() {
                blocks.push(Block::SubHeading("Reaction forces".into()));
                blocks.push(Block::Table {
                    columns: vec![
                        Column::text("Fixture", 3.0),
                        Column::number("X", 2.0),
                        Column::number("Y", 2.0),
                        Column::number("Z", 2.0),
                    ],
                    rows: results
                        .reactions
                        .iter()
                        .map(|r| {
                            let f = |v: f64| number(units.to_display(Quantity::Force, v));
                            let t = tidy(r.force);
                            vec![r.name.clone(), f(t[0]), f(t[1]), f(t[2])]
                        })
                        .collect(),
                });
            }
            for (plot, s) in &stats {
                if let Some((_, picture)) = input.pictures.plots.iter().find(|(p, _)| p == plot) {
                    blocks.push(picture_block(
                        picture,
                        format!("{}: smallest {}, largest {}", s.title, s.min, s.max),
                        PictureSize::Large,
                    ));
                }
            }
            if !left_out.is_empty() {
                blocks.push(Block::SubHeading("Not included".into()));
                blocks.push(Block::Bullets(left_out));
            }

            blocks.extend(crate::thin::results(project, results));
            if input.advanced {
                blocks.extend(crate::thin_graphs::graphs(project, results));
            }
            blocks.extend(crate::assembly::results(project, results));

            // 4. Solve checks.
            blocks.push(Block::Heading("Solve checks".into()));
            for line in results.checks.lines() {
                // The lines start with a tick or a warning sign, which the font may lack;
                // the Pass or Warning label says the same.
                let text = line
                    .text
                    .trim_start_matches(|c: char| !c.is_alphanumeric())
                    .to_owned();
                blocks.push(Block::Check { ok: line.ok, text });
            }
            if let Some(est) = &results.error_estimate {
                blocks.push(Block::Check {
                    ok: est.overall_percent <= 10.0,
                    text: format!(
                        "{}. {}",
                        est.overall_line(),
                        if est.overall_percent <= 10.0 {
                            "The mesh is fine enough for a first look."
                        } else {
                            "Over 10 %: refine the mesh where the error plot is red."
                        }
                    ),
                });
            }
        }
    }

    if let Some(results) = input.results {
        blocks.extend(crate::convergence::blocks(project, results));
    }

    // 5. Design studies of this study.
    let studies: Vec<&DesignStudy> = project
        .design_studies
        .iter()
        .filter(|d| d.study == input.study && d.table.iter().any(|r| r.state != RowState::NotRun))
        .collect();
    if !studies.is_empty() {
        blocks.push(Block::PageBreak);
        blocks.push(Block::Heading("Design study".into()));
        for d in studies {
            blocks.extend(design_blocks(project, d));
        }
    }

    // 6. Notes.
    if !settings.notes.trim().is_empty() {
        blocks.push(Block::Heading("Notes".into()));
        blocks.push(Block::Text(settings.notes.trim().to_owned()));
    }

    Ok(Document {
        title_page: TitlePage {
            title,
            subtitle: format!("{} - {}", project.name, study.name),
            author: settings.author.clone(),
            company: settings.company.clone(),
            date: input.date.clone(),
            logo: input.logo.clone(),
        },
        blocks,
        footer: format!("{} - {}", project.name, study.name),
    })
}

//! Plain-English one-line summaries of what a suggestion changes: values with units (in the
//! project's display units), how many faces or edges, old → new. Built from the project
//! before and after each command, so the user can judge a suggestion without the ghost.

use std::time::Duration;

use crate::command::{CellKind, Command, Outcome};
use crate::model::{
    FixtureKind, ForceDirection, ForceDistribution, FreeParts, LoadKind, MeshSize, Project, Target,
};
use crate::model::{Magnitude, Movement};
use crate::units::Quantity;
use crate::{ElementOrder, StudyId, Vec3};

/// The arrow between an old and a new value.
pub const ARROW: &str = "→";

thread_local! {
    /// Significant figures [`number`] writes (4 unless [`pair_by`] asks for more).
    static SIG: std::cell::Cell<usize> = const { std::cell::Cell::new(4) };
}

/// A number for people: four significant figures, no trailing zeros, scientific notation
/// for very large or very small values; a value that is not zero never reads "0". Inside
/// [`pair_by`] it writes more figures, so that an old and a new value never read the same.
pub fn number(v: f64) -> String {
    let sig = SIG.with(|s| s.get());
    if v == 0.0 || !v.is_finite() {
        return if v == 0.0 { "0".into() } else { format!("{v}") };
    }
    let a = v.abs();
    if !(1e-3..1e7).contains(&a) {
        let text = format!("{v:.*e}", sig - 1);
        let (mantissa, exp) = text.split_once('e').unwrap_or((&text, "0"));
        let mantissa = if mantissa.contains('.') {
            mantissa.trim_end_matches('0').trim_end_matches('.')
        } else {
            mantissa
        };
        return format!("{mantissa}e{exp}");
    }
    let magnitude = a.log10().floor() as i32;
    let decimals = (sig as i32 - 1 - magnitude).max(0) as usize;
    let text = format!("{v:.decimals$}");
    if text.contains('.') {
        text.trim_end_matches('0').trim_end_matches('.').to_string()
    } else {
        text
    }
}

/// "old → new" where `old` and `new` write the same thing with more and more figures
/// (4 up to 17) until the two texts differ, so a real change is never hidden behind two
/// equal-looking numbers. `None` when they are the same at every length.
fn pair_by(old: impl Fn() -> String, new: impl Fn() -> String) -> Option<String> {
    let result = (4..=17).find_map(|sig| {
        SIG.with(|s| s.set(sig));
        let (o, n) = (old(), new());
        (o != n).then(|| format!("{o} {ARROW} {n}"))
    });
    SIG.with(|s| s.set(4));
    result
}

/// A value with its unit in the project's display units: "750 N", "0.5 mm", "2 MPa".
fn value(p: &Project, q: Quantity, internal: f64) -> String {
    let u = p.display_units;
    format!("{} {}", number(u.to_display(q, internal)), u.unit_label(q))
}

fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// "on 1 face", "on 3 faces", "on face group 'Base' (4 faces)", "on 2 edges", "on the whole part".
fn target_text(p: &Project, t: &Target) -> String {
    match t {
        Target::Faces { faces, .. } => format!("on {}", plural(faces.len(), "face", "faces")),
        Target::FaceGroup { group } => match p.face_group(*group) {
            Some(g) => format!(
                "on face group '{}' ({})",
                g.name,
                plural(g.faces.len(), "face", "faces")
            ),
            None => "on a face group".into(),
        },
        Target::Edges { edges, .. } => format!("on {}", plural(edges.len(), "edge", "edges")),
        Target::EdgeGroup { group } => match p.edge_group(*group) {
            Some(g) => format!(
                "on edge group '{}' ({})",
                g.name,
                plural(g.edges.len(), "edge", "edges")
            ),
            None => "on an edge group".into(),
        },
        Target::Body => "on the whole part".into(),
        Target::PartEdges { edges, .. } => format!("on {}", plural(edges.len(), "edge", "edges")),
        Target::Beams { beams, .. } => format!("on {}", plural(beams.len(), "beam", "beams")),
        Target::BeamPoints { points, .. } => {
            format!("on {}", plural(points.len(), "point", "points"))
        }
    }
}

/// "+X", "-Z" for an axis-aligned vector, else the unit vector.
fn direction_text(v: Vec3) -> String {
    let len = v.length();
    if len == 0.0 {
        return "no direction".into();
    }
    let u = Vec3::new(v.x / len, v.y / len, v.z / len);
    for (c, name) in [(u.x, "X"), (u.y, "Y"), (u.z, "Z")] {
        if c.abs() > 0.999_999 {
            return format!("{}{name}", if c > 0.0 { "+" } else { "-" });
        }
    }
    format!("({}, {}, {})", number(u.x), number(u.y), number(u.z))
}

fn fixture_kind_text(p: &Project, k: &FixtureKind) -> String {
    match k {
        FixtureKind::Fixed => "fixed".into(),
        FixtureKind::Roller => "roller".into(),
        FixtureKind::Hinge => "hinge".into(),
        FixtureKind::Displacement { x, y, z, .. } => {
            let set: Vec<String> = [("X", x), ("Y", y), ("Z", z)]
                .into_iter()
                .filter_map(|(n, v)| v.map(|v| format!("{n} {}", value(p, Quantity::Length, v))))
                .collect();
            format!("prescribed displacement {}", set.join(", "))
        }
        FixtureKind::Elastic { stiffness_per_area } => {
            let u = p.display_units;
            let k = u.to_display(Quantity::Force, *stiffness_per_area)
                / u.to_display(Quantity::Length, 1.0).powi(3);
            format!(
                "elastic support {} {}/{}³ per area",
                number(k),
                u.unit_label(Quantity::Force),
                u.unit_label(Quantity::Length)
            )
        }
        FixtureKind::Cylindrical {
            radial,
            tangential,
            axial,
        } => {
            let m = |name: &str, mv: &Movement, q: Option<Quantity>| match (mv, q) {
                (Movement::Free, _) => format!("{name} free"),
                (Movement::Fixed, _) => format!("{name} fixed"),
                (Movement::Given { value: v }, Some(q)) => format!("{name} {}", value(p, q, *v)),
                (Movement::Given { value: v }, None) => format!("{name} {} degrees", number(*v)),
            };
            format!(
                "cylindrical fixture: {}, {}, {}",
                m("radial", radial, Some(Quantity::Length)),
                m("round the axis", tangential, None),
                m("axial", axial, Some(Quantity::Length))
            )
        }
    }
}

/// The size of a load as "750 N" (force, pressure), when it has a single size.
fn load_size(p: &Project, k: &LoadKind) -> Option<String> {
    match k {
        LoadKind::Force {
            direction: ForceDirection::Vector { force, .. },
            ..
        } => Some(value(p, Quantity::Force, force.length())),
        LoadKind::Force {
            direction: ForceDirection::Normal { magnitude },
            ..
        } => Some(value(p, Quantity::Force, *magnitude)),
        LoadKind::Pressure {
            value: Magnitude::Value(v),
        }
        | LoadKind::ForcePerArea {
            value: Magnitude::Value(v),
            ..
        } => Some(value(p, Quantity::Stress, *v)),
        LoadKind::Pressure {
            value: Magnitude::Equation { text, .. },
        }
        | LoadKind::ForcePerArea {
            value: Magnitude::Equation { text, .. },
            ..
        } => Some(format!("by the equation {text}")),
        _ => None,
    }
}

/// Where a force points, so a change of size alone can be told from a change of direction.
fn load_direction(k: &LoadKind) -> Option<String> {
    match k {
        LoadKind::Force {
            direction: ForceDirection::Vector { force, .. },
            distribution,
        } => Some(format!(
            "along {}{}",
            direction_text(*force),
            share_text(*distribution)
        )),
        LoadKind::Force {
            direction: ForceDirection::Normal { magnitude },
            distribution,
        } => Some(format!(
            "{} the face{}",
            if *magnitude >= 0.0 { "into" } else { "out of" },
            share_text(*distribution)
        )),
        _ => None,
    }
}

fn share_text(d: ForceDistribution) -> &'static str {
    match d {
        ForceDistribution::Total => "",
        ForceDistribution::PerFace => ", per face",
    }
}

fn load_kind_text(p: &Project, k: &LoadKind) -> String {
    let u = p.display_units;
    match k {
        LoadKind::Force { .. } => format!(
            "force {} {}",
            load_size(p, k).unwrap_or_default(),
            load_direction(k).unwrap_or_default()
        ),
        LoadKind::Pressure { .. } => format!("pressure {}", load_size(p, k).unwrap_or_default()),
        LoadKind::ForcePerArea { .. } => {
            format!("force per area {}", load_size(p, k).unwrap_or_default())
        }
        LoadKind::Centrifugal {
            rpm,
            angular_acceleration,
            ..
        } => {
            if *angular_acceleration == 0.0 {
                format!("spinning at {} rpm", number(*rpm))
            } else {
                format!(
                    "spinning at {} rpm, speeding up by {} rad/s²",
                    number(*rpm),
                    number(*angular_acceleration)
                )
            }
        }
        LoadKind::Gravity { acceleration } => format!(
            "gravity {} along {}",
            value(p, Quantity::Acceleration, acceleration.length()),
            direction_text(*acceleration)
        ),
        LoadKind::Torque { value: v, axis } => format!(
            "torque {} about {}",
            value(p, Quantity::Moment, *v),
            direction_text(axis.direction)
        ),
        LoadKind::Bearing { force } => format!(
            "bearing force {} along {}",
            value(p, Quantity::Force, force.length()),
            direction_text(*force)
        ),
        LoadKind::Remote {
            point,
            force,
            moment,
            mass,
            ..
        } => {
            let mut parts = Vec::new();
            if force.length() > 0.0 {
                parts.push(format!(
                    "force {}",
                    value(p, Quantity::Force, force.length())
                ));
            }
            if moment.length() > 0.0 {
                parts.push(format!(
                    "moment {}",
                    value(p, Quantity::Moment, moment.length())
                ));
            }
            if let Some(m) = mass {
                parts.push(format!("mass {}", value(p, Quantity::Mass, *m)));
            }
            let at = format!(
                "({}, {}, {}) {}",
                number(u.to_display(Quantity::Length, point.x)),
                number(u.to_display(Quantity::Length, point.y)),
                number(u.to_display(Quantity::Length, point.z)),
                u.unit_label(Quantity::Length)
            );
            format!("remote load {} at {at}", parts.join(", "))
        }
    }
}

fn study_name(p: &Project, id: StudyId) -> String {
    p.study(id)
        .map_or_else(|| format!("#{}", id.0), |s| format!("'{}'", s.name))
}

fn material_name(p: &Project, cell: crate::MaterialCellId) -> String {
    p.material_cell(cell)
        .and_then(|c| c.material)
        .and_then(|m| p.material(m))
        .map_or_else(|| "none".into(), |m| m.name.clone())
}

fn cell_words(k: CellKind) -> &'static str {
    match k {
        CellKind::Geometry => "part",
        CellKind::Material => "material",
        CellKind::Mesh => "mesh settings",
        CellKind::Fixtures => "fixtures",
        CellKind::Loads => "loads",
    }
}

fn free_parts_text(f: FreeParts) -> &'static str {
    match f {
        FreeParts::Stop => "stop and say what is missing",
        FreeParts::SoftSprings => "add soft springs",
        FreeParts::InertiaRelief => "balance with inertia",
    }
}

fn find_fixture(p: &Project, id: crate::FixtureId) -> Option<&crate::Fixture> {
    p.fixture_cells
        .iter()
        .flat_map(|c| &c.fixtures)
        .find(|f| f.id == id)
}

fn find_load(p: &Project, id: crate::LoadId) -> Option<&crate::Load> {
    p.load_cells
        .iter()
        .flat_map(|c| &c.loads)
        .find(|l| l.id == id)
}

/// "Change fixture 'Base': fixed → roller, on 1 face → on 2 faces".
fn change_text(what: &str, old_name: &str, new_name: &str, parts: Vec<String>) -> String {
    let mut out = format!("Change {what} '{old_name}'");
    let mut all = Vec::new();
    if old_name != new_name {
        all.push(format!("renamed '{new_name}'"));
    }
    all.extend(parts);
    if all.is_empty() {
        all.push("other values".into());
    }
    if !all.is_empty() {
        out.push_str(": ");
        out.push_str(&all.join(", "));
    }
    out
}

fn pair(old: &str, new: &str) -> Option<String> {
    (old != new).then(|| format!("{old} {ARROW} {new}"))
}

/// What one command does, from the project `before` it and `after` it. Falls back to the
/// command's own label (`outcome.description`) for kinds with nothing more to say.
pub fn describe_command(
    before: &Project,
    cmd: &Command,
    after: &Project,
    outcome: &Outcome,
) -> String {
    if let Some(text) = crate::assistant_thin::describe(before, cmd, after) {
        return text;
    }
    match cmd {
        Command::AddFixture {
            name, target, kind, ..
        } => format!(
            "Add fixture '{name}': {}, {}",
            fixture_kind_text(after, kind),
            target_text(after, target)
        ),
        Command::UpdateFixture {
            id,
            name,
            target,
            kind,
        } => {
            let Some(old) = find_fixture(before, *id) else {
                return outcome.description.clone();
            };
            let parts = [
                pair_by(
                    || fixture_kind_text(before, &old.kind),
                    || fixture_kind_text(after, kind),
                ),
                pair(
                    &target_text(before, &old.target),
                    &target_text(after, target),
                ),
            ]
            .into_iter()
            .flatten()
            .collect();
            change_text("fixture", &old.name, name, parts)
        }
        Command::AddLoad {
            name, target, kind, ..
        } => format!(
            "Add load '{name}': {}, {}",
            load_kind_text(after, kind),
            target_text(after, target)
        ),
        Command::UpdateLoad {
            id,
            name,
            target,
            kind,
        } => {
            let Some(old) = find_load(before, *id) else {
                return outcome.description.clone();
            };
            let same_shape = std::mem::discriminant(&old.kind) == std::mem::discriminant(kind)
                && load_direction(&old.kind) == load_direction(kind);
            let kind_change = match (load_size(before, &old.kind), load_size(after, kind)) {
                // Only the size changed: "500 N → 750 N".
                (Some(_), Some(_)) if same_shape => pair_by(
                    || load_size(before, &old.kind).unwrap_or_default(),
                    || load_size(after, kind).unwrap_or_default(),
                ),
                _ => pair_by(
                    || load_kind_text(before, &old.kind),
                    || load_kind_text(after, kind),
                ),
            };
            let parts = [
                kind_change,
                pair(
                    &target_text(before, &old.target),
                    &target_text(after, target),
                ),
            ]
            .into_iter()
            .flatten()
            .collect();
            change_text("load", &old.name, name, parts)
        }
        Command::Delete { id } => {
            if let Some(f) = find_fixture(before, crate::FixtureId(*id)) {
                format!("Remove fixture '{}'", f.name)
            } else if let Some(l) = find_load(before, crate::LoadId(*id)) {
                format!("Remove load '{}'", l.name)
            } else {
                outcome.description.clone()
            }
        }
        Command::SetSuppressed { id, suppressed } => {
            let verb = if *suppressed {
                "Switch off"
            } else {
                "Switch on"
            };
            if let Some(f) = find_fixture(before, crate::FixtureId(*id)) {
                format!("{verb} fixture '{}'", f.name)
            } else if let Some(l) = find_load(before, crate::LoadId(*id)) {
                format!("{verb} load '{}'", l.name)
            } else {
                outcome.description.clone()
            }
        }
        Command::AddMaterial { material } => format!(
            "Add material '{}': E {}",
            material.name,
            value(after, Quantity::Stress, material.youngs_modulus)
        ),
        Command::UpdateMaterial { id, material } => {
            let Some(old) = before.material(*id) else {
                return outcome.description.clone();
            };
            let mut parts = vec![];
            let mut add = |label: &str, a: f64, b: f64, q: Quantity| {
                if let Some(text) = pair_by(|| value(before, q, a), || value(after, q, b)) {
                    parts.push(format!("{label} {text}"));
                }
            };
            add(
                "E",
                old.youngs_modulus,
                material.youngs_modulus,
                Quantity::Stress,
            );
            add("density", old.density, material.density, Quantity::Density);
            for (label, a, b) in [
                (
                    "yield strength",
                    old.yield_strength,
                    material.yield_strength,
                ),
                (
                    "ultimate strength",
                    old.ultimate_strength,
                    material.ultimate_strength,
                ),
            ] {
                let text = |v: Option<f64>| {
                    v.map_or("none".to_string(), |v| value(before, Quantity::Stress, v))
                };
                if let Some(pair) = pair_by(|| text(a), || text(b)) {
                    parts.push(format!("{label} {pair}"));
                }
            }
            if let Some(text) = pair_by(
                || number(old.poisson_ratio),
                || number(material.poisson_ratio),
            ) {
                parts.push(format!("Poisson's ratio {text}"));
            }
            if parts.is_empty() {
                parts.push("other values".into());
            }
            format!("Change material '{}': {}", old.name, parts.join(", "))
        }
        Command::SetStudyMaterial { study, .. } => {
            let (Some(a), Some(b)) = (before.study(*study), after.study(*study)) else {
                return outcome.description.clone();
            };
            format!(
                "Material of study '{}': {} {ARROW} {}",
                b.name,
                material_name(before, a.material_cell),
                material_name(after, b.material_cell)
            )
        }
        Command::SetMeshSettings { study, .. } => {
            let (Some(a), Some(b)) = (before.study(*study), after.study(*study)) else {
                return outcome.description.clone();
            };
            let (Some(x), Some(y)) = (before.mesh_cell(a.mesh_cell), after.mesh_cell(b.mesh_cell))
            else {
                return outcome.description.clone();
            };
            let (x, y) = (&x.settings, &y.settings);
            let elements = |e: ElementOrder| match e {
                ElementOrder::Linear => "draft elements",
                ElementOrder::Quadratic => "high-quality elements",
            };
            let size = |p: &Project, s: MeshSize| match s {
                MeshSize::Auto => "automatic".to_string(),
                MeshSize::Value { size } => value(p, Quantity::Length, size),
            };
            let mut parts = Vec::new();
            if x.element != y.element {
                parts.push(format!(
                    "{} {ARROW} {}",
                    elements(x.element),
                    elements(y.element)
                ));
            }
            if let Some(text) = pair_by(|| size(before, x.size), || size(after, y.size)) {
                parts.push(format!("size {text}"));
            }
            if x.min_size != y.min_size || x.curvature != y.curvature {
                parts.push("fineness on curves".into());
            }
            if x.controls != y.controls {
                parts.push(format!(
                    "{} {ARROW} {}",
                    plural(x.controls.len(), "local refinement", "local refinements"),
                    plural(y.controls.len(), "local refinement", "local refinements")
                ));
            }
            if x.adaptive != y.adaptive {
                parts.push(adaptive_text(y.adaptive.as_ref()));
            }
            if parts.is_empty() {
                parts.push("other mesh values".into());
            }
            format!("Mesh settings of study '{}': {}", b.name, parts.join(", "))
        }
        Command::SetAdaptiveMeshing { study, adaptive } => {
            let element = |p: &Project| {
                let s = p.study(*study)?;
                Some(p.mesh_cell(s.mesh_cell)?.settings.element)
            };
            let also = if element(before) != element(after) {
                ", high-quality elements"
            } else {
                ""
            };
            format!(
                "Mesh settings of study {}: {}{also}",
                study_name(after, *study),
                adaptive_text(adaptive.as_ref())
            )
        }
        Command::SetSolverSettings { study, .. } => {
            let (Some(a), Some(b)) = (before.study(*study), after.study(*study)) else {
                return outcome.description.clone();
            };
            format!(
                "Parts without enough fixtures (study '{}'): {} {ARROW} {}",
                b.name,
                free_parts_text(a.solver_settings.free_parts),
                free_parts_text(b.solver_settings.free_parts)
            )
        }
        Command::LinkCell {
            from_study,
            to_study,
            cell,
        } => format!(
            "Make study {} share the {} of study {}",
            study_name(after, *to_study),
            cell_words(*cell),
            study_name(after, *from_study)
        ),
        Command::CopyCell {
            from_study,
            to_study,
            cell,
        } => format!(
            "Give study {} its own copy of the {} of study {}",
            study_name(after, *to_study),
            cell_words(*cell),
            study_name(after, *from_study)
        ),
        Command::UnlinkCell { study, cell } => format!(
            "Give study {} its own copy of its shared {}",
            study_name(after, *study),
            cell_words(*cell)
        ),
        Command::DuplicateStudy { study, name } => format!(
            "Duplicate study {} as '{name}' (needs a run)",
            study_name(before, *study)
        ),
        _ => outcome.description.clone(),
    }
}

/// "adaptive meshing on (target error 5 %, at most 5 passes and 300000 nodes)".
fn adaptive_text(a: Option<&crate::model::AdaptiveSettings>) -> String {
    match a {
        None => "adaptive meshing off".into(),
        Some(a) => format!(
            "adaptive meshing on (target error {} %, at most {} and {} nodes)",
            a.target_percent,
            plural(a.max_passes as usize, "pass", "passes"),
            a.max_nodes
        ),
    }
}

/// "Run study 'Bracket'" and " (about 4 s)" when the last run time is known.
pub fn run_summary(name: &str, took: Option<Duration>) -> String {
    match took {
        Some(t) => format!(
            "Run study '{name}' (about {} s)",
            t.as_secs_f64().round().max(1.0) as u64
        ),
        None => format!("Run study '{name}'"),
    }
}

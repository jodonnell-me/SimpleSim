//! The ghost preview of the selected AI suggestion: what the change would add, change or
//! remove, drawn in light colours over the real model, plus a text line for changes that
//! have no 3D drawing (material, mesh, solver settings, a run).
//!
//! [`ghost_diff`] is pure: it compares the project with the project after the suggestion
//! (`Assistant::preview`) for one study. The ghost never changes the project or the view.

use std::time::Duration;

use simplesim_core::{
    FixtureId, ForceDirection, FreeParts, LoadId, LoadKind, MeshSize, Project, Quantity, StudyId,
    SuggestedChange, SuggestionId,
};

use super::scene::PartDisplay;
use super::symbols::{GhostKind, Symbol, symbols_for_only};
use crate::app::{RightTab, SimpleSimApp};

/// The arrow in "500 N → 750 N" (a font symbol, so the window's fonts have it).
pub const ARROW: &str = egui_phosphor::regular::ARROW_RIGHT;

/// What a suggestion would change in one study.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct GhostDiff {
    /// Fixtures the suggestion adds.
    pub added_fixtures: Vec<FixtureId>,
    /// Fixtures it changes.
    pub changed_fixtures: Vec<FixtureId>,
    /// Fixtures it removes.
    pub removed_fixtures: Vec<FixtureId>,
    /// Loads it adds.
    pub added_loads: Vec<LoadId>,
    /// Loads it changes.
    pub changed_loads: Vec<LoadId>,
    /// Loads it removes.
    pub removed_loads: Vec<LoadId>,
    /// Text next to the symbol of a changed load: "500 N → 750 N" (display units).
    pub load_labels: Vec<(LoadId, String)>,
    /// Lines for changes with no 3D drawing: "Suggestion: material Steel → Aluminium".
    pub lines: Vec<String>,
}

impl GhostDiff {
    /// True when nothing would change (for this study).
    pub fn is_empty(&self) -> bool {
        self.added_fixtures.is_empty()
            && self.changed_fixtures.is_empty()
            && self.removed_fixtures.is_empty()
            && self.added_loads.is_empty()
            && self.changed_loads.is_empty()
            && self.removed_loads.is_empty()
            && self.lines.is_empty()
    }
}

/// The size of a force or pressure load as text in the display units ("1000 N"), and its
/// unit, or `None` for a load with no single size (gravity, torque, bearing, remote).
fn size_text(project: &Project, kind: &LoadKind) -> Option<String> {
    let units = project.display_units;
    let (q, value) = match kind {
        LoadKind::Force {
            direction: ForceDirection::Vector { force, .. },
            ..
        } => (Quantity::Force, force.length()),
        LoadKind::Force {
            direction: ForceDirection::Normal { magnitude },
            ..
        } => (Quantity::Force, *magnitude),
        LoadKind::Pressure {
            value: simplesim_core::Magnitude::Value(value),
        }
        | LoadKind::ForcePerArea {
            value: simplesim_core::Magnitude::Value(value),
            ..
        } => (Quantity::Stress, *value),
        _ => return None,
    };
    Some(format!(
        "{} {}",
        crate::summary::fmt_number(units.to_display(q, value)),
        units.unit_label(q)
    ))
}

fn element_text(e: simplesim_core::ElementOrder) -> &'static str {
    match e {
        simplesim_core::ElementOrder::Linear => "draft elements",
        simplesim_core::ElementOrder::Quadratic => "high-quality elements",
    }
}

fn mesh_size_text(project: &Project, size: MeshSize) -> String {
    match size {
        MeshSize::Auto => "automatic".into(),
        MeshSize::Value { size } => {
            let u = project.display_units;
            format!(
                "{} {}",
                crate::summary::fmt_number(u.to_display(Quantity::Length, size)),
                u.unit_label(Quantity::Length)
            )
        }
    }
}

fn free_parts_text(f: FreeParts) -> &'static str {
    match f {
        FreeParts::Stop => "stop and say what is missing",
        FreeParts::SoftSprings => "add soft springs",
        FreeParts::InertiaRelief => "balance with inertia",
    }
}

fn material_name(project: &Project, cell: simplesim_core::MaterialCellId) -> Option<String> {
    let id = project.material_cell(cell)?.material?;
    project.material(id).map(|m| m.name.clone())
}

/// Compares `current` with `preview` (the project after the suggestion) for `study`.
/// Fixtures and loads are compared by id; the diff of a project with itself is empty.
pub fn ghost_diff(current: &Project, preview: &Project, study: StudyId) -> GhostDiff {
    let mut d = GhostDiff::default();
    let (Some(cs), Some(ps)) = (current.study(study), preview.study(study)) else {
        return d;
    };
    let fixtures = |p: &Project, s: &simplesim_core::Study| {
        p.fixture_cell(s.fixture_cell)
            .map(|c| c.fixtures.clone())
            .unwrap_or_default()
    };
    let loads = |p: &Project, s: &simplesim_core::Study| {
        p.load_cell(s.load_cell)
            .map(|c| c.loads.clone())
            .unwrap_or_default()
    };
    let (cf, pf) = (fixtures(current, cs), fixtures(preview, ps));
    for f in &pf {
        match cf.iter().find(|o| o.id == f.id) {
            None => d.added_fixtures.push(f.id),
            Some(o) if o != f => d.changed_fixtures.push(f.id),
            _ => {}
        }
    }
    d.removed_fixtures = cf
        .iter()
        .filter(|o| !pf.iter().any(|f| f.id == o.id))
        .map(|o| o.id)
        .collect();
    let (cl, pl) = (loads(current, cs), loads(preview, ps));
    for l in &pl {
        match cl.iter().find(|o| o.id == l.id) {
            None => d.added_loads.push(l.id),
            Some(o) if o != l => {
                d.changed_loads.push(l.id);
                if let (Some(old), Some(new)) =
                    (size_text(current, &o.kind), size_text(preview, &l.kind))
                    && old != new
                {
                    d.load_labels.push((l.id, format!("{old} {ARROW} {new}")));
                }
            }
            _ => {}
        }
    }
    d.removed_loads = cl
        .iter()
        .filter(|o| !pl.iter().any(|l| l.id == o.id))
        .map(|o| o.id)
        .collect();

    // Material.
    let (old, new) = (
        material_name(current, cs.material_cell),
        material_name(preview, ps.material_cell),
    );
    if old != new {
        let name = |n: Option<String>| n.unwrap_or_else(|| "none".into());
        d.lines.push(format!(
            "Suggestion: material {} {ARROW} {}",
            name(old),
            name(new)
        ));
    } else if let Some(name) = old {
        let values = |p: &Project, s: &simplesim_core::Study| {
            p.material_cell(s.material_cell)
                .and_then(|c| c.material)
                .and_then(|id| p.material(id))
                .cloned()
        };
        if values(current, cs) != values(preview, ps) {
            d.lines
                .push(format!("Suggestion: change the values of material {name}"));
        }
    }
    // Mesh settings.
    if let (Some(a), Some(b)) = (
        current.mesh_cell(cs.mesh_cell),
        preview.mesh_cell(ps.mesh_cell),
    ) && a.settings != b.settings
    {
        let (a, b) = (&a.settings, &b.settings);
        let mut parts = Vec::new();
        if a.element != b.element {
            parts.push(format!(
                "{} {ARROW} {}",
                element_text(a.element),
                element_text(b.element)
            ));
        }
        if a.size != b.size {
            parts.push(format!(
                "size {} {ARROW} {}",
                mesh_size_text(current, a.size),
                mesh_size_text(preview, b.size)
            ));
        }
        if a.min_size != b.min_size || a.curvature != b.curvature {
            parts.push("fineness on curves".into());
        }
        if a.controls != b.controls {
            parts.push("local refinements".into());
        }
        d.lines
            .push(format!("Suggestion: mesh settings ({})", parts.join(", ")));
    }
    // Solver settings.
    if cs.solver_settings.free_parts != ps.solver_settings.free_parts {
        d.lines.push(format!(
            "Suggestion: parts without enough fixtures: {} {ARROW} {}",
            free_parts_text(cs.solver_settings.free_parts),
            free_parts_text(ps.solver_settings.free_parts)
        ));
    }
    d
}

/// "Suggestion: run study 'Bracket' (about 4 s)" (no time when the last run is unknown).
pub fn run_line(name: &str, took: Option<Duration>) -> String {
    match took {
        Some(t) => format!(
            "Suggestion: run study '{name}' (about {} s)",
            t.as_secs_f64().round().max(1.0) as u64
        ),
        None => format!("Suggestion: run study '{name}'"),
    }
}

/// The symbols of the ghost: what would be added or changed in light colours (a changed
/// load carries its "old → new" label), and what would go in grey. `part` and `display` are
/// the shown part.
pub fn ghost_symbols(
    diff: &GhostDiff,
    current: &Project,
    preview: &Project,
    study: StudyId,
    part: simplesim_core::PartId,
    display: &PartDisplay,
) -> Vec<Symbol> {
    let mut out = Vec::new();
    if let Some(s) = preview.study(study) {
        let mut push =
            |symbols: Vec<Symbol>, kind: GhostKind, label: Option<&String>, beside: bool| {
                for (i, mut sym) in symbols.into_iter().enumerate() {
                    sym.ghost = Some(kind);
                    if beside {
                        sym.slot += 1.0;
                    }
                    if i == 0 {
                        sym.label = label.cloned().or(sym.label);
                    }
                    out.push(sym);
                }
            };
        for id in diff.added_fixtures.iter().chain(&diff.changed_fixtures) {
            let v = symbols_for_only(preview, s, part, display, &|f| f == *id, &|_| false);
            push(v, GhostKind::New, None, false);
        }
        for id in diff.added_loads.iter().chain(&diff.changed_loads) {
            let v = symbols_for_only(preview, s, part, display, &|_| false, &|l| l == *id);
            let label = diff
                .load_labels
                .iter()
                .find(|(l, _)| l == id)
                .map(|(_, t)| t);
            // A changed load stands beside the real one, so both can be seen.
            let beside = diff.changed_loads.contains(id);
            push(v, GhostKind::New, label, beside);
        }
    }
    if let Some(s) = current.study(study) {
        for id in &diff.removed_fixtures {
            for mut sym in symbols_for_only(current, s, part, display, &|f| f == *id, &|_| false) {
                sym.ghost = Some(GhostKind::Removed);
                out.push(sym);
            }
        }
        for id in &diff.removed_loads {
            for mut sym in symbols_for_only(current, s, part, display, &|_| false, &|l| l == *id) {
                sym.ghost = Some(GhostKind::Removed);
                out.push(sym);
            }
        }
    }
    out
}

/// What identifies the ghost that was worked out last.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Key {
    suggestion: SuggestionId,
    generation: u64,
    undo_len: usize,
    last_step: Option<u64>,
    study: StudyId,
}

/// The ghost of the selected suggestion, kept between frames (it is only worked out again
/// when the selection, the suggestions or the project change).
#[derive(Debug, Default)]
pub struct GhostState {
    key: Option<Key>,
    preview: Option<Project>,
    diff: GhostDiff,
    lines: Vec<String>,
}

impl GhostState {
    /// Forgets the ghost.
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// The text lines to show under the heads-up row (material, mesh, run, …).
    pub fn lines(&self) -> &[String] {
        &self.lines
    }

    /// The preview project and the diff, when a suggestion with changes is selected.
    pub fn diff_and_preview(&self) -> Option<(&Project, &GhostDiff)> {
        self.preview.as_ref().map(|p| (p, &self.diff))
    }

    /// The symbols to draw, for the shown part.
    pub fn symbols(
        &self,
        current: &Project,
        study: StudyId,
        part: simplesim_core::PartId,
        display: &PartDisplay,
    ) -> Vec<Symbol> {
        match &self.preview {
            Some(preview) => ghost_symbols(&self.diff, current, preview, study, part, display),
            None => Vec::new(),
        }
    }
}

impl SimpleSimApp {
    /// Brings the ghost up to date: shown only while the Agent tab is open and a pending
    /// suggestion is selected. Reads the project; never changes it or the view.
    pub fn refresh_ghost(&mut self) {
        let selected = self
            .agent
            .selected
            .filter(|_| self.right_tab == RightTab::Agent);
        let (Some(id), Some(study)) = (selected, self.doc.active_study().map(|s| s.id)) else {
            self.agent.ghost.clear();
            return;
        };
        let session = self.doc.session();
        let key = Key {
            suggestion: id,
            generation: self.agent.assistant.generation(),
            undo_len: session.undo_len(),
            last_step: session.last_step(),
            study,
        };
        if self.agent.ghost.key == Some(key) {
            return;
        }
        let mut state = GhostState {
            key: Some(key),
            ..GhostState::default()
        };
        let project = self.doc.project();
        match self.agent.assistant.get(id).map(|s| s.change.clone()) {
            Some(SuggestedChange::Run { study: run }) => {
                if let Some(s) = project.study(run) {
                    state
                        .lines
                        .push(run_line(&s.name, self.store.last_took(run)));
                }
            }
            Some(SuggestedChange::RunFine { model }) => {
                if let Some((_, f)) = project.fine_model(model) {
                    state.lines.push(format!("Run fine model '{}'", f.name));
                }
            }
            Some(SuggestedChange::RunDesign { design }) => {
                if let Some(d) = project.design_study(design) {
                    state.lines.push(format!("Run design study '{}'", d.name));
                }
            }
            Some(SuggestedChange::Commands(_)) => match self.agent.assistant.preview(id, project) {
                Ok(preview) => {
                    state.diff = ghost_diff(project, &preview, study);
                    state.lines = state.diff.lines.clone();
                    if self.view.flat {
                        // A flat 2D view has no room for a label beside a symbol.
                        for (l, text) in &state.diff.load_labels {
                            let name = preview
                                .load_cells
                                .iter()
                                .flat_map(|c| &c.loads)
                                .find(|o| o.id == *l)
                                .map_or(String::new(), |o| o.name.clone());
                            state
                                .lines
                                .push(format!("Suggestion: load '{name}' {text}"));
                        }
                    }
                    state.preview = Some(preview);
                }
                Err(why) => state
                    .lines
                    .push(format!("This suggestion no longer applies: {why}")),
            },
            None => {}
        }
        self.agent.ghost = state;
    }
}

#[cfg(test)]
#[path = "ghost_tests.rs"]
mod tests;

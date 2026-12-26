//! The one way to run a fine model ([`run_fine_study`]), from the project to the results: the
//! app, the command line and MCP all call it (issue #355; owner decisions 2026-12-23,
//! `docs/UI.md`, 0.9.5).
//!
//! 1. What can never work is refused before anything runs.
//! 2. When the full study has no current results it runs first (`adaptive::run`, so with
//!    adaptive meshing when that is on; the fine model then uses the last pass).
//! 3. The mesher cuts out and meshes the area, finer than the full run's mesh.
//! 4. The piece is solved and checked (`fine_run`), and the results are put together as those
//!    of any run.
//!
//! # Fingerprints (`RunResults::inputs_hash`)
//! * The results of a fine model carry `fine_model::fine_model_inputs_hash` of the user's
//!   project. A change to the full study, the box or the fine mesh changes it; the name and the
//!   limit of the cut check do not. `fine_model::results_are_current` compares it.
//! * A full run with the study's own settings carries `run::study_inputs_hash`, as always. It is
//!   the study's own result.
//! * A study that is set to **draft** quality never drives a fine model with its draft run: the
//!   full study is run at high quality for the fine model only (owner decision 2026-12-23). That
//!   run is made on a copy of the project in which only the element quality of the study differs
//!   (`fine_model::at_high_quality`), and carries the fingerprint of that copy. The project's
//!   own fingerprint is another one, so such a run never passes for the results of the draft
//!   study, even when a front end files it there by mistake; nor are draft results ever taken
//!   for it. The fine model's fingerprint is still that of the user's project: any later change
//!   to the study makes it out of date. When the user then sets the study itself to high
//!   quality, that run *is* its current result (same inputs), and the fine model is marked out
//!   of date, which costs only its own short run.
//!
//! So the fingerprint of a fine model does not tell which full run drove it:
//! [`FineModelResults::full_run`] and [`FineModelResults::full_inputs_hash`] do.

use crate::RunError;
use crate::fine_loads::no_soft_springs;
use crate::fine_run::{FineRun, run_fine_model};
use crate::solve::SolveError;
use crate::study::{add_orthotropic_notes, own_reaction};
use simplesim_core::adaptive::StudyMesher;
use simplesim_core::fine_piece::{AreaMesh, AreaToMesh};
use simplesim_core::fine_results::FineOutcome;
use simplesim_core::ids::FineModelId;
use simplesim_core::run::{
    FixtureReaction, Progress, RunControl, RunResults, RunStep, Stage, study_inputs_hash,
};
use simplesim_core::{FreeParts, Project, Study, fine_model};
use std::borrow::Cow;
use std::sync::Arc;
use std::time::Instant;

/// Which full run a fine model was driven by.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FullRunKind {
    /// The study's own, with its own mesh settings.
    Own,
    /// One at high quality of a study that is set to draft. **Not** the study's results: keep it
    /// next to the study, for the comparison and for the next run of any of its fine models.
    HighQuality,
}

/// What to run.
#[derive(Debug, Clone, Copy)]
pub struct FineRequest<'a> {
    /// The fine model.
    pub model: FineModelId,
    /// Finished runs of its full study that the front end still has, in any order: the study's
    /// own results, and a high-quality run kept from before. Runs that are out of date or of
    /// another study may be among them: they are not used.
    pub full: &'a [&'a RunResults],
}

/// A full run that had to be made first.
#[derive(Debug, Clone)]
pub struct NewFullRun {
    /// Its results. For [`FullRunKind::Own`] the front end stores them as the results of the
    /// study, as if the study had been run.
    pub results: RunResults,
    /// Whose they are.
    pub kind: FullRunKind,
}

/// The results of a fine model.
#[derive(Debug, Clone)]
pub struct FineModelResults {
    /// The fine model.
    pub model: FineModelId,
    /// The fields on the fine mesh, for every plot, probe and export. `study` is the full study
    /// and `inputs_hash` the fingerprint of the fine model (see the module notes). `reactions`
    /// and `reaction_total` are those of the fixtures in the area: the force of the rest of the
    /// part is `outcome.cut_force`. The balance in `checks` counts it in.
    pub results: RunResults,
    /// What became of the loads and fixtures, the cut check, the table and every note: those of
    /// the mesher and of the solver, each once.
    pub outcome: FineOutcome,
    /// Which full run drove it.
    pub full_run: FullRunKind,
    /// `RunResults::inputs_hash` of that full run.
    pub full_inputs_hash: String,
}

/// What [`run_fine_study`] gives. A full run that finished is kept also when the fine model
/// then fails or is cancelled.
#[derive(Debug, Clone)]
pub struct FineStudyRun {
    /// The full run, when one had to be made.
    pub new_full: Option<NewFullRun>,
    /// A plain sentence that a full run was made first and why; `None` when none was.
    pub message: Option<String>,
    /// The results of the fine model.
    pub result: Result<FineModelResults, RunError>,
}

/// Runs a fine model, and its full study first when that has no current results in
/// `request.full` (see the module notes). `mesher` is `simplesim_mesh::GmshMesher` everywhere in
/// the program. Progress and Cancel go through `control` for both runs; `Progress::step` says
/// which one is going.
pub fn run_fine_study(
    project: &Project,
    request: &FineRequest,
    mesher: &dyn StudyMesher,
    control: &RunControl,
) -> FineStudyRun {
    let mut out = FineStudyRun {
        new_full: None,
        message: None,
        result: Err(RunError::NoFineModel),
    };
    out.result = run(project, request, mesher, control, &mut out);
    out
}

fn run(
    project: &Project,
    request: &FineRequest,
    mesher: &dyn StudyMesher,
    control: &RunControl,
    out: &mut FineStudyRun,
) -> Result<FineModelResults, RunError> {
    let (s, model) = (project.fine_model(request.model)).ok_or(RunError::NoFineModel)?;
    let refuse = |why: String| RunError::Solve(SolveError::NotSupported(why));
    if let Some(why) = fine_model::refusal(project, s) {
        return Err(refuse(why));
    }
    if let Some(why) = model.problems().into_iter().next() {
        return Err(refuse(format!("Fine model '{}': {why}.", model.name)));
    }
    let part = (s.part.and_then(|p| project.part(p))).ok_or(RunError::NoPart)?;
    if s.solver_settings.free_parts == FreeParts::SoftSprings {
        return Err(no_soft_springs().into());
    }
    let inputs_hash =
        fine_model::fine_model_inputs_hash(project, model.id).ok_or(RunError::NoFineModel)?;

    // The full run.
    let (source, kind) = if fine_model::full_study_is_draft(project, s.id) {
        let copy = fine_model::at_high_quality(project, s.id).ok_or(RunError::NoStudy)?;
        (Cow::Owned(copy), FullRunKind::HighQuality)
    } else {
        (Cow::Borrowed(project), FullRunKind::Own)
    };
    let source: &Project = &source;
    let wanted = study_inputs_hash(source, s.id).ok_or(RunError::NoStudy)?;
    control.update(|p| *p = Progress::default());
    if control.is_cancelled() {
        return Err(RunError::Cancelled);
    }
    let of_study = || request.full.iter().copied().filter(|r| r.study == s.id);
    let known = of_study().find(|r| r.inputs_hash == wanted);
    let (full, step) = match known {
        Some(r) => (r, RunStep::FineModelOnly),
        None => {
            let first = control.for_step(RunStep::FullStudyFirst);
            let results = crate::adaptive::run(source, s.id, mesher, &first)
                .map_err(|e| full_run_failed(s, kind, e))?;
            out.message = Some(ran_first(s, kind, of_study().next().is_some()));
            let new = out.new_full.insert(NewFullRun { results, kind });
            (&new.results, RunStep::FineModelSecond)
        }
    };

    // The area.
    let control = &control.for_step(step);
    control.update(|p| p.stage = Stage::Meshing);
    if control.is_cancelled() {
        return Err(RunError::Cancelled);
    }
    let started = Instant::now();
    let job = AreaToMesh {
        area: model.area,
        mesh: model.mesh,
        full_mesh: Some(&full.mesh),
    };
    let area = mesher.mesh_area(part, &job, control).map_err(|why| {
        if control.is_cancelled() {
            RunError::Cancelled
        } else {
            RunError::FineArea(why)
        }
    })?;
    let mesh_seconds = started.elapsed().as_secs_f64();
    if control.is_cancelled() {
        return Err(RunError::Cancelled);
    }
    control.update(|p| {
        p.fraction = 0.30;
        p.nodes = Some(area.mesh.nodes.len());
        p.elements = Some(area.mesh.element_count());
        p.equations = Some(area.mesh.equation_count());
    });

    // The solve.
    let started = Instant::now();
    let fine = run_fine_model(source, s.id, full, &area.piece(), control)?;
    let solve_seconds = started.elapsed().as_secs_f64();

    let mut out = put_together(project, s, area, fine);
    out.results.inputs_hash = inputs_hash;
    (out.results.mesh_seconds, out.results.solve_seconds) = (mesh_seconds, solve_seconds);
    if kind == FullRunKind::HighQuality {
        // Also when the run was kept from before.
        out.outcome.notes.insert(0, HIGH_QUALITY_NOTE.into());
    }
    control.update(|p| {
        p.stage = Stage::Done;
        p.fraction = 1.0;
    });
    Ok(FineModelResults {
        model: model.id,
        results: out.results,
        outcome: out.outcome,
        full_run: kind,
        full_inputs_hash: full.inputs_hash.clone(),
    })
}

const HIGH_QUALITY_NOTE: &str = "The full study is set to draft quality. The fine model and its \
     comparison use a run of the full study at high quality instead, not the study's own draft \
     results.";

/// Why the full run did not finish. What the quality can have caused is told with it: the user
/// did not ask for that run.
fn full_run_failed(s: &Study, kind: FullRunKind, e: RunError) -> RunError {
    let from_quality = matches!(
        e,
        RunError::Mesh(_)
            | RunError::Adaptive(_)
            | RunError::Solve(SolveError::TooBig | SolveError::Numerical(_))
    );
    if kind == FullRunKind::Own || !from_quality {
        return e;
    }
    RunError::HighQualityRun(format!(
        "Study '{}' is set to draft quality. A fine model needs a run of it at high quality \
         first, and that run did not finish: {e} The fine model was not run, because the draft \
         results are not good enough for it.",
        s.name
    ))
}

/// The sentence that the full study ran first.
fn ran_first(s: &Study, kind: FullRunKind, had_results: bool) -> String {
    let name = &s.name;
    match (kind, had_results) {
        (FullRunKind::HighQuality, _) => format!(
            "Study '{name}' is set to draft quality. It was run at high quality first, for this \
             fine model only: its mesh settings and its own results are unchanged."
        ),
        (FullRunKind::Own, true) => format!(
            "The results of study '{name}' were out of date, so the study was run again first."
        ),
        (FullRunKind::Own, false) => {
            format!("Study '{name}' had no results yet, so it was run first.")
        }
    }
}

struct Together {
    results: RunResults,
    outcome: FineOutcome,
}

/// The results as those of any run; the fingerprint and the times are the caller's.
fn put_together(project: &Project, s: &Study, area: AreaMesh, fine: FineRun) -> Together {
    let FineRun {
        solved,
        fixtures,
        mut outcome,
        error_estimate,
        ..
    } = fine;
    let fields = solved.fields;
    let mut mesh = area.mesh;
    add_orthotropic_notes(project, s, &mut mesh.notes);
    // The mesher's and the solver's, each once.
    let mut notes: Vec<String> = Vec::new();
    for note in mesh.notes.iter().chain(&outcome.notes) {
        if !notes.contains(note) {
            notes.push(note.clone());
        }
    }
    outcome.notes = notes;
    let own = fields.support_own.iter().copied();
    let reactions = (fixtures.iter())
        .zip(fields.support_reactions.iter().zip(&fields.support_moments))
        .zip(own.chain(std::iter::repeat(None)))
        .map(|((fx, (force, moment)), own)| FixtureReaction {
            fixture: fx.id,
            name: fx.name.clone(),
            force: *force,
            moment: *moment,
            own: own_reaction(&fx.kind, own),
        })
        .collect();
    let material = s.part.and_then(|p| project.part_material(s, p));
    let material = material.map(|(m, _)| m);
    let results = RunResults {
        study: s.id,
        dimension: s.dimension,
        inputs_hash: String::new(),
        mesh: Arc::new(mesh),
        displacement: fields.displacement,
        stress: fields.stress,
        von_mises: fields.von_mises,
        strain: fields.strain,
        reactions,
        yield_strength: material.and_then(|m| m.yield_strength),
        ultimate_strength: material.and_then(|m| m.ultimate_strength),
        compressive_strength: material.and_then(|m| m.compressive_strength),
        reaction_total: fields.reaction_total,
        applied_total: fields.applied_total,
        checks: fields.checks,
        mesh_seconds: 0.0,
        solve_seconds: 0.0,
        error_estimate,
        adaptive: None,
        assembly: None,
        thin: None,
    };
    Together { results, outcome }
}

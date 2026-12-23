//! The design study runner (docs/UI.md 0.9.2 part 6), shared by the app, the command line
//! and MCP.
//!
//! For each value of a design study the runner makes a scratch copy of the project,
//! sets the value on it with [`simplesim_core::design::apply`], solves the base study
//! there and turns the results into a table row. The user's project is never changed
//! here: the caller records the rows with `Command::RecordDesignRow`.
//!
//! Solving needs a mesher, which this crate does not have, so the caller passes a
//! `solve` function (meshes and solves one study, like the Run button does).
//!
//! One failing run gives a `Failed` row and the rest go on. When the control is
//! cancelled, the run that was going and all later ones become `Cancelled` rows.

use simplesim_core::DisplayUnits;
use simplesim_core::Project;
use simplesim_core::design::{self, DesignRow, DesignStudy, DesignValue};
use simplesim_core::design_table::{
    cancelled_row, current_inputs_hash, done_row, failed_row, value_text,
};
use simplesim_core::ids::{DesignStudyId, StudyId};
use simplesim_core::run::{RunControl, RunResults};

use crate::RunError;

/// What the runner reports, in order.
#[derive(Debug)]
pub enum DesignEvent {
    /// Run `index` (0 based) of `total` is starting.
    Started {
        /// Which run.
        index: usize,
        /// How many runs there are.
        total: usize,
    },
    /// Run `index` ended. `results` is there for a `Done` row (the caller may keep it in
    /// memory; it is never saved).
    Row {
        /// Which run.
        index: usize,
        /// The table row to record.
        row: DesignRow,
        /// The run's results, for a finished run.
        results: Option<Box<RunResults>>,
    },
}

/// Why the study of `ds` cannot be run as a design study: it has several parts, shells or beams.
fn refusal(project: &Project, ds: &DesignStudy) -> Option<String> {
    let s = project.study(ds.study)?;
    if s.is_assembly() {
        return Some(format!(
            "Study '{}' has several parts. A design study does not work yet with several parts.",
            s.name
        ));
    }
    simplesim_core::assembly::has_shells_or_beams(project, s).then(|| {
        format!(
            "Study '{}' has shells or beams. A design study does not work with them yet.",
            s.name
        )
    })
}

/// Runs one value of `ds`: the row, and the results when it finished. A study that cannot be run as a
/// design study ([`run_design`]) gives a failed row.
pub fn run_design_row(
    project: &Project,
    ds: &DesignStudy,
    value: DesignValue,
    solve: &mut impl FnMut(&Project, StudyId, &RunControl) -> Result<RunResults, RunError>,
    control: &RunControl,
) -> (DesignRow, Option<RunResults>) {
    // The fingerprint of the BASE study's inputs, hashed on the user's project before the
    // value is applied to the scratch copy.
    let hash = current_inputs_hash(project, ds);
    let stamp = |mut row: DesignRow| {
        row.inputs_hash = hash.clone();
        row
    };
    if control.is_cancelled() {
        return (stamp(cancelled_row(value)), None);
    }
    if let Some(why) = refusal(project, ds) {
        return (stamp(failed_row(value, why)), None);
    }
    let mut scratch = project.clone();
    if let Err(why) = design::apply(&mut scratch, ds, &value) {
        let what = value_text(project, ds, &value, DisplayUnits::MmNMpa);
        return (
            stamp(failed_row(value, format!("Value {what}: {why}."))),
            None,
        );
    }
    match solve(&scratch, ds.study, control) {
        Ok(results) => (stamp(done_row(value, &results)), Some(results)),
        Err(RunError::Cancelled) => (stamp(cancelled_row(value)), None),
        Err(e) => (stamp(failed_row(value, e.to_string())), None),
    }
}

/// Runs every value of design study `id` one after another, calling `on_event` as it
/// goes. Returns an error when the design study does not exist or its study has several
/// parts, shells or beams, which do not work yet.
pub fn run_design(
    project: &Project,
    id: DesignStudyId,
    mut solve: impl FnMut(&Project, StudyId, &RunControl) -> Result<RunResults, RunError>,
    control: &RunControl,
    mut on_event: impl FnMut(DesignEvent),
) -> Result<(), String> {
    let ds = project
        .design_study(id)
        .ok_or("That design study no longer exists.")?
        .clone();
    if let Some(why) = refusal(project, &ds) {
        return Err(why);
    }
    let values = design::expand(&ds.values);
    let total = values.len();
    for (index, value) in values.into_iter().enumerate() {
        if control.is_cancelled() {
            let mut row = cancelled_row(value);
            row.inputs_hash = current_inputs_hash(project, &ds);
            on_event(DesignEvent::Row {
                index,
                row,
                results: None,
            });
            continue;
        }
        on_event(DesignEvent::Started { index, total });
        let (row, results) = run_design_row(project, &ds, value, &mut solve, control);
        on_event(DesignEvent::Row {
            index,
            row,
            results: results.map(Box::new),
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use simplesim_core::design::{DesignParameter, DesignValues, RowState};

    fn project_with_design(values: DesignValues) -> (Project, DesignStudyId) {
        use simplesim_core::Command;
        let mut s = simplesim_core::Session::new(Project::new("T"));
        s.apply(Command::NewStudy {
            name: "S".into(),
            dimension: simplesim_core::Dimension::Solid3d,
            part: None,
            section: None,
        })
        .unwrap();
        let study = s.project().studies[0].id;
        let out = s
            .apply(Command::AddDesignStudy {
                name: "D".into(),
                study,
                parameter: DesignParameter::MeshSize,
                values,
            })
            .unwrap();
        (s.project().clone(), DesignStudyId(out.created[0]))
    }

    /// A study with shells or beams is refused: some values would change nothing (found in the review
    /// of 0.9.6: a frame with a material of its own).
    #[test]
    fn frames_are_refused() {
        use simplesim_core::{BeamPoint, BeamPointId, Command, Vec3};
        let (p, id) = project_with_design(DesignValues::List {
            values: vec![4.0, 3.0],
        });
        let mut s = simplesim_core::Session::new(p);
        let study = s.project().studies[0].id;
        s.apply(Command::AddFrame {
            name: "Rack".into(),
            points: vec![BeamPoint {
                id: BeamPointId(1),
                position: Vec3::new(0.0, 0.0, 0.0),
            }],
            beams: Vec::new(),
            source: None,
            studies: vec![study],
        })
        .unwrap();
        let solve = |_: &Project, _: StudyId, _: &RunControl| -> Result<RunResults, RunError> {
            panic!("nothing may run")
        };
        let why = run_design(s.project(), id, solve, &RunControl::new(), |_| {}).unwrap_err();
        assert!(why.contains("has shells or beams"), "{why}");
        // A row by itself, as the program runs it again.
        let ds = s.project().design_study(id).unwrap().clone();
        let value = design::expand(&ds.values)[0];
        let (row, results) = run_design_row(
            s.project(),
            &ds,
            value,
            &mut |_, _, _| panic!("nothing may run"),
            &RunControl::new(),
        );
        assert!(results.is_none());
        assert!(
            format!("{:?}", row.state).contains("has shells or beams"),
            "{row:?}"
        );
    }

    #[test]
    fn a_failing_run_is_recorded_and_the_rest_go_on() {
        let (p, id) = project_with_design(DesignValues::List {
            values: vec![4.0, 3.0, 2.0],
        });
        let control = RunControl::new();
        let mut calls = 0;
        let mut rows = Vec::new();
        run_design(
            &p,
            id,
            |_, _, _| {
                calls += 1;
                Err(RunError::NoLoads)
            },
            &control,
            |e| {
                if let DesignEvent::Row { index, row, .. } = e {
                    rows.push((index, row));
                }
            },
        )
        .unwrap();
        assert_eq!(calls, 3);
        assert_eq!(rows.len(), 3);
        assert!(
            rows.iter()
                .all(|(_, r)| matches!(r.state, RowState::Failed { .. }))
        );
    }

    #[test]
    fn cancel_marks_the_running_and_later_runs_cancelled() {
        let (p, id) = project_with_design(DesignValues::List {
            values: vec![4.0, 3.0, 2.0],
        });
        let control = RunControl::new();
        let c2 = control.clone();
        let mut rows = Vec::new();
        let mut started = Vec::new();
        run_design(
            &p,
            id,
            |_, _, _| {
                c2.cancel();
                Err(RunError::Cancelled)
            },
            &control,
            |e| match e {
                DesignEvent::Row { row, .. } => rows.push(row),
                DesignEvent::Started { index, total } => started.push((index, total)),
            },
        )
        .unwrap();
        assert_eq!(started, vec![(0, 3)]);
        assert_eq!(rows.len(), 3);
        assert!(rows.iter().all(|r| r.state == RowState::Cancelled));
    }

    #[test]
    fn a_missing_design_study_is_an_error() {
        let (p, _) = project_with_design(DesignValues::List { values: vec![1.0] });
        let r = run_design(
            &p,
            DesignStudyId(9999),
            |_, _, _| Err(RunError::NoLoads),
            &RunControl::new(),
            |_| {},
        );
        assert!(r.is_err());
    }
}

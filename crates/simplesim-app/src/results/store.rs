//! The latest results of every study, kept in memory (not saved in the project file).
//!
//! Running study 2 no longer throws away study 1's results: each study keeps its own
//! latest run and how long it took. The results panel shows the active study's entry;
//! the study manager's Results cell reads every study's entry.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use simplesim_core::run::{RunResults, study_inputs_hash};
use simplesim_core::{Project, StudyId};

/// One study's latest run.
#[derive(Debug, Clone)]
pub struct StoredRun {
    /// The results of the run.
    pub results: Arc<RunResults>,
    /// Wall time from Run pressed to results ready (meshing and solving).
    pub took: Duration,
    /// When the results arrived.
    pub finished: Instant,
}

/// The latest results of every study, keyed by study.
#[derive(Debug, Default)]
pub struct ResultsStore {
    runs: HashMap<StudyId, StoredRun>,
}

impl ResultsStore {
    /// An empty store.
    pub fn new() -> Self {
        Self::default()
    }

    /// Keeps `results` as the latest run of `study`, replacing any earlier run, and
    /// returns the stored results.
    pub fn insert(
        &mut self,
        study: StudyId,
        results: Arc<RunResults>,
        took: Duration,
    ) -> Arc<RunResults> {
        self.runs.insert(
            study,
            StoredRun {
                results: Arc::clone(&results),
                took,
                finished: Instant::now(),
            },
        );
        results
    }

    /// The latest run of `study`, if it has one (it may be out of date).
    pub fn get(&self, study: StudyId) -> Option<&StoredRun> {
        self.runs.get(&study)
    }

    /// Forgets the results of `study`.
    pub fn remove(&mut self, study: StudyId) {
        self.runs.remove(&study);
    }

    /// Forgets every study's results (another project was opened or started).
    pub fn clear(&mut self) {
        self.runs.clear();
    }

    /// How long the latest run of `study` took.
    pub fn last_took(&self, study: StudyId) -> Option<Duration> {
        self.get(study).map(|r| r.took)
    }

    /// True when `study` has results that match the study as it is now.
    pub fn is_fresh(&self, project: &Project, study: StudyId) -> bool {
        match (self.get(study), study_inputs_hash(project, study)) {
            (Some(run), Some(now)) => run.results.inputs_hash == now,
            _ => false,
        }
    }

    /// Drops the results of studies that no longer exist in `project`.
    pub fn prune(&mut self, project: &Project) {
        self.runs.retain(|id, _| project.study(*id).is_some());
    }

    /// How many studies have results.
    pub fn len(&self) -> usize {
        self.runs.len()
    }

    /// True when no study has results.
    pub fn is_empty(&self) -> bool {
        self.runs.is_empty()
    }
}

/// Results with no mesh, for tests.
#[cfg(test)]
pub(crate) fn test_results(study: StudyId, hash: &str) -> Arc<RunResults> {
    Arc::new(RunResults {
        error_estimate: None,
        adaptive: None,
        assembly: None,
        thin: None,
        strain: Vec::new(),
        reactions: Vec::new(),
        dimension: simplesim_core::Dimension::Solid3d,
        study,
        inputs_hash: hash.to_string(),
        mesh: Arc::new(simplesim_core::run::FeMesh::default()),
        displacement: vec![],
        stress: vec![],
        von_mises: vec![1.0],
        yield_strength: Some(250.0),
        ultimate_strength: None,
        compressive_strength: None,
        reaction_total: [0.0; 3],
        applied_total: [0.0; 3],
        checks: Default::default(),
        mesh_seconds: 0.0,
        solve_seconds: 0.0,
    })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::test_results as dummy;
    use super::*;
    use crate::document::Document;
    use simplesim_core::Command;

    #[test]
    fn each_study_keeps_its_own_results() {
        let mut store = ResultsStore::new();
        let (a, b) = (StudyId(1), StudyId(2));
        store.insert(a, dummy(a, "a"), Duration::from_secs(3));
        store.insert(b, dummy(b, "b"), Duration::from_secs(5));
        assert_eq!(store.get(a).unwrap().results.inputs_hash, "a");
        assert_eq!(store.get(b).unwrap().results.inputs_hash, "b");
        assert_eq!(store.len(), 2);
    }

    #[test]
    fn last_took_is_replaced_by_the_next_run() {
        let mut store = ResultsStore::new();
        let a = StudyId(1);
        assert_eq!(store.last_took(a), None);
        store.insert(a, dummy(a, "a"), Duration::from_millis(1500));
        assert_eq!(store.last_took(a), Some(Duration::from_millis(1500)));
        store.insert(a, dummy(a, "a"), Duration::from_secs(2));
        assert_eq!(store.last_took(a), Some(Duration::from_secs(2)));
    }

    #[test]
    fn remove_and_clear_forget_results() {
        let mut store = ResultsStore::new();
        let (a, b) = (StudyId(1), StudyId(2));
        store.insert(a, dummy(a, "a"), Duration::ZERO);
        store.insert(b, dummy(b, "b"), Duration::ZERO);
        store.remove(a);
        assert!(store.get(a).is_none() && store.get(b).is_some());
        store.clear();
        assert!(store.is_empty());
    }

    #[test]
    fn fresh_only_while_the_inputs_match() {
        let mut doc = Document::new();
        let study = doc.active_study().unwrap().id;
        let hash = study_inputs_hash(doc.project(), study).unwrap();
        let mut store = ResultsStore::new();
        assert!(!store.is_fresh(doc.project(), study));
        store.insert(study, dummy(study, &hash), Duration::ZERO);
        assert!(store.is_fresh(doc.project(), study));
        doc.apply(Command::SetMeshSettings {
            study,
            settings: simplesim_core::MeshSettings {
                element: simplesim_core::ElementOrder::Quadratic,
                ..Default::default()
            },
        })
        .unwrap();
        assert!(!store.is_fresh(doc.project(), study));
        assert!(doc.undo().is_some());
        assert!(store.is_fresh(doc.project(), study));
    }

    #[test]
    fn a_deleted_study_is_pruned() {
        let doc = Document::new();
        let study = doc.active_study().unwrap().id;
        let mut store = ResultsStore::new();
        store.insert(study, dummy(study, "x"), Duration::ZERO);
        store.insert(StudyId(999), dummy(StudyId(999), "y"), Duration::ZERO);
        store.prune(doc.project());
        assert!(store.get(study).is_some());
        assert!(store.get(StudyId(999)).is_none());
    }
}

//! Acceptance tests for the assistant's suggestions and questions (issue #189).
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::time::{Duration, SystemTime};

use simplesim_core::*;

fn face(id: u32) -> Face {
    Face {
        id: FaceId(id),
        kind: FaceKind::Plane,
        area: 100.0,
        centroid: Vec3::new(id as f64, 0.0, 0.0),
        normal: Some(Vec3::new(0.0, 0.0, 1.0)),
        axis: None,
        radius: None,
        fingerprint: format!("plane-{id}"),
    }
}

/// A session with one part (id 1, faces 1–3) and study "Bracket" (id 2).
fn base() -> Session {
    let mut s = Session::new(Project::new("Test"));
    s.apply(Command::AddPart {
        name: "Bracket part".into(),
        step: StepFile::new("bracket.step", b"STEP DATA".to_vec()),
        faces: vec![face(1), face(2), face(3)],
        edges: Vec::new(),
    })
    .unwrap();
    s.apply(Command::NewStudy {
        name: "Bracket".into(),
        dimension: Dimension::Solid3d,
        part: Some(PartId(1)),
        section: None,
    })
    .unwrap();
    s
}

fn study(s: &Session) -> StudyId {
    s.project().studies[0].id
}

fn fixture(study: StudyId, name: &str, f: u32) -> Command {
    Command::AddFixture {
        study,
        name: name.into(),
        target: Target::Faces {
            part: PartId(1),
            faces: vec![FaceId(f)],
        },
        kind: FixtureKind::Fixed,
    }
}

fn force(study: StudyId, name: &str, f: u32, z: f64) -> Command {
    Command::AddLoad {
        study,
        name: name.into(),
        target: Target::Faces {
            part: PartId(1),
            faces: vec![FaceId(f)],
        },
        kind: LoadKind::Force {
            direction: ForceDirection::Vector {
                force: Vec3::new(0.0, 0.0, z),
                system: None,
            },
            distribution: ForceDistribution::Total,
        },
    }
}

fn propose(a: &mut Assistant, s: &Session, commands: Vec<Command>) -> SuggestionId {
    a.propose(
        s.project(),
        None,
        "The base must be held.".into(),
        SuggestedChange::Commands(commands),
        "claude-code".into(),
    )
    .unwrap()
}

// 1. Proposing changes nothing.
#[test]
fn a_proposed_suggestion_changes_nothing() {
    let s = base();
    let before = s.project().clone();
    let (len, desc) = (s.undo_len(), s.undo_description().map(String::from));
    let mut a = Assistant::new();
    let id = propose(&mut a, &s, vec![fixture(study(&s), "Base", 1)]);
    assert_eq!(s.project(), &before);
    assert_eq!(s.undo_len(), len);
    assert_eq!(s.undo_description().map(String::from), desc);
    assert_eq!(a.pending().len(), 1);
    let p = a.get(id).unwrap();
    assert_eq!(p.summary, "Add fixture 'Base': fixed, on 1 face");
    assert_eq!(p.reason, "The base must be held.");
    assert_eq!(p.client, "claude-code");
    assert_eq!(id.to_string(), "s1");
}

// 2. A refused proposal leaves nothing pending and says why.
#[test]
fn a_proposal_that_does_not_apply_is_refused_in_plain_english() {
    let s = base();
    let mut a = Assistant::new();
    let err = a
        .propose(
            s.project(),
            None,
            "Hold it.".into(),
            SuggestedChange::Commands(vec![fixture(study(&s), "Base", 99)]),
            "c".into(),
        )
        .unwrap_err();
    // The same message the command gives when applied directly.
    let mut direct = base();
    let direct_err = direct
        .apply(fixture(study(&s), "Base", 99))
        .unwrap_err()
        .to_string();
    assert_eq!(err, direct_err);
    assert!(!err.is_empty());
    assert!(a.pending().is_empty());
    assert_eq!(a.generation(), 0);

    // A later command failing refuses the whole suggestion.
    let err = a
        .propose(
            s.project(),
            None,
            "Hold it.".into(),
            SuggestedChange::Commands(vec![
                fixture(study(&s), "Base", 1),
                fixture(StudyId(777), "Top", 2),
            ]),
            "c".into(),
        )
        .unwrap_err();
    assert_eq!(err, "There is no study with id 777.");
    assert!(a.pending().is_empty());
}

#[test]
fn empty_changes_missing_reasons_and_unknown_studies_are_refused() {
    let s = base();
    let mut a = Assistant::new();
    let empty = a.propose(
        s.project(),
        None,
        "Why".into(),
        SuggestedChange::Commands(vec![]),
        "c".into(),
    );
    assert!(empty.is_err());
    let no_reason = a.propose(
        s.project(),
        None,
        "  \n ".into(),
        SuggestedChange::Commands(vec![fixture(study(&s), "Base", 1)]),
        "c".into(),
    );
    assert!(no_reason.unwrap_err().contains("reason"));
    let run = a.propose(
        s.project(),
        None,
        "Why".into(),
        SuggestedChange::Run {
            study: StudyId(555),
        },
        "c".into(),
    );
    assert_eq!(run.unwrap_err(), "There is no study with id 555.");
    assert!(a.pending().is_empty());
}

#[test]
fn long_text_is_cut_and_a_given_summary_is_kept() {
    let s = base();
    let mut a = Assistant::new();
    let long = "x".repeat(1000);
    let id = a
        .propose(
            s.project(),
            Some(long.clone()),
            format!("line one\nline   two {long}"),
            SuggestedChange::Commands(vec![fixture(study(&s), "Base", 1)]),
            "c".into(),
        )
        .unwrap();
    let p = a.get(id).unwrap();
    // The summary is worked out; the AI's own one goes in front of the reason.
    assert_eq!(p.summary, "Add fixture 'Base': fixed, on 1 face");
    assert!(p.reason.starts_with("xxxx"));
    assert!(p.reason.ends_with('…'));
    assert_eq!(p.reason.chars().count(), assistant::MAX_TEXT_CHARS);
    let id = a
        .propose(
            s.project(),
            None,
            format!("line one\nline   two {long}"),
            SuggestedChange::Commands(vec![fixture(study(&s), "Base", 1)]),
            "c".into(),
        )
        .unwrap();
    let p = a.get(id).unwrap();
    assert!(p.reason.starts_with("line one line two x"));
    assert_eq!(p.reason.chars().count(), assistant::MAX_TEXT_CHARS);

    let id = a
        .propose(
            s.project(),
            Some("Hold the base".into()),
            "r".into(),
            SuggestedChange::Commands(vec![fixture(study(&s), "Base", 1)]),
            "c".into(),
        )
        .unwrap();
    assert_eq!(a.get(id).unwrap().reason, "Hold the base — r");
}

// 3. Apply of two commands is one undo step; undo and redo.
#[test]
fn applying_two_commands_is_one_undo_step() {
    let mut s = base();
    let sid = study(&s);
    let before = s.project().clone();
    let len = s.undo_len();
    let mut a = Assistant::new();
    let id = propose(
        &mut a,
        &s,
        vec![fixture(sid, "Base", 1), force(sid, "Push", 2, -1000.0)],
    );
    assert_eq!(
        a.get(id).unwrap().summary,
        "Add fixture 'Base': fixed, on 1 face; Add load 'Push': force 1000 N along -Z, on 1 face"
    );
    let preview = a.preview(id, s.project()).unwrap();

    let applied = a.apply(id, &mut s).unwrap();
    assert_eq!(
        applied,
        Applied::Changed {
            description: "Add fixture 'Base': fixed, on 1 face; Add load 'Push': force 1000 N along -Z, on 1 face".into()
        }
    );
    assert_eq!(s.undo_len(), len + 1);
    assert_eq!(
        s.undo_description(),
        Some(
            "Add fixture 'Base': fixed, on 1 face; Add load 'Push': force 1000 N along -Z, on 1 face"
        )
    );
    assert_ne!(s.project(), &before);
    // The preview was exactly the applied project.
    assert_eq!(s.project(), &preview);
    let after = s.project().clone();
    assert!(a.pending().is_empty());
    assert!(matches!(a.log()[0].kind, LogKind::Applied { .. }));
    assert_eq!(
        a.log()[0].text(),
        "Applied: Add fixture 'Base': fixed, on 1 face; Add load 'Push': force 1000 N along -Z, on 1 face"
    );

    s.undo().unwrap();
    assert_eq!(s.project(), &before);
    assert_eq!(s.undo_len(), len);
    s.redo().unwrap();
    assert_eq!(s.project(), &after);
}

// 4. Reject changes nothing.
#[test]
fn reject_changes_nothing_and_is_logged() {
    let s = base();
    let before = s.project().clone();
    let mut a = Assistant::new();
    let id = propose(&mut a, &s, vec![fixture(study(&s), "Base", 1)]);
    assert!(a.reject(id));
    assert!(!a.reject(id), "a rejected suggestion is no longer pending");
    assert_eq!(s.project(), &before);
    assert_eq!(s.undo_len(), 2);
    assert!(a.pending().is_empty());
    assert_eq!(a.log().len(), 1);
    assert_eq!(a.log()[0].kind, LogKind::Rejected);
    assert_eq!(
        a.log()[0].text(),
        "Rejected: Add fixture 'Base': fixed, on 1 face"
    );
    assert_eq!(a.log()[0].outcome(), "rejected");
}

// 5 (core). A run suggestion never changes the project.
#[test]
fn a_run_suggestion_changes_nothing_and_asks_for_a_run() {
    let mut s = base();
    let sid = study(&s);
    let before = s.project().clone();
    let mut a = Assistant::new();
    let id = a
        .propose(
            s.project(),
            None,
            "See the stress.".into(),
            SuggestedChange::Run { study: sid },
            "c".into(),
        )
        .unwrap();
    assert_eq!(a.get(id).unwrap().summary, "Run study 'Bracket'");
    assert!(a.get(id).unwrap().is_run());
    assert_eq!(a.preview(id, s.project()).unwrap(), before);
    assert_eq!(s.project(), &before);
    let applied = a.apply(id, &mut s).unwrap();
    assert_eq!(applied, Applied::RunRequested { study: sid });
    assert_eq!(s.project(), &before);
    assert_eq!(s.undo_len(), 2);
    assert_eq!(a.log()[0].kind, LogKind::RunStarted);
    assert!(!Assistant::can_undo(&a.log()[0], &s), "a run has no Undo");
}

// 6. A suggestion that no longer applies fails cleanly.
#[test]
fn a_stale_suggestion_fails_and_leaves_the_project_alone() {
    let mut s = base();
    let sid = study(&s);
    let mut a = Assistant::new();
    let id = propose(&mut a, &s, vec![fixture(sid, "Base", 1)]);
    // The user deletes the study meanwhile (a second study keeps the project valid).
    s.apply(Command::NewStudy {
        name: "Other".into(),
        dimension: Dimension::Solid3d,
        part: Some(PartId(1)),
        section: None,
    })
    .unwrap();
    s.apply(Command::Delete { id: sid.0 }).unwrap();
    let before = s.project().clone();
    let len = s.undo_len();
    let err = a.apply(id, &mut s).unwrap_err();
    assert!(err.contains(&sid.0.to_string()), "{err}");
    assert_eq!(s.project(), &before);
    assert_eq!(s.undo_len(), len);
    assert!(a.pending().is_empty());
    assert_eq!(a.log()[0].kind, LogKind::Failed(err.clone()));
    assert_eq!(
        a.log()[0].text(),
        format!("Could not apply: Add fixture 'Base': fixed, on 1 face. {err}")
    );

    // A stale run suggestion fails the same way.
    let mut s = base();
    let sid = study(&s);
    let id = a
        .propose(
            s.project(),
            None,
            "r".into(),
            SuggestedChange::Run { study: sid },
            "c".into(),
        )
        .unwrap();
    s.apply(Command::NewStudy {
        name: "Other".into(),
        dimension: Dimension::Solid3d,
        part: Some(PartId(1)),
        section: None,
    })
    .unwrap();
    s.apply(Command::Delete { id: sid.0 }).unwrap();
    assert!(a.apply(id, &mut s).is_err());
    assert!(matches!(a.log()[1].kind, LogKind::Failed(_)));
}

#[test]
fn several_commands_are_refused_when_their_new_ids_would_differ() {
    // s1 = new study + a fixture on it (by the id the study had when proposed).
    let mut s = base();
    let mut a = Assistant::new();
    let next = s.project().next_id;
    let commands = vec![
        Command::NewStudy {
            name: "Second".into(),
            dimension: Dimension::Solid3d,
            part: Some(PartId(1)),
            section: None,
        },
        fixture(StudyId(next), "Base", 1),
    ];
    let id = propose(&mut a, &s, commands.clone());
    // The user adds a fixture meanwhile, so the new study would get another id and the
    // fixture would land on the wrong study.
    s.apply(fixture(study(&s), "Mine", 3)).unwrap();
    let before = s.project().clone();
    let err = a.apply(id, &mut s).unwrap_err();
    assert_eq!(err, "The project changed since this suggestion was made.");
    assert_eq!(s.project(), &before);

    // Unchanged project: it applies.
    let mut s = base();
    let id = propose(&mut a, &s, commands);
    a.apply(id, &mut s).unwrap();
    let second = s
        .project()
        .studies
        .iter()
        .find(|x| x.name == "Second")
        .unwrap();
    assert_eq!(second.id, StudyId(next));
}

// 7. Apply all: one undo step each, in order.
#[test]
fn apply_all_makes_one_undo_step_per_suggestion_in_order() {
    let mut s = base();
    let sid = study(&s);
    let len = s.undo_len();
    let mut a = Assistant::new();
    let s1 = propose(&mut a, &s, vec![fixture(sid, "A", 1)]);
    let s2 = a
        .propose(
            s.project(),
            None,
            "r".into(),
            SuggestedChange::Run { study: sid },
            "c".into(),
        )
        .unwrap();
    let s3 = propose(&mut a, &s, vec![fixture(sid, "B", 2)]);
    let s4 = propose(&mut a, &s, vec![fixture(sid, "C", 3)]);
    let results = a.apply_all(&mut s);
    let ids: Vec<SuggestionId> = results.iter().map(|(id, _)| *id).collect();
    assert_eq!(ids, vec![s1, s2, s3, s4]);
    assert_eq!(results[1].1, Ok(Applied::RunRequested { study: sid }));
    assert!(results.iter().all(|(_, r)| r.is_ok()));
    assert_eq!(s.undo_len(), len + 3);
    assert_eq!(
        s.undo_description(),
        Some("Add fixture 'C': fixed, on 1 face")
    );
    s.undo();
    assert_eq!(
        s.undo_description(),
        Some("Add fixture 'B': fixed, on 1 face")
    );
    s.undo();
    assert_eq!(
        s.undo_description(),
        Some("Add fixture 'A': fixed, on 1 face")
    );
    let logged: Vec<SuggestionId> = a.log().iter().map(|e| e.suggestion).collect();
    assert_eq!(logged, vec![s1, s2, s3, s4]);
    assert!(a.pending().is_empty());
}

// 8 (core). can_undo only while the applied step is the newest one.
#[test]
fn log_undo_only_while_the_applied_step_is_newest() {
    let mut s = base();
    let sid = study(&s);
    let mut a = Assistant::new();
    let id = propose(&mut a, &s, vec![fixture(sid, "A", 1)]);
    a.apply(id, &mut s).unwrap();
    assert!(Assistant::can_undo(&a.log()[0], &s));

    // A later user change: no longer the newest step.
    s.apply(fixture(sid, "Mine", 2)).unwrap();
    assert!(!Assistant::can_undo(&a.log()[0], &s));
    let before = s.project().clone();
    assert!(a.undo_entry(0, &mut s).is_err());
    assert_eq!(s.project(), &before);

    // Undo the user's change: the suggestion's step is newest again.
    s.undo();
    assert!(Assistant::can_undo(&a.log()[0], &s));
    // Undo it, then make another change: same history length, but not the same step.
    s.undo();
    assert!(!Assistant::can_undo(&a.log()[0], &s));
    s.apply(fixture(sid, "Other", 3)).unwrap();
    assert!(!Assistant::can_undo(&a.log()[0], &s));
    s.undo();
    // Redo of the user's change keeps it the user's step; the suggestion stays undone.
    s.redo();
    assert!(!Assistant::can_undo(&a.log()[0], &s));

    // Undo from the log reverses exactly the applied step.
    let mut s = base();
    let before = s.project().clone();
    let id = propose(&mut a, &s, vec![fixture(sid, "A", 1)]);
    a.apply(id, &mut s).unwrap();
    let index = a.log().len() - 1;
    assert_eq!(
        a.undo_entry(index, &mut s).unwrap(),
        "Add fixture 'A': fixed, on 1 face"
    );
    assert_eq!(s.project(), &before);
    // Redo brings it back, and its Undo with it.
    s.redo();
    assert!(Assistant::can_undo(&a.log()[index], &s));
}

#[test]
fn undo_steps_from_another_session_never_match() {
    let mut s = base();
    let mut a = Assistant::new();
    let id = propose(&mut a, &s, vec![fixture(study(&s), "A", 1)]);
    a.apply(id, &mut s).unwrap();
    // Another session with the same history length.
    let mut other = base();
    other.apply(fixture(study(&other), "B", 2)).unwrap();
    assert_eq!(other.undo_len(), s.undo_len());
    assert!(!Assistant::can_undo(&a.log()[0], &other));
}

// 9. A suggestion stores the exact command given (units converted at the MCP edge).
#[test]
fn a_suggestion_stores_the_exact_command_in_newtons() {
    let s = base();
    let mut a = Assistant::new();
    // 1 kN, converted to N by the caller.
    let cmd = force(study(&s), "Push", 2, -1000.0);
    let id = propose(&mut a, &s, vec![cmd.clone()]);
    assert_eq!(
        a.get(id).unwrap().change,
        SuggestedChange::Commands(vec![cmd])
    );
    let SuggestedChange::Commands(stored) = &a.get(id).unwrap().change else {
        panic!("not commands");
    };
    let Command::AddLoad {
        kind:
            LoadKind::Force {
                direction: ForceDirection::Vector { force, .. },
                ..
            },
        ..
    } = &stored[0]
    else {
        panic!("not a force");
    };
    assert_eq!(force.z, -1000.0);
}

#[test]
fn only_the_suggesting_program_can_withdraw() {
    let s = base();
    let mut a = Assistant::new();
    let id = propose(&mut a, &s, vec![fixture(study(&s), "A", 1)]);
    assert!(a.withdraw(id, "claude-ai").is_err());
    assert_eq!(a.pending().len(), 1);
    a.withdraw(id, "claude-code").unwrap();
    assert!(a.pending().is_empty());
    assert_eq!(a.log()[0].kind, LogKind::Withdrawn);
    assert!(a.withdraw(id, "claude-code").is_err());
}

#[test]
fn the_badge_counts_suggestions_not_yet_seen() {
    let s = base();
    let mut a = Assistant::new();
    propose(&mut a, &s, vec![fixture(study(&s), "A", 1)]);
    let s2 = propose(&mut a, &s, vec![fixture(study(&s), "B", 2)]);
    assert_eq!(a.unseen_count(), 2);
    a.mark_seen();
    assert_eq!(a.unseen_count(), 0);
    propose(&mut a, &s, vec![fixture(study(&s), "C", 3)]);
    assert_eq!(a.unseen_count(), 1);
    a.reject(s2);
    assert_eq!(a.unseen_count(), 1);
}

// 10. Questions, generation and clearing for a new project.
#[test]
fn questions_have_ids_read_marks_and_can_be_removed() {
    let s = base();
    let mut a = Assistant::new();
    let g0 = a.generation();
    let q1 = a.ask(
        "Fixture 'Base'".into(),
        "Fixed support on face 1".into(),
        serde_json::json!({"id": 5}),
    );
    let g1 = a.generation();
    assert!(g1 > g0);
    let q2 = a.ask("Hot spot".into(), "312 MPa".into(), serde_json::Value::Null);
    let g2 = a.generation();
    assert!(g2 > g1);
    assert_eq!(q1.to_string(), "q1");
    assert_eq!(q2.to_string(), "q2");
    assert_eq!("q2".parse::<QuestionId>().unwrap(), q2);
    assert_eq!("2".parse::<QuestionId>().unwrap(), q2);
    assert!("x".parse::<QuestionId>().is_err());
    assert_eq!("s7".parse::<SuggestionId>().unwrap(), SuggestionId(7));
    assert!(!a.question(q1).unwrap().read);
    assert_eq!(a.question(q1).unwrap().data["id"], 5);

    assert!(a.mark_read(q1));
    assert!(a.question(q1).unwrap().read);
    assert!(!a.question(q2).unwrap().read);
    let g3 = a.generation();
    assert!(g3 > g2);
    assert!(!a.mark_read(QuestionId(99)));

    assert!(a.remove(q1));
    assert!(!a.remove(q1));
    let g4 = a.generation();
    assert!(g4 > g3);
    assert_eq!(a.questions().len(), 1);
    assert_eq!(a.questions()[0].id, q2);

    // Suggestions also count as changes.
    let id = propose(&mut a, &s, vec![fixture(study(&s), "A", 1)]);
    let g5 = a.generation();
    assert!(g5 > g4);
    propose(&mut a, &s, vec![fixture(study(&s), "B", 2)]);
    a.reject(id);
    assert!(a.generation() > g5);

    let g6 = a.generation();
    a.clear_for_new_project("another project was opened");
    assert!(a.generation() > g6);
    assert!(a.pending().is_empty());
    assert!(a.questions().is_empty());
    let last = a.log().last().unwrap();
    assert_eq!(
        last.kind,
        LogKind::Dropped("another project was opened".into())
    );
    assert_eq!(
        last.text(),
        "Dropped: Add fixture 'B': fixed, on 1 face (another project was opened)"
    );
    assert_eq!(a.log().len(), 2, "one rejected, one dropped");
}

// 11. ago_text boundaries.
#[test]
fn ago_text_boundaries() {
    let t = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000);
    let at = |secs: u64| ago_text(t, t + Duration::from_secs(secs));
    assert_eq!(at(0), "just now");
    assert_eq!(at(59), "just now");
    assert_eq!(at(60), "1 min ago");
    assert_eq!(at(119), "1 min ago");
    assert_eq!(at(120), "2 min ago");
    assert_eq!(at(59 * 60), "59 min ago");
    assert_eq!(at(3599), "59 min ago");
    assert_eq!(at(60 * 60), "1 h ago");
    assert_eq!(at(23 * 3600 + 3599), "23 h ago");
    assert_eq!(at(86_400), "1 day ago");
    assert_eq!(at(3 * 86_400), "3 days ago");
    // A clock that went backwards is "just now", not a panic.
    assert_eq!(ago_text(t + Duration::from_secs(10), t), "just now");
}

#[test]
fn session_undo_len_counts_steps() {
    let mut s = Session::new(Project::new("T"));
    assert_eq!(s.undo_len(), 0);
    assert_eq!(s.last_step(), None);
    s.apply(Command::SetProjectName { name: "A".into() })
        .unwrap();
    let first = s.last_step().unwrap();
    assert_eq!(s.undo_len(), 1);
    s.apply(Command::SetProjectName { name: "B".into() })
        .unwrap();
    assert_eq!(s.undo_len(), 2);
    assert_ne!(s.last_step(), Some(first));
    let second = s.last_step();
    s.undo();
    assert_eq!(s.undo_len(), 1);
    assert_eq!(s.last_step(), Some(first));
    s.redo();
    assert_eq!(s.last_step(), second, "redo keeps the step's number");
}

#![allow(clippy::unwrap_used)]

use super::*;
use crate::keys::Slot;

fn all_combos(b: &Bindings) -> Vec<(ActionId, Combo)> {
    ActionId::ordered()
        .iter()
        .flat_map(|a| b.slots(*a).into_iter().flatten().map(move |c| (*a, c)))
        .collect()
}

#[test]
fn every_built_in_profile_passes_the_strict_conflict_check() {
    for name in BUILT_IN {
        let b = built_in(name).unwrap();
        let combos = all_combos(&b);
        for (i, (action, combo)) in combos.iter().enumerate() {
            // The table's own check accepts it where it is.
            assert_eq!(b.check(*action, *combo), Ok(()), "{name}: {action:?}");
            // No other action uses it, and it is not a fixed key.
            assert_eq!(b.action_for(*combo), Some(*action), "{name}: {action:?}");
            assert!(
                !combos[i + 1..].iter().any(|(_, c)| c == combo),
                "{name}: {} is used twice",
                combo.label(action.kind())
            );
        }
        // The camera needs rotate, pan and zoom somewhere (zoom: the wheel is fixed).
        assert!(b.mouse(ActionId::Rotate).next().is_some(), "{name}");
        assert!(b.mouse(ActionId::Pan).next().is_some(), "{name}");
        // A profile round-trips through the settings file.
        let text = serde_json::to_string(&b).unwrap();
        assert_eq!(
            serde_json::from_str::<Bindings>(&text).unwrap(),
            b,
            "{name}"
        );
    }
}

#[test]
fn the_profiles_follow_their_programs() {
    let sw = built_in(SOLIDWORKS).unwrap();
    assert_eq!(
        sw.label_for(ActionId::Rotate).as_deref(),
        Some("Middle drag")
    );
    assert_eq!(
        sw.label_for(ActionId::ZoomDrag).as_deref(),
        Some("Shift+Middle drag")
    );
    assert_eq!(
        sw.mouse(ActionId::Rotate).count(),
        1,
        "no right-drag rotate"
    );
    let fu = built_in(FUSION).unwrap();
    assert_eq!(
        fu.label_for(ActionId::Rotate).as_deref(),
        Some("Shift+Middle drag")
    );
    assert_eq!(fu.label_for(ActionId::Pan).as_deref(), Some("Middle drag"));
    assert_eq!(
        fu.label_for(ActionId::Tool(Action::Measure)).as_deref(),
        Some("I")
    );
    let an = built_in(ANSYS).unwrap();
    assert_eq!(an.label_for(ActionId::Fit).as_deref(), Some("F7"));
    assert_eq!(
        an.label_for(ActionId::Tool(Action::Run)).as_deref(),
        Some("F5")
    );
    assert_eq!(
        an.label_for(ActionId::View(StandardView::Front)).as_deref(),
        Some("1")
    );
    assert_eq!(
        an.label_for(ActionId::View(StandardView::Top)).as_deref(),
        Some("8")
    );
    // Our own commands keep their SimpleSim keys when nothing clashes.
    assert_eq!(an.label_for(ActionId::FoldWorkTree).as_deref(), Some("T"));
    assert_eq!(fu.label_for(ActionId::Undo).as_deref(), Some("Ctrl+Z"));
    // SimpleSim itself is today's table.
    assert_eq!(built_in(SIMPLESIM).unwrap(), Bindings::default());
}

#[test]
fn a_clash_takes_the_key_from_our_own_command_not_from_the_profile() {
    // Fusion gives plain L to the force; nothing else in the profile may keep L.
    let fu = built_in(FUSION).unwrap();
    assert_eq!(
        fu.action_for(Combo::Key(KeyCombo::plain(Key::L))),
        Some(ActionId::Tool(Action::AddForce))
    );
    // The old Ctrl+Shift+F of the fixed support is gone from Fusion (it uses C).
    assert_eq!(
        fu.action_for(Combo::Key(KeyCombo::ctrl_shift(Key::F))),
        None
    );
}

#[test]
fn editing_a_built_in_profile_makes_a_copy() {
    let mut p = Profiles::default();
    let mut b = Bindings::default();
    p.switch_to(SOLIDWORKS, &mut b).unwrap();
    assert!(!p.is_modified(&b));
    p.note_edit(&b);
    assert_eq!(p.active, SOLIDWORKS, "nothing changed yet");
    b.assign(
        ActionId::Fit,
        Slot::Main,
        Combo::Key(KeyCombo::plain(Key::F9)),
    )
    .unwrap();
    assert!(p.is_modified(&b));
    p.note_edit(&b);
    assert_eq!(p.active, "SolidWorks-like (my copy)");
    // The built-in profile itself is unchanged.
    assert_eq!(p.saved(SOLIDWORKS).unwrap(), built_in(SOLIDWORKS).unwrap());
    // It is not saved until the user saves it.
    assert!(p.user.is_empty());
    p.save(&b).unwrap();
    assert_eq!(p.user.len(), 1);
    assert!(!p.is_modified(&b));
    // A built-in name cannot be taken.
    assert!(p.save_as("Fusion-like", &b).is_err());
}

#[test]
fn user_profiles_save_rename_and_delete() {
    let mut p = Profiles::default();
    let mut b = Bindings::default();
    b.assign(
        ActionId::Fit,
        Slot::Main,
        Combo::Key(KeyCombo::plain(Key::F9)),
    )
    .unwrap();
    p.save_as("  Mine ", &b).unwrap();
    p.save_as("Other", &Bindings::default()).unwrap();
    assert_eq!(p.names().len(), 6);
    assert_eq!(p.active, "Other");
    assert_eq!(p.saved("Mine").unwrap(), b);
    // Names: empty, built-in and taken ones are refused with a plain message.
    assert!(p.rename("Mine", "").is_err());
    assert!(p.rename("Mine", "Ansys-like").is_err());
    assert!(p.rename("Mine", "Other").is_err());
    assert!(p.rename(SOLIDWORKS, "x").is_err(), "built-in is read-only");
    p.rename("Mine", "Work keys").unwrap();
    assert!(p.is_user("Work keys") && !p.is_user("Mine"));
    p.rename("Other", "Renamed").unwrap();
    assert_eq!(p.active, "Renamed", "the active name follows a rename");
    assert!(p.delete(FUSION).is_err());
    p.delete("Work keys").unwrap();
    assert_eq!(p.user.len(), 1);
    // Old files: the stored form reads back.
    let text = serde_json::to_string(&p).unwrap();
    assert_eq!(serde_json::from_str::<Profiles>(&text).unwrap(), p);
}

#[test]
fn switching_with_changes_has_three_outcomes() {
    let changed = |p: &mut Profiles| {
        let mut b = Bindings::default();
        p.switch_to(SIMPLESIM, &mut b).unwrap();
        b.assign(
            ActionId::Fit,
            Slot::Main,
            Combo::Key(KeyCombo::plain(Key::F9)),
        )
        .unwrap();
        p.note_edit(&b);
        assert!(p.is_modified(&b));
        b
    };
    // Cancel: nothing moves.
    let mut p = Profiles::default();
    let mut b = changed(&mut p);
    let (before_b, before_p) = (b.clone(), p.clone());
    assert_eq!(
        p.switch_with_answer(ANSYS, &mut b, SwitchAnswer::Cancel),
        Ok(false)
    );
    assert_eq!((b, p), (before_b, before_p));
    // Switch: the changes are lost and nothing is saved.
    let mut p = Profiles::default();
    let mut b = changed(&mut p);
    assert_eq!(
        p.switch_with_answer(ANSYS, &mut b, SwitchAnswer::Switch),
        Ok(true)
    );
    assert_eq!(b, built_in(ANSYS).unwrap());
    assert_eq!(p.active, ANSYS);
    assert!(p.user.is_empty());
    // Save and switch: the changes are kept as "My keys".
    let mut p = Profiles::default();
    let mut b = changed(&mut p);
    let edited = b.clone();
    assert_eq!(
        p.switch_with_answer(ANSYS, &mut b, SwitchAnswer::SaveAndSwitch),
        Ok(true)
    );
    assert_eq!(b, built_in(ANSYS).unwrap());
    assert_eq!(p.saved(MY_KEYS).unwrap(), edited);
    // A second time it does not overwrite: "My keys 2".
    let mut b = edited.clone();
    p.note_edit(&b);
    p.switch_with_answer(SOLIDWORKS, &mut b, SwitchAnswer::SaveAndSwitch)
        .unwrap();
    assert!(p.is_user("My keys 2"));
    assert!(PROMPT.contains("'My keys'"));
}

#[test]
fn the_first_start_question_is_asked_once() {
    // Settings without the flag (from 0.9.0) are asked; answering is remembered.
    let old: Profiles = serde_json::from_str("{}").unwrap();
    assert!(!old.asked);
    let mut p = old;
    let mut b = Bindings::default();
    p.answer_first_start(FUSION, &mut b);
    assert!(p.asked);
    assert_eq!(b, built_in(FUSION).unwrap());
    assert_eq!(p.active, FUSION);
    let text = serde_json::to_string(&p).unwrap();
    assert!(serde_json::from_str::<Profiles>(&text).unwrap().asked);
}

#[test]
fn a_row_reset_goes_back_to_the_active_profile() {
    let mut b = built_in(FUSION).unwrap();
    let reference = built_in(FUSION).unwrap();
    assert_eq!(b.slots(ActionId::Rotate), reference.slots(ActionId::Rotate));
    b.assign(
        ActionId::Rotate,
        Slot::Main,
        Combo::Mouse(MouseCombo::plain(MouseButton::Right)),
    )
    .unwrap();
    assert_ne!(b.slots(ActionId::Rotate), reference.slots(ActionId::Rotate));
    b.reset_to(ActionId::Rotate, &reference).unwrap();
    assert_eq!(
        b.label_for(ActionId::Rotate).as_deref(),
        Some("Shift+Middle drag")
    );
}

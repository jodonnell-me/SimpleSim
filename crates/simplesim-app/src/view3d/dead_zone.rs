//! The dead zone of a left-button drag (issue #280).
//!
//! A key profile may put rotate (or pan or zoom) on the plain left button. The same button
//! also picks faces, so a press that moves less than [`DEAD_ZONE`] points is still a click,
//! and a press that moves further is a drag that turns the view and never picks.

use egui::Pos2;

/// How far (points) the pointer may move with the left button down and still count as a
/// click.
pub const DEAD_ZONE: f32 = 4.0;

/// Follows one left-button press from its start.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LeftDrag {
    /// The press has left the dead zone: it is a drag, not a click.
    moved: bool,
}

impl LeftDrag {
    /// Call every frame with whether the left button went down this frame, whether it is
    /// down, where it went down and where the pointer is. Returns true while the press is a
    /// drag (it has left the dead zone and the button is still down).
    pub fn update(
        &mut self,
        pressed_now: bool,
        down: bool,
        origin: Option<Pos2>,
        now: Option<Pos2>,
    ) -> bool {
        if pressed_now {
            self.moved = false;
        }
        if down
            && !self.moved
            && let (Some(a), Some(b)) = (origin, now)
        {
            self.moved = a.distance(b) > DEAD_ZONE;
        }
        down && self.moved
    }

    /// True when the last press became a drag. Stays true on the frame the button comes
    /// up, so the click that frame would otherwise report is dropped.
    pub fn was_drag(&self) -> bool {
        self.moved
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::pos2;

    #[test]
    fn a_small_movement_stays_a_click_and_a_large_one_is_a_drag() {
        let mut d = LeftDrag::default();
        let o = pos2(100.0, 100.0);
        assert!(!d.update(true, true, Some(o), Some(o)));
        assert!(!d.update(false, true, Some(o), Some(pos2(103.0, 102.0))));
        assert!(!d.update(false, false, Some(o), Some(pos2(103.0, 102.0))));
        assert!(!d.was_drag(), "released inside the zone: a click");

        assert!(!d.update(true, true, Some(o), Some(o)));
        assert!(d.update(false, true, Some(o), Some(pos2(110.0, 100.0))));
        // Coming back to the start does not turn it into a click again.
        assert!(d.update(false, true, Some(o), Some(o)));
        // On release the press still counts as a drag, until the next press.
        assert!(!d.update(false, false, Some(o), Some(o)));
        assert!(d.was_drag());
        assert!(!d.update(true, true, Some(o), Some(o)));
        assert!(!d.was_drag());
    }
}

/// The same rule through the 3D view widget: a click picks, a drag turns the view.
#[cfg(test)]
mod widget_tests {
    #![allow(clippy::unwrap_used)]
    use egui::{Context, Event, Modifiers, PointerButton, Pos2, Rect, pos2, vec2};
    use simplesim_core::PartId;

    use super::DEAD_ZONE;
    use crate::keys::{ActionId, Bindings, Combo, MouseButton, MouseCombo, Slot};
    use crate::view3d::scene::PartDisplay;
    use crate::view3d::scene::test_data::box_display;
    use crate::view3d::widget::{self, ViewInput};
    use crate::view3d::{ViewEvent, ViewState};

    fn left_rotate_view() -> ViewState {
        let mut b = Bindings::default();
        b.clear(ActionId::Rotate, Slot::Second);
        b.assign(
            ActionId::Rotate,
            Slot::Main,
            Combo::Mouse(MouseCombo::plain(MouseButton::Left)),
        )
        .unwrap();
        let mut view = ViewState::new();
        view.controls = b.camera_controls();
        view
    }

    fn frame(ctx: &Context, view: &mut ViewState, events: Vec<Event>) {
        let part = PartDisplay::new(std::sync::Arc::new(box_display()));
        let input = ViewInput {
            part: Some((PartId(1), &part)),
            symbols: &[],
            dark: false,
            message: None,
        };
        let rect = Rect::from_min_size(Pos2::ZERO, vec2(400.0, 300.0));
        let raw = egui::RawInput {
            events,
            screen_rect: Some(rect),
            ..Default::default()
        };
        let mut output = ctx.run_ui(raw, |ui| {
            widget::show(view, ui, None, rect, &input);
        });
        output.textures_delta.clear();
    }

    fn button(pos: Pos2, pressed: bool) -> Event {
        Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        }
    }

    /// Presses at the middle, moves by `dx` in small steps, releases.
    fn press_move_release(view: &mut ViewState, dx: f32) {
        let ctx = Context::default();
        let start = pos2(200.0, 150.0);
        frame(&ctx, view, vec![Event::PointerMoved(start)]);
        frame(&ctx, view, vec![button(start, true)]);
        let steps = (dx / 2.0).ceil().max(1.0) as usize;
        let mut at = start;
        for i in 1..=steps {
            at = pos2(start.x + (dx * i as f32 / steps as f32), start.y);
            frame(&ctx, view, vec![Event::PointerMoved(at)]);
        }
        frame(&ctx, view, vec![button(at, false)]);
        frame(&ctx, view, vec![]);
    }

    fn same_camera(a: &ViewState, b: &ViewState) -> bool {
        format!("{:?}", a.camera) == format!("{:?}", b.camera)
    }

    #[test]
    fn with_rotate_on_the_left_button_a_click_still_picks_and_a_drag_rotates() {
        // A click that moves less than the dead zone picks and does not turn the view.
        let mut view = left_rotate_view();
        let before = left_rotate_view();
        press_move_release(&mut view, DEAD_ZONE - 1.5);
        let events = view.take_events();
        assert!(
            events
                .iter()
                .any(|e| matches!(e, ViewEvent::FaceClick { .. })),
            "{events:?}"
        );
        assert!(same_camera(&view, &before), "a click does not rotate");

        // A drag past the dead zone rotates and does not pick.
        let mut view = left_rotate_view();
        press_move_release(&mut view, 60.0);
        assert!(view.take_events().is_empty(), "a drag does not pick");
        assert!(!same_camera(&view, &before), "a drag rotates");
    }

    #[test]
    fn with_the_default_keys_a_left_drag_does_not_rotate() {
        let mut view = ViewState::new();
        let before = ViewState::new();
        press_move_release(&mut view, 60.0);
        assert!(same_camera(&view, &before));
    }
}

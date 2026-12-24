//! Drawing the tour box: a small box beside the target with an arrow, kept on screen.

use egui::{
    Align2, Area, Color32, Context, CornerRadius, Frame, Id, LayerId, Order, Pos2, Rect, RichText,
    Shape, Stroke, StrokeKind, Vec2, vec2,
};

use super::NOT_SHOWN;
use crate::app::SimpleSimApp;
use crate::ui_help;

/// Width of the box.
const WIDTH: f32 = 320.0;
/// Space between the box and the target (room for the arrow).
const GAP: f32 = 26.0;
/// Space kept free at the window edge.
const MARGIN: f32 = 8.0;

/// Where the box goes and which way the arrow points.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placement {
    /// The box.
    pub rect: Rect,
    /// The arrow, from the box to the target. None for a centred box and for a target as
    /// big as the 3D view.
    pub arrow: Option<(Pos2, Pos2)>,
}

/// Works out where a box of `size` goes for a target that is drawn at `target` (or is not
/// on screen, `None`) in a window of size `screen`.
pub fn place(screen: Rect, target: Option<Rect>, size: Vec2) -> Placement {
    let keep = screen.shrink(MARGIN);
    let clamp = |pos: Pos2| -> Pos2 {
        Pos2::new(
            pos.x
                .clamp(keep.min.x, (keep.max.x - size.x).max(keep.min.x)),
            pos.y
                .clamp(keep.min.y, (keep.max.y - size.y).max(keep.min.y)),
        )
    };
    let Some(target) = target.filter(|t| t.intersects(screen)) else {
        let rect = Rect::from_center_size(screen.center(), size);
        return Placement {
            rect: Rect::from_min_size(clamp(rect.min), size),
            arrow: None,
        };
    };
    let wide = target.width() > screen.width() * 0.5;
    let tall = target.height() > screen.height() * 0.5;
    if wide && tall {
        // As big as the 3D view: the box sits inside it, near the top left corner.
        let min = clamp(target.min + vec2(40.0, 70.0));
        return Placement {
            rect: Rect::from_min_size(min, size),
            arrow: None,
        };
    }
    if tall {
        // A tall panel: the box is beside it, on the side with more room.
        let left_room = target.min.x - keep.min.x;
        let right_room = keep.max.x - target.max.x;
        let (x, from_x, to_x) = if left_room >= size.x + GAP || left_room >= right_room {
            (
                target.min.x - GAP - size.x,
                target.min.x - GAP,
                target.min.x,
            )
        } else {
            (target.max.x + GAP, target.max.x + GAP, target.max.x)
        };
        let min = clamp(Pos2::new(x, target.min.y + 60.0));
        let rect = Rect::from_min_size(min, size);
        let y = (target.min.y + 60.0 + 20.0).clamp(rect.min.y + 12.0, rect.max.y - 12.0);
        return Placement {
            rect,
            arrow: Some((Pos2::new(from_x, y), Pos2::new(to_x, y))),
        };
    }
    // A button or a small area: below it, or above it when there is no room below.
    let below = target.max.y + GAP + size.y <= keep.max.y;
    let y = if below {
        target.max.y + GAP
    } else {
        target.min.y - GAP - size.y
    };
    let min = clamp(Pos2::new(target.center().x - size.x * 0.25, y));
    let rect = Rect::from_min_size(min, size);
    let x = target
        .center()
        .x
        .clamp(rect.min.x + 14.0, rect.max.x - 14.0);
    let arrow = if below {
        (Pos2::new(x, rect.min.y), Pos2::new(x, target.max.y))
    } else {
        (Pos2::new(x, rect.max.y), Pos2::new(x, target.min.y))
    };
    Placement {
        rect,
        arrow: Some(arrow),
    }
}

/// What the buttons of the box asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Click {
    Next,
    Back,
    Close,
}

/// The tour and step whose target was last asked into view.
fn shown_id() -> Id {
    Id::NULL.with("tour step in view")
}

fn size_id() -> Id {
    Id::NULL.with("tour box size")
}

/// The tour's keys: Esc closes, right arrow or Enter goes on, left arrow goes back. They
/// work only while the pointer is over the box, so the arrow keys keep their other uses
/// (the plot cycle). Call it early in the frame, before the window's own shortcuts.
pub fn keys(app: &mut SimpleSimApp, ctx: &Context) {
    if !app.tour.is_running() || !app.tour.keys_live {
        return;
    }
    use egui::{Key, Modifiers};
    let click = ctx.input_mut(|input| {
        if input.consume_key(Modifiers::NONE, Key::Escape) {
            Some(Click::Close)
        } else if input.consume_key(Modifiers::NONE, Key::ArrowRight)
            || input.consume_key(Modifiers::NONE, Key::Enter)
        {
            Some(Click::Next)
        } else if input.consume_key(Modifiers::NONE, Key::ArrowLeft) {
            Some(Click::Back)
        } else {
            None
        }
    });
    apply(app, click);
}

fn apply(app: &mut SimpleSimApp, click: Option<Click>) {
    match click {
        Some(Click::Next) => {
            app.tour.go_next();
        }
        Some(Click::Back) => {
            app.tour.go_back();
        }
        Some(Click::Close) => app.tour.close(),
        None => {}
    }
}

/// Draws the tour box when a tour is running. Call it after the panels, so that the
/// anchors of this frame are known.
pub fn frame(app: &mut SimpleSimApp, ctx: &Context) {
    let Some((tour, step_index)) = app.tour.current() else {
        ui_help::want_in_view(ctx, None);
        ctx.data_mut(|d| d.remove::<(&'static str, usize)>(shown_id()));
        return;
    };
    let step = &tour.steps[step_index];
    // On a new step the row that it points at is scrolled into view, once: after that the
    // user can scroll as they like.
    let now = (tour.id_static(), step_index);
    let before = ctx.data(|d| d.get_temp::<(&'static str, usize)>(shown_id()));
    if before != Some(now) {
        ctx.data_mut(|d| d.insert_temp(shown_id(), now));
        ui_help::want_in_view(ctx, step.target);
        ctx.request_repaint();
    }
    let last = step_index + 1 == tour.steps.len();

    let mut click = None;
    let screen = ctx.content_rect();
    let target = step.target.and_then(|id| ui_help::anchor(ctx, id));
    let on_screen = target.filter(|t| t.intersects(screen));
    let missing = step.target.is_some() && on_screen.is_none();
    let size = ctx
        .data(|d| d.get_temp::<Vec2>(size_id()))
        .unwrap_or(vec2(WIDTH, 150.0));
    let placement = place(screen, on_screen, size);

    let color = ctx.global_style().visuals.hyperlink_color;
    if let Some(target) = on_screen {
        let painter =
            ctx.layer_painter(LayerId::new(Order::Foreground, Id::NULL.with("tour arrow")));
        let big = target.width() > screen.width() * 0.5 && target.height() > screen.height() * 0.5;
        let shown = if big {
            target.shrink(3.0)
        } else {
            target.expand(3.0)
        };
        painter.rect_stroke(
            shown,
            CornerRadius::ZERO,
            Stroke::new(2.0, color),
            StrokeKind::Outside,
        );
        if let Some((from, to)) = placement.arrow {
            draw_arrow(&painter, from, to, color);
        }
    }

    let mut focused = false;
    let mut button_ids = [Id::NULL; 3];
    let was_live = app.tour.keys_live;
    let step_count = tour.steps.len();
    let focus_next = std::mem::take(&mut app.tour.focus_next);
    let inner = Area::new(Id::NULL.with("tour box"))
        .order(Order::Foreground)
        .fixed_pos(placement.rect.min)
        .pivot(Align2::LEFT_TOP)
        .show(ctx, |ui| {
            Frame::popup(ui.style())
                .stroke(Stroke::new(2.0, color))
                .show(ui, |ui| {
                    ui.set_width(WIDTH - 24.0);
                    ui.label(
                        RichText::new(format!(
                            "{} \u{2013} step {} of {}",
                            tour.title,
                            step_index + 1,
                            step_count
                        ))
                        .small()
                        .weak(),
                    );
                    ui.add_space(2.0);
                    ui.label(&step.text);
                    if missing {
                        ui.label(RichText::new(NOT_SHOWN).weak());
                    }
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        let back = ui.add_enabled(step_index > 0, egui::Button::new("Back"));
                        if back.clicked() {
                            click = Some(Click::Back);
                        }
                        let label = if last { "Done" } else { "Next" };
                        let next = ui.add(egui::Button::new(label));
                        if next.clicked() {
                            click = Some(Click::Next);
                        }
                        // Only while the pointer is on the box, so the keys of the rest of
                        // the window (the plot cycle) are never held back by the tour.
                        if focus_next && was_live {
                            next.request_focus();
                        }
                        let close = ui.add(egui::Button::new("Close"));
                        if close.clicked() {
                            click = Some(Click::Close);
                        }
                        if back.has_focus() || next.has_focus() || close.has_focus() {
                            focused = true;
                            button_ids = [back.id, next.id, close.id];
                        }
                    });
                });
        });
    let rect = inner.response.rect;
    let pointer_over = ctx
        .pointer_hover_pos()
        .is_some_and(|pos| rect.contains(pos));
    if focused && !pointer_over {
        // The pointer left the box: give the keyboard back to the window.
        ctx.memory_mut(|m| {
            for id in button_ids {
                m.surrender_focus(id);
            }
        });
    }
    app.tour.keys_live = pointer_over;
    if (rect.size() - size).abs().max_elem() > 0.5 {
        ctx.data_mut(|d| d.insert_temp(size_id(), rect.size()));
        ctx.request_repaint();
    }

    apply(app, click);
}

/// A line with an arrow head at `to`.
fn draw_arrow(painter: &egui::Painter, from: Pos2, to: Pos2, color: Color32) {
    let direction = (to - from).normalized();
    if !direction.x.is_finite() || !direction.y.is_finite() {
        return;
    }
    let side = vec2(-direction.y, direction.x);
    let base = to - direction * 12.0;
    painter.line_segment([from, base], Stroke::new(2.0, color));
    painter.add(Shape::convex_polygon(
        vec![to, base + side * 6.0, base - side * 6.0],
        color,
        Stroke::NONE,
    ));
}

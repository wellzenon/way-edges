use util::Or;

use super::box_traits::{BoxedWidgetCtxRc, BoxedWidgetCtxRcWeak};
use crate::mouse_state::MouseEvent;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct RouteOutcome {
    pub hit: bool,
    pub redraw: bool,
}

/// Tracks the last hovered sub-widget to dispatch balanced Enter/Motion/Leave
/// transitions and press locks across a container of `BoxedWidgetCtxRc`.
#[derive(Debug, Default)]
pub struct LastWidget {
    press_lock: bool,
    current_widget: Option<BoxedWidgetCtxRcWeak>,
}

impl LastWidget {
    pub fn new() -> Self {
        Self {
            press_lock: false,
            current_widget: None,
        }
    }

    fn set_current(&mut self, w: BoxedWidgetCtxRc, pos: (f64, f64)) -> bool {
        if self.press_lock {
            return false;
        }

        let mut redraw = Or(false);

        if let Some(last) = self.current_widget.take().and_then(|w| w.upgrade()) {
            if last == w {
                redraw.or(w.borrow_mut().on_mouse_event(MouseEvent::Motion(pos)));
            } else {
                redraw.or(last.borrow_mut().on_mouse_event(MouseEvent::Leave));
                redraw.or(w.borrow_mut().on_mouse_event(MouseEvent::Enter(pos)));
            }
        } else {
            redraw.or(w.borrow_mut().on_mouse_event(MouseEvent::Enter(pos)));
        }
        self.current_widget = Some(w.downgrade());

        redraw.res()
    }

    fn dispose_current(&mut self) -> bool {
        // Here we trust that press_lock prevents `Leave` while a button is held.
        if self.press_lock {
            return false;
        }

        if let Some(last) = self.current_widget.take().and_then(|w| w.upgrade()) {
            last.borrow_mut().on_mouse_event(MouseEvent::Leave)
        } else {
            false
        }
    }

    fn lock_press(&mut self) {
        self.press_lock = true;
    }

    fn release_press(&mut self) {
        self.press_lock = false;
    }

    fn is_press_locked(&self) -> bool {
        self.press_lock
    }

    fn current(&self) -> Option<BoxedWidgetCtxRc> {
        self.current_widget.as_ref().and_then(|w| w.upgrade())
    }

    fn take_current(&mut self) -> Option<BoxedWidgetCtxRc> {
        self.current_widget.take().and_then(|w| w.upgrade())
    }
}

/// Reusable mouse-event router for any container hosting `BoxedWidgetCtxRc` items
/// (such as `wrap-box` and `dock`).
#[derive(Debug, Default)]
pub struct BoxedWidgetRouter {
    last_widget: LastWidget,
    // Because MouseEvent::Leave arrives before Release when the pointer exits
    // while holding a button, track whether we left the container before Release.
    leave_state: bool,
}

impl BoxedWidgetRouter {
    pub fn new() -> Self {
        Self {
            last_widget: LastWidget::new(),
            leave_state: false,
        }
    }

    pub fn is_press_locked(&self) -> bool {
        self.last_widget.is_press_locked()
    }

    /// Releases any active press lock and sends `MouseEvent::Leave` to the
    /// currently hovered sub-widget (e.g., when a container-level drag begins).
    pub fn cancel(&mut self) -> bool {
        self.last_widget.release_press();
        self.leave_state = false;
        self.last_widget.dispose_current()
    }

    pub fn on_mouse_event<F>(&mut self, event: MouseEvent, hit_test: F) -> RouteOutcome
    where
        F: Fn((f64, f64)) -> Option<(BoxedWidgetCtxRc, (f64, f64))>,
    {
        let mut redraw = Or(false);
        let mut hit = false;

        match event {
            MouseEvent::Enter(pos) | MouseEvent::Motion(pos) => {
                if let Some((widget, local_pos)) = hit_test(pos) {
                    hit = true;
                    redraw.or(self.last_widget.set_current(widget, local_pos));
                } else {
                    redraw.or(self.last_widget.dispose_current());
                }
                self.leave_state = false;
            }
            MouseEvent::Leave => {
                redraw.or(self.last_widget.dispose_current());
                self.leave_state = true;
            }
            MouseEvent::Press(pos, k) => {
                if let Some((widget, local_pos)) = hit_test(pos) {
                    hit = true;
                    self.last_widget.lock_press();
                    redraw.or(widget
                        .borrow_mut()
                        .on_mouse_event(MouseEvent::Press(local_pos, k)));
                }
            }
            MouseEvent::Release(pos, k) => {
                let was_locked = self.last_widget.is_press_locked();
                self.last_widget.release_press();

                if let Some((widget, local_pos)) = hit_test(pos) {
                    hit = true;
                    redraw.or(widget
                        .borrow_mut()
                        .on_mouse_event(MouseEvent::Release(local_pos, k)));
                } else if self.leave_state || was_locked {
                    hit = was_locked;
                    self.leave_state = false;
                    if let Some(last) = self.last_widget.take_current() {
                        let mut last = last.borrow_mut();
                        redraw.or(last.on_mouse_event(MouseEvent::Leave));
                        redraw.or(last.on_mouse_event(MouseEvent::Release(pos, k)));
                    }
                }
            }
            common_event => {
                if let Some(last) = self.last_widget.current() {
                    hit = true;
                    redraw.or(last.borrow_mut().on_mouse_event(common_event));
                }
            }
        }

        RouteOutcome {
            hit,
            redraw: redraw.res(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        animation::AnimationList,
        widgets::boxed::box_traits::{BoxedWidget, BoxedWidgetCtx},
    };
    use cairo::{Format, ImageSurface};
    use smithay_client_toolkit::seat::pointer::AxisScroll;
    use std::{
        cell::{Cell, RefCell},
        rc::Rc,
    };

    #[derive(Debug)]
    struct RecordingWidget {
        events: Rc<RefCell<Vec<MouseEvent>>>,
        redraw_on_event: bool,
    }

    impl BoxedWidget for RecordingWidget {
        fn content(&mut self) -> ImageSurface {
            ImageSurface::create(Format::ARgb32, 10, 10).unwrap()
        }

        fn on_mouse_event(&mut self, event: MouseEvent) -> bool {
            self.events.borrow_mut().push(event);
            self.redraw_on_event
        }
    }

    fn make_widget(redraw_on_event: bool) -> (BoxedWidgetCtxRc, Rc<RefCell<Vec<MouseEvent>>>) {
        let events = Rc::new(RefCell::new(Vec::new()));
        let ctx = BoxedWidgetCtx::new(
            RecordingWidget {
                events: events.clone(),
                redraw_on_event,
            },
            AnimationList::new(),
            Rc::new(Cell::new(false)),
        );
        (ctx.make_rc(), events)
    }

    #[test]
    fn router_dispatches_enter_motion_leave_and_preserves_hover_across_scroll() {
        let (w1, e1) = make_widget(true);
        let (w2, e2) = make_widget(true);
        let mut router = BoxedWidgetRouter::new();

        let hit = |pos: (f64, f64)| {
            if pos.0 < 10.0 {
                Some((w1.clone(), pos))
            } else if pos.0 < 20.0 {
                Some((w2.clone(), (pos.0 - 10.0, pos.1)))
            } else {
                None
            }
        };

        let out = router.on_mouse_event(MouseEvent::Enter((5.0, 5.0)), hit);
        assert!(out.hit && out.redraw);

        let scroll = MouseEvent::Scroll(AxisScroll::default(), AxisScroll::default());
        let out = router.on_mouse_event(scroll, hit);
        assert!(out.hit && out.redraw);

        // Moving to w2 should still send Leave to w1 (scroll must not drop current_widget).
        let out = router.on_mouse_event(MouseEvent::Motion((15.0, 5.0)), hit);
        assert!(out.hit && out.redraw);
        assert!(matches!(
            e1.borrow().as_slice(),
            [
                MouseEvent::Enter(_),
                MouseEvent::Scroll(_, _),
                MouseEvent::Leave
            ]
        ));
        assert!(matches!(
            e2.borrow().as_slice(),
            [MouseEvent::Enter((5.0, 5.0))]
        ));
    }

    #[test]
    fn router_handles_dropped_weak_reference_without_panicking() {
        let mut router = BoxedWidgetRouter::new();
        {
            let (w1, _) = make_widget(true);
            let out =
                router.on_mouse_event(MouseEvent::Enter((1.0, 1.0)), |pos| Some((w1.clone(), pos)));
            assert!(out.hit);
        }
        // w1 is dropped; Leave / cancel must not panic.
        let out = router.on_mouse_event(MouseEvent::Leave, |_| None);
        assert!(!out.redraw);
        assert!(!router.cancel());
    }
}

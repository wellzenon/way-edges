use std::{
    rc::{Rc, Weak},
    time::Duration,
};

use crate::animation::{ToggleAnimationRc, ToggleDirection};

#[derive(Debug)]
pub struct WindowPopState {
    pinnale: bool,
    pin_with_key: bool,
    pin_key: u32,
    pub trigger_on_hover: bool,
    pub pin_state: bool,
    pub external_hold_count: usize,
    pub hide_delay: Duration,
    pub pop_state: Option<Rc<()>>,
    pub pop_animation: ToggleAnimationRc,
}
impl WindowPopState {
    pub fn new(
        ani: ToggleAnimationRc,
        pinnale: bool,
        pin_with_key: bool,
        pin_key: u32,
        trigger_on_hover: bool,
    ) -> Self {
        Self {
            trigger_on_hover,
            pin_state: false,
            external_hold_count: 0,
            hide_delay: Duration::ZERO,
            pop_state: None,
            pop_animation: ani,
            pin_key,
            // Widgets that cannot open on hover must always be pinnable via `togglepin`.
            pinnale: pinnale || !trigger_on_hover,
            pin_with_key,
        }
    }
    pub fn is_held_open(&self) -> bool {
        self.pin_state || self.external_hold_count > 0
    }
    pub fn hold_external(&mut self) {
        self.invalidate_pop();
        self.external_hold_count = self.external_hold_count.saturating_add(1);
        self.pop_animation
            .borrow_mut()
            .set_direction(ToggleDirection::Forward);
    }
    pub fn release_external(&mut self, is_hovering: bool) -> Option<(Duration, Weak<()>)> {
        self.external_hold_count = self.external_hold_count.saturating_sub(1);
        if self.is_held_open() || (self.trigger_on_hover && is_hovering) {
            return None;
        }
        self.defer_leave()
    }
    pub fn invalidate_pop(&mut self) {
        drop(self.pop_state.take());
    }
    /// Tracks a pending timeout until hover, pin state, or another timeout invalidates it.
    pub fn start_pop_timeout(&mut self) -> Weak<()> {
        let guard = Rc::new(());
        let weak = Rc::downgrade(&guard);
        self.pop_state = Some(guard);
        weak
    }

    pub fn defer_leave(&mut self) -> Option<(Duration, Weak<()>)> {
        self.invalidate_pop();
        if self.is_held_open() {
            return None;
        }
        if self.hide_delay.is_zero() {
            self.leave();
            return None;
        }
        Some((self.hide_delay, self.start_pop_timeout()))
    }

    pub fn complete_pop_timeout(&mut self, guard: &Weak<()>, hovering: bool) -> bool {
        let is_current = self
            .pop_state
            .as_ref()
            .is_some_and(|active| guard.ptr_eq(&Rc::downgrade(active)));
        if !is_current {
            return false;
        }
        self.invalidate_pop();
        if hovering || self.is_held_open() {
            return false;
        }
        self.leave();
        true
    }

    /// Sets `pin_state` to `pinned` if pinnable and changed, returning `true` when state changed.
    pub fn set_pin(&mut self, pinned: bool, is_hovering: bool) -> bool {
        if !self.pinnale || self.pin_state == pinned {
            return false;
        }

        self.invalidate_pop();
        self.pin_state = pinned;
        if pinned {
            self.pop_animation
                .borrow_mut()
                .set_direction(ToggleDirection::Forward);
        } else if self.external_hold_count == 0 && !(self.trigger_on_hover && is_hovering) {
            self.pop_animation
                .borrow_mut()
                .set_direction(ToggleDirection::Backward);
        }
        true
    }

    pub fn toggle_pin(&mut self, is_hovering: bool) -> bool {
        self.set_pin(!self.pin_state, is_hovering)
    }

    /// Dismisses a pinned widget via an explicit `unpin-on` trigger (`esc`, `unfocus`, `action`),
    /// transitioning `Backward` even if the pointer is currently hovering the widget.
    pub fn unpin_dismiss(&mut self) -> bool {
        if !self.pin_state {
            return false;
        }
        self.invalidate_pop();
        self.pin_state = false;
        if self.external_hold_count == 0 {
            self.pop_animation
                .borrow_mut()
                .set_direction(ToggleDirection::Backward);
        }
        true
    }

    pub fn matches_pin_key(&self, key: u32) -> bool {
        self.pin_with_key && key == self.pin_key
    }

    pub fn enter(&mut self) {
        self.invalidate_pop();
        if self.is_held_open() {
            return;
        }
        self.pop_animation
            .borrow_mut()
            .set_direction(ToggleDirection::Forward);
    }
    pub fn leave(&mut self) {
        self.invalidate_pop();
        if self.is_held_open() {
            return;
        }
        self.pop_animation
            .borrow_mut()
            .set_direction(ToggleDirection::Backward);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::animation::ToggleAnimation;
    use config::def::shared::Curve;

    fn shown_state(delay: u64) -> WindowPopState {
        let animation =
            ToggleAnimation::new(Duration::from_millis(300), Curve::EaseCubic).make_rc();
        let mut state = WindowPopState::new(animation, true, false, 274, true);
        state.hide_delay = Duration::from_millis(delay);
        state.enter();
        state
    }

    #[test]
    fn pointer_leave_keeps_the_dock_shown_until_its_timeout() {
        let mut state = shown_state(1500);
        let (duration, guard) = state.defer_leave().unwrap();
        assert_eq!(duration, Duration::from_millis(1500));
        assert_eq!(
            state.pop_animation.borrow().direction,
            ToggleDirection::Forward
        );
        assert!(state.complete_pop_timeout(&guard, false));
        assert_eq!(
            state.pop_animation.borrow().direction,
            ToggleDirection::Backward
        );
        assert!(guard.upgrade().is_none());
    }

    #[test]
    fn pointer_return_cancels_the_pending_hide_and_next_leave_restarts_it() {
        let mut state = shown_state(1500);
        let (_, first) = state.defer_leave().unwrap();
        // A live external reference must not let a stale timer affect the next hover.
        let _first_guard = first.upgrade().unwrap();
        state.enter();
        assert!(!state.complete_pop_timeout(&first, false));
        assert_eq!(
            state.pop_animation.borrow().direction,
            ToggleDirection::Forward
        );
        let (duration, second) = state.defer_leave().unwrap();
        assert_eq!(duration, Duration::from_millis(1500));
        assert!(!state.complete_pop_timeout(&first, false));
        assert!(state.complete_pop_timeout(&second, false));
    }

    #[test]
    fn hovered_or_pinned_widgets_do_not_hide_when_a_timer_expires() {
        let mut state = shown_state(1500);
        let (_, guard) = state.defer_leave().unwrap();
        assert!(!state.complete_pop_timeout(&guard, true));
        assert_eq!(
            state.pop_animation.borrow().direction,
            ToggleDirection::Forward
        );
        let (_, guard) = state.defer_leave().unwrap();
        assert!(state.toggle_pin(false));
        assert!(!state.complete_pop_timeout(&guard, false));
        assert!(state.pin_state);
        assert!(state.defer_leave().is_none());
        assert_eq!(
            state.pop_animation.borrow().direction,
            ToggleDirection::Forward
        );
    }

    #[test]
    fn zero_delay_hides_immediately_without_scheduling_a_timeout() {
        let mut state = shown_state(0);
        assert!(state.defer_leave().is_none());
        assert!(state.pop_state.is_none());
        assert_eq!(
            state.pop_animation.borrow().direction,
            ToggleDirection::Backward
        );
    }

    #[test]
    fn event_triggered_pop_uses_the_same_timeout_completion() {
        let mut state = shown_state(0);
        let guard = state.start_pop_timeout();
        assert!(state.complete_pop_timeout(&guard, false));
        assert_eq!(
            state.pop_animation.borrow().direction,
            ToggleDirection::Backward
        );
    }

    #[test]
    fn pin_and_external_hold_lifecycle_for_non_hover_widget() {
        let animation =
            ToggleAnimation::new(Duration::from_millis(200), Curve::EaseCubic).make_rc();
        // `trigger_on_hover == false` implicitly makes the widget pinnable.
        let mut state = WindowPopState::new(animation, false, false, 274, false);

        assert!(!state.pin_state);
        assert!(state.toggle_pin(false));
        assert!(state.pin_state);
        assert_eq!(
            state.pop_animation.borrow().direction,
            ToggleDirection::Forward
        );

        // External hold keeps widget open even after unpinning.
        state.hold_external();
        assert!(state.set_pin(false, true));
        assert!(!state.pin_state);
        assert!(state.is_held_open());
        assert_eq!(
            state.pop_animation.borrow().direction,
            ToggleDirection::Forward
        );

        // Releasing external hold hides immediately even if pointer was over non-hover widget.
        assert!(state.release_external(true).is_none());
        assert!(!state.is_held_open());
        assert_eq!(
            state.pop_animation.borrow().direction,
            ToggleDirection::Backward
        );
    }

    #[test]
    fn unpin_dismiss_hides_even_when_trigger_on_hover_is_enabled() {
        let animation =
            ToggleAnimation::new(Duration::from_millis(200), Curve::EaseCubic).make_rc();
        let mut state = WindowPopState::new(animation, true, false, 274, true);
        assert!(state.toggle_pin(true));
        assert!(state.pin_state);
        // Explicit `unpin-on` dismiss must still animate Backward even if hovered.
        assert!(state.unpin_dismiss());
        assert!(!state.pin_state);
        assert_eq!(
            state.pop_animation.borrow().direction,
            ToggleDirection::Backward
        );
    }
}

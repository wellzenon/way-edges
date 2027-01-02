mod draw;
mod preset;

use std::cell::UnsafeCell;
use std::rc::Rc;

use cairo::ImageSurface;
use calloop::channel::Sender;
use config::def::shared::KeyEventMap;
use draw::RingDrawer;
use interval_task::runner::Runner;
use wayland_client::protocol::{wl_output::WlOutput, wl_surface::WlSurface};

use config::def::widgets::boxed::ring::RingConfig;
use preset::RunnerResult;

use crate::mouse_state::MouseEvent;
use crate::wayland::app::{dispatch_widget_action, AppAction};
use crate::widgets::boxed::box_traits::BoxedWidget;
use crate::widgets::boxed::BoxTemporaryCtx;

#[derive(Debug)]
pub struct RingCtx {
    #[allow(dead_code)]
    runner: Runner<()>,
    current: Rc<UnsafeCell<RunnerResult>>,
    drawer: RingDrawer,
    event_map: KeyEventMap,
    action_sender: Sender<AppAction>,
    output: WlOutput,
    surface: WlSurface,
    unpin_parent_on_action: bool,
}

impl BoxedWidget for RingCtx {
    fn content(&mut self) -> ImageSurface {
        let current = unsafe { self.current.get().as_ref().unwrap() };
        self.drawer.draw(current)
    }
    fn on_mouse_event(&mut self, event: MouseEvent) -> bool {
        match event {
            MouseEvent::Enter(_) => {
                self.drawer
                    .animation
                    .borrow_mut()
                    .set_direction(crate::animation::ToggleDirection::Forward);
                true
            }
            MouseEvent::Leave => {
                self.drawer
                    .animation
                    .borrow_mut()
                    .set_direction(crate::animation::ToggleDirection::Backward);
                true
            }
            MouseEvent::Release(_, key) => {
                if let Some(action) = self.event_map.get_action(key) {
                    dispatch_widget_action(
                        &action,
                        &self.action_sender,
                        &self.output,
                        &self.surface,
                    );
                    if self.unpin_parent_on_action {
                        let _ = self
                            .action_sender
                            .send(AppAction::UnpinSurface(self.surface.clone()));
                    }
                }
                false
            }
            _ => false,
        }
    }
}

pub fn init_widget(box_temp_ctx: &mut BoxTemporaryCtx, mut conf: RingConfig) -> impl BoxedWidget {
    let drawer = RingDrawer::new(box_temp_ctx, &mut conf);

    // runner
    let current = Rc::new(UnsafeCell::new(RunnerResult::default()));
    let current_weak = Rc::downgrade(&current);
    let redraw_signal = box_temp_ctx.make_redraw_channel(move |_, msg| {
        let Some(current) = current_weak.upgrade() else {
            return;
        };
        unsafe { *current.get().as_mut().unwrap() = msg };
    });
    let mut runner = preset::parse_preset(conf.preset, redraw_signal);
    runner.start().unwrap();

    RingCtx {
        runner,
        current,
        drawer,
        event_map: conf.event_map,
        action_sender: box_temp_ctx.action_sender(),
        output: box_temp_ctx.output(),
        surface: box_temp_ctx.surface(),
        unpin_parent_on_action: box_temp_ctx.unpin_parent_on_action(),
    }
}

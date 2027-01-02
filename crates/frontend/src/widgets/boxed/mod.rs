pub mod box_traits;
pub mod grid;
pub mod router;
mod widgets;

use std::{cell::Cell, rc::Rc};

use calloop::channel::Sender;
use config::def::{shared::Curve, widgets::boxed::BoxedWidget as BoxedWidgetConf};
use smithay_client_toolkit::shell::WaylandSurface;
use wayland_client::protocol::{wl_output::WlOutput, wl_surface::WlSurface};

use crate::{
    animation::{AnimationList, ToggleAnimationRc},
    wayland::app::{App, AppAction, WidgetBuilder},
};

pub use box_traits::{
    BoxedWidget, BoxedWidgetCtx, BoxedWidgetCtxRc, BoxedWidgetCtxRcWeak, BoxedWidgetGrid,
};
pub use router::{BoxedWidgetRouter, RouteOutcome};

pub fn init_boxed_widget(window: &mut WidgetBuilder, widget: BoxedWidgetConf) -> BoxedWidgetCtxRc {
    let unpin_on_action = window.common_config.unpin_on.action;
    init_boxed_widget_with_options(window, widget, unpin_on_action)
}

pub fn init_boxed_widget_with_options(
    window: &mut WidgetBuilder,
    widget: BoxedWidgetConf,
    unpin_parent_on_action: bool,
) -> BoxedWidgetCtxRc {
    let mut box_temporary_ctx = BoxTemporaryCtx::new(window, unpin_parent_on_action);

    let boxed_widget_context = match widget {
        BoxedWidgetConf::Button(button_config) => {
            let w = widgets::button::init_widget(&mut box_temporary_ctx, button_config);
            box_temporary_ctx.to_boxed_widget_ctx(w)
        }
        BoxedWidgetConf::Text(text_config) => {
            let w = widgets::text::init_text(&mut box_temporary_ctx, text_config);
            box_temporary_ctx.to_boxed_widget_ctx(w)
        }
        BoxedWidgetConf::Ring(ring_config) => {
            let w = widgets::ring::init_widget(&mut box_temporary_ctx, ring_config);
            box_temporary_ctx.to_boxed_widget_ctx(w)
        }
        BoxedWidgetConf::Tray(tray_config) => {
            let w = widgets::tray::init_widget(&mut box_temporary_ctx, tray_config);
            box_temporary_ctx.to_boxed_widget_ctx(w)
        }
    };

    boxed_widget_context.make_rc()
}

pub(crate) struct BoxTemporaryCtx<'a, 'b> {
    builder: &'a mut WidgetBuilder<'b>,
    animation_list: AnimationList,
    has_update: Rc<Cell<bool>>,
    unpin_parent_on_action: bool,
}

impl<'a, 'b> BoxTemporaryCtx<'a, 'b> {
    fn new(builder: &'a mut WidgetBuilder<'b>, unpin_parent_on_action: bool) -> Self {
        Self {
            builder,
            animation_list: AnimationList::new(),
            has_update: Rc::new(Cell::new(true)),
            unpin_parent_on_action,
        }
    }

    pub(crate) fn action_sender(&self) -> Sender<AppAction> {
        self.builder.app.action_sender.clone()
    }

    pub(crate) fn output(&self) -> WlOutput {
        self.builder.output.clone()
    }

    pub(crate) fn surface(&self) -> WlSurface {
        self.builder.layer.wl_surface().clone()
    }

    pub(crate) fn unpin_parent_on_action(&self) -> bool {
        self.unpin_parent_on_action
    }

    pub(crate) fn new_animation(&mut self, time_cost: u64, curve: Curve) -> ToggleAnimationRc {
        self.animation_list.new_transition(time_cost, curve)
    }

    pub(crate) fn animation_list(&self) -> AnimationList {
        self.animation_list.clone()
    }

    fn redraw_essential(&self) -> impl Fn() + 'static {
        let has_update = Rc::downgrade(&self.has_update);
        move || {
            let Some(has_update) = has_update.upgrade() else {
                return;
            };
            has_update.set(true);
        }
    }

    pub(crate) fn make_redraw_channel<T: 'static>(
        &mut self,
        mut func: impl FnMut(&mut App, T) + 'static,
    ) -> calloop::channel::Sender<T> {
        let update = self.redraw_essential();
        self.builder.make_redraw_channel(move |app, msg| {
            func(app, msg);
            update();
        })
    }

    #[allow(dead_code)]
    pub(crate) fn make_redraw_ping_with_func(
        &mut self,
        mut func: impl FnMut(&mut App) + 'static,
    ) -> calloop::ping::Ping {
        let update = self.redraw_essential();
        self.builder.make_redraw_ping_with_func(move |app| {
            func(app);
            update();
        })
    }

    #[allow(dead_code)]
    pub(crate) fn make_redraw_ping(&mut self) -> calloop::ping::Ping {
        let update = self.redraw_essential();
        self.builder.make_redraw_ping_with_func(move |_| {
            update();
        })
    }

    #[allow(clippy::wrong_self_convention)]
    fn to_boxed_widget_ctx(self, ctx: impl BoxedWidget + 'static) -> BoxedWidgetCtx {
        self.builder.extend_animation_list(&self.animation_list);
        BoxedWidgetCtx::new(ctx, self.animation_list, self.has_update)
    }
}

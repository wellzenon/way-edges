mod draw;

use crate::{
    mouse_state::{MouseEvent, MouseStateData},
    wayland::app::{dispatch_widget_action, AppAction, WidgetBuilder},
};
use calloop::channel::Sender;
use config::def::{shared::KeyEventMap, widgets::button::BtnConfig};
use draw::DrawConfig;
use smithay_client_toolkit::shell::WaylandSurface;
use wayland_client::protocol::{wl_output::WlOutput, wl_surface::WlSurface};

use super::WidgetContext;

pub fn init_widget(
    builder: &mut WidgetBuilder,
    size: (i32, i32),
    mut btn_config: BtnConfig,
) -> impl WidgetContext {
    let edge = builder.common_config.edge;
    btn_config.size.calculate_relative(size, edge);

    BtnContext {
        draw_conf: DrawConfig::new(&btn_config, edge),
        pressing: false,
        event_map: btn_config.event_map,
        action_sender: builder.app.action_sender.clone(),
        output: builder.output.clone(),
        surface: builder.layer.wl_surface().clone(),
        unpin_on_action: builder.common_config.unpin_on.action,
    }
}

#[derive(Debug)]
pub struct BtnContext {
    draw_conf: DrawConfig,
    pressing: bool,
    event_map: KeyEventMap,
    action_sender: Sender<AppAction>,
    output: WlOutput,
    surface: WlSurface,
    unpin_on_action: bool,
}
impl WidgetContext for BtnContext {
    fn redraw(&mut self) -> cairo::ImageSurface {
        self.draw_conf.draw(self.pressing)
    }

    fn on_mouse_event(&mut self, data: &MouseStateData, event: MouseEvent) -> bool {
        if let MouseEvent::Release(_, k) = event {
            if let Some(action) = self.event_map.get_action(k) {
                dispatch_widget_action(&action, &self.action_sender, &self.output, &self.surface);
                if self.unpin_on_action {
                    let _ = self
                        .action_sender
                        .send(AppAction::UnpinSurface(self.surface.clone()));
                }
            }
        }

        let new_pressing_state = data.pressing.is_some();
        if new_pressing_state != self.pressing {
            self.pressing = new_pressing_state;
            true
        } else {
            false
        }
    }
}

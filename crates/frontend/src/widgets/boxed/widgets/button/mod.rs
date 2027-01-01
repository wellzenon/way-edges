mod draw;

use backend::icons::{ensure_icon_loaded, shared_icon_cache, IconKey, IconStatus};
use cairo::ImageSurface;
use calloop::channel::Sender;
use config::def::{shared::WidgetAction, widgets::boxed::button::BoxedButtonConfig};
use cosmic_text::SwashCache;
use wayland_client::protocol::{wl_output::WlOutput, wl_surface::WlSurface};

use crate::{
    animation::{ToggleAnimationRc, ToggleDirection},
    mouse_state::MouseEvent,
    wayland::app::{dispatch_widget_action, AppAction},
    widgets::{
        bgra_to_surface,
        boxed::{box_traits::BoxedWidget, BoxTemporaryCtx},
    },
};

const BTN_LEFT: u32 = 272;

fn is_glyph_icon(icon: &str) -> bool {
    let trimmed = icon.trim();
    if trimmed.is_empty()
        || trimmed.contains('/')
        || trimmed.ends_with(".svg")
        || trimmed.ends_with(".png")
        || trimmed.ends_with(".jpg")
        || trimmed.ends_with(".jpeg")
    {
        return false;
    }
    let count = trimmed.chars().count();
    count <= 4
        && trimmed
            .chars()
            .any(|c| !c.is_ascii_alphanumeric() && c != '-' && c != '_')
}

#[derive(Debug)]
pub struct BoxedButtonCtx {
    config: BoxedButtonConfig,
    hover_transition: ToggleAnimationRc,
    swash_cache: SwashCache,
    icon_key: Option<IconKey>,
    glyph_icon: Option<String>,
    icon_surface: Option<ImageSurface>,
    hovered: bool,
    pressed: bool,
    last_size: (f64, f64),
    action_sender: Sender<AppAction>,
    output: WlOutput,
    surface: WlSurface,
    close_parent_on_action: bool,
}

impl BoxedButtonCtx {
    fn sync_icon(&mut self) {
        if self.icon_surface.is_some() {
            return;
        }
        let Some(key) = &self.icon_key else {
            return;
        };
        let Ok(cache) = shared_icon_cache().read() else {
            return;
        };
        if let Some(IconStatus::Ready {
            pixels,
            width,
            height,
            ..
        }) = cache.get(key)
        {
            self.icon_surface = bgra_to_surface(pixels, *width, *height);
        }
    }

    fn contains(&self, pos: (f64, f64)) -> bool {
        pos.0 >= 0.0 && pos.1 >= 0.0 && pos.0 <= self.last_size.0 && pos.1 <= self.last_size.1
    }

    fn trigger_action(&self, key: u32) {
        let action = if key == BTN_LEFT {
            self.config
                .action
                .clone()
                .or_else(|| self.config.event_map.get_action(key))
        } else {
            self.config.event_map.get_action(key)
        };

        let Some(action) = action else {
            return;
        };
        dispatch_widget_action(&action, &self.action_sender, &self.output, &self.surface);

        let should_close = self
            .config
            .close_on_action
            .unwrap_or(self.close_parent_on_action);
        if should_close && !matches!(action, WidgetAction::CloseWidget(_)) {
            let _ = self
                .action_sender
                .send(AppAction::CloseSurface(self.surface.clone()));
        }
    }
}

impl BoxedWidget for BoxedButtonCtx {
    fn content(&mut self) -> ImageSurface {
        self.sync_icon();
        let hover_progress = self.hover_transition.borrow().progress_abs();
        let glyph = if self.icon_surface.is_none() {
            self.glyph_icon
                .as_deref()
                .or(self.config.icon_fallback.as_deref())
        } else {
            None
        };
        let (surf, size) = draw::draw_button(
            &self.config,
            self.icon_surface.as_ref(),
            glyph,
            hover_progress,
            self.pressed,
            &mut self.swash_cache,
        );
        self.last_size = size;
        surf
    }

    fn on_mouse_event(&mut self, event: MouseEvent) -> bool {
        match event {
            MouseEvent::Enter(_) => {
                if !self.hovered {
                    self.hovered = true;
                    self.hover_transition
                        .borrow_mut()
                        .set_direction(ToggleDirection::Forward);
                    return true;
                }
                false
            }
            MouseEvent::Leave => {
                let mut changed = false;
                if self.hovered {
                    self.hovered = false;
                    self.hover_transition
                        .borrow_mut()
                        .set_direction(ToggleDirection::Backward);
                    changed = true;
                }
                if self.pressed {
                    self.pressed = false;
                    changed = true;
                }
                changed
            }
            MouseEvent::Press(_, _) => {
                if !self.pressed {
                    self.pressed = true;
                    return true;
                }
                false
            }
            MouseEvent::Release(pos, key) => {
                let was_pressed = self.pressed;
                self.pressed = false;
                if was_pressed && self.contains(pos) {
                    self.trigger_action(key);
                }
                was_pressed
            }
            _ => false,
        }
    }
}

pub fn init_widget(
    box_temp_ctx: &mut BoxTemporaryCtx,
    config: BoxedButtonConfig,
) -> impl BoxedWidget {
    let hover_transition = box_temp_ctx.new_animation(
        config.hover_transition_duration,
        config.hover_animation_curve,
    );

    let mut icon_key = None;
    let mut glyph_icon = None;

    if let Some(icon) = config
        .icon
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        if is_glyph_icon(icon) {
            glyph_icon = Some(icon.to_string());
        } else if config.icon_size > 0.0 {
            let key = IconKey {
                app_id: icon.to_string(),
                size: config.icon_size.round().max(1.0) as u32,
                theme: config.icon_theme.clone(),
                fallback: config.icon_fallback.clone(),
            };
            let ping = box_temp_ctx.make_redraw_ping();
            ensure_icon_loaded(shared_icon_cache(), key.clone(), move |_| {
                ping.ping();
            });
            icon_key = Some(key);
        }
    }

    let action_sender = box_temp_ctx.action_sender();
    let output = box_temp_ctx.output();
    let surface = box_temp_ctx.surface();
    let close_parent_on_action = box_temp_ctx.close_parent_on_action();

    BoxedButtonCtx {
        config,
        hover_transition,
        swash_cache: SwashCache::new(),
        icon_key,
        glyph_icon,
        icon_surface: None,
        hovered: false,
        pressed: false,
        last_size: (0.0, 0.0),
        action_sender,
        output,
        surface,
        close_parent_on_action,
    }
}

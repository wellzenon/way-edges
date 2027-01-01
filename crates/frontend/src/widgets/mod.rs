use cairo::ImageSurface;

use crate::{
    mouse_state::{MouseEvent, MouseStateData},
    wayland::keyboard::{KeyboardInputEvent, KeyboardOutcome},
};

pub mod app_menu;
pub mod boxed;
pub mod button;
pub mod dock;
pub mod render;
pub mod slide;
pub mod workspace;
pub mod wrapbox;

pub use render::bgra_to_surface;

pub trait WidgetContext: std::fmt::Debug {
    fn redraw(&mut self) -> ImageSurface;
    fn on_mouse_event(&mut self, data: &MouseStateData, event: MouseEvent) -> bool;
    fn on_keyboard_event(&mut self, _event: &KeyboardInputEvent) -> KeyboardOutcome {
        KeyboardOutcome::default()
    }
    fn on_keyboard_focus(&mut self, _focused: bool) -> bool {
        false
    }
    fn on_drawer_state_change(&mut self, _open: bool) -> bool {
        false
    }
    /// Called when a `trigger_on_hover == false` drawer finishes its close
    /// animation (`progress <= 0.0 && !is_drawer_open`). Returns `true` if
    /// the widget needs a redraw on next open (e.g. search was cleared).
    fn on_hidden(&mut self) -> bool {
        false
    }
}

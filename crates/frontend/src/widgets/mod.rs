use cairo::{Format, ImageSurface};

use crate::{
    mouse_state::{MouseEvent, MouseStateData},
    wayland::keyboard::{KeyboardInputEvent, KeyboardOutcome},
};

pub mod app_menu;
pub mod boxed;
pub mod button;
pub mod dock;
pub mod slide;
pub mod workspace;
pub mod wrapbox;

pub fn bgra_to_surface(pixels: &[u8], width: i32, height: i32) -> Option<ImageSurface> {
    if width <= 0 || height <= 0 {
        return None;
    }
    let mut surface = ImageSurface::create(Format::ARgb32, width, height).ok()?;
    let stride = surface.stride() as usize;
    let w_bytes = (width as usize) * 4;
    if pixels.len() < w_bytes * (height as usize) {
        return None;
    }
    {
        let mut data = surface.data().ok()?;
        for (dest_row, src_row) in data
            .chunks_exact_mut(stride)
            .zip(pixels.chunks_exact(w_bytes))
        {
            dest_row[..w_bytes].copy_from_slice(src_row);
        }
    }
    surface.mark_dirty();
    Some(surface)
}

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
}

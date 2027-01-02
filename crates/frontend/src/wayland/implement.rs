use smithay_client_toolkit::{
    compositor::{CompositorHandler, SurfaceData as SctkSurfaceData},
    delegate_compositor, delegate_keyboard, delegate_layer, delegate_output, delegate_pointer,
    delegate_registry, delegate_seat, delegate_shm, delegate_simple,
    output::{OutputHandler, OutputState},
    reexports::protocols::wp::{
        fractional_scale::v1::client::{
            wp_fractional_scale_manager_v1::WpFractionalScaleManagerV1,
            wp_fractional_scale_v1::{self, WpFractionalScaleV1},
        },
        viewporter::client::{wp_viewport::WpViewport, wp_viewporter::WpViewporter},
    },
    registry::{ProvidesRegistryState, RegistryState},
    registry_handlers,
    seat::{
        keyboard::{KeyEvent, KeyboardHandler, Keysym, Modifiers, RawModifiers},
        pointer::{PointerEvent, PointerHandler},
        Capability, SeatHandler, SeatState,
    },
    shell::{
        wlr_layer::{LayerShellHandler, LayerSurface, LayerSurfaceConfigure},
        WaylandSurface,
    },
    shm::{Shm, ShmHandler},
};
use wayland_client::{
    delegate_noop,
    protocol::{
        wl_keyboard, wl_output, wl_pointer, wl_seat,
        wl_surface::{self, WlSurface},
    },
    Connection, QueueHandle,
};

use super::{
    app::{App, SurfaceData},
    keyboard::KeyboardInputEvent,
};

impl CompositorHandler for App {
    fn scale_factor_changed(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        surface: &wl_surface::WlSurface,
        new_factor: i32,
    ) {
        log::debug!("scale factor changes");
        let data = SurfaceData::from_wl(surface);
        if let Some(w) = data.get_widget() {
            let mut w = w.lock().unwrap();
            w.update_normal(new_factor as u32, self);
        }
    }

    fn transform_changed(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _surface: &wl_surface::WlSurface,
        _new_transform: wl_output::Transform,
    ) {
        // Not needed for this example.
    }

    fn frame(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _surface: &wl_surface::WlSurface,
        _time: u32,
    ) {
        let Some(widget) = SurfaceData::from_wl(_surface).get_widget() else {
            return;
        };
        widget.lock().unwrap().on_frame_callback(self);
    }

    fn surface_enter(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _surface: &wl_surface::WlSurface,
        _output: &wl_output::WlOutput,
    ) {
        // Not needed for this example.
    }

    fn surface_leave(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _surface: &wl_surface::WlSurface,
        _output: &wl_output::WlOutput,
    ) {
        // Not needed for this example.
    }
}

impl OutputHandler for App {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.output_state
    }

    fn new_output(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _output: wl_output::WlOutput,
    ) {
        if !self.first_time_initialized {
            return;
        }
        log::info!("new output detected");
        self.reload();
    }

    fn update_output(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _output: wl_output::WlOutput,
    ) {
        if !self.first_time_initialized {
            return;
        }
        log::info!("output updated");
        self.reload();
    }

    fn output_destroyed(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _output: wl_output::WlOutput,
    ) {
        if !self.first_time_initialized {
            return;
        }
        log::info!("output destroyed");
        self.reload();
    }
}

impl LayerShellHandler for App {
    fn closed(&mut self, _conn: &Connection, _qh: &QueueHandle<Self>, _layer: &LayerSurface) {
        log::debug!("Close event from layer surface: {_layer:?}");
        if let Some(widget) = SurfaceData::from_wl(_layer.wl_surface()).get_widget() {
            widget.lock().unwrap().configured = false;
        }
    }

    fn configure(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        layer: &LayerSurface,
        _configure: LayerSurfaceConfigure,
        _serial: u32,
    ) {
        log::debug!("configure layer");
        let Some(layer) = SurfaceData::from_wl(layer.wl_surface()).get_widget() else {
            return;
        };

        // Initiate the first draw.
        let mut layer = layer.lock().unwrap();
        if !layer.configured {
            layer.configured = true;
            layer.draw(self);
        }
    }
}

impl SeatHandler for App {
    fn seat_state(&mut self) -> &mut SeatState {
        &mut self.seat_state
    }

    fn new_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat) {}

    fn new_capability(
        &mut self,
        _conn: &Connection,
        qh: &QueueHandle<Self>,
        seat: wl_seat::WlSeat,
        capability: Capability,
    ) {
        // mouse
        if capability == Capability::Pointer && self.pointer.is_none() {
            log::info!("got pointer capability");

            match self.seat_state.get_pointer(qh, &seat) {
                Ok(pointer) => self.pointer = Some(pointer),
                Err(e) => log::error!("Failed to create pointer: {e}"),
            }
        }
        // keyboard
        if capability == Capability::Keyboard && self.keyboard.is_none() {
            log::info!("got keyboard capability");

            match self.seat_state.get_keyboard_with_repeat(
                qh,
                &seat,
                None,
                self.event_loop_handle.clone(),
                Box::new(|app, _wl_kbd, event| {
                    app.dispatch_keyboard_event(event, true);
                }),
            ) {
                Ok(keyboard) => self.keyboard = Some(keyboard),
                Err(e) => log::error!("Failed to create keyboard: {e}"),
            }
        }
    }

    fn remove_capability(
        &mut self,
        _conn: &Connection,
        _: &QueueHandle<Self>,
        _: wl_seat::WlSeat,
        capability: Capability,
    ) {
        // mouse
        if capability == Capability::Pointer {
            if let Some(pointer) = self.pointer.take() {
                log::warn!("remove pointer capability");
                pointer.release();
            }
        }
        // keyboard
        if capability == Capability::Keyboard {
            if let Some(keyboard) = self.keyboard.take() {
                log::warn!("remove keyboard capability");
                self.keyboard_focus = None;
                keyboard.release();
            }
        }
    }

    fn remove_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat) {}
}

impl PointerHandler for App {
    fn pointer_frame(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _pointer: &wl_pointer::WlPointer,
        events: &[PointerEvent],
    ) {
        // as for keys: [https://github.com/torvalds/linux/blob/fda5e3f284002ea55dac1c98c1498d6dd684046e/include/uapi/linux/input-event-codes.h#L355]
        for event in events {
            if self.show_mouse_key {
                use smithay_client_toolkit::seat::pointer::PointerEventKind::*;
                match event.kind {
                    Press {
                        time: _,
                        button,
                        serial: _,
                    }
                    | Release {
                        time: _,
                        button,
                        serial: _,
                    } => {
                        println!("MOUSE DEBUG KEY PRESSED OR RELEASED: {button}");
                    }
                    _ => {}
                }
            }
            let Some(w) = SurfaceData::from_wl(&event.surface).get_widget() else {
                continue;
            };
            w.lock().unwrap().on_mouse_event(self, event);
        }
    }
}

impl wayland_client::Dispatch<WpFractionalScaleV1, WlSurface> for App {
    fn event(
        app: &mut App,
        _: &WpFractionalScaleV1,
        event: wp_fractional_scale_v1::Event,
        surface: &WlSurface,
        _: &wayland_client::Connection,
        _qh: &QueueHandle<App>,
    ) {
        if let wp_fractional_scale_v1::Event::PreferredScale { scale } = event {
            let Some(w) = SurfaceData::from_wl(surface).get_widget() else {
                return;
            };
            w.lock().unwrap().update_fraction(scale, app);
        }
    }
}

impl ShmHandler for App {
    fn shm_state(&mut self) -> &mut Shm {
        &mut self.shm
    }
}

impl ProvidesRegistryState for App {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.registry_state
    }
    registry_handlers![OutputState, SeatState];
}

impl KeyboardHandler for App {
    fn enter(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _keyboard: &wl_keyboard::WlKeyboard,
        surface: &WlSurface,
        _serial: u32,
        _raw: &[u32],
        _keysyms: &[Keysym],
    ) {
        self.keyboard_focus = Some(surface.clone());
        if let Some(w) = SurfaceData::from_wl(surface).get_widget() {
            if let Ok(mut wg) = w.lock() {
                wg.on_keyboard_focus(self, true);
            }
        }
    }

    fn leave(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _keyboard: &wl_keyboard::WlKeyboard,
        surface: &WlSurface,
        _serial: u32,
    ) {
        if self.keyboard_focus.as_ref() == Some(surface) {
            self.keyboard_focus = None;
        }
        if let Some(w) = SurfaceData::from_wl(surface).get_widget() {
            if let Ok(mut wg) = w.lock() {
                wg.on_keyboard_focus(self, false);
            }
        }
    }

    fn press_key(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _keyboard: &wl_keyboard::WlKeyboard,
        _serial: u32,
        event: KeyEvent,
    ) {
        self.dispatch_keyboard_event(event, false);
    }

    fn repeat_key(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _keyboard: &wl_keyboard::WlKeyboard,
        _serial: u32,
        event: KeyEvent,
    ) {
        self.dispatch_keyboard_event(event, true);
    }

    fn release_key(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _keyboard: &wl_keyboard::WlKeyboard,
        _serial: u32,
        _event: KeyEvent,
    ) {
    }

    fn update_modifiers(
        &mut self,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
        _keyboard: &wl_keyboard::WlKeyboard,
        _serial: u32,
        modifiers: Modifiers,
        _raw_modifiers: RawModifiers,
        _layout: u32,
    ) {
        self.keyboard_modifiers = modifiers;
    }
}

impl App {
    pub(crate) fn dispatch_keyboard_event(&mut self, event: KeyEvent, repeat: bool) {
        let Some(surface) = self.keyboard_focus.clone() else {
            return;
        };
        let Some(w) = SurfaceData::from_wl(&surface).get_widget() else {
            return;
        };
        let input = KeyboardInputEvent {
            keysym: event.keysym,
            utf8: event.utf8,
            modifiers: self.keyboard_modifiers,
            repeat,
        };
        if let Ok(mut wg) = w.lock() {
            wg.on_keyboard_event(self, input);
        };
    }
}

delegate_compositor!(App, surface: [SctkSurfaceData, SurfaceData]);
delegate_output!(App);
delegate_shm!(App);
delegate_layer!(App);
delegate_registry!(App);
delegate_simple!(App, WpFractionalScaleManagerV1, 1);
delegate_simple!(App, WpViewporter, 1);
delegate_noop!(App: WpViewport);

delegate_seat!(App);
delegate_pointer!(App);
delegate_keyboard!(App);

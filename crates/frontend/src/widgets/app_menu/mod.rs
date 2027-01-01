mod draw;
pub mod layout;

use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::rc::Rc;
use std::sync::Arc;

use backend::apps::{
    filter_and_rank, launch_app, subscribe_app_catalog, AppCatalogHandler, AppEntry,
};
use backend::icons::{ensure_icon_loaded, shared_icon_cache, IconKey, IconStatus};
use cairo::ImageSurface;
use calloop::channel::Sender;
use calloop::ping::Ping;
use config::def::widgets::app_menu::AppMenuConfig;
use smithay_client_toolkit::seat::keyboard::Keysym;
use smithay_client_toolkit::shell::WaylandSurface;
use wayland_client::protocol::wl_surface::WlSurface;

use crate::mouse_state::{MouseEvent, MouseStateData};
use crate::wayland::app::{AppAction, WidgetBuilder};
use crate::wayland::keyboard::{KeyboardInputEvent, KeyboardOutcome};
use crate::widgets::render::{bgra_to_surface, with_render_context, FrameBuffers};
use crate::widgets::WidgetContext;

use layout::AppMenuLayout;

const BTN_LEFT: u32 = 272;

#[derive(Debug)]
pub(super) enum CachedIcon {
    Ready(ImageSurface),
    NotFound,
}

#[derive(Debug)]
pub(super) struct IconSurfaceLru {
    entries: HashMap<Arc<str>, CachedIcon>,
    order: VecDeque<Arc<str>>,
    capacity: usize,
}

impl IconSurfaceLru {
    fn new(capacity: usize) -> Self {
        Self {
            entries: HashMap::new(),
            order: VecDeque::new(),
            capacity: capacity.max(1),
        }
    }

    pub(super) fn get(&self, key: &str) -> Option<&CachedIcon> {
        self.entries.get(key)
    }

    fn contains(&self, key: &str) -> bool {
        self.entries.contains_key(key)
    }

    fn insert(&mut self, key: Arc<str>, value: CachedIcon) {
        if self.entries.contains_key(key.as_ref()) {
            self.entries.insert(key, value);
            return;
        }
        while self.order.len() >= self.capacity {
            if let Some(oldest) = self.order.pop_front() {
                self.entries.remove(oldest.as_ref());
            } else {
                break;
            }
        }
        self.order.push_back(Arc::clone(&key));
        self.entries.insert(key, value);
    }
}

#[derive(Debug, Default)]
struct CatalogState {
    entries: Arc<Vec<AppEntry>>,
    dirty: bool,
}

#[derive(Debug)]
pub struct AppMenuCtx {
    config: AppMenuConfig,
    layout: AppMenuLayout,
    catalog_state: Rc<RefCell<CatalogState>>,
    _catalog_handler: AppCatalogHandler,
    filtered: Vec<usize>,
    query: String,
    selected: usize,
    hovered: Option<usize>,
    pressed_item: Option<usize>,
    scroll_offset: f64,
    keyboard_focused: bool,
    frames: FrameBuffers,
    text_cache: draw::TextCache,
    icon_surfaces: IconSurfaceLru,
    icons_dirty: bool,
    pending_icons: bool,
    icon_ping: Ping,
    action_sender: Sender<AppAction>,
    surface: WlSurface,
}

impl AppMenuCtx {
    fn sync_catalog(&mut self) {
        let mut state = self.catalog_state.borrow_mut();
        if std::mem::take(&mut state.dirty) {
            let entries = Arc::clone(&state.entries);
            drop(state);
            self.recompute_filter(&entries);
        }
    }

    fn recompute_filter(&mut self, entries: &[AppEntry]) {
        self.filtered = filter_and_rank(entries, &self.query);
        self.selected = 0;
        self.scroll_offset = 0.0;
        self.hovered = None;
        self.pressed_item = None;
        self.icons_dirty = true;
    }

    fn ensure_visible_icons(&mut self, entries: &[AppEntry]) {
        if self.config.icon_size <= 0.0 || self.filtered.is_empty() {
            self.icons_dirty = false;
            self.pending_icons = false;
            return;
        }
        if !self.icons_dirty && !self.pending_icons {
            return;
        }
        self.icons_dirty = false;

        let (first_row, last_row) = self
            .layout
            .visible_row_range(self.filtered.len(), self.scroll_offset);
        let prefetch_end = (last_row + 1).min(self.layout.total_rows(self.filtered.len()));
        let start_idx = first_row * self.layout.columns;
        let end_idx = (prefetch_end * self.layout.columns).min(self.filtered.len());

        let cache = shared_icon_cache();
        let Ok(read_guard) = cache.read() else {
            return;
        };
        let icon_size = self.config.icon_size.round().max(1.0) as u32;
        let mut to_load = Vec::new();
        let mut still_pending = false;

        for &entry_idx in &self.filtered[start_idx..end_idx] {
            let entry = &entries[entry_idx];
            if self.icon_surfaces.contains(entry.icon_key.as_ref()) {
                continue;
            }
            let key = IconKey::icon_name(
                entry.icon_key.to_string(),
                icon_size,
                self.config.icon_theme.clone(),
                self.config.icon_fallback.clone(),
            );
            match read_guard.get(&key) {
                Some(IconStatus::Ready {
                    pixels,
                    width,
                    height,
                    ..
                }) => {
                    if let Some(surf) = bgra_to_surface(pixels, *width, *height) {
                        self.icon_surfaces
                            .insert(Arc::clone(&entry.icon_key), CachedIcon::Ready(surf));
                    } else {
                        self.icon_surfaces
                            .insert(Arc::clone(&entry.icon_key), CachedIcon::NotFound);
                    }
                }
                Some(IconStatus::NotFound) => {
                    self.icon_surfaces
                        .insert(Arc::clone(&entry.icon_key), CachedIcon::NotFound);
                }
                Some(IconStatus::Loading(_)) => {
                    still_pending = true;
                }
                None => {
                    still_pending = true;
                    to_load.push(key);
                }
            }
        }
        drop(read_guard);

        self.pending_icons = still_pending;
        for key in to_load {
            let ping = self.icon_ping.clone();
            ensure_icon_loaded(cache, key, move |_| {
                ping.ping();
            });
        }
    }

    fn launch_selected(&mut self, idx: usize) -> bool {
        let state = self.catalog_state.borrow();
        let Some(&entry_idx) = self.filtered.get(idx) else {
            return false;
        };
        let Some(entry) = state.entries.get(entry_idx) else {
            return false;
        };
        launch_app(entry, self.config.terminal.as_deref());
        if self.config.close_on_launch {
            let _ = self
                .action_sender
                .send(AppAction::CloseSurface(self.surface.clone()));
        }
        true
    }
}

impl WidgetContext for AppMenuCtx {
    fn redraw(&mut self) -> ImageSurface {
        self.sync_catalog();
        let entries = Arc::clone(&self.catalog_state.borrow().entries);
        self.ensure_visible_icons(&entries);

        let width = self.layout.total_width.ceil().max(1.0) as i32;
        let height = self.layout.total_height.ceil().max(1.0) as i32;
        let surface = self.frames.next(width, height);

        with_render_context(|fonts, swash, glyphs| {
            draw::paint(
                &surface,
                &self.layout,
                &self.config,
                &entries,
                &self.filtered,
                &self.query,
                self.keyboard_focused,
                self.selected,
                self.hovered,
                self.scroll_offset,
                &self.icon_surfaces,
                fonts,
                swash,
                glyphs,
                &mut self.text_cache,
            );
        });
        surface
    }

    fn on_mouse_event(&mut self, _data: &MouseStateData, event: MouseEvent) -> bool {
        self.sync_catalog();
        match event {
            MouseEvent::Enter((x, y)) | MouseEvent::Motion((x, y)) => {
                let next = self
                    .layout
                    .hit_test_item(x, y, self.filtered.len(), self.scroll_offset);
                if next != self.hovered {
                    self.hovered = next;
                    true
                } else {
                    false
                }
            }
            MouseEvent::Leave => {
                self.hovered.take().is_some() || self.pressed_item.take().is_some()
            }
            MouseEvent::Press((x, y), key) if key == BTN_LEFT => {
                self.pressed_item =
                    self.layout
                        .hit_test_item(x, y, self.filtered.len(), self.scroll_offset);
                if let Some(idx) = self.pressed_item {
                    self.selected = idx;
                    return true;
                }
                false
            }
            MouseEvent::Release((x, y), key) if key == BTN_LEFT => {
                let pressed = self.pressed_item.take();
                let hit = self
                    .layout
                    .hit_test_item(x, y, self.filtered.len(), self.scroll_offset);
                if let (Some(p), Some(h)) = (pressed, hit) {
                    if p == h {
                        return self.launch_selected(h);
                    }
                }
                false
            }
            MouseEvent::Scroll(_, v) => {
                let max_scroll = self.layout.max_scroll(self.filtered.len());
                if max_scroll <= 0.0 {
                    return false;
                }
                let delta = if v.discrete != 0 {
                    (v.discrete as f64) * self.config.scroll_step
                } else if v.absolute.abs() > 0.1 {
                    v.absolute
                } else {
                    return false;
                };
                let next = (self.scroll_offset + delta).clamp(0.0, max_scroll);
                if (next - self.scroll_offset).abs() > 0.1 {
                    self.scroll_offset = next;
                    self.icons_dirty = true;
                    true
                } else {
                    false
                }
            }
            _ => false,
        }
    }

    fn on_keyboard_event(&mut self, event: &KeyboardInputEvent) -> KeyboardOutcome {
        self.sync_catalog();
        match event.keysym {
            Keysym::Escape => KeyboardOutcome {
                redraw: false,
                consumed: true,
                close_drawer: true,
            },
            Keysym::Return | Keysym::KP_Enter => {
                let launched = self.launch_selected(self.selected);
                KeyboardOutcome {
                    redraw: launched,
                    consumed: true,
                    close_drawer: false,
                }
            }
            Keysym::Left | Keysym::ISO_Left_Tab => {
                self.selected = self
                    .layout
                    .navigate(self.selected, self.filtered.len(), -1, 0);
                let next_scroll = self.layout.ensure_visible(
                    self.selected,
                    self.filtered.len(),
                    self.scroll_offset,
                );
                if (next_scroll - self.scroll_offset).abs() > 0.1 {
                    self.scroll_offset = next_scroll;
                    self.icons_dirty = true;
                }
                KeyboardOutcome {
                    redraw: true,
                    consumed: true,
                    close_drawer: false,
                }
            }
            Keysym::Right | Keysym::Tab => {
                self.selected = self
                    .layout
                    .navigate(self.selected, self.filtered.len(), 1, 0);
                let next_scroll = self.layout.ensure_visible(
                    self.selected,
                    self.filtered.len(),
                    self.scroll_offset,
                );
                if (next_scroll - self.scroll_offset).abs() > 0.1 {
                    self.scroll_offset = next_scroll;
                    self.icons_dirty = true;
                }
                KeyboardOutcome {
                    redraw: true,
                    consumed: true,
                    close_drawer: false,
                }
            }
            Keysym::Up => {
                self.selected = self
                    .layout
                    .navigate(self.selected, self.filtered.len(), 0, -1);
                let next_scroll = self.layout.ensure_visible(
                    self.selected,
                    self.filtered.len(),
                    self.scroll_offset,
                );
                if (next_scroll - self.scroll_offset).abs() > 0.1 {
                    self.scroll_offset = next_scroll;
                    self.icons_dirty = true;
                }
                KeyboardOutcome {
                    redraw: true,
                    consumed: true,
                    close_drawer: false,
                }
            }
            Keysym::Down => {
                self.selected = self
                    .layout
                    .navigate(self.selected, self.filtered.len(), 0, 1);
                let next_scroll = self.layout.ensure_visible(
                    self.selected,
                    self.filtered.len(),
                    self.scroll_offset,
                );
                if (next_scroll - self.scroll_offset).abs() > 0.1 {
                    self.scroll_offset = next_scroll;
                    self.icons_dirty = true;
                }
                KeyboardOutcome {
                    redraw: true,
                    consumed: true,
                    close_drawer: false,
                }
            }
            Keysym::BackSpace => {
                if self.query.is_empty() {
                    return KeyboardOutcome {
                        redraw: false,
                        consumed: true,
                        close_drawer: false,
                    };
                }
                if event.modifiers.ctrl {
                    let trimmed = self.query.trim_end();
                    let cut = trimmed
                        .rfind(char::is_whitespace)
                        .map(|i| i + 1)
                        .unwrap_or(0);
                    self.query.truncate(cut);
                } else {
                    self.query.pop();
                }
                let entries = Arc::clone(&self.catalog_state.borrow().entries);
                self.recompute_filter(&entries);
                KeyboardOutcome {
                    redraw: true,
                    consumed: true,
                    close_drawer: false,
                }
            }
            Keysym::u if event.modifiers.ctrl => {
                if !self.query.is_empty() {
                    self.query.clear();
                    let entries = Arc::clone(&self.catalog_state.borrow().entries);
                    self.recompute_filter(&entries);
                    return KeyboardOutcome {
                        redraw: true,
                        consumed: true,
                        close_drawer: false,
                    };
                }
                KeyboardOutcome {
                    redraw: false,
                    consumed: true,
                    close_drawer: false,
                }
            }
            Keysym::w if event.modifiers.ctrl => {
                if !self.query.is_empty() {
                    let trimmed = self.query.trim_end();
                    let cut = trimmed
                        .rfind(char::is_whitespace)
                        .map(|i| i + 1)
                        .unwrap_or(0);
                    self.query.truncate(cut);
                    let entries = Arc::clone(&self.catalog_state.borrow().entries);
                    self.recompute_filter(&entries);
                    return KeyboardOutcome {
                        redraw: true,
                        consumed: true,
                        close_drawer: false,
                    };
                }
                KeyboardOutcome {
                    redraw: false,
                    consumed: true,
                    close_drawer: false,
                }
            }
            _ => {
                if !event.modifiers.ctrl && !event.modifiers.alt && !event.modifiers.logo {
                    if let Some(text) = &event.utf8 {
                        let filtered_chars: String =
                            text.chars().filter(|c| !c.is_control()).collect();
                        if !filtered_chars.is_empty() {
                            self.query.push_str(&filtered_chars);
                            let entries = Arc::clone(&self.catalog_state.borrow().entries);
                            self.recompute_filter(&entries);
                            return KeyboardOutcome {
                                redraw: true,
                                consumed: true,
                                close_drawer: false,
                            };
                        }
                    }
                }
                KeyboardOutcome::default()
            }
        }
    }

    fn on_keyboard_focus(&mut self, focused: bool) -> bool {
        if self.keyboard_focused != focused {
            self.keyboard_focused = focused;
            true
        } else {
            false
        }
    }

    fn on_drawer_state_change(&mut self, open: bool) -> bool {
        if !open {
            let changed = self.hovered.take().is_some() || self.pressed_item.take().is_some();
            return changed;
        }
        false
    }

    fn on_hidden(&mut self) -> bool {
        // Release the 2 redundant double-buffer surfaces while keeping `Widget::buffer`
        // and the warm icon LRU intact for instant slide-in on next open.
        self.frames.clear();

        let mut needs_redraw = false;
        if self.config.clear_search_on_close && !self.query.is_empty() {
            self.query.clear();
            let entries = Arc::clone(&self.catalog_state.borrow().entries);
            self.recompute_filter(&entries);
            needs_redraw = true;
        } else if self.scroll_offset != 0.0 || self.selected != 0 {
            self.scroll_offset = 0.0;
            self.selected = 0;
            self.icons_dirty = true;
            needs_redraw = true;
        }
        needs_redraw
    }
}

pub fn init_widget(builder: &mut WidgetBuilder, config: AppMenuConfig) -> impl WidgetContext {
    let layout = AppMenuLayout::compute(&config);
    let visible_rows =
        (layout.grid_viewport.height() / layout.row_stride().max(1.0)).ceil() as usize;
    let icon_lru_cap = (layout.columns * (visible_rows + 3)).max(48);

    let catalog_state = Rc::new(RefCell::new(CatalogState::default()));
    let catalog_weak = Rc::downgrade(&catalog_state);

    let sender = builder.make_redraw_channel(move |_app, entries: Arc<Vec<AppEntry>>| {
        if let Some(state) = catalog_weak.upgrade() {
            let mut st = state.borrow_mut();
            st.entries = entries;
            st.dirty = true;
        }
    });
    let catalog_handler = subscribe_app_catalog(sender);
    let icon_ping = builder.make_redraw_ping();

    AppMenuCtx {
        config,
        layout,
        catalog_state,
        _catalog_handler: catalog_handler,
        filtered: Vec::new(),
        query: String::new(),
        selected: 0,
        hovered: None,
        pressed_item: None,
        scroll_offset: 0.0,
        keyboard_focused: false,
        frames: FrameBuffers::default(),
        text_cache: draw::TextCache::default(),
        icon_surfaces: IconSurfaceLru::new(icon_lru_cap),
        icons_dirty: true,
        pending_icons: false,
        icon_ping,
        action_sender: builder.app.action_sender.clone(),
        surface: builder.layer.wl_surface().clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icon_surface_lru_bounds_capacity_and_caches_not_found() {
        let mut lru = IconSurfaceLru::new(2);
        lru.insert(Arc::from("a"), CachedIcon::NotFound);
        lru.insert(Arc::from("b"), CachedIcon::NotFound);
        lru.insert(Arc::from("c"), CachedIcon::NotFound);
        assert!(!lru.contains("a"));
        assert!(matches!(lru.get("b"), Some(CachedIcon::NotFound)));
        assert!(matches!(lru.get("c"), Some(CachedIcon::NotFound)));
    }
}

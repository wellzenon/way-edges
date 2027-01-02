mod drag;
pub mod draw;
mod focus;
mod hover;
pub mod layout;

use crate::animation::ToggleAnimationRc;
use crate::mouse_state::{MouseEvent, MouseStateData};
use crate::wayland::app::WidgetBuilder;
use crate::widgets::boxed::{init_boxed_widget, BoxedWidgetCtxRc, BoxedWidgetRouter};
use crate::widgets::render::{bgra_to_surface, with_render_context, FrameBuffers, GlyphCache};
use backend::dock::icons::{IconKey, IconStatus};
use backend::dock::{DockCB, DockData, DockHandler};
use cairo::ImageSurface;
use config::def::widgets::dock::{DockConfig, ScrollAction, ShowTitles};
use cosmic_text::{FontSystem, SwashCache};
use smithay_client_toolkit::output::OutputInfo;
use smithay_client_toolkit::seat::pointer::{BTN_LEFT, BTN_MIDDLE};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use super::WidgetContext;
use layout::{DockLayout, DockWidgetSizes, Transition, WidgetSectionKind, WidthCache};

#[derive(Debug, Default)]
struct DockState {
    data: Arc<DockData>,
    layout_dirty: bool,
    titles_dirty: bool,
    icons_dirty: bool,
}

impl DockState {
    fn receive(&mut self, next: Arc<DockData>) {
        if Arc::ptr_eq(&self.data, &next) {
            self.icons_dirty = true;
            return;
        }
        let same_items = self.data.windows.len() == next.windows.len()
            && self.data.windows.iter().zip(&next.windows).all(|(a, b)| {
                a.id == b.id && a.workspace_id == b.workspace_id && a.app_id == b.app_id
            });
        self.icons_dirty |= !same_items;
        self.layout_dirty |= !same_items
            || self.data.workspaces != next.workspaces
            || self
                .data
                .windows
                .iter()
                .zip(&next.windows)
                .any(|(a, b)| a.is_focused != b.is_focused);
        self.titles_dirty = !self.layout_dirty;
        self.data = next;
    }
}

#[derive(Debug, Default)]
struct WidgetSizeCache {
    start: Vec<(f64, f64)>,
    end: Vec<(f64, f64)>,
}

impl WidgetSizeCache {
    fn new(start_len: usize, end_len: usize) -> Self {
        Self {
            start: vec![(0.0, 0.0); start_len],
            end: vec![(0.0, 0.0); end_len],
        }
    }

    fn differs(&self, start: &[(f64, f64)], end: &[(f64, f64)]) -> bool {
        self.start.as_slice() != start || self.end.as_slice() != end
    }

    fn update(&mut self, start: &[(f64, f64)], end: &[(f64, f64)]) {
        self.start.clear();
        self.start.extend_from_slice(start);
        self.end.clear();
        self.end.extend_from_slice(end);
    }
}

#[derive(Debug)]
pub struct DockCtx {
    pub config: DockConfig,
    pub last_layout: DockLayout,
    transition: Option<Transition>,
    widths: WidthCache,
    frames: FrameBuffers,
    text_cache: draw::TextCache,
    layout_transition: ToggleAnimationRc,
    hover_transition: ToggleAnimationRc,
    hover: hover::HoverState,
    drag: drag::DragState,
    pub icon_surface_cache: HashMap<IconKey, ImageSurface>,
    dock_data: Rc<RefCell<DockState>>,
    pub handler: DockHandler,
    pub is_vertical: bool,
    focus_requests: focus::FocusRequests,
    pointer_position: Option<(f64, f64)>,
    output_logical_width: f64,
    last_scroll: Option<Instant>,
    last_click: Option<(u64, Instant)>,
    start_widgets: Vec<BoxedWidgetCtxRc>,
    end_widgets: Vec<BoxedWidgetCtxRc>,
    widget_router: BoxedWidgetRouter,
    last_widget_sizes: WidgetSizeCache,
}

/// Maximum delay between two clicks on the same window to count as a double click.
const DOUBLE_CLICK_MS: u128 = 400;

fn register_double_click(last_click: &mut Option<(u64, Instant)>, id: u64, now: Instant) -> bool {
    let is_double_click = last_click.is_some_and(|(last_id, at)| {
        last_id == id && now.duration_since(at).as_millis() < DOUBLE_CLICK_MS
    });
    if is_double_click {
        *last_click = None;
    } else {
        *last_click = Some((id, now));
    }
    is_double_click
}

/// Returns `true` when enough time elapsed since the last scroll-triggered action.
fn scroll_cooldown_elapsed(
    last_scroll: &mut Option<Instant>,
    cooldown_ms: u64,
    now: Instant,
) -> bool {
    if let Some(last) = *last_scroll {
        if now.duration_since(last).as_millis() < u128::from(cooldown_ms) {
            return false;
        }
    }
    *last_scroll = Some(now);
    true
}

fn match_dock_widget(
    layout: &DockLayout,
    start: &[BoxedWidgetCtxRc],
    end: &[BoxedWidgetCtxRc],
    pos: (f64, f64),
) -> Option<(BoxedWidgetCtxRc, (f64, f64))> {
    let (section, index, local_pos) = layout.find_widget_slot(pos.0, pos.1)?;
    let widget = match section {
        WidgetSectionKind::Start => start.get(index)?,
        WidgetSectionKind::End => end.get(index)?,
    };
    Some((widget.clone(), local_pos))
}
impl DockCtx {
    /// RECONCILIATION: Transforms the backend cache (`DockHandler.icon_cache`)
    /// into Cairo `ImageSurface`s and populates the frontend cache (`icon_surface_cache`).
    /// This keeps the UI rendering detached from backend image fetching logic.
    fn reconcile_icons(&mut self, windows: &[backend::dock::DockWindowData]) -> bool {
        if self.config.windows.show_titles == ShowTitles::Only
            || self.config.windows.icon_size <= 0.0
        {
            return false;
        }
        let active: HashSet<_> = windows
            .iter()
            .map(|win| win.app_id.as_deref().unwrap_or_default())
            .collect();
        self.icon_surface_cache
            .retain(|key, _| active.contains(key.app_id.as_str()));
        let mut resized = false;
        let Ok(backend_cache) = self.handler.icon_cache().read() else {
            return false;
        };
        let config = &self.config.windows;

        for app_id in active {
            let key = IconKey::app_id(
                app_id.to_owned(),
                config.icon_size as u32,
                config.icon_theme.clone(),
                config.icon_fallback.clone(),
            );

            if self.icon_surface_cache.contains_key(&key) {
                continue;
            }

            if let Some(IconStatus::Ready {
                pixels,
                width,
                height,
                ..
            }) = backend_cache.get(&key)
            {
                if let Some(surface) = bgra_to_surface(pixels, *width, *height) {
                    resized |=
                        *width as f64 != config.icon_size || *height as f64 != config.icon_size;
                    self.icon_surface_cache.insert(key, surface);
                }
            }
        }
        resized
    }

    fn update_layout(
        &mut self,
        fonts: &mut FontSystem,
        start_sizes: &[(f64, f64)],
        end_sizes: &[(f64, f64)],
    ) {
        let widget_sizes_changed = self.last_widget_sizes.differs(start_sizes, end_sizes);
        let widget_sizes = DockWidgetSizes {
            start: start_sizes,
            end: end_sizes,
        };

        let state = self.dock_data.clone();
        let mut state = state.borrow_mut();
        if self
            .drag
            .reconcile(&state.data.windows, &state.data.workspaces)
        {
            state.layout_dirty = true;
        }
        if std::mem::take(&mut state.icons_dirty) && self.reconcile_icons(&state.data.windows) {
            state.layout_dirty = true;
        }
        if std::mem::take(&mut state.titles_dirty) && !state.layout_dirty {
            if self.widths.titles_fit(&state.data, &self.config, fonts) {
                self.last_layout.update_titles(&state.data);
                if let Some(transition) = &mut self.transition {
                    transition.target.update_titles(&state.data);
                }
            } else {
                state.layout_dirty = true;
            }
        }
        let dock_layout_dirty = std::mem::take(&mut state.layout_dirty);
        if dock_layout_dirty || widget_sizes_changed {
            let data = &state.data;
            self.focus_requests.reconcile(&data.windows);
            let target = DockLayout::calculate_cached(
                data,
                &self.config,
                &self.icon_surface_cache,
                fonts,
                self.is_vertical,
                self.drag.layout_info(),
                widget_sizes,
                &mut self.widths,
            );
            if widget_sizes_changed {
                self.last_widget_sizes.update(start_sizes, end_sizes);
            }
            let previous = self
                .transition
                .as_ref()
                .map_or(&self.last_layout, |transition| &transition.target);
            if !dock_layout_dirty || target.same_geometry(previous) {
                // Sub-widget animations (Ring text, Tray presence/menu) drive their own
                // per-frame sizes; apply them directly without restarting dock layout_transition.
                if let Some(transition) = &mut self.transition {
                    self.last_layout = target.clone();
                    transition.target = target;
                } else {
                    self.last_layout = target;
                }
            } else if self.last_layout.is_empty() {
                self.transition = None;
                self.last_layout = target;
            } else {
                self.layout_transition.borrow_mut().restart();
                let from = std::mem::replace(&mut self.last_layout, target.clone());
                self.transition = Some(Transition::new(from, target));
            }
        }

        if let Some(transition) = &self.transition {
            let progress = self.layout_transition.borrow().progress_abs();
            if progress >= 1.0 {
                self.last_layout = self.transition.take().unwrap().target;
            } else {
                transition.sample(&mut self.last_layout, progress);
            }
        }
    }

    fn draw_child_widgets(&self) -> (Vec<ImageSurface>, Vec<ImageSurface>) {
        // Child boxed widgets (`button`, `text`, `ring`, `tray`) acquire the shared
        // `FontSystem` / render context themselves, so draw them before locking it.
        let start_surfaces: Vec<ImageSurface> = self
            .start_widgets
            .iter()
            .map(|w| w.borrow_mut().draw())
            .collect();
        let end_surfaces: Vec<ImageSurface> = self
            .end_widgets
            .iter()
            .map(|w| w.borrow_mut().draw())
            .collect();
        (start_surfaces, end_surfaces)
    }

    fn render(
        &mut self,
        start_surfaces: &[ImageSurface],
        end_surfaces: &[ImageSurface],
        fonts: &mut FontSystem,
        swash: &mut SwashCache,
        glyphs: &mut GlyphCache,
    ) -> ImageSurface {
        let start_sizes: Vec<(f64, f64)> = start_surfaces
            .iter()
            .map(|s| (s.width() as f64, s.height() as f64))
            .collect();
        let end_sizes: Vec<(f64, f64)> = end_surfaces
            .iter()
            .map(|s| (s.width() as f64, s.height() as f64))
            .collect();

        self.update_layout(fonts, &start_sizes, &end_sizes);
        self.drag.sync_layout_size((
            self.last_layout.rect.width(),
            self.last_layout.rect.height(),
        ));
        let hover_pos = (!self.drag.is_active())
            .then_some(self.pointer_position)
            .flatten()
            .filter(|pos| self.last_layout.find_widget_slot(pos.0, pos.1).is_none());
        self.last_layout.update_hover(hover_pos);
        let progress = self.hover_transition.borrow().progress_abs();
        if self
            .hover
            .retarget(self.last_layout.hovered_window, progress)
        {
            self.hover_transition.borrow_mut().restart();
        }
        let progress = self.hover_transition.borrow().progress_abs();
        for window in self
            .last_layout
            .workspaces
            .iter_mut()
            .flat_map(|workspace| &mut workspace.windows)
        {
            window.hover_opacity = self.hover.opacity(window.id, progress);
        }

        let width = self.last_layout.rect.width().ceil().max(1.0) as i32;
        let height = self.last_layout.rect.height().ceil().max(1.0) as i32;
        let surface = self.frames.next(width, height);
        let widget_surfaces = draw::DockWidgetSurfaces {
            start: start_surfaces,
            end: end_surfaces,
        };
        draw::paint(
            &surface,
            &self.last_layout,
            &widget_surfaces,
            self.drag.active(),
            &self.config,
            &self.icon_surface_cache,
            fonts,
            swash,
            glyphs,
            &mut self.text_cache,
        );

        surface
    }
}

impl WidgetContext for DockCtx {
    fn redraw(&mut self) -> ImageSurface {
        let (start_surfaces, end_surfaces) = self.draw_child_widgets();
        with_render_context(|fonts, swash, glyphs| {
            self.render(&start_surfaces, &end_surfaces, fonts, swash, glyphs)
        })
    }

    fn on_mouse_event(&mut self, _data: &MouseStateData, event: MouseEvent) -> bool {
        let has_widgets = !self.start_widgets.is_empty() || !self.end_widgets.is_empty();
        match event {
            MouseEvent::Enter(position) => {
                self.pointer_position = Some(position);
                if self.drag.is_active() {
                    false
                } else if has_widgets {
                    let route =
                        self.widget_router
                            .on_mouse_event(MouseEvent::Enter(position), |pos| {
                                match_dock_widget(
                                    &self.last_layout,
                                    &self.start_widgets,
                                    &self.end_widgets,
                                    pos,
                                )
                            });
                    let hover_changed = if route.hit {
                        self.last_layout.update_hover(None)
                    } else {
                        self.last_layout.update_hover(self.pointer_position)
                    };
                    route.redraw || hover_changed
                } else {
                    self.last_layout.update_hover(self.pointer_position)
                }
            }
            MouseEvent::Motion(position) => {
                self.pointer_position = Some(position);
                if has_widgets && self.widget_router.is_press_locked() {
                    return self
                        .widget_router
                        .on_mouse_event(MouseEvent::Motion(position), |pos| {
                            match_dock_widget(
                                &self.last_layout,
                                &self.start_widgets,
                                &self.end_widgets,
                                pos,
                            )
                        })
                        .redraw;
                }
                let outcome =
                    self.drag
                        .motion(position, &self.last_layout, self.transition.is_some());
                if outcome.layout_dirty {
                    self.dock_data.borrow_mut().layout_dirty = true;
                }
                if self.drag.is_active() {
                    let widget_redraw = has_widgets && self.widget_router.cancel();
                    outcome.redraw || widget_redraw
                } else if has_widgets {
                    let route =
                        self.widget_router
                            .on_mouse_event(MouseEvent::Motion(position), |pos| {
                                match_dock_widget(
                                    &self.last_layout,
                                    &self.start_widgets,
                                    &self.end_widgets,
                                    pos,
                                )
                            });
                    let hover_changed = if route.hit {
                        self.last_layout.update_hover(None)
                    } else {
                        self.last_layout.update_hover(self.pointer_position)
                    };
                    route.redraw || hover_changed || outcome.redraw
                } else {
                    self.last_layout.update_hover(self.pointer_position) || outcome.redraw
                }
            }
            MouseEvent::Leave => {
                self.pointer_position = None;
                self.last_click = None;
                let widget_redraw = has_widgets
                    && self
                        .widget_router
                        .on_mouse_event(MouseEvent::Leave, |_| None)
                        .redraw;
                let was_dragging = self.drag.cancel();
                if was_dragging {
                    self.dock_data.borrow_mut().layout_dirty = true;
                }
                self.last_layout.update_hover(None) || was_dragging || widget_redraw
            }

            MouseEvent::Press((x, y), button) => {
                self.pointer_position = Some((x, y));
                if has_widgets && !self.drag.is_active() {
                    let route = self.widget_router.on_mouse_event(
                        MouseEvent::Press((x, y), button),
                        |pos| {
                            match_dock_widget(
                                &self.last_layout,
                                &self.start_widgets,
                                &self.end_widgets,
                                pos,
                            )
                        },
                    );
                    if route.hit {
                        let hover_changed = self.last_layout.update_hover(None);
                        return route.redraw || hover_changed;
                    }
                }
                let hover_changed = if self.drag.is_active() {
                    false
                } else {
                    self.last_layout.update_hover(self.pointer_position)
                };
                let is_left = button == BTN_LEFT;
                let is_middle = button == BTN_MIDDLE;

                if let Some((ws_id, win_idx, item)) =
                    self.last_layout.find_clicked_item_with_workspace(x, y)
                {
                    if is_left {
                        self.drag.press(
                            item,
                            ws_id,
                            win_idx,
                            (x, y),
                            (
                                self.last_layout.rect.width(),
                                self.last_layout.rect.height(),
                            ),
                        );
                        return hover_changed;
                    } else if is_middle && !self.drag.is_active() {
                        self.last_click = None;
                        self.handler.close_window(item.id);
                        return true;
                    }
                }
                hover_changed
            }
            MouseEvent::Release((x, y), button) => {
                self.pointer_position = Some((x, y));
                if has_widgets
                    && (self.widget_router.is_press_locked()
                        || (!self.drag.is_active() && !self.drag.is_pending()))
                {
                    let was_locked = self.widget_router.is_press_locked();
                    let route = self.widget_router.on_mouse_event(
                        MouseEvent::Release((x, y), button),
                        |pos| {
                            match_dock_widget(
                                &self.last_layout,
                                &self.start_widgets,
                                &self.end_widgets,
                                pos,
                            )
                        },
                    );
                    if was_locked || route.hit {
                        let hover_changed = if route.hit {
                            self.last_layout.update_hover(None)
                        } else {
                            self.last_layout.update_hover(self.pointer_position)
                        };
                        return route.redraw || hover_changed;
                    }
                }
                if button == BTN_LEFT {
                    match self
                        .drag
                        .release((x, y), &self.last_layout, self.transition.is_some())
                    {
                        drag::ReleaseOutcome::Click(id) => {
                            if register_double_click(&mut self.last_click, id, Instant::now()) {
                                self.handler.center_window(id);
                            } else {
                                self.focus_requests.request(id);
                                self.handler.focus_window(id);
                            }
                            return true;
                        }
                        drag::ReleaseOutcome::Drop { window_id, target } => {
                            self.last_click = None;
                            match target {
                                layout::DragTarget::Workspace {
                                    workspace_id,
                                    index,
                                } => {
                                    self.handler.move_window_to_workspace(
                                        window_id,
                                        workspace_id,
                                        index,
                                    );
                                }
                                layout::DragTarget::NewWorkspace {
                                    before_workspace_id,
                                } => {
                                    self.handler.move_window_to_new_workspace(
                                        window_id,
                                        before_workspace_id,
                                    );
                                }
                            }
                            self.dock_data.borrow_mut().layout_dirty = true;
                            return true;
                        }
                        drag::ReleaseOutcome::Cancel => {
                            self.last_click = None;
                            self.dock_data.borrow_mut().layout_dirty = true;
                            return true;
                        }
                        drag::ReleaseOutcome::None => {
                            self.last_click = None;
                        }
                    }
                }
                false
            }
            MouseEvent::Scroll(h, v) => {
                if self.drag.is_active() {
                    return false;
                }
                if has_widgets
                    && self
                        .widget_router
                        .on_mouse_event(MouseEvent::Scroll(h, v), |_| None)
                        .redraw
                {
                    return true;
                }
                let mut delta = v.discrete;
                if delta == 0 {
                    delta = h.discrete;
                }
                if delta == 0 {
                    // Fallback to absolute for smooth scrolling (touchpads)
                    if v.absolute > 5.0 || h.absolute > 5.0 {
                        delta = 1;
                    } else if v.absolute < -5.0 || h.absolute < -5.0 {
                        delta = -1;
                    } else {
                        return false;
                    }
                }

                match self.config.scroll_action {
                    ScrollAction::Windows => {
                        let dock_data = self.dock_data.borrow();
                        let windows = &dock_data.data.windows;

                        if windows.is_empty() {
                            return false;
                        }

                        let Some(window_id) = self.focus_requests.next(windows, delta) else {
                            return false;
                        };
                        drop(dock_data);
                        self.handler.focus_window(window_id);
                        true
                    }
                    ScrollAction::Workspace => {
                        if !scroll_cooldown_elapsed(
                            &mut self.last_scroll,
                            self.config.scroll_cooldown_ms,
                            Instant::now(),
                        ) {
                            return true;
                        }
                        self.handler.focus_workspace_by_offset(delta.signum());
                        true
                    }
                    ScrollAction::Resize => {
                        let Some((x, y)) = self.pointer_position else {
                            return false;
                        };
                        let Some(window_id) =
                            self.last_layout.find_clicked_item(x, y).map(|item| item.id)
                        else {
                            return false;
                        };
                        if !scroll_cooldown_elapsed(
                            &mut self.last_scroll,
                            self.config.scroll_cooldown_ms,
                            Instant::now(),
                        ) {
                            return true;
                        }
                        let step =
                            self.config.scroll_resize_step_clamped() * f64::from(delta.signum());
                        self.handler
                            .resize_window(window_id, step, self.output_logical_width);
                        true
                    }
                }
            }
        }
    }
}

/// Initializes the Dock Widget state context.
/// Establishes the communication channel (`calloop`) with the agnostic backend.
pub fn init_widget(
    builder: &mut WidgetBuilder,
    _size: (i32, i32),
    mut config: DockConfig,
    output: &OutputInfo,
) -> impl WidgetContext {
    builder.window_pop_state.hide_delay = Duration::from_millis(config.pop_duration);
    let output_name = output.name.clone().unwrap_or_default();
    let output_logical_width = output
        .logical_size
        .map(|(width, _)| width as f64)
        .filter(|width| width.is_finite() && *width > 0.0)
        .unwrap_or(1920.0);

    let edge = builder.common_config.edge;
    let anchor = edge | builder.common_config.position.unwrap_or(edge);
    use smithay_client_toolkit::shell::wlr_layer::Anchor;
    let is_vertical = edge.contains(Anchor::LEFT) || edge.contains(Anchor::RIGHT);
    let anchor_shift = (
        match (
            anchor.contains(Anchor::LEFT),
            anchor.contains(Anchor::RIGHT),
        ) {
            (true, false) => 0.0,
            (false, true) => 1.0,
            _ => 0.5,
        },
        match (
            anchor.contains(Anchor::TOP),
            anchor.contains(Anchor::BOTTOM),
        ) {
            (true, false) => 0.0,
            (false, true) => 1.0,
            _ => 0.5,
        },
    );

    let dock_data = Rc::new(RefCell::new(DockState {
        layout_dirty: true,
        ..Default::default()
    }));
    let dock_data_weak = Rc::downgrade(&dock_data);
    let pop_ping = config
        .pop_on_focus_change
        .then(|| builder.make_pop_ping(config.pop_duration));
    let mut focus_changes = focus::FocusChangeTracker::default();

    // `make_redraw_channel` creates a `calloop::channel` internally.
    // The provided closure runs in the main Wayland Event Loop when data is pushed from the backend.
    // We update the local `RefCell` so that `WidgetContext::redraw()` can draw the new state.
    let sender = builder.make_redraw_channel(move |_app, msg: Arc<DockData>| {
        if let Some(data) = dock_data_weak.upgrade() {
            let mut state = data.borrow_mut();
            state.receive(msg);
            if focus_changes.update(&state.data) {
                if let Some(ping) = &pop_ping {
                    ping.ping();
                }
            }
        }
    });

    let cb = DockCB::new(
        sender,
        output_name,
        if config.windows.show_titles == ShowTitles::Only {
            0
        } else {
            config.windows.icon_size as u32
        },
        config.windows.icon_theme.clone(),
        config.windows.icon_fallback.clone(),
    );
    let handler = backend::dock::niri::register_dock_callback(cb);

    let start_widgets: Vec<BoxedWidgetCtxRc> = std::mem::take(&mut config.widgets_start.items)
        .into_iter()
        .map(|item| init_boxed_widget(builder, item))
        .collect();
    let end_widgets: Vec<BoxedWidgetCtxRc> = std::mem::take(&mut config.widgets_end.items)
        .into_iter()
        .map(|item| init_boxed_widget(builder, item))
        .collect();
    let last_widget_sizes = WidgetSizeCache::new(start_widgets.len(), end_widgets.len());

    let layout_transition = builder.new_animation(
        config.focus_transition_duration,
        config.focus_animation_curve,
    );
    let hover_transition = builder.new_animation(
        config.hover_transition_duration,
        config.hover_animation_curve,
    );
    DockCtx {
        config,
        last_layout: DockLayout::new(),
        transition: None,
        text_cache: draw::TextCache::default(),
        layout_transition,
        hover_transition,
        hover: hover::HoverState::default(),
        drag: drag::DragState::with_anchor_shift(anchor_shift),
        widths: WidthCache::default(),
        frames: FrameBuffers::default(),
        icon_surface_cache: HashMap::new(),
        dock_data,
        handler,
        is_vertical,
        focus_requests: focus::FocusRequests::default(),
        pointer_position: None,
        output_logical_width,
        last_scroll: None,
        last_click: None,
        start_widgets,
        end_widgets,
        widget_router: BoxedWidgetRouter::new(),
        last_widget_sizes,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reused_frames_are_clear_and_never_overwrite_outstanding_readers() {
        let mut frames = FrameBuffers::default();
        let first = frames.next(12, 10);
        let ptr = first.to_raw_none();
        let cr = cairo::Context::new(&first).unwrap();
        cr.set_source_rgb(1.0, 0.0, 0.0);
        cr.paint().unwrap();
        drop(cr);
        drop(first);
        let held = frames.next(12, 10);
        let reused = frames.next(12, 10);
        assert_eq!(reused.to_raw_none(), ptr);
        reused
            .with_data(|data| assert!(data.iter().all(|b| *b == 0)))
            .unwrap();
        assert_ne!(frames.next(12, 10).to_raw_none(), held.to_raw_none());
        assert_eq!(frames.next(24, 10).width(), 24);
    }

    #[test]
    fn title_changes_coalesce_with_icon_completion_and_focus_changes() {
        let mut data = DockData::default();
        data.windows.push(backend::dock::DockWindowData {
            id: 1,
            workspace_id: Some(1),
            app_id: None,
            title: Some("a long title".into()),
            is_focused: true,
            is_floating: false,
            is_urgent: false,
        });
        let mut state = DockState {
            data: Arc::new(data.clone()),
            ..Default::default()
        };
        let mut cfg = DockConfig::default();
        cfg.windows.show_titles = ShowTitles::Always;
        cfg.windows.title_width = 12.0;
        let mut fonts = FontSystem::new();
        let mut widths = WidthCache::default();
        let mut frame = DockLayout::calculate_cached(
            &data,
            &cfg,
            &HashMap::new(),
            &mut fonts,
            false,
            None,
            DockWidgetSizes::default(),
            &mut widths,
        );
        data.windows[0].title = Some("another long title".into());
        let next = Arc::new(data.clone());
        state.receive(next.clone());
        assert!(state.titles_dirty && !state.layout_dirty && !state.icons_dirty);
        state.receive(next);
        assert!(state.titles_dirty && state.icons_dirty && !state.layout_dirty);
        assert!(widths.titles_fit(&state.data, &cfg, &mut fonts));
        frame.update_titles(&state.data);
        assert_eq!(frame.workspaces[0].windows[0].title, data.windows[0].title);
        data.windows[0].title = None;
        assert!(!widths.titles_fit(&data, &cfg, &mut fonts));
        data.windows[0].is_focused = false;
        state.receive(Arc::new(data));
        state.receive(state.data.clone());
        assert!(state.layout_dirty && !state.titles_dirty);
    }

    #[test]
    fn double_click_requires_same_window_within_window_ms() {
        let start = Instant::now();
        let mut last_click = None;
        assert!(!register_double_click(&mut last_click, 1, start));
        assert!(register_double_click(
            &mut last_click,
            1,
            start + Duration::from_millis(200)
        ));
        // Double-click consumes the stored click so a third click starts fresh.
        assert!(!register_double_click(
            &mut last_click,
            1,
            start + Duration::from_millis(250)
        ));
        // Clicking a different window replaces the anchor.
        assert!(!register_double_click(
            &mut last_click,
            2,
            start + Duration::from_millis(300)
        ));
        // Exceeding the timeout does not trigger double-click.
        assert!(!register_double_click(
            &mut last_click,
            2,
            start + Duration::from_millis(800)
        ));
    }

    #[test]
    fn scroll_cooldown_gates_events_until_elapsed() {
        let start = Instant::now();
        let mut last_scroll = None;
        assert!(scroll_cooldown_elapsed(&mut last_scroll, 120, start));
        assert!(!scroll_cooldown_elapsed(
            &mut last_scroll,
            120,
            start + Duration::from_millis(119)
        ));
        assert!(scroll_cooldown_elapsed(
            &mut last_scroll,
            120,
            start + Duration::from_millis(120)
        ));
        assert!(scroll_cooldown_elapsed(
            &mut last_scroll,
            0,
            start + Duration::from_millis(120)
        ));
    }

    #[test]
    fn dock_redraw_with_text_and_render_child_widgets_does_not_deadlock() {
        use crate::animation::AnimationList;
        use crate::widgets::boxed::{BoxedWidget, BoxedWidgetCtx};
        use std::cell::Cell;

        #[derive(Debug)]
        struct TextAndRenderChild;
        impl BoxedWidget for TextAndRenderChild {
            fn content(&mut self) -> ImageSurface {
                let _ = util::text::draw_text(
                    "ok",
                    util::text::TextConfig::new(
                        cosmic_text::Family::SansSerif,
                        None,
                        cosmic_text::Color::rgba(255, 255, 255, 255),
                        12,
                    ),
                );
                with_render_context(|_, _, _| {
                    ImageSurface::create(cairo::Format::ARgb32, 16, 16).unwrap()
                })
            }
        }

        let child = BoxedWidgetCtx::new(
            TextAndRenderChild,
            AnimationList::new(),
            Rc::new(Cell::new(true)),
        )
        .make_rc();
        // Mirrors DockCtx::redraw(): draw child widgets first, then acquire shared render context.
        let surf = child.borrow_mut().draw();
        assert_eq!((surf.width(), surf.height()), (16, 16));
        with_render_context(|_, _, _| {});
    }
}

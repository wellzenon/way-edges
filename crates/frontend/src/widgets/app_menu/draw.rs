use backend::apps::AppEntry;
use cairo::{Context, ImageSurface, Rectangle};
use config::def::widgets::app_menu::AppMenuConfig;
use cosmic_text::{Color, FontSystem, SwashCache};
use util::color::cairo_set_color;

use crate::widgets::render::{
    draw_rounded_rect, paint_buffer, rounded_rect_path, GlyphCache, TextCache as SharedTextCache,
    TextOverflow,
};

use super::layout::AppMenuLayout;
use super::{CachedIcon, IconSurfaceCache};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum TextSlot {
    Search,
    Empty,
    FallbackIcon,
    Label(usize),
}

pub(super) type TextCache = SharedTextCache<TextSlot>;

#[allow(clippy::too_many_arguments)]
fn paint_cached_text(
    cache: &mut TextCache,
    slot: TextSlot,
    cr: &Context,
    fonts: &mut FontSystem,
    swash: &mut SwashCache,
    glyphs: &mut GlyphCache,
    text: &str,
    font_size: i32,
    family: cosmic_text::Family<'_>,
    max_width: Option<f64>,
    max_lines: usize,
    x: f64,
    y: f64,
    center_x_in: Option<f64>,
    color: Color,
) -> f64 {
    let wrap = max_width.is_some();
    let cached = cache.get_or_shape(
        slot,
        fonts,
        text,
        font_size,
        1.25,
        family,
        max_width,
        None,
        wrap,
        TextOverflow::Clip,
    );
    let max_line_w = cached.max_line_w;
    paint_buffer(
        cr,
        &cached.buffer,
        x,
        y,
        max_lines,
        center_x_in,
        color,
        fonts,
        swash,
        glyphs,
    );
    max_line_w
}

#[allow(clippy::too_many_arguments)]
pub(super) fn paint(
    surface: &ImageSurface,
    layout: &AppMenuLayout,
    config: &AppMenuConfig,
    entries: &[AppEntry],
    filtered: &[usize],
    query: &str,
    keyboard_focused: bool,
    selected: usize,
    hovered: Option<usize>,
    scroll_offset: f64,
    icons: &IconSurfaceCache,
    fonts: &mut FontSystem,
    swash: &mut SwashCache,
    glyphs: &mut GlyphCache,
    text_cache: &mut TextCache,
) {
    text_cache.sweep_unused();

    let Ok(cr) = Context::new(surface) else {
        return;
    };

    // Container background
    let container = Rectangle::new(0.0, 0.0, layout.total_width, layout.total_height);
    draw_rounded_rect(
        &cr,
        &container,
        config.border_radius,
        config.border_width,
        config.border_color,
        config.color,
    );

    // Search bar
    let search_border = if keyboard_focused {
        config.search.focus_border_color
    } else {
        config.search.border_color
    };
    draw_rounded_rect(
        &cr,
        &layout.search_rect,
        config.search.border_radius,
        config.search.border_width,
        search_border,
        config.search.bg_color,
    );

    let pad_x = 12.0;
    let text_x = layout.search_rect.x() + pad_x;
    let search_line_h = (config.search.font_size as f64) * 1.25;
    let text_y =
        layout.search_rect.y() + ((layout.search_rect.height() - search_line_h) / 2.0).max(0.0);

    let _ = cr.save();
    cr.rectangle(
        layout.search_rect.x() + 4.0,
        layout.search_rect.y() + 2.0,
        (layout.search_rect.width() - 8.0).max(0.0),
        (layout.search_rect.height() - 4.0).max(0.0),
    );
    cr.clip();

    let display_text = if query.is_empty() {
        config.search.placeholder.as_str()
    } else {
        query
    };
    let text_color = if query.is_empty() {
        config.search.placeholder_color
    } else {
        config.search.fg_color
    };
    let drawn_w = paint_cached_text(
        text_cache,
        TextSlot::Search,
        &cr,
        fonts,
        swash,
        glyphs,
        display_text,
        config.search.font_size,
        config.search.font_family.as_family(),
        None,
        1,
        text_x,
        text_y,
        None,
        text_color,
    );

    if keyboard_focused {
        let cursor_x = if query.is_empty() {
            text_x
        } else {
            text_x + drawn_w + 2.0
        };
        let cursor_h = (config.search.font_size as f64 * 1.15)
            .min(layout.search_rect.height() - 10.0)
            .max(10.0);
        let cursor_y = layout.search_rect.y() + (layout.search_rect.height() - cursor_h) / 2.0;
        cairo_set_color(&cr, config.search.cursor_color);
        cr.rectangle(cursor_x, cursor_y, 2.0, cursor_h);
        let _ = cr.fill();
    }
    let _ = cr.restore();

    // Clipped app grid viewport
    let _ = cr.save();
    cr.rectangle(
        layout.grid_viewport.x(),
        layout.grid_viewport.y(),
        layout.grid_viewport.width(),
        layout.grid_viewport.height(),
    );
    cr.clip();

    if filtered.is_empty() {
        let msg = "No applications found";
        paint_cached_text(
            text_cache,
            TextSlot::Empty,
            &cr,
            fonts,
            swash,
            glyphs,
            msg,
            config.search.font_size,
            config.font_family.as_family(),
            Some(layout.grid_viewport.width()),
            1,
            layout.grid_viewport.x(),
            layout.grid_viewport.y() + layout.grid_viewport.height() / 2.0 - 10.0,
            Some(layout.grid_viewport.width()),
            config.search.placeholder_color,
        );
    } else {
        let (first_row, last_row) = layout.visible_row_range(filtered.len(), scroll_offset);
        let start_idx = first_row * layout.columns;
        let end_idx = (last_row * layout.columns).min(filtered.len());

        for (vis_idx, &entry_idx) in filtered[start_idx..end_idx].iter().enumerate() {
            let grid_idx = start_idx + vis_idx;
            let entry = &entries[entry_idx];
            let rect = layout.cell_rect(grid_idx, scroll_offset);
            let is_selected = grid_idx == selected;
            let is_hovered = hovered == Some(grid_idx);

            let bg = if is_selected {
                config.item_selected_bg_color
            } else if is_hovered {
                config.item_hover_bg_color
            } else {
                config.item_bg_color
            };
            let border = if is_selected {
                config.item_selected_border_color
            } else {
                config.item_border_color
            };
            draw_rounded_rect(
                &cr,
                &rect,
                config.item_border_radius,
                config.item_border_width,
                border,
                bg,
            );

            let icon_size = config.icon_size.max(0.0);
            let icon_x = rect.x() + (rect.width() - icon_size) / 2.0;
            let icon_y = rect.y() + 8.0;

            if let Some(CachedIcon::Ready(icon_surf)) = icons.get(entry.icon_key.as_ref()) {
                let _ = cr.set_source_surface(icon_surf, icon_x.round(), icon_y.round());
                let _ = cr.paint();
            } else {
                let fallback = config
                    .icon_fallback
                    .as_deref()
                    .filter(|s| !s.ends_with(".svg") && !s.ends_with(".png"))
                    .unwrap_or("?");
                paint_cached_text(
                    text_cache,
                    TextSlot::FallbackIcon,
                    &cr,
                    fonts,
                    swash,
                    glyphs,
                    fallback,
                    (icon_size * 0.65).max(12.0) as i32,
                    config.font_family.as_family(),
                    None,
                    1,
                    rect.x(),
                    icon_y + icon_size * 0.15,
                    Some(rect.width()),
                    config.fg_color,
                );
            }

            let label_y = icon_y + icon_size + 6.0;
            let label_color = if is_selected {
                config.selected_fg_color
            } else {
                config.fg_color
            };
            let label_w = (rect.width() - 10.0).max(16.0);
            paint_cached_text(
                text_cache,
                TextSlot::Label(entry_idx),
                &cr,
                fonts,
                swash,
                glyphs,
                &entry.name,
                config.font_size,
                config.font_family.as_family(),
                Some(label_w),
                2,
                rect.x() + 5.0,
                label_y,
                Some(label_w),
                label_color,
            );
        }
    }
    let _ = cr.restore();

    // Scrollbar
    let max_scroll = layout.max_scroll(filtered.len());
    if let Some(track) = layout.scrollbar_track {
        if max_scroll > 0.0 {
            let content_h = layout.content_height(filtered.len()).max(1.0);
            let thumb_h = (track.height() * (track.height() / content_h))
                .max(24.0)
                .min(track.height());
            let thumb_y = track.y() + (scroll_offset / max_scroll) * (track.height() - thumb_h);
            let r = track.width() / 2.0;
            rounded_rect_path(&cr, track.x(), track.y(), track.width(), track.height(), r);
            cairo_set_color(&cr, config.scrollbar_bg_color);
            let _ = cr.fill();

            rounded_rect_path(&cr, track.x(), thumb_y, track.width(), thumb_h, r);
            cairo_set_color(&cr, config.scrollbar_color);
            let _ = cr.fill();
        }
    }
}

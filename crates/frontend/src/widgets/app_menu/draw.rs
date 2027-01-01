use std::collections::HashMap;

use backend::apps::AppEntry;
use backend::icons::IconKey;
use cairo::{Context, Format, ImageSurface, Rectangle};
use config::def::widgets::app_menu::AppMenuConfig;
use cosmic_text::{Attrs, Buffer, Color, FontSystem, Metrics, Shaping, SwashCache, Wrap};
use util::color::cairo_set_color;

use super::layout::AppMenuLayout;

fn rounded_rect_path(cr: &Context, x: f64, y: f64, w: f64, h: f64, radius: f64) {
    let r = radius.clamp(0.0, (w / 2.0).min(h / 2.0).max(0.0));
    let deg = std::f64::consts::PI / 180.0;
    cr.new_sub_path();
    cr.arc(x + w - r, y + r, r, -90.0 * deg, 0.0);
    cr.arc(x + w - r, y + h - r, r, 0.0, 90.0 * deg);
    cr.arc(x + r, y + h - r, r, 90.0 * deg, 180.0 * deg);
    cr.arc(x + r, y + r, r, 180.0 * deg, 270.0 * deg);
    cr.close_path();
}

fn fill_and_stroke(
    cr: &Context,
    rect: &Rectangle,
    radius: f64,
    border_width: f64,
    border_color: Color,
    bg_color: Color,
) {
    let (x, y, w, h) = (rect.x(), rect.y(), rect.width(), rect.height());
    if w <= 0.0 || h <= 0.0 {
        return;
    }
    rounded_rect_path(cr, x, y, w, h, radius);
    cairo_set_color(cr, bg_color);
    let _ = cr.fill();

    if border_width > 0.0 && w > border_width && h > border_width {
        let half = border_width / 2.0;
        rounded_rect_path(
            cr,
            x + half,
            y + half,
            w - border_width,
            h - border_width,
            (radius - half).max(0.0),
        );
        cr.set_line_width(border_width);
        cairo_set_color(cr, border_color);
        let _ = cr.stroke();
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_text(
    cr: &Context,
    fonts: &mut FontSystem,
    swash: &mut SwashCache,
    text: &str,
    font_size: f32,
    family: cosmic_text::Family<'_>,
    max_width: Option<f32>,
    max_lines: usize,
    x: f64,
    y: f64,
    center_x_in: Option<f64>,
    color: Color,
) -> f64 {
    let line_height = (font_size * 1.25).max(1.0);
    let mut buffer = Buffer::new(fonts, Metrics::new(font_size, line_height));
    buffer.set_wrap(
        fonts,
        if max_width.is_some() {
            Wrap::WordOrGlyph
        } else {
            Wrap::None
        },
    );
    buffer.set_size(fonts, max_width, None);
    let attrs = Attrs::new().family(family);
    buffer.set_text(fonts, text, &attrs, Shaping::Advanced);
    buffer.shape_until_scroll(fonts, false);

    let mut max_line_w = 0.0_f64;
    for (line_idx, run) in buffer.layout_runs().enumerate() {
        if line_idx >= max_lines {
            break;
        }
        max_line_w = max_line_w.max(run.line_w as f64);
        let offset_x = center_x_in
            .map(|box_w| ((box_w - run.line_w as f64) / 2.0).max(0.0))
            .unwrap_or(0.0);
        for glyph in run.glyphs.iter() {
            let physical = glyph.physical((0.0, 0.0), 1.0);
            let Some(img) = swash.get_image(fonts, physical.cache_key) else {
                continue;
            };
            if img.placement.width == 0 || img.placement.height == 0 {
                continue;
            }
            let gx = x + offset_x + physical.x as f64 + img.placement.left as f64;
            let gy = y + run.line_y as f64 + physical.y as f64 - img.placement.top as f64;
            let w = img.placement.width as i32;
            let h = img.placement.height as i32;
            let Ok(mut surf) = ImageSurface::create(Format::ARgb32, w, h) else {
                continue;
            };
            let stride = surf.stride() as usize;
            if let Ok(mut data) = surf.data() {
                match img.content {
                    cosmic_text::SwashContent::Mask => {
                        for row in 0..(h as usize) {
                            let src = &img.data[row * (w as usize)..(row + 1) * (w as usize)];
                            let dst = &mut data[row * stride..row * stride + (w as usize) * 4];
                            for (i, &alpha) in src.iter().enumerate() {
                                let a = ((alpha as u16 * color.a() as u16) / 255) as u8;
                                let r = ((color.r() as u16 * a as u16) / 255) as u8;
                                let g = ((color.g() as u16 * a as u16) / 255) as u8;
                                let b = ((color.b() as u16 * a as u16) / 255) as u8;
                                dst[i * 4] = b;
                                dst[i * 4 + 1] = g;
                                dst[i * 4 + 2] = r;
                                dst[i * 4 + 3] = a;
                            }
                        }
                    }
                    cosmic_text::SwashContent::Color => {
                        for row in 0..(h as usize) {
                            let src =
                                &img.data[row * (w as usize) * 4..(row + 1) * (w as usize) * 4];
                            let dst = &mut data[row * stride..row * stride + (w as usize) * 4];
                            for i in 0..(w as usize) {
                                let r = src[i * 4];
                                let g = src[i * 4 + 1];
                                let b = src[i * 4 + 2];
                                let a = src[i * 4 + 3];
                                let pr = ((r as u16 * a as u16) / 255) as u8;
                                let pg = ((g as u16 * a as u16) / 255) as u8;
                                let pb = ((b as u16 * a as u16) / 255) as u8;
                                dst[i * 4] = pb;
                                dst[i * 4 + 1] = pg;
                                dst[i * 4 + 2] = pr;
                                dst[i * 4 + 3] = a;
                            }
                        }
                    }
                    cosmic_text::SwashContent::SubpixelMask => {}
                }
            }
            surf.mark_dirty();
            let _ = cr.set_source_surface(&surf, gx, gy);
            let _ = cr.paint();
        }
    }
    max_line_w
}

#[allow(clippy::too_many_arguments)]
pub fn paint(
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
    icons: &HashMap<IconKey, ImageSurface>,
    fonts: &mut FontSystem,
    swash: &mut SwashCache,
) {
    let Ok(cr) = Context::new(surface) else {
        return;
    };

    // Container background
    let container = Rectangle::new(0.0, 0.0, layout.total_width, layout.total_height);
    fill_and_stroke(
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
    fill_and_stroke(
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
    let drawn_w = paint_text(
        &cr,
        fonts,
        swash,
        display_text,
        config.search.font_size as f32,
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
        paint_text(
            &cr,
            fonts,
            swash,
            msg,
            config.search.font_size as f32,
            config.font_family.as_family(),
            Some(layout.grid_viewport.width() as f32),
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
            fill_and_stroke(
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

            let key = IconKey {
                app_id: entry
                    .icon
                    .clone()
                    .unwrap_or_else(|| entry.id.trim_end_matches(".desktop").to_string()),
                size: icon_size.round().max(1.0) as u32,
                theme: config.icon_theme.clone(),
                fallback: config.icon_fallback.clone(),
            };
            if let Some(icon_surf) = icons.get(&key) {
                let _ = cr.set_source_surface(icon_surf, icon_x.round(), icon_y.round());
                let _ = cr.paint();
            } else {
                let fallback = config
                    .icon_fallback
                    .as_deref()
                    .filter(|s| !s.ends_with(".svg") && !s.ends_with(".png"))
                    .unwrap_or("?");
                paint_text(
                    &cr,
                    fonts,
                    swash,
                    fallback,
                    (icon_size * 0.65).max(12.0) as f32,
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
            paint_text(
                &cr,
                fonts,
                swash,
                &entry.name,
                config.font_size as f32,
                config.font_family.as_family(),
                Some((rect.width() - 10.0).max(16.0) as f32),
                2,
                rect.x() + 5.0,
                label_y,
                Some((rect.width() - 10.0).max(16.0)),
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

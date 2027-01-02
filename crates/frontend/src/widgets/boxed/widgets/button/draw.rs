use cairo::{Context, ImageSurface, Rectangle};
use config::def::widgets::boxed::button::{BoxedButtonConfig, IconPosition};
use cosmic_text::{Buffer, FontSystem, SwashCache};

use crate::widgets::render::{
    draw_rounded_rect, lerp_color, paint_buffer, FrameBuffers, GlyphCache,
};

#[allow(clippy::too_many_arguments)]
pub fn draw_button(
    config: &BoxedButtonConfig,
    frames: &mut FrameBuffers,
    icon_surface: Option<&ImageSurface>,
    glyph_buf: Option<&(f64, f64, Buffer)>,
    label_buf: Option<&(f64, f64, Buffer)>,
    hover_progress: f64,
    pressed: bool,
    fonts: &mut FontSystem,
    swash: &mut SwashCache,
    glyphs: &mut GlyphCache,
) -> (ImageSurface, (f64, f64)) {
    let fg = lerp_color(config.fg_color, config.hover_fg_color, hover_progress);
    let bg = if pressed {
        config.active_bg_color
    } else {
        lerp_color(config.bg_color, config.hover_bg_color, hover_progress)
    };
    let border = lerp_color(
        config.border_color,
        config.hover_border_color,
        hover_progress,
    );

    let icon_size = if let Some(surf) = icon_surface {
        (surf.width() as f64, surf.height() as f64)
    } else if let Some((gw, gh, _)) = glyph_buf {
        (*gw, *gh)
    } else {
        (0.0, 0.0)
    };
    let label_size = label_buf.map(|(w, h, _)| (*w, *h)).unwrap_or((0.0, 0.0));

    let has_icon = icon_surface.is_some() || glyph_buf.is_some();
    let has_label = label_buf.is_some();
    let gap = if has_icon && has_label {
        config.gap
    } else {
        0.0
    };

    let (content_w, content_h) = match config.icon_position {
        IconPosition::Top | IconPosition::Bottom => (
            icon_size.0.max(label_size.0),
            icon_size.1 + gap + label_size.1,
        ),
        IconPosition::Left | IconPosition::Right => (
            icon_size.0 + gap + label_size.0,
            icon_size.1.max(label_size.1),
        ),
    };

    let pad_x = (config.margins.left + config.margins.right) as f64;
    let pad_y = (config.margins.top + config.margins.bottom) as f64;

    let total_w = config
        .width
        .unwrap_or_else(|| (content_w + pad_x).max(1.0))
        .ceil()
        .max(1.0);
    let total_h = config
        .height
        .unwrap_or_else(|| (content_h + pad_y).max(1.0))
        .ceil()
        .max(1.0);

    let surface = frames.next(total_w as i32, total_h as i32);
    let Ok(cr) = Context::new(&surface) else {
        return (surface, (total_w, total_h));
    };

    draw_rounded_rect(
        &cr,
        &Rectangle::new(0.0, 0.0, total_w, total_h),
        config.border_radius,
        config.border_width,
        border,
        bg,
    );

    let start_x = (total_w - content_w) / 2.0;
    let start_y = (total_h - content_h) / 2.0;

    let (icon_pos, label_pos) = match config.icon_position {
        IconPosition::Top => (
            (start_x + (content_w - icon_size.0) / 2.0, start_y),
            (
                start_x + (content_w - label_size.0) / 2.0,
                start_y + icon_size.1 + gap,
            ),
        ),
        IconPosition::Bottom => (
            (
                start_x + (content_w - icon_size.0) / 2.0,
                start_y + label_size.1 + gap,
            ),
            (start_x + (content_w - label_size.0) / 2.0, start_y),
        ),
        IconPosition::Left => (
            (start_x, start_y + (content_h - icon_size.1) / 2.0),
            (
                start_x + icon_size.0 + gap,
                start_y + (content_h - label_size.1) / 2.0,
            ),
        ),
        IconPosition::Right => (
            (
                start_x + label_size.0 + gap,
                start_y + (content_h - icon_size.1) / 2.0,
            ),
            (start_x, start_y + (content_h - label_size.1) / 2.0),
        ),
    };

    if let Some(surf) = icon_surface {
        let _ = cr.set_source_surface(surf, icon_pos.0.round(), icon_pos.1.round());
        let _ = cr.paint();
    } else if let Some((_, _, buf)) = glyph_buf {
        paint_buffer(
            &cr,
            buf,
            icon_pos.0,
            icon_pos.1,
            usize::MAX,
            None,
            fg,
            fonts,
            swash,
            glyphs,
        );
    }

    if let Some((_, _, buf)) = label_buf {
        paint_buffer(
            &cr,
            buf,
            label_pos.0,
            label_pos.1,
            usize::MAX,
            None,
            fg,
            fonts,
            swash,
            glyphs,
        );
    }

    (surface, (total_w, total_h))
}

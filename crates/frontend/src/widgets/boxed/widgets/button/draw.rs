use std::cell::RefCell;

use cairo::{Context, Format, ImageSurface};
use config::def::widgets::boxed::button::{BoxedButtonConfig, IconPosition};
use cosmic_text::{Attrs, Buffer, Color, FontSystem, Metrics, Shaping, SwashCache};
use util::color::cairo_set_color;

thread_local! {
    static BUTTON_FONTS: RefCell<FontSystem> = RefCell::new(FontSystem::new());
}

fn lerp_color(a: Color, b: Color, t: f64) -> Color {
    let t = t.clamp(0.0, 1.0);
    let mix = |x: u8, y: u8| -> u8 { (x as f64 + (y as f64 - x as f64) * t).round() as u8 };
    Color::rgba(
        mix(a.r(), b.r()),
        mix(a.g(), b.g()),
        mix(a.b(), b.b()),
        mix(a.a(), b.a()),
    )
}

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

fn measure_text(
    fonts: &mut FontSystem,
    text: &str,
    font_size: f32,
    family: cosmic_text::Family<'_>,
) -> (f64, f64, Buffer) {
    let line_height = (font_size * 1.25).max(1.0);
    let mut buffer = Buffer::new(fonts, Metrics::new(font_size, line_height));
    buffer.set_size(fonts, None, None);
    let attrs = Attrs::new().family(family);
    buffer.set_text(fonts, text, &attrs, Shaping::Advanced);
    buffer.shape_until_scroll(fonts, false);
    let mut max_w = 0.0_f32;
    let mut lines = 0usize;
    for run in buffer.layout_runs() {
        max_w = max_w.max(run.line_w);
        lines += 1;
    }
    let h = (lines.max(1) as f32) * line_height;
    (max_w as f64, h as f64, buffer)
}

fn paint_buffer(
    cr: &Context,
    fonts: &mut FontSystem,
    swash: &mut SwashCache,
    buffer: &Buffer,
    origin_x: f64,
    origin_y: f64,
    color: Color,
) {
    for run in buffer.layout_runs() {
        for glyph in run.glyphs.iter() {
            let physical = glyph.physical((0.0, 0.0), 1.0);
            let Some(img) = swash.get_image(fonts, physical.cache_key) else {
                continue;
            };
            if img.placement.width == 0 || img.placement.height == 0 {
                continue;
            }
            let gx = origin_x + physical.x as f64 + img.placement.left as f64;
            let gy = origin_y + run.line_y as f64 + physical.y as f64 - img.placement.top as f64;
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
}

pub fn draw_button(
    config: &BoxedButtonConfig,
    icon_surface: Option<&ImageSurface>,
    glyph_icon: Option<&str>,
    hover_progress: f64,
    pressed: bool,
    swash: &mut SwashCache,
) -> (ImageSurface, (f64, f64)) {
    BUTTON_FONTS.with_borrow_mut(|fonts| {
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

        let icon_dims = if let Some(surf) = icon_surface {
            Some((surf.width() as f64, surf.height() as f64))
        } else {
            glyph_icon.map(|_| (config.icon_size, config.icon_size))
        };

        let glyph_buf = if icon_surface.is_none() {
            glyph_icon.map(|g| {
                measure_text(
                    fonts,
                    g,
                    config.icon_size as f32,
                    config.font_family.as_family(),
                )
            })
        } else {
            None
        };

        let label_buf = config
            .label
            .as_deref()
            .filter(|s| !s.is_empty())
            .map(|text| {
                measure_text(
                    fonts,
                    text,
                    config.font_size as f32,
                    config.font_family.as_family(),
                )
            });

        let icon_size = if let Some((w, h)) = icon_dims {
            if let Some((gw, gh, _)) = &glyph_buf {
                (*gw, *gh)
            } else {
                (w, h)
            }
        } else {
            (0.0, 0.0)
        };
        let label_size = label_buf
            .as_ref()
            .map(|(w, h, _)| (*w, *h))
            .unwrap_or((0.0, 0.0));

        let has_icon = icon_dims.is_some();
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

        let surface = ImageSurface::create(Format::ARgb32, total_w as i32, total_h as i32)
            .expect("Failed to create boxed button surface");
        let cr = Context::new(&surface).expect("Failed to create cairo context");

        rounded_rect_path(&cr, 0.0, 0.0, total_w, total_h, config.border_radius);
        cairo_set_color(&cr, bg);
        let _ = cr.fill();

        if config.border_width > 0.0
            && total_w > config.border_width
            && total_h > config.border_width
        {
            let half = config.border_width / 2.0;
            rounded_rect_path(
                &cr,
                half,
                half,
                total_w - config.border_width,
                total_h - config.border_width,
                (config.border_radius - half).max(0.0),
            );
            cr.set_line_width(config.border_width);
            cairo_set_color(&cr, border);
            let _ = cr.stroke();
        }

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
        } else if let Some((_, _, ref buf)) = glyph_buf {
            paint_buffer(&cr, fonts, swash, buf, icon_pos.0, icon_pos.1, fg);
        }

        if let Some((_, _, ref buf)) = label_buf {
            paint_buffer(&cr, fonts, swash, buf, label_pos.0, label_pos.1, fg);
        }

        (surface, (total_w, total_h))
    })
}

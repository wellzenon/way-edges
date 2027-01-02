use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::hash::Hash;

use cairo::{Context, Format, ImageSurface, Rectangle};
use cosmic_text::{
    Attrs, Buffer, CacheKey, Color, Family, FontSystem, Metrics, Shaping, SwashCache, SwashContent,
    Wrap,
};
use util::color::cairo_set_color;

thread_local! {
    static RENDER_STATE: RefCell<(SwashCache, GlyphCache)> =
        RefCell::new((SwashCache::new(), GlyphCache::default()));
}

/// Runs `f` with the process-wide shared `FontSystem` and the frontend thread's
/// shared `SwashCache` and bounded `GlyphCache`.
pub fn with_render_context<R>(
    f: impl FnOnce(&mut FontSystem, &mut SwashCache, &mut GlyphCache) -> R,
) -> R {
    util::text::with_font_system(|fonts| {
        RENDER_STATE.with_borrow_mut(|(swash, glyphs)| f(fonts, swash, glyphs))
    })
}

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

#[derive(Debug, Default)]
pub struct FrameBuffers([Option<ImageSurface>; 2]);

impl FrameBuffers {
    pub fn next(&mut self, width: i32, height: i32) -> ImageSurface {
        let width = width.max(1);
        let height = height.max(1);
        // The previous frame may still be owned by the widget buffer during redraw.
        self.0.swap(0, 1);
        if let Some(surface) = &mut self.0[0] {
            if surface.width() == width && surface.height() == height {
                // Cairo grants mutable data only when no external reader holds this frame.
                if surface.data().map(|mut data| data.fill(0)).is_ok() {
                    return surface.clone();
                }
            }
        }
        let surface = ImageSurface::create(Format::ARgb32, width, height)
            .expect("Failed to allocate widget surface");
        self.0[0] = Some(surface.clone());
        surface
    }

    pub fn clear(&mut self) {
        self.0 = [None, None];
    }
}

pub fn lerp_color(a: Color, b: Color, t: f64) -> Color {
    let t = t.clamp(0.0, 1.0);
    let mix = |x: u8, y: u8| -> u8 { (x as f64 + (y as f64 - x as f64) * t).round() as u8 };
    Color::rgba(
        mix(a.r(), b.r()),
        mix(a.g(), b.g()),
        mix(a.b(), b.b()),
        mix(a.a(), b.a()),
    )
}

pub fn rounded_rect_path(cr: &Context, x: f64, y: f64, w: f64, h: f64, radius: f64) {
    let r = radius.clamp(0.0, (w / 2.0).min(h / 2.0).max(0.0));
    let degrees = std::f64::consts::PI / 180.0;
    cr.new_sub_path();
    cr.arc(x + w - r, y + r, r, -90.0 * degrees, 0.0 * degrees);
    cr.arc(x + w - r, y + h - r, r, 0.0 * degrees, 90.0 * degrees);
    cr.arc(x + r, y + h - r, r, 90.0 * degrees, 180.0 * degrees);
    cr.arc(x + r, y + r, r, 180.0 * degrees, 270.0 * degrees);
    cr.close_path();
}

pub fn draw_rounded_rect(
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
        let half_border = border_width / 2.0;
        rounded_rect_path(
            cr,
            x + half_border,
            y + half_border,
            w - border_width,
            h - border_width,
            (radius - half_border).max(0.0),
        );
        cr.set_line_width(border_width);
        cairo_set_color(cr, border_color);
        let _ = cr.stroke();
    } else {
        cr.new_path();
    }
}

#[derive(Debug)]
pub struct CachedGlyph {
    pub surface: ImageSurface,
    pub is_color: bool,
    pub left: i32,
    pub top: i32,
}

/// Bounded FIFO glyph raster cache backed by Cairo surfaces.
/// Uses `Format::A8` for monochrome glyphs (4x smaller than ARgb32) and
/// `Format::ARgb32` only for color emoji glyphs, never retaining a duplicate
/// bitmap copy inside `SwashCache`.
#[derive(Debug, Default)]
pub struct GlyphCache {
    entries: HashMap<CacheKey, Option<CachedGlyph>>,
    order: VecDeque<CacheKey>,
}

impl GlyphCache {
    pub const LIMIT: usize = 2048;

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn contains(&self, key: &CacheKey) -> bool {
        self.entries.contains_key(key)
    }

    pub fn get(
        &mut self,
        fonts: &mut FontSystem,
        swash: &mut SwashCache,
        key: CacheKey,
    ) -> Option<&CachedGlyph> {
        if self.entries.len() >= Self::LIMIT && !self.entries.contains_key(&key) {
            if let Some(oldest) = self.order.pop_front() {
                self.entries.remove(&oldest);
            }
        }
        self.entries
            .entry(key)
            .or_insert_with(|| {
                self.order.push_back(key);
                let image = swash.get_image_uncached(fonts, key)?;
                let p = image.placement;
                if image.data.is_empty() || p.width == 0 || p.height == 0 {
                    return None;
                }
                let width = p.width as usize;
                let height = p.height as usize;
                match image.content {
                    SwashContent::Mask => {
                        let mut mask =
                            ImageSurface::create(Format::A8, p.width as i32, p.height as i32)
                                .ok()?;
                        let stride = mask.stride() as usize;
                        {
                            let mut data = mask.data().ok()?;
                            for (dst, src) in data
                                .chunks_exact_mut(stride)
                                .zip(image.data.chunks_exact(width))
                            {
                                dst[..width].copy_from_slice(src);
                            }
                        }
                        mask.mark_dirty();
                        Some(CachedGlyph {
                            surface: mask,
                            is_color: false,
                            left: p.left,
                            top: p.top,
                        })
                    }
                    SwashContent::Color => {
                        let mut surf =
                            ImageSurface::create(Format::ARgb32, p.width as i32, p.height as i32)
                                .ok()?;
                        let stride = surf.stride() as usize;
                        {
                            let mut data = surf.data().ok()?;
                            for row in 0..height {
                                let src = &image.data[row * width * 4..(row + 1) * width * 4];
                                let dst = &mut data[row * stride..row * stride + width * 4];
                                for i in 0..width {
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
                        surf.mark_dirty();
                        Some(CachedGlyph {
                            surface: surf,
                            is_color: true,
                            left: p.left,
                            top: p.top,
                        })
                    }
                    SwashContent::SubpixelMask => None,
                }
            })
            .as_ref()
    }
}

pub fn paint_glyph(cr: &Context, glyph: &CachedGlyph, x: f64, y: f64, color: Color) {
    if glyph.is_color {
        let _ = cr.set_source_surface(&glyph.surface, x, y);
        let _ = cr.paint();
    } else {
        cairo_set_color(cr, color);
        let _ = cr.mask_surface(&glyph.surface, x, y);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextOverflow {
    Clip,
    Ellipsis,
}

#[derive(Debug)]
pub struct CachedText {
    pub text: String,
    pub width: f64,
    pub height: f64,
    pub font_size: i32,
    pub line_height: f64,
    pub wrap: bool,
    pub overflow: TextOverflow,
    pub buffer: Buffer,
    pub max_line_w: f64,
    pub line_count: usize,
    pub used: bool,
}

#[derive(Debug)]
pub struct TextCache<K: Eq + Hash> {
    entries: HashMap<K, CachedText>,
}

impl<K: Eq + Hash> Default for TextCache<K> {
    fn default() -> Self {
        Self {
            entries: HashMap::new(),
        }
    }
}

impl<K: Eq + Hash> TextCache<K> {
    pub fn sweep_unused(&mut self) {
        self.entries
            .retain(|_, entry| std::mem::take(&mut entry.used));
    }

    pub fn clear(&mut self) {
        self.entries.clear();
    }

    #[allow(clippy::too_many_arguments)]
    pub fn get_or_shape(
        &mut self,
        key: K,
        fonts: &mut FontSystem,
        text: &str,
        font_size: i32,
        line_height: f64,
        family: Family<'_>,
        max_width: Option<f64>,
        max_height: Option<f64>,
        wrap: bool,
        overflow: TextOverflow,
    ) -> &CachedText {
        let width_key = if wrap || matches!(overflow, TextOverflow::Ellipsis) {
            max_width.unwrap_or(0.0)
        } else {
            0.0
        };
        let height_key = max_height.unwrap_or(0.0);

        let shape = |fonts: &mut FontSystem| -> CachedText {
            let font_height = (font_size as f64 * line_height).max(1.0);
            let mut buffer = Buffer::new(fonts, Metrics::new(font_size as f32, font_height as f32));
            buffer.set_wrap(fonts, if wrap { Wrap::WordOrGlyph } else { Wrap::None });
            let buf_w = if wrap {
                max_width.map(|w| w as f32)
            } else {
                None
            };
            buffer.set_size(fonts, buf_w, max_height.map(|h| h as f32));

            let attrs = Attrs::new().family(family);
            buffer.set_text(fonts, text, &attrs, Shaping::Advanced);
            buffer.shape_until_scroll(fonts, true);

            if !wrap && matches!(overflow, TextOverflow::Ellipsis) {
                if let Some(w_limit) = max_width {
                    if buffer.layout_runs().any(|run| run.line_w > w_limit as f32) {
                        let boundaries: Vec<_> = text
                            .char_indices()
                            .map(|(offset, _)| offset)
                            .chain(std::iter::once(text.len()))
                            .collect();
                        let mut low = 0;
                        let mut high = boundaries.len() - 1;
                        let mut candidate = String::with_capacity(text.len() + '…'.len_utf8());
                        while low < high {
                            let middle = (low + high).div_ceil(2);
                            candidate.clear();
                            candidate.push_str(&text[..boundaries[middle]]);
                            candidate.push('…');
                            buffer.set_text(fonts, &candidate, &attrs, Shaping::Advanced);
                            buffer.shape_until_scroll(fonts, true);
                            if buffer.layout_runs().all(|run| run.line_w <= w_limit as f32) {
                                low = middle;
                            } else {
                                high = middle - 1;
                            }
                        }
                        candidate.clear();
                        candidate.push_str(&text[..boundaries[low]]);
                        candidate.push('…');
                        buffer.set_text(fonts, &candidate, &attrs, Shaping::Advanced);
                        buffer.shape_until_scroll(fonts, true);
                    }
                }
            }

            let mut max_line_w = 0.0_f64;
            let mut line_count = 0usize;
            for run in buffer.layout_runs() {
                max_line_w = max_line_w.max(run.line_w as f64);
                line_count += 1;
            }

            CachedText {
                text: text.to_owned(),
                width: width_key,
                height: height_key,
                font_size,
                line_height,
                wrap,
                overflow,
                buffer,
                max_line_w,
                line_count,
                used: true,
            }
        };

        let entry = self.entries.entry(key);
        let cached = match entry {
            std::collections::hash_map::Entry::Occupied(mut entry) => {
                let old = entry.get();
                if old.text != text
                    || old.width != width_key
                    || old.height != height_key
                    || old.font_size != font_size
                    || old.line_height != line_height
                    || old.wrap != wrap
                    || old.overflow != overflow
                {
                    entry.insert(shape(fonts));
                }
                entry.into_mut()
            }
            std::collections::hash_map::Entry::Vacant(entry) => entry.insert(shape(fonts)),
        };
        cached.used = true;
        cached
    }
}

/// Paints a pre-shaped `Buffer` using the shared `GlyphCache`.
#[allow(clippy::too_many_arguments)]
pub fn paint_buffer(
    cr: &Context,
    buffer: &Buffer,
    origin_x: f64,
    origin_y: f64,
    max_lines: usize,
    center_x_in: Option<f64>,
    color: Color,
    fonts: &mut FontSystem,
    swash: &mut SwashCache,
    glyph_cache: &mut GlyphCache,
) {
    for run in buffer.layout_runs().take(max_lines) {
        let offset_x = center_x_in
            .map(|box_w| (box_w - run.line_w as f64) / 2.0)
            .unwrap_or(0.0);
        let line_start_x = (origin_x + offset_x) as f32;
        let line_start_y = origin_y as f32 + run.line_y;

        for glyph in run.glyphs.iter() {
            let physical = glyph.physical((line_start_x, line_start_y), 1.0);
            if let Some(cached) = glyph_cache.get(fonts, swash, physical.cache_key) {
                let gx = (physical.x + cached.left) as f64;
                let gy = (physical.y - cached.top) as f64;
                paint_glyph(cr, cached, gx, gy, color);
            }
        }
    }
}

/// Shapes a standalone `Buffer` and returns `(max_width, total_height, buffer)`.
pub fn shape_text(
    fonts: &mut FontSystem,
    text: &str,
    font_size: f32,
    line_height_mult: f32,
    family: Family<'_>,
) -> (f64, f64, Buffer) {
    let line_height = (font_size * line_height_mult).max(1.0);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_buffers_reuse_and_clear() {
        let mut frames = FrameBuffers::default();
        let first = frames.next(16, 12);
        let ptr = first.to_raw_none();
        drop(first);
        let held = frames.next(16, 12);
        let reused = frames.next(16, 12);
        assert_eq!(reused.to_raw_none(), ptr);
        drop(held);
        drop(reused);
        frames.clear();
        assert!(frames.0[0].is_none() && frames.0[1].is_none());
    }

    #[test]
    fn glyph_cache_uses_a8_for_text_and_respects_limit() {
        let mut fonts = FontSystem::new();
        let mut swash = SwashCache::new();
        let mut cache = GlyphCache::default();
        let (_, _, buf) = shape_text(&mut fonts, "Hello 123", 14.0, 1.25, Family::SansSerif);
        let mut found = false;
        for run in buf.layout_runs() {
            for g in run.glyphs.iter() {
                let phys = g.physical((0.0, 0.0), 1.0);
                if let Some(cached) = cache.get(&mut fonts, &mut swash, phys.cache_key) {
                    if !cached.is_color {
                        assert_eq!(cached.surface.format(), Format::A8);
                        found = true;
                    }
                }
            }
        }
        assert!(found, "expected at least one A8 text glyph");
        assert!(cache.len() <= GlyphCache::LIMIT);
    }
}

/// Agnostic icon loading and caching module for Dock, AppMenu, and BoxedButton widgets.
/// This module handles freedesktop icon lookup, SVG rasterization via `resvg`,
/// PNG/JPEG decoding via `image`, and RGBA-to-BGRA pixel format conversion
/// for Cairo compatibility. It is entirely independent of any Window Manager.
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::Path;
use std::sync::{Arc, LazyLock, OnceLock, RwLock};

use freedesktop_icons::SizeScheme;
use image::imageops::FilterType;
use resvg::tiny_skia::{Pixmap, Transform};
use resvg::usvg::{Options, Tree};

use crate::desktop::{global_desktop_index, parse_raw_desktop};
use crate::runtime::get_backend_runtime_handle;

static DEFAULT_ICON_THEME: LazyLock<Option<String>> = LazyLock::new(linicon_theme::get_icon_theme);

// ==========================================
// ICON TYPES
// ==========================================

/// Controls whether `IconKey::app_id` should be resolved via `.desktop` files
/// before querying the icon theme.
#[derive(Clone, Copy, Debug, Default, Hash, PartialEq, Eq)]
pub enum IconLookupKind {
    /// Window `app_id`: look up `<app_id>.desktop` or `StartupWMClass` first.
    #[default]
    AppId,
    /// Already an icon name or file path (from `.desktop` `Icon=` or user config):
    /// skip `.desktop` resolution completely.
    IconName,
}

/// Unique cache key for an application icon.
/// Composed of the app_id/icon name, desired pixel size, icon theme name,
/// fallback path, and lookup kind.
#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub struct IconKey {
    pub app_id: String,
    pub size: u32,
    pub theme: Option<String>,
    pub fallback: Option<String>,
    pub kind: IconLookupKind,
}

impl IconKey {
    pub fn app_id(
        app_id: String,
        size: u32,
        theme: Option<String>,
        fallback: Option<String>,
    ) -> Self {
        Self {
            app_id,
            size,
            theme,
            fallback,
            kind: IconLookupKind::AppId,
        }
    }

    pub fn icon_name(
        name: String,
        size: u32,
        theme: Option<String>,
        fallback: Option<String>,
    ) -> Self {
        Self {
            app_id: name,
            size,
            theme,
            fallback,
            kind: IconLookupKind::IconName,
        }
    }
}

/// Represents the current loading state of an icon in the backend pixel cache.
#[derive(Clone, Debug)]
pub enum IconStatus {
    /// Icon lookup/rasterization is in progress on a background thread.
    Loading(Arc<()>),
    /// Icon has been successfully rasterized into pre-multiplied BGRA pixels.
    Ready {
        pixels: Arc<[u8]>,
        width: i32,
        height: i32,
        fallback: bool,
    },
    /// Icon could not be found via freedesktop lookup or fallback path.
    NotFound,
}

/// Unified icon cache with pinned keys (for active dock windows) and a bounded
/// LRU for on-demand icons (app-menu, boxed buttons).
#[derive(Debug)]
pub struct IconCache {
    entries: HashMap<IconKey, IconStatus>,
    pinned: HashSet<IconKey>,
    lru: VecDeque<IconKey>,
    max_unpinned: usize,
}

impl Default for IconCache {
    fn default() -> Self {
        Self::with_max_unpinned(Self::DEFAULT_MAX_UNPINNED)
    }
}

impl IconCache {
    pub const DEFAULT_MAX_UNPINNED: usize = 96;

    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_max_unpinned(max_unpinned: usize) -> Self {
        Self {
            entries: HashMap::new(),
            pinned: HashSet::new(),
            lru: VecDeque::new(),
            max_unpinned,
        }
    }

    pub fn get(&self, key: &IconKey) -> Option<&IconStatus> {
        self.entries.get(key)
    }

    pub fn contains_key(&self, key: &IconKey) -> bool {
        self.entries.contains_key(key)
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn insert(&mut self, key: IconKey, status: IconStatus) {
        let is_pinned = self.pinned.contains(&key);
        self.entries.insert(key.clone(), status);
        if !is_pinned {
            self.touch_unpinned(&key);
            self.evict_unpinned();
        }
    }

    /// Updates the set of pinned keys (e.g. active dock windows).
    /// Previously pinned keys that are no longer pinned (and not tracked in the
    /// unpinned LRU) are evicted immediately. Returns the pinned keys that are
    /// not yet present in the cache.
    pub fn sync_pinned(&mut self, next_pinned: HashSet<IconKey>) -> Vec<IconKey> {
        // Any newly pinned key is now owned by the pinned set rather than the unpinned LRU.
        self.lru.retain(|k| !next_pinned.contains(k));
        for old in self.pinned.difference(&next_pinned) {
            if !self.lru.iter().any(|k| k == old) {
                self.entries.remove(old);
            }
        }
        self.pinned = next_pinned;
        self.pinned
            .iter()
            .filter(|k| !self.entries.contains_key(*k))
            .cloned()
            .collect()
    }

    fn touch_unpinned(&mut self, key: &IconKey) {
        if let Some(pos) = self.lru.iter().position(|k| k == key) {
            self.lru.remove(pos);
        }
        self.lru.push_back(key.clone());
    }

    fn evict_unpinned(&mut self) {
        while self.lru.len() > self.max_unpinned {
            let Some(oldest) = self.lru.pop_front() else {
                break;
            };
            if !self.pinned.contains(&oldest) {
                self.entries.remove(&oldest);
            }
        }
    }
}

pub type SharedIconCache = Arc<RwLock<IconCache>>;

/// Returns the process-wide shared icon cache for all widgets (`dock`, `app-menu`, `boxed::button`).
pub fn shared_icon_cache() -> &'static SharedIconCache {
    static CACHE: OnceLock<SharedIconCache> = OnceLock::new();
    CACHE.get_or_init(|| Arc::new(RwLock::new(IconCache::new())))
}

// ==========================================
// ICON CACHE MANAGEMENT
// ==========================================

/// Checks if a given icon is already in the cache. If not, triggers an
/// asynchronous background load. When the icon finishes loading, `on_ready`
/// is called so that the caller can trigger a redraw notification.
pub fn ensure_icon_loaded(
    icon_cache: &SharedIconCache,
    icon_key: IconKey,
    on_ready: impl FnOnce(&IconKey) + Send + Sync + 'static,
) {
    let ticket = Arc::new(());
    {
        let Ok(mut cache) = icon_cache.write() else {
            return;
        };
        if cache.contains_key(&icon_key) {
            return;
        }
        cache.insert(icon_key.clone(), IconStatus::Loading(ticket.clone()));
    }
    let cache = Arc::clone(icon_cache);
    get_backend_runtime_handle().spawn(async move {
        let status = load_and_rasterize_icon_async(&icon_key).await;
        let ready = matches!(status, IconStatus::Ready { .. });
        {
            let Ok(mut cache) = cache.write() else {
                return;
            };
            // Closing and reopening a window can start another load for the same key.
            if !matches!(cache.get(&icon_key), Some(IconStatus::Loading(current)) if Arc::ptr_eq(current, &ticket))
            {
                return;
            }
            cache.insert(icon_key.clone(), status);
        }
        if ready {
            on_ready(&icon_key);
        }
    });
}

// ==========================================
// ICON LOADING (ASYNC)
// ==========================================

/// Main async entry point for icon loading.
/// Attempts to find the icon first, then falls back to the configured
/// fallback path if provided.
async fn load_and_rasterize_icon_async(icon: &IconKey) -> IconStatus {
    if let Some((pixels, width, height)) = fetch_icon_pixels(icon).await {
        return IconStatus::Ready {
            pixels: pixels.into(),
            width,
            height,
            fallback: false,
        };
    }

    let fallback_str = match &icon.fallback {
        Some(path) if Path::new(path).is_file() => path.clone(),
        _ => return IconStatus::NotFound,
    };

    let fb_key = IconKey::icon_name(
        fallback_str,
        icon.size,
        icon.theme.clone(),
        icon.fallback.clone(),
    );

    match fetch_icon_pixels(&fb_key).await {
        Some((pixels, width, height)) => IconStatus::Ready {
            pixels: pixels.into(),
            width,
            height,
            fallback: true,
        },
        None => IconStatus::NotFound,
    }
}

// ==========================================
// ICON RESOLUTION (FREEDESKTOP)
// ==========================================

fn get_icon_from_desktop_file(app_id: &str) -> Option<String> {
    if app_id.is_empty() || app_id.contains('/') {
        return None;
    }
    let dirs = xdg::BaseDirectories::new();
    let entry = dirs
        .find_data_file(format!("applications/{app_id}.desktop"))
        .and_then(|path| std::fs::read_to_string(path).ok());
    if let Some(raw) = entry.as_deref().and_then(parse_raw_desktop) {
        if !raw.hidden {
            if let Some(icon) = raw.icon.filter(|s| !s.is_empty()) {
                return Some(icon);
            }
        }
    }

    // Some windows use StartupWMClass, different casing, or their resolved binary
    // name instead of the desktop file ID. Fall back to the shared XDG index.
    global_desktop_index()
        .lookup_icon(app_id)
        .map(str::to_owned)
}

fn lookup_icon_candidates(
    candidates: &[String],
    size_u16: u16,
    effective_theme: Option<&str>,
    load: &impl Fn(&Path) -> Option<(Vec<u8>, i32, i32)>,
) -> Option<(Vec<u8>, i32, i32)> {
    for name in candidates {
        let path = Path::new(name);
        if path.is_absolute() {
            if let Some(image) = load(path) {
                return Some(image);
            }
            continue;
        }
        let mut builder = freedesktop_icons::lookup(name)
            .with_size(size_u16)
            .with_size_scheme(SizeScheme::LargerClosest)
            .with_cache();
        if let Some(t) = effective_theme {
            builder = builder.with_theme(t);
        }
        if let Some(image) = builder.find().and_then(|path| load(&path)) {
            return Some(image);
        }
    }
    None
}

fn build_names_to_try(app_id: &str, kind: IconLookupKind) -> Vec<String> {
    let mut names_to_try = Vec::with_capacity(4);
    if kind == IconLookupKind::AppId {
        if let Some(desktop_icon_name) = get_icon_from_desktop_file(app_id) {
            names_to_try.push(desktop_icon_name);
        }
    }

    let (app_id_lower, app_id_short) = generate_search_variants(app_id);
    for name in [app_id.to_owned(), app_id_lower, app_id_short] {
        if !name.is_empty() && !names_to_try.contains(&name) {
            names_to_try.push(name);
        }
    }
    names_to_try
}

/// Fetches the raw BGRA pixel data for the given icon key.
/// Runs the blocking filesystem I/O and image processing on a dedicated
/// Tokio blocking thread to avoid stalling the async executor.
async fn fetch_icon_pixels(icon: &IconKey) -> Option<(Vec<u8>, i32, i32)> {
    let (app_id, theme, size, kind) = (
        icon.app_id.clone(),
        icon.theme.clone(),
        icon.size,
        icon.kind,
    );

    tokio::task::spawn_blocking(move || {
        let load = |path: &Path| {
            let mut pixels = process_image_file(path, size)?;
            swizzle_rgba_to_bgra(&mut pixels);
            Some((pixels, size as i32, size as i32))
        };
        let path = Path::new(&app_id);
        if path.is_file() {
            return load(path);
        }

        let names_to_try = build_names_to_try(&app_id, kind);
        let size_u16 = size.min(u16::MAX as u32) as u16;
        let effective_theme = theme
            .as_deref()
            .filter(|t| !t.is_empty())
            .or(DEFAULT_ICON_THEME.as_deref());

        if let Some(image) = lookup_icon_candidates(&names_to_try, size_u16, effective_theme, &load)
        {
            return Some(image);
        }

        // Fallback for suffixed app IDs (e.g. `antigravity-app`, `code-oss`) when
        // neither a matching desktop entry nor an exact icon name exists.
        if kind == IconLookupKind::AppId {
            let (_, app_id_short) = generate_search_variants(&app_id);
            if let Some((prefix, _)) = app_id_short.rsplit_once('-') {
                if !prefix.is_empty() {
                    let mut fallback_names = Vec::new();
                    if let Some(desktop_icon_name) = get_icon_from_desktop_file(prefix) {
                        if !names_to_try.contains(&desktop_icon_name) {
                            fallback_names.push(desktop_icon_name);
                        }
                    }
                    let prefix_owned = prefix.to_owned();
                    if !names_to_try.contains(&prefix_owned)
                        && !fallback_names.contains(&prefix_owned)
                    {
                        fallback_names.push(prefix_owned);
                    }
                    return lookup_icon_candidates(
                        &fallback_names,
                        size_u16,
                        effective_theme,
                        &load,
                    );
                }
            }
        }
        None
    })
    .await
    .unwrap_or(None)
}

// ==========================================
// IMAGE PROCESSING
// ==========================================

/// Dispatches image processing based on file extension (SVG vs raster).
fn process_image_file(path: &Path, size: u32) -> Option<Vec<u8>> {
    let extension = path.extension().and_then(|s| s.to_str()).unwrap_or("");
    match extension {
        "svg" => rasterize_svg(path, size),
        "png" | "jpg" | "jpeg" => decode_and_resize_raster(path, size),
        _ => None,
    }
}

/// Rasterizes an SVG file to RGBA pixels at the given target size using `resvg`.
fn rasterize_svg(path: &Path, size: u32) -> Option<Vec<u8>> {
    let svg_data = std::fs::read(path).ok()?;
    let opt = Options::default();
    let tree = Tree::from_data(&svg_data, &opt).ok()?;
    let mut pixmap = Pixmap::new(size, size)?;

    let svg_size = tree.size();
    let scale = (size as f32 / svg_size.width()).min(size as f32 / svg_size.height());
    let transform = Transform::from_scale(scale, scale);

    resvg::render(&tree, transform, &mut pixmap.as_mut());
    Some(pixmap.take())
}

/// Decodes a raster image (PNG/JPEG) and resizes it to the target size.
/// Pre-multiplies alpha for Cairo compatibility.
fn decode_and_resize_raster(path: &Path, size: u32) -> Option<Vec<u8>> {
    let img = image::open(path).ok()?;
    let resized = img.resize_exact(size, size, FilterType::Lanczos3);
    let mut rgba_img = resized.into_rgba8();

    for pixel in rgba_img.pixels_mut() {
        let alpha = pixel[3] as f32 / 255.0;
        pixel[0] = (pixel[0] as f32 * alpha) as u8;
        pixel[1] = (pixel[1] as f32 * alpha) as u8;
        pixel[2] = (pixel[2] as f32 * alpha) as u8;
    }
    Some(rgba_img.into_raw())
}

/// Converts RGBA pixel data to BGRA format (required by Cairo's ARgb32).
#[inline(always)]
fn swizzle_rgba_to_bgra(pixels: &mut [u8]) {
    for chunk in pixels.chunks_exact_mut(4) {
        let r = chunk[0];
        let b = chunk[2];
        chunk[0] = b;
        chunk[2] = r;
    }
}

/// Generates lowercase and short (last dot-segment) variants of an app_id
/// for fuzzy icon lookup.
fn generate_search_variants(app_id: &str) -> (String, String) {
    let app_id_lower = app_id.to_lowercase();
    let app_id_short = app_id_lower
        .split('.')
        .next_back()
        .unwrap_or(&app_id_lower)
        .to_string();
    (app_id_lower, app_id_short)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icon_name_lookup_skips_desktop_file_resolution() {
        let names = build_names_to_try("org.example.App", IconLookupKind::IconName);
        assert_eq!(names, vec!["org.example.App", "org.example.app", "app"]);
    }

    #[test]
    fn bounded_lru_evicts_unpinned_while_preserving_pinned() {
        let mut cache = IconCache::with_max_unpinned(2);
        let pinned = IconKey::app_id("dock-app".into(), 32, None, None);
        let mut set = HashSet::new();
        set.insert(pinned.clone());
        let missing = cache.sync_pinned(set);
        assert_eq!(missing, vec![pinned.clone()]);
        cache.insert(pinned.clone(), IconStatus::NotFound);

        let a = IconKey::icon_name("a".into(), 32, None, None);
        let b = IconKey::icon_name("b".into(), 32, None, None);
        let c = IconKey::icon_name("c".into(), 32, None, None);
        cache.insert(a.clone(), IconStatus::NotFound);
        cache.insert(b.clone(), IconStatus::NotFound);
        cache.insert(c.clone(), IconStatus::NotFound);

        // Pinned key is preserved; oldest unpinned (`a`) is evicted.
        assert!(cache.contains_key(&pinned));
        assert!(!cache.contains_key(&a));
        assert!(cache.contains_key(&b));
        assert!(cache.contains_key(&c));

        // Unpinning `pinned` removes it since it is not in the unpinned LRU.
        cache.sync_pinned(HashSet::new());
        assert!(!cache.contains_key(&pinned));
    }
}

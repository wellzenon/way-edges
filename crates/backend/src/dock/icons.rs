/// Agnostic icon loading and caching module for the Dock widget.
/// This module handles freedesktop icon lookup, SVG rasterization via `resvg`,
/// PNG/JPEG decoding via `image`, and RGBA-to-BGRA pixel format conversion
/// for Cairo compatibility. It is entirely independent of any Window Manager.
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, RwLock};

use image::imageops::FilterType;
use resvg::tiny_skia::{Pixmap, Transform};
use resvg::usvg::{Options, Tree};

use crate::runtime::get_backend_runtime_handle;

// ==========================================
// ICON TYPES
// ==========================================

/// Unique cache key for an application icon.
/// Composed of the app_id, desired pixel size, icon theme name, and fallback path.
#[derive(Clone, Debug, Hash, PartialEq, Eq)]
pub struct IconKey {
    pub app_id: String,
    pub size: u32,
    pub theme: Option<String>,
    pub fallback: Option<String>,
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

// ==========================================
// ICON CACHE MANAGEMENT
// ==========================================

/// Checks if a given icon is already in the cache. If not, triggers an
/// asynchronous background load. When the icon finishes loading, `on_ready`
/// is called so that the caller can trigger a redraw notification.
pub fn ensure_icon_loaded(
    icon_cache: &Arc<RwLock<HashMap<IconKey, IconStatus>>>,
    icon_key: IconKey,
    on_ready: impl FnOnce(&IconKey) + Send + Sync + 'static,
) {
    let ticket = Arc::new(());
    {
        let mut cache = icon_cache.write().unwrap();
        let std::collections::hash_map::Entry::Vacant(slot) = cache.entry(icon_key.clone()) else {
            return;
        };
        slot.insert(IconStatus::Loading(ticket.clone()));
    }
    let cache = Arc::clone(icon_cache);
    get_backend_runtime_handle().spawn(async move {
        let status = load_and_rasterize_icon_async(&icon_key).await;
        let ready = matches!(status, IconStatus::Ready { .. });
        {
            let mut cache = cache.write().unwrap();
            // Closing and reopening a window can start another load for the same key.
            if !matches!(cache.get(&icon_key), Some(IconStatus::Loading(current)) if Arc::ptr_eq(current, &ticket)) {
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
/// Attempts to find the icon by app_id first, then falls back to the configured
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

    let fb_key = IconKey {
        app_id: fallback_str,
        size: icon.size,
        theme: icon.theme.clone(),
        fallback: icon.fallback.clone(),
    };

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

#[derive(Debug, PartialEq, Eq)]
struct DesktopEntry<'a> {
    icon: &'a str,
    class: Option<&'a str>,
    exec: Option<&'a str>,
    no_display: bool,
}

/// Only read the main entry; desktop actions can have their own icons.
fn desktop_entry(content: &str) -> Option<DesktopEntry<'_>> {
    let mut lines = content.lines().map(str::trim);
    lines.find(|line| *line == "[Desktop Entry]")?;
    let mut icon = None;
    let mut class = None;
    let mut exec = None;
    let mut no_display = false;
    for line in lines.take_while(|line| !line.starts_with('[')) {
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let value = value.trim();
        if value.is_empty() {
            continue;
        }
        match key.trim() {
            "Icon" => icon = Some(value),
            "StartupWMClass" => class = Some(value),
            "Exec" => exec = Some(value),
            "Hidden" if value.eq_ignore_ascii_case("true") => return None,
            "NoDisplay" => no_display = value.eq_ignore_ascii_case("true"),
            _ => {}
        }
    }
    Some(DesktopEntry {
        icon: icon?,
        class,
        exec,
        no_display,
    })
}

/// Extracts the executable path or name from a Freedesktop `Exec=` value,
/// handling quotes, backslash escapes, and leading `env VAR=VAL` wrappers.
fn exec_command(exec: &str) -> Option<String> {
    let mut chars = exec.chars().peekable();
    let mut in_env = false;
    let mut skip_next = false;

    loop {
        while chars.peek().is_some_and(|c| c.is_whitespace()) {
            chars.next();
        }
        chars.peek()?;

        let mut token = String::new();
        let mut quote: Option<char> = None;
        while let Some(ch) = chars.next() {
            match quote {
                Some(q) if ch == q => quote = None,
                Some('"') if ch == '\\' => {
                    if let Some(escaped) = chars.next() {
                        token.push(escaped);
                    }
                }
                Some(_) => token.push(ch),
                None if ch == '"' || ch == '\'' => quote = Some(ch),
                None if ch == '\\' => {
                    if let Some(escaped) = chars.next() {
                        token.push(escaped);
                    }
                }
                None if ch.is_whitespace() => break,
                None => token.push(ch),
            }
        }

        if token.is_empty() {
            continue;
        }
        if skip_next {
            skip_next = false;
            continue;
        }
        if !in_env {
            let base = Path::new(&token)
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or(&token);
            if base == "env" {
                in_env = true;
                continue;
            }
            return Some(token);
        }
        if matches!(token.as_str(), "-u" | "--unset" | "-C" | "--chdir") {
            skip_next = true;
            continue;
        }
        if token.contains('=') || token.starts_with('-') {
            continue;
        }
        return Some(token);
    }
}

fn is_generic_launcher(name: &str) -> bool {
    matches!(
        name,
        "sh" | "bash"
            | "dash"
            | "zsh"
            | "fish"
            | "env"
            | "flatpak"
            | "snap"
            | "xdg-open"
            | "gio"
            | "python"
            | "python3"
            | "node"
            | "java"
    )
}

fn resolve_exec_names(exec: &str, path_dirs: &[PathBuf]) -> Vec<String> {
    let Some(cmd) = exec_command(exec) else {
        return Vec::new();
    };
    let mut names = Vec::with_capacity(2);
    if let Some(name) = Path::new(&cmd).file_name().and_then(|s| s.to_str()) {
        names.push(name.to_lowercase());
    }
    let resolved = if cmd.contains('/') {
        Some(PathBuf::from(&cmd))
    } else {
        path_dirs
            .iter()
            .map(|dir| dir.join(&cmd))
            .find(|path| path.is_file())
    };
    if let Some(real_name) = resolved
        .and_then(|path| {
            std::fs::canonicalize(&path)
                .ok()
                .or_else(|| std::fs::read_link(&path).ok())
        })
        .and_then(|path| {
            path.file_name()
                .and_then(|s| s.to_str())
                .map(str::to_lowercase)
        })
    {
        if !names.contains(&real_name) {
            names.push(real_name);
        }
    }
    names
}

#[derive(Default)]
struct DesktopIndex {
    by_class: HashMap<String, String>,
    by_id_lower: HashMap<String, String>,
    by_exec: HashMap<String, String>,
}

impl DesktopIndex {
    fn insert(&mut self, stem: Option<&str>, entry: &DesktopEntry<'_>, exec_names: &[String]) {
        if let Some(class) = entry.class {
            self.by_class
                .entry(class.to_owned())
                .or_insert_with(|| entry.icon.to_owned());
            self.by_id_lower
                .entry(class.to_lowercase())
                .or_insert_with(|| entry.icon.to_owned());
        }
        if let Some(stem) = stem {
            self.by_id_lower
                .entry(stem.to_lowercase())
                .or_insert_with(|| entry.icon.to_owned());
        }
        if !entry.no_display {
            for name in exec_names {
                if !is_generic_launcher(name) {
                    self.by_exec
                        .entry(name.clone())
                        .or_insert_with(|| entry.icon.to_owned());
                }
            }
        }
    }

    fn lookup(&self, app_id: &str) -> Option<&str> {
        if let Some(icon) = self.by_class.get(app_id) {
            return Some(icon);
        }
        let lower = app_id.to_lowercase();
        self.by_id_lower
            .get(&lower)
            .or_else(|| self.by_exec.get(&lower))
            .map(String::as_str)
    }
}

fn get_icon_from_desktop_file(app_id: &str) -> Option<String> {
    if app_id.is_empty() || app_id.contains('/') {
        return None;
    }
    let dirs = xdg::BaseDirectories::new();
    let entry = dirs
        .find_data_file(format!("applications/{app_id}.desktop"))
        .and_then(|path| std::fs::read_to_string(path).ok());
    if let Some(entry) = entry.as_deref().and_then(desktop_entry) {
        return Some(entry.icon.to_owned());
    }

    // Some windows use StartupWMClass, different casing, or their resolved binary
    // name instead of the desktop file ID. Scan XDG directories once on first miss.
    static DESKTOP_INDEX: LazyLock<DesktopIndex> = LazyLock::new(|| {
        let mut index = DesktopIndex::default();
        let path_dirs: Vec<PathBuf> = std::env::var_os("PATH")
            .map(|paths| std::env::split_paths(&paths).collect())
            .unwrap_or_default();
        for path in xdg::BaseDirectories::new().list_data_files_once("applications") {
            if path.extension().is_none_or(|ext| ext != "desktop") || !path.is_file() {
                continue;
            }
            let Ok(content) = std::fs::read_to_string(&path) else {
                continue;
            };
            let Some(entry) = desktop_entry(&content) else {
                continue;
            };
            let stem = path.file_stem().and_then(|s| s.to_str());
            let exec_names = if entry.no_display {
                Vec::new()
            } else {
                entry
                    .exec
                    .map(|exec| resolve_exec_names(exec, &path_dirs))
                    .unwrap_or_default()
            };
            index.insert(stem, &entry, &exec_names);
        }
        index
    });
    DESKTOP_INDEX.lookup(app_id).map(str::to_owned)
}

fn lookup_icon_candidates(
    candidates: &[String],
    ordered_sizes: &[u16],
    theme: Option<&str>,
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
        for &size_u16 in ordered_sizes {
            let mut builder = freedesktop_icons::lookup(name).with_size(size_u16);
            if let Some(t) = theme {
                if !t.is_empty() {
                    builder = builder.with_theme(t);
                }
            }
            if let Some(image) = builder.find().and_then(|path| load(&path)) {
                return Some(image);
            }
        }
    }
    None
}

/// Fetches the raw BGRA pixel data for the given icon key.
/// Runs the blocking filesystem I/O and image processing on a dedicated
/// Tokio blocking thread to avoid stalling the async executor.
async fn fetch_icon_pixels(icon: &IconKey) -> Option<(Vec<u8>, i32, i32)> {
    let (app_id, theme, size) = (icon.app_id.to_string(), icon.theme.clone(), icon.size);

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

        let (app_id_lower, app_id_short) = generate_search_variants(&app_id);
        let ordered_sizes = generate_ordered_sizes(size);
        let theme_ref = theme.as_deref();

        let mut names_to_try = Vec::new();

        if let Some(desktop_icon_name) = get_icon_from_desktop_file(&app_id) {
            names_to_try.push(desktop_icon_name);
        }

        for name in [app_id.clone(), app_id_lower, app_id_short.clone()] {
            if !names_to_try.contains(&name) {
                names_to_try.push(name);
            }
        }

        if let Some(image) = lookup_icon_candidates(&names_to_try, &ordered_sizes, theme_ref, &load)
        {
            return Some(image);
        }

        // Fallback for suffixed app IDs (e.g. `antigravity-app`, `code-oss`) when
        // neither a matching desktop entry nor an exact icon name exists.
        if let Some((prefix, _)) = app_id_short.rsplit_once('-') {
            if !prefix.is_empty() {
                let mut fallback_names = Vec::new();
                if let Some(desktop_icon_name) = get_icon_from_desktop_file(prefix) {
                    if !names_to_try.contains(&desktop_icon_name) {
                        fallback_names.push(desktop_icon_name);
                    }
                }
                let prefix_owned = prefix.to_owned();
                if !names_to_try.contains(&prefix_owned) && !fallback_names.contains(&prefix_owned)
                {
                    fallback_names.push(prefix_owned);
                }
                return lookup_icon_candidates(&fallback_names, &ordered_sizes, theme_ref, &load);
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

/// Generates an ordered list of standard icon sizes to try, starting from
/// the closest size >= target and then falling back to smaller sizes.
fn generate_ordered_sizes(target_size: u32) -> Vec<u16> {
    const STANDARD_SIZES: [u16; 21] = [
        8, 16, 20, 22, 24, 28, 32, 36, 42, 44, 48, 64, 72, 96, 128, 150, 192, 256, 384, 512, 1024,
    ];
    let partition_point = STANDARD_SIZES.partition_point(|&x| x < target_size as u16);
    STANDARD_SIZES[partition_point..]
        .iter()
        .chain(STANDARD_SIZES[..partition_point].iter().rev())
        .copied()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_class_and_exec_after_absolute_icon_path() {
        let content = "[Desktop Entry]\nIcon=/opt/example/icon.png\nExec=/usr/bin/example %U\nStartupWMClass=org.example.dev\n";
        assert_eq!(
            desktop_entry(content),
            Some(DesktopEntry {
                icon: "/opt/example/icon.png",
                class: Some("org.example.dev"),
                exec: Some("/usr/bin/example %U"),
                no_display: false,
            })
        );
    }

    #[test]
    fn ignores_action_icons_classes_and_hidden_entries() {
        let content = "[Desktop Entry]\nIcon=example\n[Desktop Action New]\nIcon=new\nStartupWMClass=other\nExec=/usr/bin/other\n";
        assert_eq!(
            desktop_entry(content),
            Some(DesktopEntry {
                icon: "example",
                class: None,
                exec: None,
                no_display: false,
            })
        );
        assert_eq!(desktop_entry(&content.replace("Icon=example", "")), None);
        assert_eq!(
            desktop_entry("[Desktop Entry]\nIcon=example\nHidden=true\n"),
            None
        );
    }

    #[test]
    fn parses_exec_command_variants() {
        assert_eq!(
            exec_command("/usr/bin/antigravity %U").as_deref(),
            Some("/usr/bin/antigravity")
        );
        assert_eq!(
            exec_command("\"/usr/lib/librewolf/librewolf\" \"-taskbar-tab\" \"id\"").as_deref(),
            Some("/usr/lib/librewolf/librewolf")
        );
        assert_eq!(
            exec_command("/opt/My\\ App/my-app %U").as_deref(),
            Some("/opt/My App/my-app")
        );
        assert_eq!(
            exec_command("env UBUNTU_MENUPROXY=0 tenacity %F").as_deref(),
            Some("tenacity")
        );
        assert_eq!(
            exec_command("/usr/bin/env -u DISPLAY FOO=1 /opt/foo/foo-app %U").as_deref(),
            Some("/opt/foo/foo-app")
        );
        assert_eq!(exec_command("env FOO=1"), None);
    }

    #[test]
    fn resolves_exec_symlink_target_name() {
        let unique = format!(
            "way-edges-icon-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        );
        let dir = std::env::temp_dir().join(unique);
        std::fs::create_dir_all(&dir).unwrap();
        let target = dir.join("antigravity-app");
        let link = dir.join("antigravity");
        std::fs::write(&target, b"").unwrap();
        std::os::unix::fs::symlink(&target, &link).unwrap();

        let exec = format!("{} %U", link.display());
        let names = resolve_exec_names(&exec, &[]);
        assert_eq!(names, vec!["antigravity", "antigravity-app"]);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn desktop_index_resolves_class_case_and_exec_with_precedence() {
        let mut index = DesktopIndex::default();
        let main = DesktopEntry {
            icon: "antigravity",
            class: Some("Antigravity"),
            exec: Some("/usr/bin/antigravity %U"),
            no_display: false,
        };
        index.insert(
            Some("antigravity"),
            &main,
            &["antigravity".into(), "antigravity-app".into()],
        );

        let helper = DesktopEntry {
            icon: "helper-icon",
            class: Some("antigravity-helper"),
            exec: Some("/usr/bin/antigravity --helper"),
            no_display: true,
        };
        index.insert(
            Some("antigravity-helper"),
            &helper,
            &["antigravity".into(), "antigravity-app".into()],
        );

        let shell_entry = DesktopEntry {
            icon: "shell-app",
            class: None,
            exec: Some("sh -c foo"),
            no_display: false,
        };
        index.insert(Some("shell-app"), &shell_entry, &["sh".into()]);

        assert_eq!(index.lookup("Antigravity"), Some("antigravity"));
        assert_eq!(index.lookup("antigravity"), Some("antigravity"));
        assert_eq!(index.lookup("antigravity-app"), Some("antigravity"));
        assert_eq!(index.lookup("antigravity-helper"), Some("helper-icon"));
        assert_eq!(index.lookup("sh"), None);
    }
}

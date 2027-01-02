//! Shared Freedesktop `.desktop` discovery, parsing, and lookup index.
//!
//! Used as the single source of truth by `apps`, `icons`, and `session`.

pub mod exec;

use std::collections::hash_map::Entry;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use exec::{is_generic_launcher, path_dirs, resolve_exec_names};

#[derive(Debug, Default)]
pub struct RawDesktopEntry {
    pub entry_type: Option<String>,
    pub name: Option<String>,
    pub localized_names: HashMap<String, String>,
    pub generic_name: Option<String>,
    pub comment: Option<String>,
    pub keywords: Vec<String>,
    pub icon: Option<String>,
    pub exec: Option<String>,
    pub try_exec: Option<String>,
    pub path: Option<String>,
    pub terminal: bool,
    pub hidden: bool,
    pub no_display: bool,
    pub startup_wm_class: Option<String>,
}

fn parse_bool(val: &str) -> bool {
    val.eq_ignore_ascii_case("true") || val == "1"
}

/// Full parser for the `[Desktop Entry]` section of a `.desktop` file.
/// Ignores `[Desktop Action ...]` and other subsequent sections.
pub fn parse_raw_desktop(content: &str) -> Option<RawDesktopEntry> {
    let mut lines = content.lines().map(str::trim);
    lines.find(|line| *line == "[Desktop Entry]")?;

    let mut raw = RawDesktopEntry::default();
    for line in lines.take_while(|line| !line.starts_with('[')) {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let key = key.trim();
        let value = value.trim();
        if value.is_empty() {
            continue;
        }

        if let Some(locale) = key.strip_prefix("Name[").and_then(|s| s.strip_suffix(']')) {
            raw.localized_names
                .insert(locale.to_string(), value.to_string());
            continue;
        }

        match key {
            "Type" => raw.entry_type = Some(value.to_string()),
            "Name" => raw.name = Some(value.to_string()),
            "GenericName" => raw.generic_name = Some(value.to_string()),
            "Comment" => raw.comment = Some(value.to_string()),
            "Keywords" => {
                raw.keywords = value
                    .split(';')
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(ToOwned::to_owned)
                    .collect();
            }
            "Icon" => raw.icon = Some(value.to_string()),
            "Exec" => raw.exec = Some(value.to_string()),
            "TryExec" => raw.try_exec = Some(value.to_string()),
            "Path" => raw.path = Some(value.to_string()),
            "Terminal" => raw.terminal = parse_bool(value),
            "Hidden" => raw.hidden = parse_bool(value),
            "NoDisplay" => raw.no_display = parse_bool(value),
            "StartupWMClass" => raw.startup_wm_class = Some(value.to_string()),
            _ => {}
        }
    }
    Some(raw)
}

/// Returns deduplicated XDG + Flatpak + host `applications` directories in
/// priority order.
pub fn application_dirs() -> Vec<PathBuf> {
    let xdg_dirs = xdg::BaseDirectories::new();
    let mut dirs = Vec::new();
    let mut seen = HashSet::new();
    let mut push_unique = |path: PathBuf| {
        if seen.insert(path.clone()) {
            dirs.push(path);
        }
    };

    if let Some(data_home) = xdg_dirs.get_data_home() {
        push_unique(data_home.join("applications"));
        push_unique(data_home.join("flatpak/exports/share/applications"));
    }
    for data_dir in xdg_dirs.get_data_dirs() {
        push_unique(data_dir.join("applications"));
        push_unique(data_dir.join("flatpak/exports/share/applications"));
    }
    push_unique(PathBuf::from("/var/lib/flatpak/exports/share/applications"));
    push_unique(PathBuf::from("/run/host/usr/share/applications"));
    push_unique(PathBuf::from("/run/host/share/applications"));

    dirs
}

/// Lists all `.desktop` files across `dirs` in priority order, sorted
/// deterministically within each directory and deduplicated by desktop file ID.
pub fn list_desktop_files_in(dirs: &[PathBuf]) -> Vec<(String, PathBuf)> {
    let mut seen_ids = HashSet::new();
    let mut files = Vec::new();

    for base_dir in dirs {
        if !base_dir.is_dir() {
            continue;
        }
        let mut dir_entries: Vec<(String, PathBuf)> = walkdir::WalkDir::new(base_dir)
            .follow_links(true)
            .into_iter()
            .filter_map(Result::ok)
            .filter_map(|entry| {
                let path = entry.path();
                if !path.is_file()
                    || !path
                        .extension()
                        .is_some_and(|ext| ext.eq_ignore_ascii_case("desktop"))
                {
                    return None;
                }
                let rel = path.strip_prefix(base_dir).ok()?;
                let id = rel
                    .components()
                    .map(|c| c.as_os_str().to_string_lossy())
                    .collect::<Vec<_>>()
                    .join("-");
                Some((id, path.to_path_buf()))
            })
            .collect();
        dir_entries.sort_by(|a, b| a.1.cmp(&b.1));

        for (id, path) in dir_entries {
            if seen_ids.insert(id.clone()) {
                files.push((id, path));
            }
        }
    }
    files
}

/// Lists all `.desktop` files across standard XDG `applications` directories
/// in priority order, deduplicated by desktop file ID.
pub fn list_desktop_files() -> Vec<(String, PathBuf)> {
    list_desktop_files_in(&application_dirs())
}

#[derive(Debug, Clone)]
pub struct IndexedDesktop {
    pub path: PathBuf,
    pub icon: Option<String>,
    pub has_exec: bool,
    pub no_display: bool,
}

/// Process-wide index mapping desktop stems, `StartupWMClass`, dotted suffixes,
/// and `Exec=` binary/symlink targets to their `.desktop` metadata.
#[derive(Debug, Default)]
pub struct DesktopIndex {
    entries: Vec<IndexedDesktop>,
    by_stem_exact: HashMap<String, usize>,
    by_class_exact: HashMap<String, usize>,
    by_stem_lower: HashMap<String, usize>,
    by_class_lower: HashMap<String, usize>,
    by_dot_suffix: HashMap<String, usize>,
    by_exec: HashMap<String, usize>,
}

static DESKTOP_INDEX: OnceLock<DesktopIndex> = OnceLock::new();

/// Returns the process-wide shared `.desktop` index (scanned once on first miss).
pub fn global_desktop_index() -> &'static DesktopIndex {
    DESKTOP_INDEX.get_or_init(|| {
        let dirs = application_dirs();
        let path_dirs = path_dirs();
        DesktopIndex::from_dirs(&dirs, &path_dirs)
    })
}

impl DesktopIndex {
    pub fn from_dirs(dirs: &[PathBuf], path_dirs: &[PathBuf]) -> Self {
        let mut index = Self::default();

        for (_, path) in list_desktop_files_in(dirs) {
            let Ok(content) = std::fs::read_to_string(&path) else {
                continue;
            };
            let Some(raw) = parse_raw_desktop(&content) else {
                continue;
            };
            if raw.hidden {
                continue;
            }
            let exec = raw.exec.as_deref().map(str::trim).filter(|s| !s.is_empty());
            let icon = raw
                .icon
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToOwned::to_owned);
            if exec.is_none() && icon.is_none() {
                continue;
            }

            let no_display = raw.no_display;
            let stem = path.file_stem().and_then(|s| s.to_str());
            let wm_class = raw
                .startup_wm_class
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty());
            let exec_names = if no_display {
                Vec::new()
            } else {
                exec.map(|e| resolve_exec_names(e, path_dirs))
                    .unwrap_or_default()
            };

            let entry_idx = index.entries.len();
            index.entries.push(IndexedDesktop {
                path: path.clone(),
                icon,
                has_exec: exec.is_some(),
                no_display,
            });
            index.insert_keys(entry_idx, stem, wm_class, no_display, &exec_names);
        }

        index
    }

    fn insert_keys(
        &mut self,
        entry_idx: usize,
        stem: Option<&str>,
        wm_class: Option<&str>,
        no_display: bool,
        exec_names: &[String],
    ) {
        if let Some(stem) = stem {
            insert_preferred(
                &mut self.by_stem_exact,
                &self.entries,
                stem.to_owned(),
                entry_idx,
                no_display,
            );
            insert_preferred(
                &mut self.by_stem_lower,
                &self.entries,
                stem.to_lowercase(),
                entry_idx,
                no_display,
            );
            if !no_display && stem.contains('.') {
                if let Some(last) = stem.rsplit('.').next() {
                    let last_lower = last.to_lowercase();
                    if !last_lower.is_empty() && last_lower != "desktop" {
                        insert_preferred(
                            &mut self.by_dot_suffix,
                            &self.entries,
                            last_lower,
                            entry_idx,
                            no_display,
                        );
                    }
                }
            }
        }

        if let Some(class) = wm_class {
            insert_preferred(
                &mut self.by_class_exact,
                &self.entries,
                class.to_owned(),
                entry_idx,
                no_display,
            );
            insert_preferred(
                &mut self.by_class_lower,
                &self.entries,
                class.to_lowercase(),
                entry_idx,
                no_display,
            );
        }

        if !no_display {
            for name in exec_names {
                if !is_generic_launcher(name) {
                    insert_preferred(
                        &mut self.by_exec,
                        &self.entries,
                        name.clone(),
                        entry_idx,
                        no_display,
                    );
                }
            }
        }
    }

    /// Resolves `app_id` with exact/case-insensitive stem, `StartupWMClass`,
    /// dotted alias, and `Exec=` target matching, plus a `-<suffix>` fallback.
    pub fn lookup(&self, app_id: &str) -> Option<&IndexedDesktop> {
        let app_id = app_id.trim();
        if app_id.is_empty() {
            return None;
        }
        if let Some(entry) = self.lookup_primary(app_id) {
            return Some(entry);
        }

        // Secondary fallback for suffixed app IDs (e.g. `antigravity-app` -> `antigravity`,
        // `code-oss` -> `code`) when Exec points to a wrapper script rather than a symlink.
        if let Some((prefix, _)) = app_id.rsplit_once('-') {
            if !prefix.is_empty() {
                if let Some(entry) = self.lookup_primary(prefix) {
                    return Some(entry);
                }
            }
        }
        if let Some(last) = app_id.rsplit('.').next().filter(|last| *last != app_id) {
            if let Some((prefix, _)) = last.rsplit_once('-') {
                if !prefix.is_empty() {
                    return self.lookup_primary(prefix);
                }
            }
        }

        None
    }

    /// Resolves `app_id` to a launchable `.desktop` path (requires `Exec=`).
    pub fn lookup_launchable_path(&self, app_id: &str) -> Option<&Path> {
        self.lookup(app_id)
            .filter(|entry| entry.has_exec)
            .map(|entry| entry.path.as_path())
    }

    /// Resolves `app_id` to an `Icon=` value from its `.desktop` file.
    pub fn lookup_icon(&self, app_id: &str) -> Option<&str> {
        self.lookup(app_id).and_then(|entry| entry.icon.as_deref())
    }

    fn lookup_primary(&self, app_id: &str) -> Option<&IndexedDesktop> {
        let get = |idx: &usize| self.entries.get(*idx);

        if let Some(entry) = self.by_stem_exact.get(app_id).and_then(get) {
            return Some(entry);
        }
        if let Some(entry) = self.by_class_exact.get(app_id).and_then(get) {
            return Some(entry);
        }

        let lower = app_id.to_lowercase();
        if let Some(entry) = self.by_stem_lower.get(&lower).and_then(get) {
            return Some(entry);
        }
        if let Some(entry) = self.by_class_lower.get(&lower).and_then(get) {
            return Some(entry);
        }

        if let Some(last) = app_id
            .rsplit('.')
            .next()
            .filter(|last| *last != app_id && !last.is_empty())
        {
            let last_lower = last.to_lowercase();
            if let Some(entry) = self
                .by_stem_exact
                .get(last)
                .or_else(|| self.by_class_exact.get(last))
                .or_else(|| self.by_stem_lower.get(&last_lower))
                .or_else(|| self.by_class_lower.get(&last_lower))
                .and_then(get)
            {
                return Some(entry);
            }
        }

        if let Some(entry) = self.by_dot_suffix.get(&lower).and_then(get) {
            return Some(entry);
        }
        if let Some(entry) = self.by_exec.get(&lower).and_then(get) {
            return Some(entry);
        }

        if let Some(last) = app_id
            .rsplit('.')
            .next()
            .filter(|last| *last != app_id && !last.is_empty())
        {
            let last_lower = last.to_lowercase();
            if let Some(entry) = self.by_exec.get(&last_lower).and_then(get) {
                return Some(entry);
            }
        }

        None
    }
}

fn insert_preferred(
    map: &mut HashMap<String, usize>,
    entries: &[IndexedDesktop],
    key: String,
    entry_idx: usize,
    no_display: bool,
) {
    match map.entry(key) {
        Entry::Vacant(slot) => {
            slot.insert(entry_idx);
        }
        Entry::Occupied(mut slot) => {
            // Prefer visible desktop entries over `NoDisplay=true` helper entries
            // when both share the same class/stem/exec.
            if entries[*slot.get()].no_display && !no_display {
                slot.insert(entry_idx);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_desktop_entry_and_ignores_actions() {
        let entry = "[Desktop Entry]\nIcon=/opt/example/icon.png\nStartupWMClass=org.example.dev\n[Desktop Action New]\nIcon=new\nStartupWMClass=other\n";
        let raw = parse_raw_desktop(entry).unwrap();
        assert_eq!(raw.icon.as_deref(), Some("/opt/example/icon.png"));
        assert_eq!(raw.startup_wm_class.as_deref(), Some("org.example.dev"));
    }
}

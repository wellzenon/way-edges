//! Desktop entry lookup for session restore.
//!
//! Resolves a Wayland `app_id` to its `.desktop` file across XDG application
//! directories (preserving XDG precedence), matching exact/case-insensitive
//! desktop stems, `StartupWMClass`, dotted aliases, and `Exec=` binary/symlink
//! targets, with a secondary `-<suffix>` fallback for wrapper-launched apps.

use std::collections::hash_map::Entry;
use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use freedesktop_desktop_entry::DesktopEntry;

static DESKTOP_INDEX: OnceLock<DesktopIndex> = OnceLock::new();

fn application_dirs() -> Vec<PathBuf> {
    let xdg = xdg::BaseDirectories::new();
    let mut dirs = Vec::new();
    let mut seen = HashSet::new();
    let mut push_unique = |path: PathBuf| {
        if seen.insert(path.clone()) {
            dirs.push(path);
        }
    };

    if let Some(data_home) = xdg.get_data_home() {
        push_unique(data_home.join("applications"));
        push_unique(data_home.join("flatpak/exports/share/applications"));
    }
    for data_dir in xdg.get_data_dirs() {
        push_unique(data_dir.join("applications"));
        push_unique(data_dir.join("flatpak/exports/share/applications"));
    }
    push_unique(PathBuf::from("/var/lib/flatpak/exports/share/applications"));
    push_unique(PathBuf::from("/run/host/usr/share/applications"));
    push_unique(PathBuf::from("/run/host/share/applications"));

    dirs
}

fn path_dirs() -> Vec<PathBuf> {
    std::env::var_os("PATH")
        .map(|paths| std::env::split_paths(&paths).collect())
        .unwrap_or_default()
}

/// Searches desktop entry directories for an application ID.
pub fn find_desktop_file_path(app_id: &str) -> Option<PathBuf> {
    let index = DESKTOP_INDEX.get_or_init(|| {
        let dirs = application_dirs();
        let path_dirs = path_dirs();
        DesktopIndex::from_dirs(&dirs, &path_dirs)
    });
    index.lookup(app_id).map(Path::to_path_buf)
}

#[derive(Debug, Clone)]
struct IndexedPath {
    path: PathBuf,
    no_display: bool,
}

#[derive(Debug, Default)]
struct DesktopIndex {
    by_stem_exact: HashMap<String, IndexedPath>,
    by_class_exact: HashMap<String, IndexedPath>,
    by_stem_lower: HashMap<String, IndexedPath>,
    by_class_lower: HashMap<String, IndexedPath>,
    by_dot_suffix: HashMap<String, IndexedPath>,
    by_exec: HashMap<String, IndexedPath>,
}

impl DesktopIndex {
    fn from_dirs(dirs: &[PathBuf], path_dirs: &[PathBuf]) -> Self {
        let mut index = Self::default();
        // Track relative desktop filenames in XDG precedence order so higher-priority
        // entries (including `Hidden=true` overrides) mask lower-priority ones.
        let mut seen_files: HashSet<OsString> = HashSet::new();

        for dir in dirs {
            let mut entries = desktop_files_in_dir(dir);
            entries.sort();

            for path in entries {
                let Some(file_name) = path.file_name() else {
                    continue;
                };
                if !seen_files.insert(file_name.to_os_string()) {
                    continue;
                }
                let Ok(entry) = DesktopEntry::from_path(&path, None::<&[&str]>) else {
                    continue;
                };
                if entry.hidden() {
                    continue;
                }
                let Some(exec) = entry.exec().map(str::trim).filter(|exec| !exec.is_empty()) else {
                    continue;
                };

                let no_display = entry.no_display();
                let stem = path.file_stem().and_then(|s| s.to_str());
                let wm_class = entry
                    .startup_wm_class()
                    .map(str::trim)
                    .filter(|value| !value.is_empty());
                let exec_names = if no_display {
                    Vec::new()
                } else {
                    resolve_exec_names(exec, path_dirs)
                };

                index.insert(&path, stem, wm_class, no_display, &exec_names);
            }
        }

        index
    }

    fn insert(
        &mut self,
        path: &Path,
        stem: Option<&str>,
        wm_class: Option<&str>,
        no_display: bool,
        exec_names: &[String],
    ) {
        if let Some(stem) = stem {
            insert_preferred(&mut self.by_stem_exact, stem.to_owned(), path, no_display);
            insert_preferred(
                &mut self.by_stem_lower,
                stem.to_lowercase(),
                path,
                no_display,
            );
            if !no_display && stem.contains('.') {
                if let Some(last) = stem.rsplit('.').next() {
                    let last_lower = last.to_lowercase();
                    if !last_lower.is_empty() && last_lower != "desktop" {
                        insert_preferred(&mut self.by_dot_suffix, last_lower, path, no_display);
                    }
                }
            }
        }

        if let Some(class) = wm_class {
            insert_preferred(&mut self.by_class_exact, class.to_owned(), path, no_display);
            insert_preferred(
                &mut self.by_class_lower,
                class.to_lowercase(),
                path,
                no_display,
            );
        }

        if !no_display {
            for name in exec_names {
                if !is_generic_launcher(name) {
                    insert_preferred(&mut self.by_exec, name.clone(), path, no_display);
                }
            }
        }
    }

    fn lookup(&self, app_id: &str) -> Option<&Path> {
        let app_id = app_id.trim();
        if app_id.is_empty() {
            return None;
        }
        if let Some(path) = self.lookup_primary(app_id) {
            return Some(path);
        }

        // Secondary fallback for suffixed app IDs (e.g. `antigravity-app` -> `antigravity`,
        // `code-oss` -> `code`) when Exec points to a wrapper script rather than a symlink.
        if let Some((prefix, _)) = app_id.rsplit_once('-') {
            if !prefix.is_empty() {
                if let Some(path) = self.lookup_primary(prefix) {
                    return Some(path);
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

    fn lookup_primary(&self, app_id: &str) -> Option<&Path> {
        if let Some(entry) = self.by_stem_exact.get(app_id) {
            return Some(entry.path.as_path());
        }
        if let Some(entry) = self.by_class_exact.get(app_id) {
            return Some(entry.path.as_path());
        }

        let lower = app_id.to_lowercase();
        if let Some(entry) = self.by_stem_lower.get(&lower) {
            return Some(entry.path.as_path());
        }
        if let Some(entry) = self.by_class_lower.get(&lower) {
            return Some(entry.path.as_path());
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
            {
                return Some(entry.path.as_path());
            }
        }

        if let Some(entry) = self.by_dot_suffix.get(&lower) {
            return Some(entry.path.as_path());
        }
        if let Some(entry) = self.by_exec.get(&lower) {
            return Some(entry.path.as_path());
        }

        if let Some(last) = app_id
            .rsplit('.')
            .next()
            .filter(|last| *last != app_id && !last.is_empty())
        {
            let last_lower = last.to_lowercase();
            if let Some(entry) = self.by_exec.get(&last_lower) {
                return Some(entry.path.as_path());
            }
        }

        None
    }
}

fn insert_preferred(
    map: &mut HashMap<String, IndexedPath>,
    key: String,
    path: &Path,
    no_display: bool,
) {
    match map.entry(key) {
        Entry::Vacant(slot) => {
            slot.insert(IndexedPath {
                path: path.to_path_buf(),
                no_display,
            });
        }
        Entry::Occupied(mut slot) => {
            // Prefer visible desktop entries over `NoDisplay=true` helper entries
            // when both share the same class/stem.
            if slot.get().no_display && !no_display {
                slot.insert(IndexedPath {
                    path: path.to_path_buf(),
                    no_display,
                });
            }
        }
    }
}

fn desktop_files_in_dir(dir: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(dir)
        .map(|entries| {
            entries
                .flatten()
                .map(|entry| entry.path())
                .filter(|path| {
                    path.extension()
                        .is_some_and(|ext| ext.eq_ignore_ascii_case("desktop"))
                        && path.is_file()
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Extracts the executable path or name from a Freedesktop `Exec=` value,
/// handling quotes, backslash escapes, and leading `env VAR=VAL` wrappers.
fn exec_command(exec: &str) -> Option<String> {
    let tokens = shlex::split(exec)?;
    let mut in_env = false;
    let mut skip_next = false;

    for token in tokens {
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

    None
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

#[cfg(test)]
mod tests {
    use super::{exec_command, resolve_exec_names, DesktopIndex};
    use std::fs;
    use std::path::PathBuf;

    fn temp_dir(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("way-edges-apps-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn find_in_dirs(app_id: &str, dirs: &[PathBuf]) -> Option<PathBuf> {
        DesktopIndex::from_dirs(dirs, &[])
            .lookup(app_id)
            .map(PathBuf::from)
    }

    #[test]
    fn matches_full_id_last_component_and_wm_class() {
        let dir = temp_dir("wm");
        let entry = dir.join("org.example.Cool.desktop");
        fs::write(
            &entry,
            "[Desktop Entry]\nName=Cool\nExec=cool\nStartupWMClass=cool-wm\n",
        )
        .unwrap();

        let dirs = [dir.clone()];
        assert_eq!(find_in_dirs("org.example.Cool", &dirs), Some(entry.clone()));
        assert_eq!(find_in_dirs("Cool", &dirs), Some(entry.clone()));
        assert_eq!(find_in_dirs("cool-wm", &dirs), Some(entry.clone()));
        assert_eq!(find_in_dirs("missing", &dirs), None);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn matches_app_id_with_extra_desktop_suffix() {
        let dir = temp_dir("suffix");
        let entry = dir.join("ai.opencode.desktop.desktop");
        fs::write(&entry, "[Desktop Entry]\nName=OpenCode\nExec=opencode\n").unwrap();

        let dirs = [dir.clone()];
        assert_eq!(
            find_in_dirs("ai.opencode.desktop", &dirs),
            Some(entry.clone())
        );

        let _ = fs::remove_dir_all(&dir);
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
    fn resolves_exec_symlink_target_and_prefers_visible_entry() {
        let dir = temp_dir("symlink");
        let bin_dir = dir.join("bin");
        fs::create_dir_all(&bin_dir).unwrap();
        let target = bin_dir.join("antigravity-app");
        let link = bin_dir.join("antigravity");
        fs::write(&target, b"").unwrap();
        std::os::unix::fs::symlink(&target, &link).unwrap();

        let names = resolve_exec_names(&format!("{} %U", link.display()), &[]);
        assert_eq!(names, vec!["antigravity", "antigravity-app"]);

        let main = dir.join("antigravity.desktop");
        fs::write(
            &main,
            format!(
                "[Desktop Entry]\nName=Antigravity\nStartupWMClass=Antigravity\nExec={} %U\n",
                link.display()
            ),
        )
        .unwrap();

        // Sorts before `antigravity.desktop` because `-` < `.`, and shares Exec/WMClass.
        let helper = dir.join("antigravity-url-handler.desktop");
        fs::write(
            &helper,
            format!(
                "[Desktop Entry]\nName=URL Handler\nNoDisplay=true\nStartupWMClass=Antigravity\nExec={} --open-url %U\n",
                link.display()
            ),
        )
        .unwrap();

        let shell_app = dir.join("shell-app.desktop");
        fs::write(&shell_app, "[Desktop Entry]\nName=Shell\nExec=sh -c foo\n").unwrap();

        let index = DesktopIndex::from_dirs(&[dir.clone()], &[]);
        assert_eq!(index.lookup("antigravity-app"), Some(main.as_path()));
        assert_eq!(index.lookup("Antigravity"), Some(main.as_path()));
        assert_eq!(
            index.lookup("antigravity-url-handler"),
            Some(helper.as_path())
        );
        assert_eq!(index.lookup("sh"), None);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn dash_suffix_fallback_resolves_wrapper_launched_apps_without_shadowing_exact() {
        let dir = temp_dir("dash-fallback");
        let wrapper = dir.join("antigravity.desktop");
        fs::write(
            &wrapper,
            "[Desktop Entry]\nName=Antigravity\nExec=/usr/bin/antigravity-wrapper %U\n",
        )
        .unwrap();
        let code = dir.join("code.desktop");
        fs::write(&code, "[Desktop Entry]\nName=Code\nExec=/usr/bin/code %F\n").unwrap();
        let code_oss = dir.join("code-oss.desktop");
        fs::write(
            &code_oss,
            "[Desktop Entry]\nName=Code OSS\nExec=/usr/bin/code-oss %F\n",
        )
        .unwrap();

        let index = DesktopIndex::from_dirs(&[dir.clone()], &[]);
        assert_eq!(index.lookup("antigravity-app"), Some(wrapper.as_path()));
        assert_eq!(index.lookup("code-oss"), Some(code_oss.as_path()));
        assert_eq!(index.lookup("code-insiders"), Some(code.as_path()));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn hidden_entries_mask_lower_priority_dirs_and_actions_are_ignored() {
        let high = temp_dir("prio-high");
        let low = temp_dir("prio-low");

        fs::write(
            high.join("masked.desktop"),
            "[Desktop Entry]\nName=Masked\nExec=masked\nHidden=true\n",
        )
        .unwrap();
        fs::write(
            low.join("masked.desktop"),
            "[Desktop Entry]\nName=Masked\nExec=masked\n",
        )
        .unwrap();

        let override_entry = high.join("app.desktop");
        fs::write(
            &override_entry,
            "[Desktop Entry]\nName=App\nExec=app-custom\n[Desktop Action New]\nExec=action-bin\nStartupWMClass=action-wm\n",
        )
        .unwrap();
        fs::write(
            low.join("app.desktop"),
            "[Desktop Entry]\nName=App\nExec=app-system\n",
        )
        .unwrap();

        let index = DesktopIndex::from_dirs(&[high.clone(), low.clone()], &[]);
        assert_eq!(index.lookup("masked"), None);
        assert_eq!(index.lookup("app"), Some(override_entry.as_path()));
        assert_eq!(index.lookup("action-bin"), None);
        assert_eq!(index.lookup("action-wm"), None);

        let _ = fs::remove_dir_all(&high);
        let _ = fs::remove_dir_all(&low);
    }
}

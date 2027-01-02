use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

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

/// Fast zero-allocation parser for `[Desktop Entry]` extracting only
/// `Icon` and `StartupWMClass`. Ignores `[Desktop Action ...]` sections.
pub fn parse_desktop_icon(content: &str) -> Option<(&str, Option<&str>)> {
    let mut lines = content.lines().map(str::trim);
    lines.find(|line| *line == "[Desktop Entry]")?;
    let mut icon = None;
    let mut class = None;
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
            _ => {}
        }
    }
    Some((icon?, class))
}

/// Full parser for the `[Desktop Entry]` section of a `.desktop` file.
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

/// Returns deduplicated XDG `applications` directories in priority order.
pub fn application_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    let xdg_dirs = xdg::BaseDirectories::new();
    if let Some(data_home) = xdg_dirs.get_data_home() {
        dirs.push(data_home.join("applications"));
    }
    for dir in xdg_dirs.get_data_dirs() {
        let app_dir = dir.join("applications");
        if !dirs.contains(&app_dir) {
            dirs.push(app_dir);
        }
    }
    dirs
}

/// Lists all `.desktop` files across XDG `applications` directories in priority
/// order, deduplicated by desktop file ID.
pub fn list_desktop_files() -> Vec<(String, PathBuf)> {
    let mut seen_ids = HashSet::new();
    let mut files = Vec::new();

    for base_dir in application_dirs() {
        if !base_dir.is_dir() {
            continue;
        }
        for entry in walkdir::WalkDir::new(&base_dir)
            .follow_links(true)
            .into_iter()
            .filter_map(Result::ok)
        {
            let path = entry.path();
            if !path.is_file() || path.extension().is_none_or(|ext| ext != "desktop") {
                continue;
            }
            let Ok(rel) = path.strip_prefix(&base_dir) else {
                continue;
            };
            let id = rel
                .components()
                .map(|c| c.as_os_str().to_string_lossy())
                .collect::<Vec<_>>()
                .join("-");
            if seen_ids.insert(id.clone()) {
                files.push((id, path.to_path_buf()));
            }
        }
    }
    files
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_class_after_absolute_icon_path() {
        let entry = "[Desktop Entry]\nIcon=/opt/example/icon.png\nStartupWMClass=org.example.dev\n";
        assert_eq!(
            parse_desktop_icon(entry),
            Some(("/opt/example/icon.png", Some("org.example.dev")))
        );
    }

    #[test]
    fn ignores_action_icons_and_classes() {
        let entry =
            "[Desktop Entry]\nIcon=example\n[Desktop Action New]\nIcon=new\nStartupWMClass=other";
        assert_eq!(parse_desktop_icon(entry), Some(("example", None)));
        assert_eq!(parse_desktop_icon(&entry.replace("Icon=example", "")), None);
    }
}

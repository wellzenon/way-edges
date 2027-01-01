use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppEntry {
    pub id: String,
    pub desktop_path: PathBuf,
    pub name: String,
    pub generic_name: Option<String>,
    pub comment: Option<String>,
    pub keywords: Vec<String>,
    pub icon: Option<String>,
    pub exec: String,
    pub working_dir: Option<PathBuf>,
    pub terminal: bool,
    pub startup_wm_class: Option<String>,
    pub name_lower: String,
    pub generic_lower: String,
    pub comment_lower: String,
    pub keywords_lower: Vec<String>,
    pub exec_lower: String,
    pub id_lower: String,
}

#[derive(Debug, Default)]
struct RawDesktopEntry {
    entry_type: Option<String>,
    name: Option<String>,
    localized_names: HashMap<String, String>,
    generic_name: Option<String>,
    comment: Option<String>,
    keywords: Vec<String>,
    icon: Option<String>,
    exec: Option<String>,
    try_exec: Option<String>,
    path: Option<String>,
    terminal: bool,
    hidden: bool,
    no_display: bool,
    startup_wm_class: Option<String>,
}

fn current_locales() -> Vec<String> {
    let raw = std::env::var("LC_ALL")
        .ok()
        .filter(|s| !s.is_empty())
        .or_else(|| std::env::var("LC_MESSAGES").ok().filter(|s| !s.is_empty()))
        .or_else(|| std::env::var("LANG").ok().filter(|s| !s.is_empty()));
    let Some(raw) = raw else {
        return Vec::new();
    };
    let base = raw.split('.').next().unwrap_or(&raw);
    let base = base.split('@').next().unwrap_or(base);
    let mut locales = Vec::new();
    if !base.is_empty() && base != "C" && base != "POSIX" {
        locales.push(base.to_string());
        if let Some((lang, _)) = base.split_once('_') {
            if !lang.is_empty() {
                locales.push(lang.to_string());
            }
        }
    }
    locales
}

fn parse_bool(val: &str) -> bool {
    val.eq_ignore_ascii_case("true") || val == "1"
}

fn parse_raw_desktop(content: &str) -> Option<RawDesktopEntry> {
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

fn try_exec_available(try_exec: &str) -> bool {
    let path = Path::new(try_exec);
    if path.is_absolute() {
        return path.is_file();
    }
    let Some(path_env) = std::env::var_os("PATH") else {
        return false;
    };
    std::env::split_paths(&path_env).any(|dir| dir.join(try_exec).is_file())
}

pub fn parse_desktop_entry(
    id: String,
    desktop_path: PathBuf,
    content: &str,
    locales: &[String],
) -> Option<AppEntry> {
    let raw = parse_raw_desktop(content)?;
    if raw.hidden || raw.no_display {
        return None;
    }
    if raw.entry_type.as_deref() != Some("Application") {
        return None;
    }
    if let Some(try_exec) = &raw.try_exec {
        if !try_exec_available(try_exec) {
            return None;
        }
    }
    let exec = raw.exec?;
    let name = locales
        .iter()
        .find_map(|loc| raw.localized_names.get(loc))
        .cloned()
        .or(raw.name)?;

    let name_lower = name.to_lowercase();
    let generic_lower = raw
        .generic_name
        .as_deref()
        .unwrap_or_default()
        .to_lowercase();
    let comment_lower = raw.comment.as_deref().unwrap_or_default().to_lowercase();
    let keywords_lower = raw.keywords.iter().map(|k| k.to_lowercase()).collect();
    let exec_lower = exec.to_lowercase();
    let id_lower = id.to_lowercase();

    Some(AppEntry {
        id,
        desktop_path,
        name,
        generic_name: raw.generic_name,
        comment: raw.comment,
        keywords: raw.keywords,
        icon: raw.icon,
        exec,
        working_dir: raw.path.map(PathBuf::from),
        terminal: raw.terminal,
        startup_wm_class: raw.startup_wm_class,
        name_lower,
        generic_lower,
        comment_lower,
        keywords_lower,
        exec_lower,
        id_lower,
    })
}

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

pub fn scan_applications() -> Vec<AppEntry> {
    let locales = current_locales();
    let mut seen_ids = HashSet::new();
    let mut apps = Vec::new();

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
            if !seen_ids.insert(id.clone()) {
                continue;
            }
            let Ok(content) = std::fs::read_to_string(path) else {
                continue;
            };
            if let Some(app) = parse_desktop_entry(id, path.to_path_buf(), &content, &locales) {
                apps.push(app);
            }
        }
    }

    apps.sort_by(|a, b| {
        a.name_lower
            .cmp(&b.name_lower)
            .then_with(|| a.id.cmp(&b.id))
    });
    apps
}

/// Tokenizes a Freedesktop `Exec` line and expands/strips field codes.
pub fn expand_exec_args(entry: &AppEntry) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut in_quotes = false;
    let mut chars = entry.exec.chars().peekable();

    while let Some(ch) = chars.next() {
        if in_quotes {
            match ch {
                '"' => in_quotes = false,
                '\\' => {
                    if let Some(next) = chars.next() {
                        current.push(next);
                    }
                }
                _ => current.push(ch),
            }
        } else {
            match ch {
                '"' => in_quotes = true,
                '\\' => {
                    if let Some(next) = chars.next() {
                        current.push(next);
                    }
                }
                c if c.is_whitespace() => {
                    if !current.is_empty() {
                        tokens.push(std::mem::take(&mut current));
                    }
                }
                _ => current.push(ch),
            }
        }
    }
    if !current.is_empty() {
        tokens.push(current);
    }

    let mut out = Vec::with_capacity(tokens.len());
    for token in tokens {
        match token.as_str() {
            "%f" | "%F" | "%u" | "%U" | "%d" | "%D" | "%n" | "%N" | "%v" | "%m" => {}
            "%i" => {
                if let Some(icon) = &entry.icon {
                    out.push("--icon".to_string());
                    out.push(icon.clone());
                }
            }
            "%c" => out.push(entry.name.clone()),
            "%k" => out.push(entry.desktop_path.to_string_lossy().into_owned()),
            _ => {
                let mut expanded = String::with_capacity(token.len());
                let mut it = token.chars().peekable();
                while let Some(c) = it.next() {
                    if c == '%' {
                        match it.peek().copied() {
                            Some('%') => {
                                it.next();
                                expanded.push('%');
                            }
                            Some('c') => {
                                it.next();
                                expanded.push_str(&entry.name);
                            }
                            Some('k') => {
                                it.next();
                                expanded.push_str(&entry.desktop_path.to_string_lossy());
                            }
                            Some(
                                'f' | 'F' | 'u' | 'U' | 'd' | 'D' | 'n' | 'N' | 'v' | 'm' | 'i',
                            ) => {
                                it.next();
                            }
                            _ => expanded.push(c),
                        }
                    } else {
                        expanded.push(c);
                    }
                }
                if !expanded.is_empty() {
                    out.push(expanded);
                }
            }
        }
    }
    out
}

fn resolve_terminal(override_terminal: Option<&str>) -> Option<String> {
    if let Some(term) = override_terminal.map(str::trim).filter(|s| !s.is_empty()) {
        return Some(term.to_string());
    }
    if let Ok(term) = std::env::var("TERMINAL") {
        if !term.trim().is_empty() {
            return Some(term);
        }
    }
    for candidate in [
        "xdg-terminal-exec",
        "foot",
        "alacritty",
        "kitty",
        "wezterm",
        "ghostty",
        "gnome-terminal",
        "xterm",
    ] {
        if try_exec_available(candidate) {
            return Some(candidate.to_string());
        }
    }
    None
}

pub fn launch_app(entry: &AppEntry, terminal_override: Option<&str>) {
    let args = expand_exec_args(entry);
    if args.is_empty() {
        log::warn!("App '{}' has empty Exec command", entry.name);
        return;
    }

    let (program, cmd_args): (String, Vec<String>) = if entry.terminal {
        let Some(term) = resolve_terminal(terminal_override) else {
            log::error!(
                "Cannot launch terminal app '{}': no terminal emulator found",
                entry.name
            );
            return;
        };
        if term == "xdg-terminal-exec" {
            (term, args)
        } else {
            let mut full = Vec::with_capacity(args.len() + 1);
            full.push("-e".to_string());
            full.extend(args);
            (term, full)
        }
    } else {
        (args[0].clone(), args[1..].to_vec())
    };

    util::shell::spawn_detached(program, cmd_args, entry.working_dir.clone());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_localized_desktop_entry_and_ignores_hidden_or_actions() {
        let content = r#"
[Desktop Entry]
Type=Application
Name=Firefox
Name[pt_BR]=Navegador Firefox
GenericName=Web Browser
Keywords=internet;web;browser;
Icon=firefox
Exec=/usr/bin/firefox %u --title="%c" %%
Terminal=false

[Desktop Action new-window]
Name=New Window
Exec=/usr/bin/firefox --new-window
"#;
        let entry = parse_desktop_entry(
            "firefox.desktop".into(),
            PathBuf::from("/usr/share/applications/firefox.desktop"),
            content,
            &["pt_BR".into(), "pt".into()],
        )
        .unwrap();
        assert_eq!(entry.name, "Navegador Firefox");
        assert_eq!(entry.icon.as_deref(), Some("firefox"));
        assert_eq!(entry.keywords, vec!["internet", "web", "browser"]);
        assert_eq!(
            expand_exec_args(&entry),
            vec!["/usr/bin/firefox", "--title=Navegador Firefox", "%"]
        );

        let hidden = "[Desktop Entry]\nType=Application\nName=Hidden\nExec=foo\nNoDisplay=true\n";
        assert!(parse_desktop_entry("h.desktop".into(), PathBuf::new(), hidden, &[]).is_none());
    }
}

use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::desktop::{list_desktop_files, parse_raw_desktop};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppEntry {
    pub id: Box<str>,
    pub desktop_path: PathBuf,
    pub name: Box<str>,
    pub icon: Option<Box<str>>,
    /// Pre-computed icon lookup key (`icon` if present, otherwise `id` without `.desktop`),
    /// shared as `Arc<str>` for zero-allocation indexing in frontend caches.
    pub icon_key: Arc<str>,
    pub exec: Box<str>,
    pub working_dir: Option<PathBuf>,
    pub terminal: bool,
    pub name_lower: Box<str>,
    /// Consolidated lowercase search text for `GenericName` and `Keywords`.
    pub keywords_blob: Box<str>,
    /// Consolidated lowercase search text for `Exec`, `id`, and `Comment`.
    pub meta_blob: Box<str>,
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

    let name_lower = name.to_lowercase().into_boxed_str();

    let mut keywords_blob = String::new();
    if let Some(generic) = raw.generic_name.as_deref() {
        keywords_blob.push_str(&generic.to_lowercase());
    }
    for kw in &raw.keywords {
        if !keywords_blob.is_empty() {
            keywords_blob.push('\0');
        }
        keywords_blob.push_str(&kw.to_lowercase());
    }

    let mut meta_blob = String::new();
    meta_blob.push_str(&exec.to_lowercase());
    meta_blob.push('\0');
    meta_blob.push_str(&id.to_lowercase());
    if let Some(comment) = raw.comment.as_deref() {
        meta_blob.push('\0');
        meta_blob.push_str(&comment.to_lowercase());
    }

    let icon_key: Arc<str> = match raw.icon.as_deref() {
        Some(icon) => Arc::from(icon),
        None => Arc::from(id.trim_end_matches(".desktop")),
    };

    Some(AppEntry {
        id: id.into_boxed_str(),
        desktop_path,
        name: name.into_boxed_str(),
        icon: raw.icon.map(String::into_boxed_str),
        icon_key,
        exec: exec.into_boxed_str(),
        working_dir: raw.path.map(PathBuf::from),
        terminal: raw.terminal,
        name_lower,
        keywords_blob: keywords_blob.into_boxed_str(),
        meta_blob: meta_blob.into_boxed_str(),
    })
}

pub fn scan_applications() -> Vec<AppEntry> {
    let locales = current_locales();
    let mut apps = Vec::new();

    for (id, path) in list_desktop_files() {
        let Ok(content) = std::fs::read_to_string(&path) else {
            continue;
        };
        if let Some(app) = parse_desktop_entry(id, path, &content, &locales) {
            apps.push(app);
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
                    out.push(icon.to_string());
                }
            }
            "%c" => out.push(entry.name.to_string()),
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
        assert_eq!(entry.name.as_ref(), "Navegador Firefox");
        assert_eq!(entry.icon.as_deref(), Some("firefox"));
        assert_eq!(entry.icon_key.as_ref(), "firefox");
        assert!(entry.keywords_blob.contains("web browser"));
        assert!(entry.keywords_blob.contains("internet"));
        assert_eq!(
            expand_exec_args(&entry),
            vec!["/usr/bin/firefox", "--title=Navegador Firefox", "%"]
        );

        let hidden = "[Desktop Entry]\nType=Application\nName=Hidden\nExec=foo\nNoDisplay=true\n";
        assert!(parse_desktop_entry("h.desktop".into(), PathBuf::new(), hidden, &[]).is_none());
    }
}

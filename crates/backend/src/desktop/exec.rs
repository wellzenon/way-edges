//! Freedesktop `Exec=` tokenization, field-code expansion, executable lookup,
//! and terminal emulator resolution shared by `apps`, `icons`, and `session`.

use std::path::{Path, PathBuf};

/// Optional context used when expanding Freedesktop `Exec=` field codes.
#[derive(Debug, Default, Clone, Copy)]
pub struct ExecExpandContext<'a> {
    pub icon: Option<&'a str>,
    pub name: Option<&'a str>,
    pub desktop_path: Option<&'a Path>,
}

/// Tokenizes a Freedesktop `Exec=` (or terminal command) string handling
/// double/single quotes and backslash escapes without external crates.
/// Returns `None` on unterminated quotes.
pub fn split_exec_tokens(input: &str) -> Option<Vec<String>> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut has_token = false;
    let mut quote: Option<char> = None;
    let mut chars = input.chars();

    while let Some(ch) = chars.next() {
        match quote {
            Some('\'') => {
                if ch == '\'' {
                    quote = None;
                } else {
                    current.push(ch);
                }
            }
            Some('"') => match ch {
                '"' => quote = None,
                '\\' => {
                    if let Some(escaped) = chars.next() {
                        current.push(escaped);
                    }
                }
                _ => current.push(ch),
            },
            Some(_) => unreachable!(),
            None => match ch {
                '"' | '\'' => {
                    quote = Some(ch);
                    has_token = true;
                }
                '\\' => {
                    has_token = true;
                    if let Some(escaped) = chars.next() {
                        current.push(escaped);
                    }
                }
                c if c.is_whitespace() => {
                    if has_token {
                        tokens.push(std::mem::take(&mut current));
                        has_token = false;
                    }
                }
                _ => {
                    has_token = true;
                    current.push(ch);
                }
            },
        }
    }

    if quote.is_some() {
        return None;
    }
    if has_token {
        tokens.push(current);
    }
    Some(tokens)
}

/// Tokenizes a Freedesktop `Exec=` value and expands/strips field codes.
pub fn expand_exec_args(exec: &str, ctx: ExecExpandContext<'_>) -> Option<Vec<String>> {
    let tokens = split_exec_tokens(exec)?;
    let mut out = Vec::with_capacity(tokens.len());

    for token in tokens {
        match token.as_str() {
            "%f" | "%F" | "%u" | "%U" | "%d" | "%D" | "%n" | "%N" | "%v" | "%m" => {}
            "%i" => {
                if let Some(icon) = ctx.icon {
                    out.push("--icon".to_string());
                    out.push(icon.to_string());
                }
            }
            "%c" => {
                if let Some(name) = ctx.name {
                    out.push(name.to_string());
                }
            }
            "%k" => {
                if let Some(path) = ctx.desktop_path {
                    out.push(path.to_string_lossy().into_owned());
                }
            }
            _ if !token.contains('%') => {
                if !token.is_empty() {
                    out.push(token);
                }
            }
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
                            Some('c') if ctx.name.is_some() => {
                                it.next();
                                if let Some(name) = ctx.name {
                                    expanded.push_str(name);
                                }
                            }
                            Some('k') if ctx.desktop_path.is_some() => {
                                it.next();
                                if let Some(path) = ctx.desktop_path {
                                    expanded.push_str(&path.to_string_lossy());
                                }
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

    Some(out)
}

/// Extracts the executable path or name from a Freedesktop `Exec=` value,
/// handling quotes, backslash escapes, and leading `env VAR=VAL` wrappers.
pub fn exec_command(exec: &str) -> Option<String> {
    let tokens = split_exec_tokens(exec)?;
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

pub fn is_generic_launcher(name: &str) -> bool {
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

pub fn path_dirs() -> Vec<PathBuf> {
    std::env::var_os("PATH")
        .map(|paths| std::env::split_paths(&paths).collect())
        .unwrap_or_default()
}

/// Returns `true` if `binary` is an existing absolute file path or can be found
/// in `$PATH`.
pub fn binary_in_path(binary: &str) -> bool {
    let path = Path::new(binary);
    if path.is_absolute() {
        return path.is_file();
    }
    let Some(path_env) = std::env::var_os("PATH") else {
        return false;
    };
    std::env::split_paths(&path_env).any(|dir| dir.join(binary).is_file())
}

/// Resolves the lowercase executable name (and symlink target name, if any)
/// referenced by a Freedesktop `Exec=` value.
pub fn resolve_exec_names(exec: &str, path_dirs: &[PathBuf]) -> Vec<String> {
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

/// Resolves the preferred terminal emulator checking:
/// 1. Explicit `override_terminal`
/// 2. `$TERMINAL`
/// 3. `$XDG_CONFIG_HOME/{xdg-terminals.list,xdg-default-terminal.list}`
/// 4. Common terminal emulators available in `$PATH`
pub fn resolve_terminal(override_terminal: Option<&str>) -> Option<String> {
    if let Some(term) = override_terminal.map(str::trim).filter(|s| !s.is_empty()) {
        return Some(term.to_string());
    }
    if let Ok(term) = std::env::var("TERMINAL") {
        let term = term.trim();
        if !term.is_empty() {
            return Some(term.to_owned());
        }
    }
    if let Some(config_home) = xdg::BaseDirectories::new().get_config_home() {
        for file in ["xdg-terminals.list", "xdg-default-terminal.list"] {
            let Ok(content) = std::fs::read_to_string(config_home.join(file)) else {
                continue;
            };
            if let Some(desktop_id) = content
                .lines()
                .map(str::trim)
                .find(|line| !line.is_empty() && !line.starts_with('#'))
            {
                return Some(
                    desktop_id
                        .strip_suffix(".desktop")
                        .unwrap_or(desktop_id)
                        .to_owned(),
                );
            }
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
        if binary_in_path(candidate) {
            return Some(candidate.to_string());
        }
    }
    None
}

/// Wraps `application` command arguments with the appropriate invocation flags
/// for `terminal`, optionally setting the window class/app-id.
pub fn prepare_terminal_args(
    application: Vec<String>,
    app_id: Option<&str>,
    terminal: &str,
) -> Result<Vec<String>, String> {
    let mut command = split_exec_tokens(terminal)
        .filter(|args| !args.is_empty())
        .ok_or_else(|| format!("invalid terminal command {terminal:?}"))?;
    let terminal_name = Path::new(&command[0])
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or(&command[0])
        .to_ascii_lowercase();

    match terminal_name.as_str() {
        "xdg-terminal-exec" => {}
        "foot" | "footclient" => {
            if let Some(id) = app_id {
                command.extend(["-a".into(), id.into()]);
            }
            command.push("-e".into());
        }
        "alacritty" => {
            if let Some(id) = app_id {
                command.extend(["--class".into(), id.into()]);
            }
            command.push("-e".into());
        }
        "kitty" => {
            if let Some(id) = app_id {
                command.extend(["--class".into(), id.into()]);
            }
        }
        "ghostty" => {
            if let Some(id) = app_id {
                command.push(format!("--class={id}"));
            }
            command.push("-e".into());
        }
        "cosmic-term" => {
            if let Some(id) = app_id {
                command.push(format!("--app-id={id}"));
            }
            command.push("-e".into());
        }
        "wezterm" => {
            command.push("start".into());
            if let Some(id) = app_id {
                command.extend(["--class".into(), id.into()]);
            }
            command.push("--".into());
        }
        _ => command.push("-e".into()),
    }
    command.extend(application);
    Ok(command)
}

#[cfg(test)]
mod tests {
    use super::*;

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
        assert_eq!(split_exec_tokens("\"unclosed"), None);
    }

    #[test]
    fn expands_field_codes_and_preserves_quoted_shell_commands() {
        let ctx = ExecExpandContext {
            icon: Some("firefox"),
            name: Some("Navegador Firefox"),
            desktop_path: Some(Path::new("/usr/share/applications/firefox.desktop")),
        };
        assert_eq!(
            expand_exec_args("/usr/bin/firefox %u --title=\"%c\" %%", ctx).unwrap(),
            vec!["/usr/bin/firefox", "--title=Navegador Firefox", "%"]
        );
        assert_eq!(
            expand_exec_args(
                "sh -c \"/usr/bin/app -o '%u'\"",
                ExecExpandContext::default()
            )
            .unwrap(),
            vec!["sh", "-c", "/usr/bin/app -o '%u'"]
        );
    }

    #[test]
    fn terminal_args_match_emulator_conventions() {
        assert_eq!(
            prepare_terminal_args(vec!["nvim".into()], Some("org.neovim.nvim"), "foot").unwrap(),
            vec!["foot", "-a", "org.neovim.nvim", "-e", "nvim"]
        );
        assert_eq!(
            prepare_terminal_args(vec!["htop".into()], Some("org.example.Term"), "myterm").unwrap(),
            vec!["myterm", "-e", "htop"]
        );
        assert_eq!(
            prepare_terminal_args(vec!["htop".into()], None, "xdg-terminal-exec").unwrap(),
            vec!["xdg-terminal-exec", "htop"]
        );
    }
}

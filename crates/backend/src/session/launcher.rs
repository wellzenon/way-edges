//! Builds the launch commands used to restore missing session windows.
//!
//! This is a deliberately small port of the cosmic extension launcher: resolve
//! a desktop entry by app id, reuse `uwsm` when available and `flatpak-spawn`
//! when way-edges itself runs inside a Flatpak. The command is handed to Niri
//! through `Action::Spawn`, so the application starts in the compositor's
//! environment instead of the daemon's.

use std::path::Path;
use std::process::Command;

use freedesktop_desktop_entry::DesktopEntry;
use niri_ipc::Action;

use super::applications::find_desktop_file_path;

/// Builds the Niri spawn action for `app_id`, or returns `None` when the
/// desktop entry cannot be resolved.
pub fn launch_action(app_id: &str) -> Option<Action> {
    match build_launch_command(app_id) {
        Ok(command) => Some(Action::Spawn { command }),
        Err(error) => {
            log::warn!("Cannot launch {app_id}: {error}");
            None
        }
    }
}

fn build_launch_command(app_id: &str) -> Result<Vec<String>, String> {
    let (exec, terminal) = match find_desktop_file_path(app_id) {
        Some(path) => {
            let entry = DesktopEntry::from_path(&path, None::<&[&str]>).map_err(|error| {
                format!("could not read desktop entry {}: {error}", path.display())
            })?;
            let exec = entry
                .exec()
                .map(str::to_owned)
                .ok_or_else(|| format!("desktop entry {} has no Exec field", path.display()))?;
            (exec, entry.terminal())
        }
        // Mirror the extension: if no desktop entry exists, try the app id as
        // a command. Some compositors report the binary name as the app id.
        None => (app_id.to_owned(), false),
    };
    let application = prepare_exec_args(&exec, app_id, terminal)?;

    let mut command = Vec::new();
    if is_flatpak() {
        command.extend(["flatpak-spawn".into(), "--host".into()]);
    }
    if binary_exists("uwsm") {
        command.extend(["uwsm".into(), "app".into(), "--".into()]);
    }
    command.extend(application);

    Ok(command)
}

fn prepare_exec_args(exec: &str, app_id: &str, terminal: bool) -> Result<Vec<String>, String> {
    let application = shlex::split(exec)
        .filter(|args| !args.is_empty())
        .ok_or_else(|| format!("invalid Exec field for {app_id}: {exec:?}"))?
        .into_iter()
        // Standalone field codes (%f, %u, ...) are ignored: no files were
        // supplied by the caller.
        .filter(|arg| !arg.starts_with('%'))
        .collect::<Vec<_>>();
    if application.is_empty() {
        return Err(format!("Exec field for {app_id} is empty after expansion"));
    }
    if !terminal {
        return Ok(application);
    }

    let terminal = default_terminal_emulator()
        .ok_or_else(|| format!("no terminal configured for {app_id}"))?;
    prepare_terminal_args(application, app_id, &terminal)
}

fn prepare_terminal_args(
    application: Vec<String>,
    app_id: &str,
    terminal: &str,
) -> Result<Vec<String>, String> {
    let mut command = shlex::split(terminal)
        .filter(|args| !args.is_empty())
        .ok_or_else(|| format!("invalid terminal command {terminal:?}"))?;
    let terminal_name = Path::new(&command[0])
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or(&command[0])
        .to_ascii_lowercase();

    match terminal_name.as_str() {
        "foot" | "footclient" => command.extend(["-a".into(), app_id.into(), "-e".into()]),
        "alacritty" => command.extend(["--class".into(), app_id.into(), "-e".into()]),
        "kitty" => command.extend(["--class".into(), app_id.into()]),
        "ghostty" => command.extend([format!("--class={app_id}"), "-e".into()]),
        "cosmic-term" => command.extend([format!("--app-id={app_id}"), "-e".into()]),
        "wezterm" => command.extend(["start".into(), "--class".into(), app_id.into(), "--".into()]),
        _ => command.push("-e".into()),
    }
    command.extend(application);
    Ok(command)
}

fn default_terminal_emulator() -> Option<String> {
    if let Ok(terminal) = std::env::var("TERMINAL") {
        let terminal = terminal.trim();
        if !terminal.is_empty() {
            return Some(terminal.to_owned());
        }
    }

    let config_home = xdg::BaseDirectories::new().get_config_home()?;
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
    None
}

fn is_flatpak() -> bool {
    Path::new("/.flatpak-info").exists() || std::env::var_os("FLATPAK_ID").is_some()
}

fn binary_exists(name: &str) -> bool {
    if std::env::var_os("PATH").is_some_and(|path| {
        std::env::split_paths(&path).any(|directory| directory.join(name).is_file())
    }) {
        return true;
    }
    is_flatpak()
        && Command::new("flatpak-spawn")
            .args(["--host", "which", name])
            .output()
            .is_ok_and(|output| output.status.success())
}

#[cfg(test)]
mod tests {
    use super::{prepare_exec_args, prepare_terminal_args};

    #[test]
    fn exec_field_codes_are_removed() {
        let command = prepare_exec_args("nvim %F", "org.neovim.nvim", false).unwrap();
        assert_eq!(command, ["nvim"]);
    }

    #[test]
    fn quoted_shell_command_remains_one_argument() {
        let command =
            prepare_exec_args("sh -c \"/usr/bin/app -o '%u'\"", "org.example.App", false).unwrap();
        assert_eq!(command, ["sh", "-c", "/usr/bin/app -o '%u'"]);
    }

    #[test]
    fn terminal_exec_uses_configured_terminal() {
        let command =
            prepare_terminal_args(vec!["nvim".into()], "org.neovim.nvim", "foot").unwrap();
        assert_eq!(command, ["foot", "-a", "org.neovim.nvim", "-e", "nvim"]);
    }

    #[test]
    fn unknown_terminal_uses_dash_e() {
        let command =
            prepare_terminal_args(vec!["htop".into()], "org.example.Term", "myterm").unwrap();
        assert_eq!(command, ["myterm", "-e", "htop"]);
    }
}

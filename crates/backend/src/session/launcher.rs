//! Builds the launch commands used to restore missing session windows.
//!
//! Resolves a desktop entry by app id, reuses `uwsm` when available and
//! `flatpak-spawn` when way-edges itself runs inside a Flatpak. The command is
//! handed to Niri through `Action::Spawn`, so the application starts in the
//! compositor's environment instead of the daemon's.

use std::fmt;
use std::path::{Path, PathBuf};
use std::process::Command;

use niri_ipc::Action;

use crate::desktop::exec::{
    binary_in_path, expand_exec_args, prepare_terminal_args, resolve_terminal, ExecExpandContext,
};
use crate::desktop::parse_raw_desktop;

use super::applications::find_desktop_file_path;

#[derive(Debug)]
enum LaunchError {
    ReadDesktop {
        path: PathBuf,
        source: std::io::Error,
    },
    MissingDesktopSection(PathBuf),
    MissingExec(PathBuf),
    InvalidExec {
        app_id: String,
        exec: String,
    },
    NoTerminal(String),
    InvalidTerminal(String),
}

impl fmt::Display for LaunchError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ReadDesktop { path, source } => {
                write!(
                    f,
                    "could not read desktop entry {}: {source}",
                    path.display()
                )
            }
            Self::MissingDesktopSection(path) => {
                write!(
                    f,
                    "desktop entry {} has no [Desktop Entry] section",
                    path.display()
                )
            }
            Self::MissingExec(path) => {
                write!(f, "desktop entry {} has no Exec field", path.display())
            }
            Self::InvalidExec { app_id, exec } => {
                write!(f, "invalid Exec field for {app_id}: {exec:?}")
            }
            Self::NoTerminal(app_id) => write!(f, "no terminal configured for {app_id}"),
            Self::InvalidTerminal(msg) => f.write_str(msg),
        }
    }
}

impl std::error::Error for LaunchError {}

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

fn build_launch_command(app_id: &str) -> Result<Vec<String>, LaunchError> {
    let application = match find_desktop_file_path(app_id) {
        Some(path) => {
            let content =
                std::fs::read_to_string(&path).map_err(|source| LaunchError::ReadDesktop {
                    path: path.clone(),
                    source,
                })?;
            let entry = parse_raw_desktop(&content)
                .ok_or_else(|| LaunchError::MissingDesktopSection(path.clone()))?;
            let exec = entry
                .exec
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| LaunchError::MissingExec(path.clone()))?;
            let ctx = ExecExpandContext {
                icon: entry.icon.as_deref(),
                name: entry.name.as_deref(),
                desktop_path: Some(path.as_path()),
            };
            prepare_exec_args(exec, app_id, entry.terminal, ctx)?
        }
        // If no desktop entry exists, try the app id as a command.
        // Some compositors report the binary name as the app id.
        None => prepare_exec_args(app_id, app_id, false, ExecExpandContext::default())?,
    };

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

fn prepare_exec_args(
    exec: &str,
    app_id: &str,
    terminal: bool,
    ctx: ExecExpandContext<'_>,
) -> Result<Vec<String>, LaunchError> {
    let application = expand_exec_args(exec, ctx)
        .filter(|args| !args.is_empty())
        .ok_or_else(|| LaunchError::InvalidExec {
            app_id: app_id.to_owned(),
            exec: exec.to_owned(),
        })?;
    if !terminal {
        return Ok(application);
    }

    let terminal =
        resolve_terminal(None).ok_or_else(|| LaunchError::NoTerminal(app_id.to_owned()))?;
    prepare_terminal_args(application, Some(app_id), &terminal)
        .map_err(LaunchError::InvalidTerminal)
}

fn is_flatpak() -> bool {
    Path::new("/.flatpak-info").exists() || std::env::var_os("FLATPAK_ID").is_some()
}

fn binary_exists(name: &str) -> bool {
    if binary_in_path(name) {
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
    use super::prepare_exec_args;
    use crate::desktop::exec::{prepare_terminal_args, ExecExpandContext};

    #[test]
    fn exec_field_codes_are_removed() {
        let command = prepare_exec_args(
            "nvim %F",
            "org.neovim.nvim",
            false,
            ExecExpandContext::default(),
        )
        .unwrap();
        assert_eq!(command, ["nvim"]);
    }

    #[test]
    fn quoted_shell_command_remains_one_argument() {
        let command = prepare_exec_args(
            "sh -c \"/usr/bin/app -o '%u'\"",
            "org.example.App",
            false,
            ExecExpandContext::default(),
        )
        .unwrap();
        assert_eq!(command, ["sh", "-c", "/usr/bin/app -o '%u'"]);
    }

    #[test]
    fn terminal_exec_uses_configured_terminal() {
        let command =
            prepare_terminal_args(vec!["nvim".into()], Some("org.neovim.nvim"), "foot").unwrap();
        assert_eq!(command, ["foot", "-a", "org.neovim.nvim", "-e", "nvim"]);
    }

    #[test]
    fn unknown_terminal_uses_dash_e() {
        let command =
            prepare_terminal_args(vec!["htop".into()], Some("org.example.Term"), "myterm").unwrap();
        assert_eq!(command, ["myterm", "-e", "htop"]);
    }
}

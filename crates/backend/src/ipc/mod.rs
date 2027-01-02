mod listen;
use std::{
    io::Write,
    os::unix::net::UnixStream,
    path::{Path, PathBuf},
    sync::OnceLock,
};

pub use listen::start_ipc;

use serde::{Deserialize, Serialize};

#[derive(Debug, Deserialize, Serialize)]
pub struct CommandBody {
    #[serde(default)]
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
}

pub const IPC_COMMAND_RELOAD: &str = "reload";
pub const IPC_COMMAND_QUIT: &str = "q";
pub const IPC_COMMAND_TOGGLE_PIN: &str = "togglepin";
pub const IPC_COMMAND_SESSION_SAVE: &str = "session-save";
pub const IPC_COMMAND_SESSION_CLEAR: &str = "session-clear";
pub const IPC_COMMAND_SESSION_RESTORE: &str = "session-restore";

static SOCK_FILE: OnceLock<PathBuf> = OnceLock::new();
static NAMESPACE: OnceLock<Option<String>> = OnceLock::new();

pub fn set_ipc_namespace(namespace: Option<&str>) {
    let _ = NAMESPACE.set(namespace.map(str::to_owned));
    SOCK_FILE
        .set(
            xdg::BaseDirectories::new()
                .place_runtime_file(format!("way-edges{}.sock", namespace.unwrap_or_default()))
                .unwrap(),
        )
        .unwrap();
}

/// IPC namespace passed with `-i/--ipc-namespace`, if any.
/// Used to keep session state files separate between instances.
pub fn get_ipc_namespace() -> Option<&'static str> {
    NAMESPACE.get().and_then(|namespace| namespace.as_deref())
}

fn get_ipc_sock() -> &'static Path {
    SOCK_FILE.get().expect("IPC socket file not set")
}

pub fn send_command(cmd: CommandBody) {
    let data = serde_jsonrc::to_string(&cmd).unwrap();
    let mut socket = UnixStream::connect(get_ipc_sock()).unwrap();
    socket.write_all(data.as_bytes()).unwrap();
}

#[derive(Debug)]
pub enum IPCCommand {
    TogglePin(String),
    Reload,
    Exit,
    SessionSave,
    SessionClear,
    SessionRestore,
}

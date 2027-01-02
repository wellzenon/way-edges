use std::ffi::OsString;
use std::fmt;
use std::path::{Path, PathBuf};

use config::def::session::SessionConfig;
use serde::{Deserialize, Serialize};

#[derive(Debug)]
pub enum SessionStateError {
    Inspect {
        path: PathBuf,
        source: std::io::Error,
    },
    TooLarge {
        path: PathBuf,
        size: u64,
        max: u64,
    },
    Read {
        path: PathBuf,
        source: std::io::Error,
    },
    Parse {
        path: PathBuf,
        source: serde_jsonrc::Error,
    },
    UnsupportedVersion {
        path: PathBuf,
        found: u32,
        expected: u32,
    },
    CreateDir(std::io::Error),
    Serialize(serde_jsonrc::Error),
    WriteTemp(std::io::Error),
    Commit(std::io::Error),
}

impl fmt::Display for SessionStateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Inspect { path, source } => {
                write!(f, "failed to inspect session {path:?}: {source}")
            }
            Self::TooLarge { path, size, max } => {
                write!(
                    f,
                    "session file {path:?} ({size} bytes) exceeds maximum supported size ({max} bytes)"
                )
            }
            Self::Read { path, source } => write!(f, "failed to read session {path:?}: {source}"),
            Self::Parse { path, source } => {
                write!(f, "failed to parse session {path:?}: {source}")
            }
            Self::UnsupportedVersion {
                path,
                found,
                expected,
            } => write!(
                f,
                "unsupported session version {found} in {path:?} (expected {expected})"
            ),
            Self::CreateDir(source) => write!(f, "failed to create session directory: {source}"),
            Self::Serialize(source) => write!(f, "failed to serialize session: {source}"),
            Self::WriteTemp(source) => write!(f, "failed to write temporary session: {source}"),
            Self::Commit(source) => write!(f, "failed to commit session file: {source}"),
        }
    }
}

impl std::error::Error for SessionStateError {}

/// Version of the on-disk snapshot format.
pub const SESSION_VERSION: u32 = 1;

/// Refuse to load snapshots larger than this. Keeps a corrupted or hostile
/// file from exhausting memory.
const MAX_SESSION_BYTES: u64 = 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SizeSpec {
    /// Fraction of the Niri working area, where `1.0` is 100%.
    Proportion(f64),
    /// Size in logical pixels.
    Fixed(f64),
}

impl SizeSpec {
    pub fn to_niri_size_change(self) -> Option<niri_ipc::SizeChange> {
        match self {
            Self::Proportion(value) if value.is_finite() && value > 0.0 => {
                let percentage = value * 100.0;
                percentage
                    .is_finite()
                    .then_some(niri_ipc::SizeChange::SetProportion(percentage))
            }
            Self::Fixed(value)
                if value.is_finite() && value > 0.0 && value <= f64::from(i32::MAX) =>
            {
                Some(niri_ipc::SizeChange::SetFixed(value.round().max(1.0) as i32))
            }
            _ => None,
        }
    }

    pub fn is_full_proportion(self) -> bool {
        matches!(self, Self::Proportion(value) if (value - 1.0).abs() < 0.005)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub struct WindowSnapshot {
    pub app_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    pub column: usize,
    pub tile: usize,
    pub floating: bool,
    pub focused: bool,
    pub width: SizeSpec,
    pub height: SizeSpec,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub struct WorkspaceSnapshot {
    pub id: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    pub index: u8,
    #[serde(default)]
    pub windows: Vec<WindowSnapshot>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub struct OutputSnapshot {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<u32>,
    #[serde(default)]
    pub workspaces: Vec<WorkspaceSnapshot>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub struct SessionSnapshot {
    pub version: u32,
    #[serde(default)]
    pub outputs: Vec<OutputSnapshot>,
}

impl Default for SessionSnapshot {
    fn default() -> Self {
        Self {
            version: SESSION_VERSION,
            outputs: Vec::new(),
        }
    }
}

/// Resolves the snapshot path, honoring `session.state-file`.
///
/// Relative paths are resolved under `$XDG_STATE_HOME/way-edges/`. The default
/// name includes the IPC namespace so multiple instances do not collide.
pub fn session_path(config: &SessionConfig) -> PathBuf {
    if let Some(raw) = config
        .state_file
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        let path = expand_tilde(raw);
        if path.is_absolute() {
            return path;
        }
        return state_dir().unwrap_or_else(|| PathBuf::from(".")).join(path);
    }

    let file_name = match crate::ipc::get_ipc_namespace() {
        Some(namespace) if !namespace.is_empty() => format!("session-{namespace}.jsonc"),
        _ => "session.jsonc".to_string(),
    };
    state_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join(file_name)
}

fn state_dir() -> Option<PathBuf> {
    xdg::BaseDirectories::new()
        .get_state_home()
        .map(|dir| dir.join("way-edges"))
}

fn expand_tilde(path: &str) -> PathBuf {
    if let Some(rest) = path.strip_prefix("~/") {
        if let Some(home) = std::env::var_os("HOME") {
            return PathBuf::from(home).join(rest);
        }
    }
    PathBuf::from(path)
}

fn temp_path_for(path: &Path) -> PathBuf {
    let mut os = OsString::from(path.as_os_str());
    os.push(format!(".tmp.{}", std::process::id()));
    PathBuf::from(os)
}

pub fn load_from(path: &Path) -> Result<Option<SessionSnapshot>, SessionStateError> {
    let metadata = match std::fs::metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(source) => {
            return Err(SessionStateError::Inspect {
                path: path.to_path_buf(),
                source,
            })
        }
    };
    if metadata.len() > MAX_SESSION_BYTES {
        return Err(SessionStateError::TooLarge {
            path: path.to_path_buf(),
            size: metadata.len(),
            max: MAX_SESSION_BYTES,
        });
    }

    let content = std::fs::read_to_string(path).map_err(|source| SessionStateError::Read {
        path: path.to_path_buf(),
        source,
    })?;
    let snapshot: SessionSnapshot =
        serde_jsonrc::from_str(&content).map_err(|source| SessionStateError::Parse {
            path: path.to_path_buf(),
            source,
        })?;
    if snapshot.version != SESSION_VERSION {
        return Err(SessionStateError::UnsupportedVersion {
            path: path.to_path_buf(),
            found: snapshot.version,
            expected: SESSION_VERSION,
        });
    }
    Ok(Some(snapshot))
}

pub fn save_to(path: &Path, snapshot: &SessionSnapshot) -> Result<(), SessionStateError> {
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent).map_err(SessionStateError::CreateDir)?;
    }

    let content = serde_jsonrc::to_string_pretty(snapshot).map_err(SessionStateError::Serialize)?;
    let temporary = temp_path_for(path);
    std::fs::write(&temporary, content).map_err(SessionStateError::WriteTemp)?;
    std::fs::rename(&temporary, path).map_err(SessionStateError::Commit)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snapshot() -> SessionSnapshot {
        SessionSnapshot {
            version: SESSION_VERSION,
            outputs: vec![OutputSnapshot {
                name: Some("DP-1".into()),
                width: Some(2560),
                height: Some(1440),
                workspaces: vec![WorkspaceSnapshot {
                    id: 3,
                    name: Some("work".into()),
                    index: 2,
                    windows: vec![WindowSnapshot {
                        app_id: "org.example.App".into(),
                        title: Some("Arquivo".into()),
                        column: 2,
                        tile: 1,
                        floating: false,
                        focused: true,
                        width: SizeSpec::Proportion(0.5),
                        height: SizeSpec::Proportion(1.0),
                    }],
                }],
            }],
        }
    }

    #[test]
    fn round_trips_through_jsonc() {
        let dir = std::env::temp_dir().join(format!("way-edges-test-{}", std::process::id()));
        let path = dir.join("session.jsonc");
        let _ = std::fs::remove_file(&path);

        save_to(&path, &snapshot()).unwrap();
        let loaded = load_from(&path).unwrap().unwrap();
        assert_eq!(loaded, snapshot());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn missing_file_is_not_an_error() {
        let path = std::env::temp_dir().join("way-edges-does-not-exist.jsonc");
        let _ = std::fs::remove_file(&path);
        assert_eq!(load_from(&path).unwrap(), None);
    }

    #[test]
    fn rejects_unknown_version() {
        let dir = std::env::temp_dir().join(format!("way-edges-version-{}", std::process::id()));
        let path = dir.join("session.jsonc");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(&path, r#"{"version": 999, "outputs": []}"#).unwrap();
        assert!(load_from(&path).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn size_specs_convert_to_niri_changes() {
        assert_eq!(
            SizeSpec::Proportion(0.4).to_niri_size_change(),
            Some(niri_ipc::SizeChange::SetProportion(40.0))
        );
        assert_eq!(
            SizeSpec::Fixed(754.0).to_niri_size_change(),
            Some(niri_ipc::SizeChange::SetFixed(754))
        );
        assert!(SizeSpec::Proportion(1.0).is_full_proportion());
        assert!(!SizeSpec::Proportion(0.5).is_full_proportion());
    }
}

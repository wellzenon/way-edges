//! Layout session persistence.
//!
//! The session runtime is a single task on the backend runtime. It receives
//! debounced change notifications from the Niri manager, writes an atomic JSONC
//! snapshot and, on startup, replays that snapshot through Niri IPC actions.
//! No frontend rendering is involved.

pub mod applications;
pub mod launcher;
pub mod restore;
pub mod snapshot;
pub mod state;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use config::def::session::SessionConfig;
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver, UnboundedSender};

use crate::niri::manager::{get_manager, NiriManager};
use crate::runtime::get_backend_runtime_handle;

use restore::RestoreState;

const RESTORE_TICK: Duration = Duration::from_millis(150);

enum SessionMsg {
    /// Niri state changed; schedule a save (or feed the restore).
    Event,
    SaveNow,
    Clear,
    RestoreNow,
    Reconfigure(Box<SessionConfig>),
}

static SENDER: OnceLock<UnboundedSender<SessionMsg>> = OnceLock::new();
static ENABLED: AtomicBool = AtomicBool::new(false);

/// Starts the session runtime. Must be called once, after the backend runtime
/// is initialized.
pub fn start(config: SessionConfig) {
    let (sender, receiver) = unbounded_channel();
    if SENDER.set(sender).is_err() {
        log::warn!("Session runtime already started");
        return;
    }
    ENABLED.store(config.enabled, Ordering::Relaxed);
    get_backend_runtime_handle().spawn(run(receiver, config));
}

/// Applies a new configuration (hot reload) without restarting the runtime.
pub fn reconfigure(config: SessionConfig) {
    send(SessionMsg::Reconfigure(Box::new(config)));
}

/// Notifies the session that the Niri cache changed.
///
/// Does nothing when the session is disabled, so Niri events stay as cheap as
/// before for the default configuration.
pub fn notify_event() {
    if !ENABLED.load(Ordering::Relaxed) {
        return;
    }
    send(SessionMsg::Event);
}

/// Saves a snapshot immediately, regardless of `auto-save`.
pub fn save_now() {
    send(SessionMsg::SaveNow);
}

/// Removes the snapshot file.
pub fn clear() {
    send(SessionMsg::Clear);
}

/// Restores the snapshot now instead of at startup.
pub fn restore_now() {
    send(SessionMsg::RestoreNow);
}

fn send(message: SessionMsg) {
    if let Some(sender) = SENDER.get() {
        let _ = sender.send(message);
    }
}

async fn run(mut receiver: UnboundedReceiver<SessionMsg>, mut config: SessionConfig) {
    // Only touch the Niri manager when the session actually needs it. Starting
    // it unconditionally would connect to Niri (and log an error) for configs
    // that use another backend.
    let mut manager_active = config.enabled;
    if manager_active {
        get_manager().set_session_active(true);
    }

    let mut dirty_at: Option<Instant> = None;
    let mut restore = initial_restore(&config);

    loop {
        let deadline = next_deadline(dirty_at, restore.as_ref());
        let sleep = tokio::time::sleep_until(tokio::time::Instant::from_std(
            deadline.unwrap_or_else(|| Instant::now() + Duration::from_secs(3600)),
        ));

        tokio::select! {
            message = receiver.recv() => {
                let Some(message) = message else {
                    break;
                };
                match message {
                    SessionMsg::Event => {
                        if restore.is_none() && config.enabled && config.auto_save {
                            dirty_at = Some(Instant::now() + Duration::from_millis(config.save_delay_ms));
                        }
                    }
                    SessionMsg::SaveNow => {
                        if restore.is_some() {
                            log::warn!("session-save ignored while a restore is in progress");
                        } else if config.enabled {
                            save_snapshot(&config).await;
                        } else {
                            log::warn!("session-save ignored: session is disabled");
                        }
                        dirty_at = None;
                    }
                    SessionMsg::Clear => {
                        let path = state::session_path(&config);
                        match std::fs::remove_file(&path) {
                            Ok(()) => log::info!("Removed session snapshot {path:?}"),
                            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                            Err(error) => log::warn!("Failed to remove session {path:?}: {error}"),
                        }
                        if let Some(mut state) = restore.take() {
                            state.finish();
                        }
                        dirty_at = None;
                    }
                    SessionMsg::RestoreNow => {
                        if !config.enabled {
                            log::warn!("session-restore ignored: session is disabled");
                        } else if restore.is_some() {
                            log::warn!("session-restore ignored: a restore is already running");
                        } else {
                            dirty_at = None;
                            restore = begin_restore(&config);
                        }
                    }
                    SessionMsg::Reconfigure(new_config) => {
                        config = *new_config;
                        ENABLED.store(config.enabled, Ordering::Relaxed);
                        if config.enabled != manager_active {
                            get_manager().set_session_active(config.enabled);
                            manager_active = config.enabled;
                        }
                        if !config.enabled {
                            if let Some(mut state) = restore.take() {
                                state.finish();
                            }
                            dirty_at = None;
                        } else if !config.auto_save {
                            dirty_at = None;
                        }
                    }
                }
            }
            _ = sleep, if deadline.is_some() => {
                let now = Instant::now();
                if dirty_at.is_some_and(|at| now >= at) {
                    dirty_at = None;
                    if config.enabled && config.auto_save {
                        save_snapshot(&config).await;
                    }
                }

                if let Some(state) = restore.as_mut() {
                    if state.should_launch(now) && config.launch_missing {
                        state.launch_pending();
                    }

                    let done = {
                        let cache = get_manager().cache.read().unwrap();
                        state.tick(&cache)
                    };

                    if done {
                        log::debug!("session restore finished");
                        restore = None;
                    } else if state.timed_out(now) {
                        log::warn!(
                            "Session restore timed out waiting for windows: {}",
                            state.pending_app_ids().join(", ")
                        );
                        state.finish();
                        restore = None;
                    }
                }
            }
        }
    }
}

fn next_deadline(dirty_at: Option<Instant>, restore: Option<&RestoreState>) -> Option<Instant> {
    let save = dirty_at;
    let restore = restore.map(|_| Instant::now() + RESTORE_TICK);
    match (save, restore) {
        (Some(save), Some(restore)) => Some(save.min(restore)),
        (save, None) => save,
        (None, restore) => restore,
    }
}

fn initial_restore(config: &SessionConfig) -> Option<RestoreState> {
    if config.enabled && config.restore_on_startup {
        begin_restore(config)
    } else {
        None
    }
}

fn begin_restore(config: &SessionConfig) -> Option<RestoreState> {
    let path = state::session_path(config);
    match state::load_from(&path) {
        Ok(Some(snapshot)) => {
            log::info!("Restoring layout session from {path:?}");
            Some(RestoreState::new(
                snapshot,
                Duration::from_millis(config.restore_timeout_ms),
            ))
        }
        Ok(None) => {
            log::info!("No layout session to restore at {path:?}");
            None
        }
        Err(error) => {
            log::warn!("Ignoring layout session: {error}");
            None
        }
    }
}

async fn save_snapshot(config: &SessionConfig) {
    let outputs = NiriManager::fetch_outputs().await.unwrap_or_default();
    let snapshot = {
        let cache = get_manager().cache.read().unwrap();
        snapshot::build_snapshot(&cache, &outputs, config.include_floating)
    };
    let path = state::session_path(config);
    if let Err(error) = state::save_to(&path, &snapshot) {
        log::warn!("Failed to save layout session: {error}");
    }
}

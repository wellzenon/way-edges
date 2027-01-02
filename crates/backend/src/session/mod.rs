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
    let mut restore = initial_restore(&config).await;
    let mut next_restore_tick = restore.as_ref().map(|_| Instant::now() + RESTORE_TICK);

    let sleep = tokio::time::sleep(Duration::from_secs(3600));
    tokio::pin!(sleep);
    let mut scheduled_deadline: Option<Instant> = None;

    loop {
        let deadline = next_deadline(dirty_at, next_restore_tick);
        if deadline != scheduled_deadline {
            if let Some(target) = deadline {
                sleep.as_mut().reset(tokio::time::Instant::from_std(target));
            }
            scheduled_deadline = deadline;
        }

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
                        let remove_result = tokio::task::spawn_blocking(move || {
                            let res = std::fs::remove_file(&path);
                            (path, res)
                        })
                        .await;
                        if let Ok((path, res)) = remove_result {
                            match res {
                                Ok(()) => log::info!("Removed session snapshot {path:?}"),
                                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                                Err(error) => log::warn!("Failed to remove session {path:?}: {error}"),
                            }
                        }
                        if let Some(mut state) = restore.take() {
                            state.finish();
                        }
                        next_restore_tick = None;
                        dirty_at = None;
                    }
                    SessionMsg::RestoreNow => {
                        if !config.enabled {
                            log::warn!("session-restore ignored: session is disabled");
                        } else if restore.is_some() {
                            log::warn!("session-restore ignored: a restore is already running");
                        } else {
                            dirty_at = None;
                            restore = begin_restore(&config).await;
                            next_restore_tick = restore.as_ref().map(|_| Instant::now() + RESTORE_TICK);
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
                            next_restore_tick = None;
                            dirty_at = None;
                        } else if !config.auto_save {
                            dirty_at = None;
                        }
                    }
                }
            }
            () = &mut sleep, if deadline.is_some() => {
                scheduled_deadline = None;
                let now = Instant::now();
                if dirty_at.is_some_and(|at| now >= at) {
                    dirty_at = None;
                    if config.enabled && config.auto_save {
                        save_snapshot(&config).await;
                    }
                }

                if next_restore_tick.is_some_and(|at| now >= at) {
                    if let Some(state) = restore.as_mut() {
                        if state.should_launch(now) && config.launch_missing {
                            let app_ids = state.take_launch_app_ids();
                            if !app_ids.is_empty() {
                                get_backend_runtime_handle().spawn(async move {
                                    let actions = tokio::task::spawn_blocking(move || {
                                        app_ids
                                            .iter()
                                            .filter_map(|app_id| launcher::launch_action(app_id))
                                            .collect::<Vec<_>>()
                                    })
                                    .await
                                    .unwrap_or_default();
                                    get_manager().execute_actions(actions);
                                });
                            }
                        }

                        let done = match get_manager().cache.read() {
                            Ok(cache) => state.tick(&cache),
                            Err(err) => {
                                log::error!("Failed to read Niri cache during session restore: {err}");
                                false
                            }
                        };

                        if done {
                            log::debug!("session restore finished");
                            restore = None;
                            next_restore_tick = None;
                        } else if state.timed_out(now) {
                            log::warn!(
                                "Session restore timed out waiting for windows: {}",
                                state.pending_app_ids().join(", ")
                            );
                            state.finish();
                            restore = None;
                            next_restore_tick = None;
                        } else {
                            next_restore_tick = Some(Instant::now() + RESTORE_TICK);
                        }
                    } else {
                        next_restore_tick = None;
                    }
                }
            }
        }
    }
}

fn next_deadline(dirty_at: Option<Instant>, next_restore_tick: Option<Instant>) -> Option<Instant> {
    match (dirty_at, next_restore_tick) {
        (Some(save), Some(restore)) => Some(save.min(restore)),
        (save, None) => save,
        (None, restore) => restore,
    }
}

async fn initial_restore(config: &SessionConfig) -> Option<RestoreState> {
    if config.enabled && config.restore_on_startup {
        begin_restore(config).await
    } else {
        None
    }
}

async fn begin_restore(config: &SessionConfig) -> Option<RestoreState> {
    let path = state::session_path(config);
    let loaded = tokio::task::spawn_blocking(move || {
        let res = state::load_from(&path);
        (path, res)
    })
    .await;
    let Ok((path, result)) = loaded else {
        log::warn!("Failed to join session load task");
        return None;
    };
    match result {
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
        let Ok(cache) = get_manager().cache.read() else {
            log::error!("Failed to read Niri cache while saving layout session");
            return;
        };
        snapshot::build_snapshot(&cache, &outputs, config.include_floating)
    };
    let path = state::session_path(config);
    match tokio::task::spawn_blocking(move || state::save_to(&path, &snapshot)).await {
        Ok(Ok(())) => {}
        Ok(Err(error)) => log::warn!("Failed to save layout session: {error}"),
        Err(error) => log::warn!("Failed to join session save task: {error}"),
    }
}

#[cfg(test)]
mod tests {
    use super::next_deadline;
    use std::time::{Duration, Instant};

    #[test]
    fn next_deadline_picks_earliest_without_pushing_back() {
        let now = Instant::now();
        let soon = now + Duration::from_millis(50);
        let later = now + Duration::from_millis(200);
        assert_eq!(next_deadline(None, None), None);
        assert_eq!(next_deadline(Some(later), None), Some(later));
        assert_eq!(next_deadline(None, Some(soon)), Some(soon));
        assert_eq!(next_deadline(Some(later), Some(soon)), Some(soon));
        assert_eq!(next_deadline(Some(soon), Some(later)), Some(soon));
    }
}

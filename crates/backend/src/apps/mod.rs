pub mod desktop;
pub mod search;

use std::collections::HashMap;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use calloop::channel::Sender;
use futures_util::StreamExt;
use inotify::{Inotify, WatchMask};
use tokio::sync::mpsc;

use crate::desktop::application_dirs;
use crate::runtime::get_backend_runtime_handle;

pub use desktop::{launch_app, AppEntry};
pub use search::filter_and_rank;

type SubId = u64;

enum CatalogMsg {
    Subscribe {
        id: SubId,
        sender: Sender<Arc<Vec<AppEntry>>>,
    },
    Unsubscribe(SubId),
    Rescan,
}

static CATALOG_TX: OnceLock<mpsc::UnboundedSender<CatalogMsg>> = OnceLock::new();
static NEXT_SUB_ID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

fn catalog_tx() -> &'static mpsc::UnboundedSender<CatalogMsg> {
    CATALOG_TX.get_or_init(|| {
        let (tx, rx) = mpsc::unbounded_channel();
        let tx_watcher = tx.clone();
        get_backend_runtime_handle().spawn(async move {
            run_catalog_actor(rx, tx_watcher).await;
        });
        tx
    })
}

async fn run_catalog_actor(
    mut rx: mpsc::UnboundedReceiver<CatalogMsg>,
    tx_self: mpsc::UnboundedSender<CatalogMsg>,
) {
    let mut subscribers: HashMap<SubId, Sender<Arc<Vec<AppEntry>>>> = HashMap::new();
    let mut catalog: Option<Arc<Vec<AppEntry>>> = None;

    spawn_directory_watcher(tx_self);

    while let Some(msg) = rx.recv().await {
        match msg {
            CatalogMsg::Subscribe { id, sender } => {
                let current = match &catalog {
                    Some(existing) => Arc::clone(existing),
                    None => {
                        let scanned = tokio::task::spawn_blocking(desktop::scan_applications)
                            .await
                            .unwrap_or_default();
                        let arc = Arc::new(scanned);
                        catalog = Some(Arc::clone(&arc));
                        arc
                    }
                };
                let _ = sender.send(current);
                subscribers.insert(id, sender);
            }
            CatalogMsg::Unsubscribe(id) => {
                subscribers.remove(&id);
                if subscribers.is_empty() {
                    catalog = None;
                }
            }
            CatalogMsg::Rescan => {
                if subscribers.is_empty() {
                    catalog = None;
                    continue;
                }
                let next = tokio::task::spawn_blocking(desktop::scan_applications)
                    .await
                    .unwrap_or_default();
                let changed = catalog.as_deref().is_none_or(|prev| prev != &next);
                if changed {
                    let arc = Arc::new(next);
                    subscribers.retain(|_, sender| sender.send(Arc::clone(&arc)).is_ok());
                    catalog = if subscribers.is_empty() {
                        None
                    } else {
                        Some(arc)
                    };
                }
            }
        }
    }
}

fn spawn_directory_watcher(tx: mpsc::UnboundedSender<CatalogMsg>) {
    get_backend_runtime_handle().spawn(async move {
        let Ok(inotify) = Inotify::init() else {
            log::warn!("Failed to initialize inotify for app catalog");
            return;
        };
        let mask = WatchMask::CREATE
            | WatchMask::DELETE
            | WatchMask::MODIFY
            | WatchMask::MOVED_FROM
            | WatchMask::MOVED_TO;
        let mut watched_any = false;
        for dir in application_dirs() {
            if dir.is_dir() && inotify.watches().add(&dir, mask).is_ok() {
                watched_any = true;
            }
        }
        if !watched_any {
            return;
        }
        let Ok(mut stream) = inotify.into_event_stream([0u8; 4096]) else {
            return;
        };

        // True trailing debounce: coalesce bursts of package-manager writes into
        // a single rescan after 300ms of quiet.
        const DEBOUNCE: Duration = Duration::from_millis(300);
        let mut pending = false;
        let sleep = tokio::time::sleep(DEBOUNCE);
        tokio::pin!(sleep);

        loop {
            tokio::select! {
                event = stream.next() => {
                    match event {
                        Some(Ok(_)) => {
                            pending = true;
                            sleep.as_mut().reset(tokio::time::Instant::now() + DEBOUNCE);
                        }
                        Some(Err(_)) | None => break,
                    }
                }
                () = &mut sleep, if pending => {
                    pending = false;
                    if tx.send(CatalogMsg::Rescan).is_err() {
                        break;
                    }
                }
            }
        }
    });
}

#[derive(Debug)]
pub struct AppCatalogHandler {
    id: SubId,
}

impl Drop for AppCatalogHandler {
    fn drop(&mut self) {
        let _ = catalog_tx().send(CatalogMsg::Unsubscribe(self.id));
    }
}

pub fn subscribe_app_catalog(sender: Sender<Arc<Vec<AppEntry>>>) -> AppCatalogHandler {
    let id = NEXT_SUB_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let _ = catalog_tx().send(CatalogMsg::Subscribe { id, sender });
    AppCatalogHandler { id }
}

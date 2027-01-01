pub mod desktop;
pub mod search;

use std::collections::HashMap;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use calloop::channel::Sender;
use futures_util::StreamExt;
use inotify::{Inotify, WatchMask};
use tokio::sync::mpsc;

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
    let initial = tokio::task::spawn_blocking(desktop::scan_applications)
        .await
        .unwrap_or_default();
    let mut catalog = Arc::new(initial);

    spawn_directory_watcher(tx_self);

    while let Some(msg) = rx.recv().await {
        match msg {
            CatalogMsg::Subscribe { id, sender } => {
                let _ = sender.send(Arc::clone(&catalog));
                subscribers.insert(id, sender);
            }
            CatalogMsg::Unsubscribe(id) => {
                subscribers.remove(&id);
            }
            CatalogMsg::Rescan => {
                let next = tokio::task::spawn_blocking(desktop::scan_applications)
                    .await
                    .unwrap_or_default();
                if *catalog != next {
                    catalog = Arc::new(next);
                    subscribers.retain(|_, sender| sender.send(Arc::clone(&catalog)).is_ok());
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
        for dir in desktop::application_dirs() {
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
        while let Some(event) = stream.next().await {
            if event.is_err() {
                break;
            }
            // Debounce rapid package-manager writes.
            tokio::time::sleep(Duration::from_millis(300)).await;
            let _ = tx.send(CatalogMsg::Rescan);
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

use std::collections::HashSet;
use std::time::{Duration, Instant};

use niri_ipc::{Action, WorkspaceReferenceArg};

use crate::niri::manager::{get_manager, DataCache};

use super::state::{SessionSnapshot, WindowSnapshot, WorkspaceSnapshot};

/// Delay before trying to launch applications that were in the snapshot but
/// are not open yet. Desktop autostart and the compositor race during login.
const LAUNCH_DELAY: Duration = Duration::from_millis(1500);

#[derive(Debug, Clone, PartialEq, Eq)]
struct WorkspaceTarget {
    name: Option<String>,
    index: u8,
}

/// In-progress restore of a session snapshot.
pub struct RestoreState {
    snapshot: SessionSnapshot,
    pending: Vec<(WorkspaceTarget, WindowSnapshot)>,
    matched: HashSet<u64>,
    focused_window: Option<u64>,
    temporary_names: Vec<String>,
    prepared: bool,
    launched: bool,
    started: Instant,
    timeout: Duration,
}

impl RestoreState {
    pub fn new(snapshot: SessionSnapshot, timeout: Duration) -> Self {
        Self {
            snapshot,
            pending: Vec::new(),
            matched: HashSet::new(),
            focused_window: None,
            temporary_names: Vec::new(),
            prepared: false,
            launched: false,
            started: Instant::now(),
            timeout,
        }
    }

    pub fn should_launch(&self, now: Instant) -> bool {
        !self.launched
            && !self.pending.is_empty()
            && now.duration_since(self.started) >= LAUNCH_DELAY
    }

    pub fn timed_out(&self, now: Instant) -> bool {
        now.duration_since(self.started) >= self.timeout
    }

    /// Prepares workspaces (once Niri has reported them) and matches the
    /// pending windows against the current window list.
    ///
    /// Returns `true` when every snapshot window has been matched.
    pub fn tick(&mut self, cache: &DataCache) -> bool {
        if !self.prepared {
            if cache.workspaces.is_empty() {
                log::debug!("session restore: waiting for workspaces");
                return false;
            }
            log::debug!("session restore: preparing temporary workspaces");
            self.prepare_workspaces();
            if self.pending.is_empty() {
                self.finish();
                return true;
            }
        }

        if !self.pending.is_empty() {
            let before = self.pending.len();
            self.reconcile(cache);
            if self.pending.len() != before {
                log::debug!(
                    "session restore: matched {} windows, {} pending",
                    before - self.pending.len(),
                    self.pending.len()
                );
            }
        }
        self.pending.is_empty()
    }

    /// Marks the launch phase as triggered and returns the list of still-pending
    /// `app_id`s so the caller can resolve desktop entries on a blocking thread
    /// without stalling the backend async runtime.
    pub fn take_launch_app_ids(&mut self) -> Vec<String> {
        self.launched = true;
        self.pending
            .iter()
            .map(|(_, window)| window.app_id.clone())
            .collect()
    }

    /// App ids that still have no window. Used for diagnostics on timeout.
    pub fn pending_app_ids(&self) -> Vec<&str> {
        self.pending
            .iter()
            .map(|(_, window)| window.app_id.as_str())
            .collect()
    }

    /// Removes temporary workspace names created during the restore.
    pub fn finish(&mut self) {
        let actions = self.take_unset_actions();
        get_manager().execute_actions(actions);
    }

    fn take_unset_actions(&mut self) -> Vec<Action> {
        self.temporary_names
            .drain(..)
            .map(|name| Action::UnsetWorkspaceName {
                reference: Some(WorkspaceReferenceArg::Name(name)),
            })
            .collect()
    }

    fn prepare_workspaces(&mut self) {
        let mut actions = Vec::new();
        let pid = std::process::id();
        let mut temporary_counter = 0usize;

        for output in &mut self.snapshot.outputs {
            if let Some(name) = &output.name {
                actions.push(Action::FocusMonitor {
                    output: name.clone(),
                });
            }
            for workspace in &mut output.workspaces {
                actions.push(Action::FocusWorkspace {
                    reference: WorkspaceReferenceArg::Index(workspace.index),
                });

                let target_name = workspace.name.clone().unwrap_or_else(|| {
                    temporary_counter += 1;
                    format!("__way_edges_restore_{pid}_{temporary_counter}")
                });
                actions.push(Action::SetWorkspaceName {
                    name: target_name.clone(),
                    workspace: Some(WorkspaceReferenceArg::Index(workspace.index)),
                });
                if workspace.name.is_none() {
                    self.temporary_names.push(target_name.clone());
                }
                workspace.name = Some(target_name);
            }
        }

        self.pending.clear();
        for output in &mut self.snapshot.outputs {
            for workspace in &mut output.workspaces {
                let target = WorkspaceTarget {
                    name: workspace.name.clone(),
                    index: workspace.index,
                };
                for window in workspace.windows.drain(..) {
                    self.pending.push((target.clone(), window));
                }
            }
        }

        self.prepared = true;
        get_manager().execute_actions(actions);
    }

    fn reconcile(&mut self, cache: &DataCache) {
        let mut actions = Vec::new();
        let mut index = 0;
        while index < self.pending.len() {
            let app_id = &self.pending[index].1.app_id;
            let Some(window_id) = find_unmatched_window_by_app_id(cache, &self.matched, app_id)
            else {
                index += 1;
                continue;
            };

            let (workspace, window) = self.pending.remove(index);
            self.matched.insert(window_id);
            if window.focused {
                self.focused_window = Some(window_id);
            }
            push_apply_actions(&mut actions, window_id, &window, &workspace);
        }

        if self.pending.is_empty() {
            // Unset temporary names in the same ordered batch as the final
            // moves, so a workspace cannot be renamed before its windows land
            // there. Re-focus the saved window last so it survives the moves.
            actions.extend(self.take_unset_actions());
            if let Some(window_id) = self.focused_window {
                actions.push(Action::FocusWindow { id: window_id });
            }
        }

        get_manager().execute_actions(actions);
    }
}

fn find_unmatched_window_by_app_id(
    cache: &DataCache,
    matched: &HashSet<u64>,
    app_id: &str,
) -> Option<u64> {
    cache
        .windows
        .values()
        .find(|window| window.app_id.as_deref() == Some(app_id) && !matched.contains(&window.id))
        .map(|window| window.id)
}

fn push_apply_actions(
    actions: &mut Vec<Action>,
    window_id: u64,
    window: &WindowSnapshot,
    workspace: &WorkspaceTarget,
) {
    let reference = match &workspace.name {
        Some(name) => WorkspaceReferenceArg::Name(name.clone()),
        None => WorkspaceReferenceArg::Index(workspace.index),
    };

    actions.push(Action::MoveWindowToWorkspace {
        window_id: Some(window_id),
        reference,
        focus: false,
    });
    actions.push(if window.floating {
        Action::MoveWindowToFloating {
            id: Some(window_id),
        }
    } else {
        Action::MoveWindowToTiling {
            id: Some(window_id),
        }
    });

    if let Some(change) = window.width.to_niri_size_change() {
        actions.push(Action::SetWindowWidth {
            id: Some(window_id),
            change,
        });
    }
    if !window.floating && window.height.is_full_proportion() {
        actions.push(Action::ResetWindowHeight {
            id: Some(window_id),
        });
    } else if let Some(change) = window.height.to_niri_size_change() {
        actions.push(Action::SetWindowHeight {
            id: Some(window_id),
            change,
        });
    }

    // Focusing the window is required before moving its column: the column
    // action applies to the focused column. Floating windows have no column.
    actions.push(Action::FocusWindow { id: window_id });
    if !window.floating && window.column > 0 {
        actions.push(Action::MoveColumnToIndex {
            index: window.column,
        });
    }
}

/// Plans the action sequence for a single window. Exposed for tests so the
/// restore order can be validated without a running Niri instance.
pub fn plan_window_actions(
    window_id: u64,
    window: &WindowSnapshot,
    workspace: &WorkspaceSnapshot,
) -> Vec<Action> {
    let target = WorkspaceTarget {
        name: workspace.name.clone(),
        index: workspace.index,
    };
    let mut actions = Vec::new();
    push_apply_actions(&mut actions, window_id, window, &target);
    actions
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::state::SizeSpec;
    use niri_ipc::{Window, WindowLayout};

    fn workspace_snapshot(name: Option<&str>) -> WorkspaceSnapshot {
        WorkspaceSnapshot {
            id: 1,
            name: name.map(str::to_owned),
            index: 1,
            windows: Vec::new(),
        }
    }

    fn window_snapshot() -> WindowSnapshot {
        WindowSnapshot {
            app_id: "org.example.App".into(),
            title: None,
            column: 2,
            tile: 1,
            floating: false,
            focused: true,
            width: SizeSpec::Proportion(0.5),
            height: SizeSpec::Proportion(1.0),
        }
    }

    fn window(id: u64, app_id: &str) -> Window {
        Window {
            id,
            title: None,
            app_id: Some(app_id.into()),
            pid: None,
            workspace_id: Some(1),
            is_focused: false,
            is_floating: false,
            is_urgent: false,
            layout: WindowLayout {
                pos_in_scrolling_layout: Some((1, 1)),
                tile_size: (100.0, 100.0),
                window_size: (100, 100),
                tile_pos_in_workspace_view: None,
                window_offset_in_tile: (0.0, 0.0),
            },
        }
    }

    #[test]
    fn matches_only_unmatched_windows_in_id_order() {
        let mut cache = DataCache::default();
        cache.windows.insert(5, window(5, "org.example.App"));
        cache.windows.insert(3, window(3, "org.example.App"));
        cache.windows.insert(4, window(4, "org.example.Other"));

        let mut matched = HashSet::new();
        assert_eq!(
            find_unmatched_window_by_app_id(&cache, &matched, "org.example.App"),
            Some(3)
        );
        matched.insert(3);
        assert_eq!(
            find_unmatched_window_by_app_id(&cache, &matched, "org.example.App"),
            Some(5)
        );
        matched.insert(5);
        assert_eq!(
            find_unmatched_window_by_app_id(&cache, &matched, "org.example.App"),
            None
        );
    }

    #[test]
    fn plans_the_cosmic_restore_sequence() {
        let actions =
            plan_window_actions(42, &window_snapshot(), &workspace_snapshot(Some("work")));
        assert!(matches!(
            actions.first(),
            Some(Action::MoveWindowToWorkspace { window_id: Some(42), reference: WorkspaceReferenceArg::Name(name), focus: false }) if name == "work"
        ));
        assert!(actions.iter().any(|action| matches!(
            action,
            Action::SetWindowWidth { id: Some(42), change: niri_ipc::SizeChange::SetProportion(value) } if (*value - 50.0).abs() < 0.001
        )));
        assert!(actions
            .iter()
            .any(|action| matches!(action, Action::ResetWindowHeight { id: Some(42) })));
        assert!(actions
            .iter()
            .any(|action| matches!(action, Action::MoveColumnToIndex { index: 2 })));
        // The column action needs the window focused first.
        let focus = actions
            .iter()
            .position(|action| matches!(action, Action::FocusWindow { id: 42 }))
            .unwrap();
        let column = actions
            .iter()
            .position(|action| matches!(action, Action::MoveColumnToIndex { index: 2 }))
            .unwrap();
        assert!(focus < column);
    }

    #[test]
    fn floating_windows_use_fixed_sizes_and_skip_height_reset() {
        let mut snapshot = window_snapshot();
        snapshot.floating = true;
        snapshot.width = SizeSpec::Fixed(800.0);
        snapshot.height = SizeSpec::Fixed(600.0);
        let actions = plan_window_actions(42, &snapshot, &workspace_snapshot(None));
        assert!(actions
            .iter()
            .any(|action| matches!(action, Action::MoveWindowToFloating { id: Some(42) })));
        assert!(!actions
            .iter()
            .any(|action| matches!(action, Action::ResetWindowHeight { .. })));
        assert!(!actions
            .iter()
            .any(|action| matches!(action, Action::MoveColumnToIndex { .. })));
        assert!(actions.iter().any(|action| matches!(
            action,
            Action::SetWindowHeight {
                id: Some(42),
                change: niri_ipc::SizeChange::SetFixed(600)
            }
        )));
        assert!(matches!(
            actions.first(),
            Some(Action::MoveWindowToWorkspace {
                reference: WorkspaceReferenceArg::Index(1),
                ..
            })
        ));
    }

    #[test]
    fn workspaces_without_a_name_use_their_index() {
        let actions = plan_window_actions(1, &window_snapshot(), &workspace_snapshot(None));
        assert!(matches!(
            actions.first(),
            Some(Action::MoveWindowToWorkspace {
                reference: WorkspaceReferenceArg::Index(1),
                ..
            })
        ));
    }
}

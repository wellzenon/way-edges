use std::collections::HashMap;

use niri_ipc::{Output, Window};

use crate::niri::manager::DataCache;

use super::state::{OutputSnapshot, SessionSnapshot, SizeSpec, WindowSnapshot, WorkspaceSnapshot};

#[derive(Debug, Default)]
struct OutputMetrics {
    max_column_width: f64,
    column_heights: HashMap<(u64, usize), f64>,
}

/// Builds a snapshot of the current Niri layout.
///
/// Workspaces are ordered by output then index; windows by their position in
/// the scrolling layout then id. Floating windows are only included when
/// `include_floating` is set.
pub fn build_snapshot(
    cache: &DataCache,
    outputs: &HashMap<String, Output>,
    include_floating: bool,
) -> SessionSnapshot {
    let working_extents = working_extents(cache, outputs);

    let mut workspace_ids: Vec<u64> = cache.workspaces.keys().copied().collect();
    workspace_ids.sort_by_key(|id| {
        let workspace = &cache.workspaces[id];
        (
            workspace.output.clone().unwrap_or_default(),
            workspace.idx,
            *id,
        )
    });

    let mut snapshot = SessionSnapshot::default();
    for workspace_id in workspace_ids {
        let Some(workspace) = cache.workspaces.get(&workspace_id) else {
            continue;
        };
        let output_name = workspace.output.clone();
        let output_index = match snapshot
            .outputs
            .iter()
            .position(|output| output.name == output_name)
        {
            Some(index) => index,
            None => {
                let logical = output_name
                    .as_deref()
                    .and_then(|name| outputs.get(name))
                    .and_then(|output| output.logical.as_ref());
                snapshot.outputs.push(OutputSnapshot {
                    name: output_name.clone(),
                    width: logical.map(|logical| logical.width),
                    height: logical.map(|logical| logical.height),
                    workspaces: Vec::new(),
                });
                snapshot.outputs.len() - 1
            }
        };

        let (working_width, working_height) = working_extents
            .get(&output_name.clone().unwrap_or_default())
            .copied()
            .unwrap_or((None, None));

        let mut windows: Vec<&Window> = cache
            .windows
            .values()
            .filter(|window| window.workspace_id == Some(workspace_id))
            .filter(|window| include_floating || !window.is_floating)
            .collect();
        windows.sort_by_key(|window| (window.layout.pos_in_scrolling_layout, window.id));

        let mut workspace_snapshot = WorkspaceSnapshot {
            id: workspace.id,
            name: workspace.name.clone(),
            index: workspace.idx,
            windows: Vec::new(),
        };
        for window in windows {
            let Some(app_id) = window.app_id.clone() else {
                continue;
            };
            let (column, tile) = window.layout.pos_in_scrolling_layout.unwrap_or((1, 1));
            workspace_snapshot.windows.push(WindowSnapshot {
                app_id,
                title: window.title.clone(),
                column,
                tile,
                floating: window.is_floating,
                focused: window.is_focused,
                width: snapshot_size(window.is_floating, window.layout.tile_size.0, working_width),
                height: snapshot_size(
                    window.is_floating,
                    window.layout.tile_size.1,
                    working_height,
                ),
            });
        }

        snapshot.outputs[output_index]
            .workspaces
            .push(workspace_snapshot);
    }

    snapshot
}

fn working_extents(
    cache: &DataCache,
    outputs: &HashMap<String, Output>,
) -> HashMap<String, (Option<f64>, Option<f64>)> {
    let mut metrics: HashMap<String, OutputMetrics> = HashMap::new();

    for window in cache.windows.values() {
        if window.is_floating {
            continue;
        }
        let Some(workspace_id) = window.workspace_id else {
            continue;
        };
        let Some(workspace) = cache.workspaces.get(&workspace_id) else {
            continue;
        };
        let Some((column, _)) = window.layout.pos_in_scrolling_layout else {
            continue;
        };

        let output = workspace.output.clone().unwrap_or_default();
        let entry = metrics.entry(output).or_default();
        entry.max_column_width = entry.max_column_width.max(window.layout.tile_size.0);
        *entry
            .column_heights
            .entry((workspace_id, column))
            .or_default() += window.layout.tile_size.1;
    }

    metrics
        .into_iter()
        .map(|(output, metrics)| {
            let logical = outputs
                .get(&output)
                .and_then(|output| output.logical.as_ref());
            let max_column_height = metrics.column_heights.values().copied().fold(0.0, f64::max);
            (
                output,
                (
                    inferred_working_extent(
                        logical.map(|logical| logical.width),
                        metrics.max_column_width,
                    ),
                    inferred_working_extent(
                        logical.map(|logical| logical.height),
                        max_column_height,
                    ),
                ),
            )
        })
        .collect()
}

fn inferred_working_extent(logical_extent: Option<u32>, observed_extent: f64) -> Option<f64> {
    let logical_extent = logical_extent.filter(|extent| *extent > 0).map(f64::from);
    let observed_extent =
        (observed_extent.is_finite() && observed_extent > 0.0).then_some(observed_extent);

    match (logical_extent, observed_extent) {
        (Some(logical), Some(observed)) if (0.9..=1.1).contains(&(observed / logical)) => {
            Some(observed)
        }
        (Some(logical), _) => Some(logical),
        (None, observed) => observed,
    }
}

fn infer_proportional_size(value: f64, working_extent: Option<f64>) -> SizeSpec {
    let proportion = working_extent
        .filter(|extent| extent.is_finite() && *extent > 0.0)
        .map(|extent| value / extent)
        .filter(|value| value.is_finite() && *value > 0.0)
        .unwrap_or(1.0);
    SizeSpec::Proportion(((proportion * 100.0).round() / 100.0).max(0.01))
}

fn snapshot_size(floating: bool, observed: f64, working_extent: Option<f64>) -> SizeSpec {
    let observed = if observed.is_finite() && observed > 0.0 {
        observed
    } else {
        1.0
    };
    if floating {
        SizeSpec::Fixed(observed)
    } else {
        infer_proportional_size(observed, working_extent)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use niri_ipc::{LogicalOutput, Transform, WindowLayout, Workspace};

    fn workspace(id: u64, idx: u8, output: &str, name: Option<&str>) -> Workspace {
        Workspace {
            id,
            idx,
            name: name.map(str::to_owned),
            output: Some(output.into()),
            is_urgent: false,
            is_active: false,
            is_focused: false,
            active_window_id: None,
        }
    }

    fn window(
        id: u64,
        workspace_id: u64,
        app_id: &str,
        column: usize,
        floating: bool,
        focused: bool,
        tile_size: (f64, f64),
    ) -> Window {
        Window {
            id,
            title: Some(format!("Window {id}")),
            app_id: Some(app_id.into()),
            pid: None,
            workspace_id: Some(workspace_id),
            is_focused: focused,
            is_floating: floating,
            is_urgent: false,
            layout: WindowLayout {
                pos_in_scrolling_layout: Some((column, 1)),
                tile_size,
                window_size: (tile_size.0 as i32, tile_size.1 as i32),
                tile_pos_in_workspace_view: None,
                window_offset_in_tile: (0.0, 0.0),
            },
        }
    }

    fn output(width: u32, height: u32) -> Output {
        Output {
            name: "DP-1".into(),
            make: String::new(),
            model: String::new(),
            serial: None,
            physical_size: None,
            modes: Vec::new(),
            current_mode: None,
            vrr_supported: false,
            vrr_enabled: false,
            logical: Some(LogicalOutput {
                x: 0,
                y: 0,
                width,
                height,
                scale: 1.0,
                transform: Transform::Normal,
            }),
        }
    }

    #[test]
    fn orders_workspaces_and_computes_proportions() {
        let mut cache = DataCache::default();
        cache.workspaces.insert(2, workspace(2, 2, "DP-1", None));
        cache
            .workspaces
            .insert(1, workspace(1, 1, "DP-1", Some("work")));
        cache.windows.insert(
            10,
            window(10, 1, "org.example.A", 1, false, true, (960.0, 1080.0)),
        );
        cache.windows.insert(
            11,
            window(11, 2, "org.example.B", 1, false, false, (1920.0, 1080.0)),
        );

        let outputs = HashMap::from([("DP-1".to_string(), output(1920, 1080))]);
        let snapshot = build_snapshot(&cache, &outputs, true);

        assert_eq!(snapshot.outputs.len(), 1);
        let output = &snapshot.outputs[0];
        assert_eq!(output.width, Some(1920));
        assert_eq!(output.height, Some(1080));
        assert_eq!(output.workspaces.len(), 2);
        assert_eq!(output.workspaces[0].name.as_deref(), Some("work"));
        assert_eq!(
            output.workspaces[0].windows[0].width,
            SizeSpec::Proportion(0.5)
        );
        assert_eq!(
            output.workspaces[1].windows[0].width,
            SizeSpec::Proportion(1.0)
        );
    }

    #[test]
    fn skips_floating_windows_when_disabled_and_keeps_fixed_sizes_when_enabled() {
        let mut cache = DataCache::default();
        cache.workspaces.insert(1, workspace(1, 1, "DP-1", None));
        cache.windows.insert(
            10,
            window(10, 1, "org.example.A", 1, true, false, (400.0, 300.0)),
        );

        let outputs = HashMap::from([("DP-1".to_string(), output(1920, 1080))]);
        assert!(
            build_snapshot(&cache, &outputs, false).outputs[0].workspaces[0]
                .windows
                .is_empty()
        );

        let snapshot = build_snapshot(&cache, &outputs, true);
        let window = &snapshot.outputs[0].workspaces[0].windows[0];
        assert!(window.floating);
        assert_eq!(window.width, SizeSpec::Fixed(400.0));
        assert_eq!(window.height, SizeSpec::Fixed(300.0));
    }

    #[test]
    fn skips_windows_without_app_id() {
        let mut cache = DataCache::default();
        cache.workspaces.insert(1, workspace(1, 1, "DP-1", None));
        let mut win = window(10, 1, "org.example.A", 1, false, false, (100.0, 100.0));
        win.app_id = None;
        cache.windows.insert(10, win);

        let snapshot = build_snapshot(&cache, &HashMap::new(), true);
        assert!(snapshot.outputs[0].workspaces[0].windows.is_empty());
    }
}

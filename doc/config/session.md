# Session

The session feature saves the Niri layout (workspaces, columns, window sizes,
floating state and focus) to a JSONC file and restores it on startup. It is
**opt-in**: existing configurations keep working exactly as before.

The session lives entirely in the backend. It does not change how the dock is
drawn and it does not add any UI.

## Configuration

```kdl
session {
    enabled true
    restore-on-startup true
    auto-save false
    save-delay-ms 800
    restore-timeout-ms 20000
    launch-missing true
    include-floating true
    state-file "~/.local/state/way-edges/session.jsonc"
}
```

```json
{
  "session": {
    "enabled": true,
    "restore-on-startup": true
  },
  "widgets": []
}
```

| Name                 | Default | Description |
| -------------------- | ------- | ----------- |
| enabled              | false   | Turns the session runtime on. |
| restore-on-startup   | true    | Restores the snapshot when way-edges starts. Only used when `enabled` is true. |
| auto-save            | false   | Saves automatically after Niri layout changes. Leave it off to save only with `way-edges session-save`. |
| save-delay-ms        | 800     | Debounce before writing the snapshot. |
| restore-timeout-ms   | 20000   | How long to wait for missing windows before giving up. |
| launch-missing       | true    | Launches applications from the snapshot that are not open yet, through Niri's `spawn` action. |
| include-floating     | true    | Includes floating windows in the snapshot. |
| state-file           | XDG     | Optional path. Relative paths resolve under `$XDG_STATE_HOME/way-edges/`. |

The default state file is `$XDG_STATE_HOME/way-edges/session.jsonc`. When
`-i/--ipc-namespace` is used, the default name becomes
`session-<namespace>.jsonc` so instances do not overwrite each other.

## Commands

```sh
way-edges session-save     # write the snapshot now
way-edges session-clear    # delete the snapshot
way-edges session-restore  # restore the snapshot now
```

`session-save` always works, even with `auto-save false`, because it is explicit.
`session-restore` is useful for testing without restarting way-edges. Both
require `session.enabled true`; `session-clear` only deletes the file and works
regardless.

## State format

The file is versioned JSONC with comments allowed. A minimal example:

```jsonc
{
  "version": 1,
  "outputs": [
    {
      "name": "DP-1",
      "width": 2560,
      "height": 1440,
      "workspaces": [
        {
          "id": 1,
          "name": "work",
          "index": 1,
          "windows": [
            {
              "app-id": "org.example.App",
              "title": "Arquivo",
              "column": 2,
              "tile": 1,
              "floating": false,
              "focused": true,
              "width": { "proportion": 0.5 },
              "height": { "proportion": 1.0 }
            }
          ]
        }
      ]
    }
  ]
}
```

Writes are atomic (`*.jsonc.tmp` followed by a rename), snapshots larger than
1 MiB are rejected and unknown versions are ignored with a warning.

## Behavior

- When `auto-save` is enabled, changes are debounced by `save-delay-ms`.
- While a restore is running, saves are suspended so a partial layout cannot
  overwrite the snapshot.
- On restore, way-edges focuses each saved output/workspace, renames unnamed
  workspaces temporarily and removes those names when finished.
- Windows are matched by exact `app-id`, in id order. Ambiguous apps (browsers,
  web apps) may need the launcher/canonical-id work planned for a later phase.
- Missing applications are launched after 1.5 s through Niri's `spawn` action,
  using the desktop entry (`StartupWMClass`, `Exec` target/symlink, app-id
  aliases, and `-<suffix>` fallback) when one exists. Set `launch-missing false`
  to only rearrange windows that are already open.
- Configuration changes are applied on reload. A restore only starts on
  startup or through `session-restore`.

## Privacy

The snapshot contains application ids and window titles. It is written under
`$XDG_STATE_HOME`, not `$XDG_CONFIG_HOME`, and never leaves the machine.
Use `way-edges session-clear` to remove it.

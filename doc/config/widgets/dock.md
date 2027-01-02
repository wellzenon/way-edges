# Dock

The dock currently supports Niri. It shows open windows from all workspaces on
the widget's output, grouped in workspace order. `edge "top"` and `edge "bottom"`
use a horizontal layout; `edge "left"` and `edge "right"` use a vertical layout.

- Left-click a window to focus it.
- Double-click a window to center it on its output.
- Middle-click a window to close it.
- Scroll cycles through windows by default. See `scroll-action` below to switch
  workspaces or resize the column under the pointer instead.

## Scroll actions

`scroll-action` selects what scrolling on the dock does:

| Value         | Behavior |
| ------------- | -------- |
| `"windows"`   | Cycle focus between the windows on the output. This is the default and preserves the existing behavior. |
| `"workspace"` | Switch the active workspace of the dock output, wrapping around. |
| `"resize"`    | Resize the column of the window under the pointer. Tiled windows use a proportion of the working area; floating windows use logical pixels. |

`scroll-resize-step` is the proportion applied per resize event (default `0.05`,
clamped between `0.01` and `0.25`). `scroll-cooldown-ms` (default `120`) limits
how often workspace switching and resizing trigger, so a touchpad gesture does
not fire dozens of steps.

```kdl
dock {
  edge "bottom"
  scroll-action "workspace" // "windows" | "workspace" | "resize"
  scroll-resize-step 0.05
  scroll-cooldown-ms 120
}
```

A minimal standalone configuration is available in [dock.kdl](../dock.kdl).
Run it alongside your existing daemon from the repository root:

```sh
cargo build --release -p way-edges
./target/release/way-edges -i dock-test -c doc/config/dock.kdl
```

For a vertical dock, use [dock-left.kdl](../dock-left.kdl) or
[dock-right.kdl](../dock-right.kdl). Stop the current test instance before changing
configuration, then start it with the selected file:

```sh
./target/release/way-edges -i dock-test quit
./target/release/way-edges -i dock-test -c doc/config/dock-left.kdl
```

The only required setting is `edge "left"` or `edge "right"`. Windows stack from
top to bottom while workspace and window titles stay upright. The dock slides
out from the selected edge and uses the same `pop-duration` delay before hiding.
The locator and selection animation follow the vertical window order.

To stop that test instance, run `./target/release/way-edges -i dock-test quit`.
The example hides at the screen edge and appears on pointer hover. Add
`pin-on-startup` if you want it to stay visible.

`pop-duration` keeps the dock visible after the pointer leaves (1500ms by default).
Re-entering cancels the pending hide; leaving again starts a fresh interval.
This provides time to return to the dock when a focus change shrinks its surface
away from the pointer. Set `pop-duration 0` for immediate hiding.

`pop-on-focus-change` defaults to `true`. The dock also appears when its output's
active workspace changes, a window on that output gains focus, or focus moves to
that output (including an empty workspace). It hides after `pop-duration` unless
hovered or pinned. Set `pop-on-focus-change false` to disable automatic popping;
pointer hover still reveals the dock. Title, icon, and other content updates do
not trigger a pop, and the first data snapshot does not trigger one.

To enlarge the dock, increase `windows.icon-size` (64 in the example).
`windows.font-size` controls window titles, and `workspaces.font-size` controls
workspace labels. Top-level `padding`, `gap`, `section-gap`, `border-*`, and
`separator-*` define the shared dock style inherited by both `workspaces` and
`windows`. Any matching option inside `workspaces` or `windows` overrides the
dock-wide default for that section (for detailed padding, `margins` overrides
`padding`, which overrides the top-level `padding`). Passing `""` in KDL or
`null` in JSONC for an optional section color clears the override so it inherits
the top-level value again.

When `workspaces.border-radius` or `windows.border-radius` is omitted, radii
are derived concentrically from the outer container (`border-radius -
border-width - min(margins/padding)`). Setting the top-level `border-radius 0`
acts as a global flat switch: workspaces, windows, and separators all use square
corners. `separator-margin` defaults to the resolved section padding's smallest
inset, and `separator-radius` defaults to `separator-width / 2` (clamped to that
maximum).

Increase `gap` (or `windows.gap`) for spacing between windows, and
`section-gap` (or `workspaces.gap`) for spacing between workspace groups. The
examples use `windows.gap 0` and larger top/bottom margins so adjacent window
cells touch while their contents keep some breathing room. When `windows.gap` is
nonzero, the space between adjacent contents is included in the neighboring
window cells, so their hit areas still meet without dead zones.
`windows.hover-bg-color` controls the subtle background shown under the pointer
(default `#ffffff12`), including the item's padding.

Hover highlights fade in and out with `hover-transition-duration` (160ms by
default) and `hover-animation-curve` (`"ease-cubic"` by default in KDL). Moving
between windows crossfades their highlights. Moving or leaving during a
transition continues from the displayed opacity. Set `hover-transition-duration 0`
to make hover changes immediate. Hover animation does not change item sizes or
hit areas, and completed transitions stop requesting frames.

Workspace headers sit above their window groups, with labels such as
`WS 02 / browser`. Each header has a rail spanning the windows it owns.
The focused workspace shows `FOCUS`; the focused window has an accent locator
and corner marks. `workspaces.active-fg-color` sets the locator accent.
`workspaces.rail-width` controls rail thickness (3 pixels by default).

Focus changes animate the outline's position and size together with the window
layout. `focus-transition-duration` sets the duration in milliseconds (260 by
default; 0 disables animation), and `focus-animation-curve` sets the easing curve
(`"ease-cubic"` by default in KDL). A focus change during a transition continues
from the displayed position. Completed transitions stop requesting frames.
Window titles stay upright in both orientations. Their actual text width sets
the selected window width, capped at `windows.title-width`; longer titles end
with an ellipsis. Workspace labels are measured at their full width.
Workspace separators are disabled by default; set `separator-width` (or
`workspaces.separator-width`) to enable them.

```kdl
dock {
  namespace "dock"
  edge "bottom"
  monitor "*"
  pinnable
  pop-on-focus-change true
  pop-duration 1500
  hover-transition-duration 160
  hover-animation-curve "ease-cubic"
  color "#222"
  border-color "#00000000"
  active-border-color "#ffffff1e"
  border-radius 10
  border-width 0
  padding 5
  gap 0
  section-gap 20
  separator-width 0
  separator-color "#ffffff32"
  margins {
    top 3
    left 3
    bottom 3
    right 3
  }
  workspaces {
    font-family "Geist Mono"
    font-size 26
    show-titles false
    fg-color "#555"
    bg-color "#00000000"
    active-fg-color "#777"
    active-bg-color "#00000000"
    // Optional overrides (omit to inherit from top-level dock style):
    // border-color "#00000000"
    // active-border-color "#00000000"
    // border-width 1
    // border-radius 10
    // separator-width 1
    // separator-margin 6
    // separator-radius 0.5
    // separator-color "#444"
    // padding 4
    // gap 10
    // margins { left 3; right 3; top 3; bottom 3; }
  }
  windows {
    font-family "Geist"
    font-size 16
    line-height 1.4
    title-width 80
    show-titles "focused"
    wrap-titles false
    icon-theme "Reversal"
    icon-size 32
    icon-fallback ""
    icon-opacity 1
    active-icon-opacity 1
    fg-color "#777"
    bg-color "#00000000"
    active-fg-color "#ccc"
    active-bg-color "#333"
    // Optional overrides (omit to inherit from top-level dock style):
    // border-color "#00000000"
    // active-border-color "#444"
    // border-width 1
    // border-radius 5
    // separator-width 0
    // separator-margin 6
    // separator-radius 0
    // separator-color "#fff"
    // padding 5
    // gap 5
    // margins { left 5; right 5; top 5; bottom 5; }
  }
}
```

| Name                | Description                                                                                                         |
| ------------------- | ------------------------------------------------------------------------------------------------------------------- |
| grid-align          | top-left, top-center, top-right, center-left, center-center, center-right, bottom-left, bottom-center, bottom-right |
| color               | color                                                                                                               |
| border-color        | default border color inherited by workspaces and windows                                                            |
| active-border-color | default active border color inherited by workspaces and windows                                                     |
| border-width        | float; default border width inherited by workspaces and windows                                                     |
| border-radius       | float; outer corner radius (`0` forces flat square corners on all nested elements and separators)                   |
| padding             | float; uniform inner padding inherited by workspaces and windows                                                    |
| gap                 | float; default spacing between windows                                                                              |
| section-gap         | float; default spacing between workspace groups                                                                     |
| separator-width     | float; default separator thickness inherited by workspaces and windows                                              |
| separator-margin    | optional float; defaults to each section's smallest resolved padding inset                                          |
| separator-radius    | optional float; defaults to `separator-width / 2` (clamped to that maximum, or `0` in flat mode)                    |
| separator-color     | default separator color inherited by workspaces and windows                                                         |
| margins             | outer margins between the dock border and workspace groups                                                          |
| scroll-action       | windows (default), workspace, resize                                                                                |
| scroll-resize-step  | float, proportion of the working area per resize event (default 0.05, clamped 0.01..0.25)                           |
| scroll-cooldown-ms  | int, minimum delay between workspace/resize scroll actions (default 120)                                            |

## workspaces

| Name                | Description                                                        |
| ------------------- | ------------------------------------------------------------------ |
| rail-width          | float                                                              |
| font-family         | font family                                                        |
| font-size           | int                                                                |
| show-titles         | bool                                                               |
| fg-color            | color                                                              |
| active-fg-color     | color                                                              |
| bg-color            | color                                                              |
| active-bg-color     | color                                                              |
| border-color        | optional color override (inherits `dock.border-color`)             |
| active-border-color | optional color override (inherits `dock.active-border-color`)      |
| border-width        | optional float override (inherits `dock.border-width`)             |
| border-radius       | optional float override (derived concentrically when omitted)      |
| separator-width     | optional float override (inherits `dock.separator-width`)          |
| separator-radius    | optional float override (inherits `dock.separator-radius`)         |
| separator-margin    | optional float override (inherits `dock.separator-margin`)         |
| separator-color     | optional color override (inherits `dock.separator-color`)          |
| padding             | optional float override (inherits `dock.padding`)                  |
| gap                 | optional float override (inherits `dock.section-gap`)              |
| margins             | optional per-side override (overrides `padding` and `dock.padding`) |


## windows

| Name                | Description                                                                 |
| ------------------- | --------------------------------------------------------------------------- |
| font-family         | font family                                                                 |
| font-size           | int                                                                         |
| line-height         | float                                                                       |
| title-width         | int                                                                         |
| show-titles         | 4 options: always, never, focused, only (only option won't show icons)      |
| wrap-titles         | bool                                                                        |
| icon-theme          | string                                                                      |
| icon-size           | int                                                                         |
| icon-fallback       | path to image file or 1 char or null to fallback to the title first letter  |
| icon-opacity        | float: 0.0 to 1.0                                                           |
| active-icon-opacity | float: 0.0 to 1.0                                                           |
| fg-color            | color                                                                       |
| active-fg-color     | color                                                                       |
| bg-color            | color                                                                       |
| hover-bg-color      | color shown while hovering a window                                         |
| active-bg-color     | color                                                                       |
| border-color        | optional color override (inherits `dock.border-color`)                      |
| active-border-color | optional color override (inherits `dock.active-border-color`)               |
| border-width        | optional float override (inherits `dock.border-width`)                      |
| border-radius       | optional float override (derived concentrically when omitted)               |
| separator-width     | optional float override (inherits `dock.separator-width`)                   |
| separator-radius    | optional float override (inherits `dock.separator-radius`)                  |
| separator-margin    | optional float override (inherits `dock.separator-margin`)                  |
| separator-color     | optional color override (inherits `dock.separator-color`)                   |
| padding             | optional float override (inherits `dock.padding`)                           |
| gap                 | optional float override (inherits `dock.gap`)                               |
| margins             | optional per-side override (overrides `padding` and `dock.padding`)         |

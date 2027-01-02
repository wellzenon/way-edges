# App Menu

An on-demand application launcher drawer that discovers Freedesktop `.desktop` applications, supports real-time search, renders a scrollable icon grid, and supports full keyboard navigation (`arrows`, `Tab`, `Enter`, `Backspace`, `Ctrl+W`, `Ctrl+U`, `Esc`).

It uses the standard `togglepin` mechanism, pairing naturally with a `dock` `item "button"` trigger (`action "togglepin" "app-drawer"`) or compositor keybinds (`way-edges togglepin app-drawer`), and `unpin-on` (`"never"`, `"esc"`, `"unfocus"`, `"action"`) to control automatic dismissal.

## `keyboard-interactivity` & `unpin-on` notes (`wlr-layer-shell`)

- **`"exclusive"`** (recommended for `app-menu`): grants keyboard focus immediately on open so you can start typing right away, while preventing normal windows from taking focus until dismissed via `Esc`, `action`, or `togglepin`. Because compositors like Niri keep focus locked on `exclusive` layer surfaces, `unpin-on "unfocus"` does not fire on normal window clicks in this mode.
- **`"on-demand"`**: does not grab focus automatically on open (nor block normal apps). Once you click inside the widget to focus it, clicking another window triggers `wl_keyboard::leave` and dismisses the widget when `unpin-on "unfocus"` is enabled.

```kdl
app-menu {
    namespace "app-drawer"
    edge "bottom"
    margins { bottom 84; }
    pinnable
    trigger-on-hover false
    unpin-on "esc" "action"
    keyboard-interactivity "exclusive"
    columns 5
    visible-rows 4
    cell-width 112
    cell-height 96
    icon-size 48
    clear-search-on-close true
    search {
        placeholder "Search applications..."
        position "top"
    }
}
```

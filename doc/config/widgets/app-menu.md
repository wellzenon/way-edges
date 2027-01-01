# App Menu

An on-demand application launcher drawer that discovers Freedesktop `.desktop` applications, supports real-time search, renders a scrollable icon grid, and supports full keyboard navigation (`arrows`, `Tab`, `Enter`, `Backspace`, `Ctrl+W`, `Ctrl+U`, `Esc`).

It uses the standard `togglepin` mechanism, pairing naturally with a `dock` `item "button"` trigger (`action "togglepin" "app-drawer"`) or compositor keybinds (`way-edges togglepin app-drawer`), and `unpin-on` (`"never"`, `"esc"`, `"unfocus"`, `"action"`) to control automatic dismissal.

```kdl
app-menu {
    namespace "app-drawer"
    edge "bottom"
    margins { bottom 84; }
    pinnable
    trigger-on-hover false
    unpin-on "esc" "unfocus" "action"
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

# App Menu

An on-demand application launcher drawer that discovers Freedesktop `.desktop` applications, supports real-time search, renders a scrollable icon grid, and supports full keyboard navigation (`arrows`, `Tab`, `Enter`, `Backspace`, `Ctrl+W`, `Ctrl+U`, `Esc`).

It pairs naturally with a `dock` `item "button"` trigger (`action "toggle-widget" "app-drawer"`) or compositor keybinds (`way-edges toggle app-drawer`).

```kdl
app-menu {
    namespace "app-drawer"
    edge "bottom"
    margins { bottom 84; }
    trigger-on-hover false
    close-on-unfocus true
    close-on-escape true
    keyboard-interactivity "exclusive"
    columns 5
    visible-rows 4
    cell-width 112
    cell-height 96
    icon-size 48
    close-on-launch true
    clear-search-on-close true
    search {
        placeholder "Search applications..."
        position "top"
    }
}
```

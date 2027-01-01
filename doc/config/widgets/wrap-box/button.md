# Button (Boxed Widget)

A clickable button item usable inside both `wrap-box` (to build custom button-grid menus) and `dock` (`widgets-start` / `widgets-end`, e.g. to open an `app-menu` or `wrap-box` drawer).

```kdl
item "button" {
    index 0 0
    icon "view-app-grid-symbolic"
    icon-fallback "⊞"
    label "Apps"
    icon-position "top"
    width 96
    height 84
    border-radius 8
    action "toggle-widget" "app-drawer"
}
```

## Supported `action` values

- `action "exec" "<shell command>"`
- `action "toggle-widget" "<namespace>"`
- `action "open-widget" "<namespace>"`
- `action "close-widget" "<namespace>"`
- `action "toggle-pin" "<namespace>"`

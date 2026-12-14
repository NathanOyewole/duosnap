# duosnap

A tiny Windows utility that snaps and **pairs** two application windows so they sit
flush side by side (or stacked) and stay aligned while you resize them. One small
native exe, no runtime, no installer.

Built in Rust against Win32: global hotkeys (`RegisterHotKey`) and exact window
placement (`SetWindowPos`) using DWM visible frame bounds, so panes meet with no
gaps.

## Hotkeys

All bindings use `Ctrl+Alt+<digit>` (digits, so they don't collide with the Intel
Graphics rotation shortcuts).

| Keys | Action |
| --- | --- |
| `Ctrl+Alt+1` | focused window to the left half |
| `Ctrl+Alt+2` | focused window to the right half |
| `Ctrl+Alt+3` | focused window to the top half |
| `Ctrl+Alt+4` | focused window to the bottom half |
| `Ctrl+Alt+5` | pair the two most recently used windows side by side, 50/50 |
| `Ctrl+Alt+6` | pair them side by side, 65/35 |
| `Ctrl+Alt+7` | pair them stacked, 50/50 |
| `Ctrl+Alt+8` | bind/unbind the current pair |
| `Ctrl+Alt+0` | quit |

### The two-key workflow

1. Focus app A, press `Ctrl+Alt+1` (it goes to the left half).
2. Focus app B, press `Ctrl+Alt+2` within 10 seconds.

They pair and bind automatically. That is the whole setup.

**Bind mode** is the point of the tool: resize either window and the other
follows, so the two always stay flush at the same ratio. Press `Ctrl+Alt+8` to
release them. Bind reacts to resizes; dragging a whole window around is left
alone.

Pairing skips windows that refuse the size (dialogs, fixed-size windows) and
picks the next recent resizable window instead.

## Tray icon

duosnap lives in the notification area. It shows a balloon when it starts and a
right-click menu with the pair commands, help, and quit. Double-click it for the
hotkey list. Windows 11 may hide the icon under the `^` overflow until you pin
it.

## Run

Download `duosnap.exe` from the latest release and run it. It sits in the
notification area and only responds to hotkeys.

To start it with Windows, put a shortcut to `duosnap.exe` in
`shell:startup` (Win+R -> `shell:startup`).

`duosnap.exe --help` shows the hotkey list in a message box.

Logs go to `%LOCALAPPDATA%\duosnap\duosnap.log`.

## Build

```
cargo build --release
```

Produces `target/release/duosnap.exe`.

The GNU toolchain works (`stable-x86_64-pc-windows-gnu`); no MSVC toolchain is
required. Unit tests cover the split/half geometry:

```
cargo test
```

## Notes

- Pair placement uses the monitor containing the first window; both windows are
  moved there.
- Maximized and minimized windows are restored before being placed.
- The process is single-instance (named mutex).

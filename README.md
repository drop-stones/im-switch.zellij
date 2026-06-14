# im-switch.zellij

A [Zellij](https://zellij.dev) plugin that automatically switches input methods on mode change.

When using non-Latin input methods (Japanese, Chinese, Korean, etc.), zellij keybindings break in non-base modes because the IM intercepts key presses. This plugin switches to a safe IM (e.g., `keyboard-us`) when you leave the base mode, and restores your previous IM when you return.

## Installation

Add to your zellij config (`config.kdl`):

```kdl
plugins {
  im-switch location="https://github.com/drop-stones/im-switch.zellij/releases/latest/download/im-switch.wasm" {
    default_im "keyboard-us"
  }
}

load_plugins {
  "im-switch"
}
```

The [`im-switch`](https://github.com/drop-stones/im-switch) CLI is automatically downloaded on first launch.

## Configuration

### `default_im`

The IM to switch to in non-base modes. The plugin auto-detects your platform and uses the appropriate key:

| Key | Platform |
|---|---|
| `default_im` | Linux |
| `default_im_mac` | macOS |

On Windows/WSL2, IME is automatically disabled in non-base modes (no configuration needed).

### `get_im_command` / `set_im_command`

Custom commands for querying and switching the IM (Linux only). When both are set, the plugin uses these commands instead of the built-in `im-switch` CLI, and the CLI auto-download is skipped.

- `get_im_command` — runs as-is; stdout is treated as the current IM name
- `set_im_command` — the IM name is appended as the last argument

```kdl
get_im_command "fcitx5-remote -n"
set_im_command "fcitx5-remote -s"
```

Both must be specified together; if only one is set, it is ignored.

### `strategy`

Controls how the plugin handles IM switching. Default: `"restore"`.

#### Restore (default)

Switches to `default_im` in non-base modes, then restores the previous IM when returning to base mode. Each pane remembers its own IM independently.

- Mode switching: typing with Japanese IM, press `Ctrl+p` → automatically switches to `keyboard-us` → press `Esc` to return → Japanese IM is restored
- Pane switching: switching between Pane A (Japanese) and Pane B (English) preserves each pane's IM

#### Fixed

Always switches to `default_im` when entering non-base modes. The IM is not restored when returning.

```kdl
strategy "fixed"
```

### `wsl2_server`

On WSL2 the plugin controls the **Windows** IME. By default it runs `im-switch.exe` through WSL interop on every switch, which adds about 60 ms of process-startup latency per call.

Set `wsl2_server true` to enable the **loopback IPC fast path**: a long-lived Windows daemon is started once and each switch is forwarded to it over TCP (about 1–2 ms instead of 60 ms), with a transparent fallback to a direct call if the daemon is unreachable.

```kdl
wsl2_server true
```

Requirements:

- WSL2 **mirrored networking mode** (Windows 11 22H2+), set in `C:\Users\<user>\.wslconfig` (run `wsl --shutdown` after editing):

  ```ini
  [wsl2]
  networkingMode=mirrored

  [experimental]
  hostAddressLoopback=true
  ```

Default: `false`. When enabled, the plugin auto-downloads two binaries into its install dir — the native Linux client and the Windows server — so there is no manual setup.

## Troubleshooting

Plugin logs go to zellij's log file (lines prefixed with `im-switch:`):

```sh
# Find log location
zellij setup --check
```

## License

MIT

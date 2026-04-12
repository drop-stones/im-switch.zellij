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

## Troubleshooting

Plugin logs go to zellij's log file (lines prefixed with `im-switch:`):

```sh
# Find log location
zellij setup --check
```

## License

MIT

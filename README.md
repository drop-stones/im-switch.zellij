# im-switch.zellij

A [Zellij](https://zellij.dev) plugin that automatically switches your input method when changing modes. Runs as a background daemon with no visible UI.

## Why?

When using non-Latin input methods (e.g., Japanese, Chinese, Korean), zellij keybindings break in non-base modes (Pane, Tab, Resize, etc.) because the IM intercepts key presses. This plugin automatically switches to a safe IM (e.g., `keyboard-us`) when you leave the base mode, and optionally restores your previous IM when you return.

## Installation

Add to your zellij config (`config.kdl`):

```kdl
plugins {
  im-switch location="https://github.com/drop-stones/im-switch.zellij/releases/latest/download/im-switch.wasm" {
    default_im "keyboard-us"
    // strategy "restore"  // default: capture & restore IM per pane
    // strategy "fixed"    // always switch to default_im, no restore
  }
}

load_plugins {
  "im-switch"
}
```

On first launch, the plugin automatically downloads the [`im-switch`](https://github.com/drop-stones/im-switch) CLI to `~/.local/share/im-switch.zellij/`.

## Configuration

| Key | Description | Example |
|---|---|---|
| `default_im` | IM to switch to in non-base modes (Linux) | `"keyboard-us"` |
| `default_im_mac` | Same, for macOS | `"com.apple.keylayout.ABC"` |
| `default_im_windows` | Same, for Windows/WSL2 | `"disable"` |
| `strategy` | Switching strategy: `"fixed"` or `"restore"` | `"restore"` |

The plugin auto-detects your platform and uses the appropriate `default_im*` key.

### Finding your IM name

```sh
# After im-switch CLI is installed:
~/.local/share/im-switch.zellij/im-switch list   # list available IMs
~/.local/share/im-switch.zellij/im-switch get     # show current IM
```

## Strategies

### Fixed (default)

Every time zellij leaves the base mode (e.g., Normal → Pane mode), the plugin sets the IM to `default_im`. When returning to base mode, the IM is left unchanged.

```
Normal (Japanese) → Ctrl+p → Pane mode (keyboard-us) → Esc → Normal (keyboard-us)
```

Simple and safe. Use this if you always want English input in your terminal.

### Restore

Like Fixed, but the plugin **captures** the current IM before switching and **restores** it when returning to base mode. IM state is tracked **per pane**, so each pane remembers its own IM independently.

```
Normal (Japanese) → Ctrl+p → Pane mode (keyboard-us) → Esc → Normal (Japanese) ✓
```

#### Per-pane tracking

The plugin tracks which terminal pane is focused (via `PaneUpdate` and `TabUpdate` events). When you switch focus between panes in base mode, the plugin:

1. Captures the current IM and stores it for the pane you're leaving
2. Restores the stored IM for the pane you're switching to

```
Pane A (Japanese) → focus Pane B (English) → focus Pane A (Japanese) ✓
```

This works across tabs too — switching tabs changes the focused pane, triggering the same capture/restore flow.

**Notes:**
- New panes start without a stored IM. The plugin leaves the IM as-is until the first capture.
- Plugin panes (file picker, session manager, etc.) are ignored. The IM is not changed when focusing a plugin pane.
- Floating ↔ tiled layer switches are treated as normal focus changes.

## How it works

```
zellij startup
  → plugin loaded: request permissions, subscribe to events
  → permissions granted: hide UI, start CLI setup
  → CLI setup: detect platform → check version → [download if needed] → ready
  → ready: begin IM switching based on strategy
```

### Mode switching (both strategies)

The plugin uses `ModeInfo.base_mode` to determine the zellij base mode (typically Normal or Locked). IM switching only occurs when the mode crosses the base-mode boundary:

- **Base → non-base**: switch to `default_im` (capture first if Restore)
- **Non-base → non-base**: no action (e.g., Pane → Tab)
- **Non-base → base**: restore IM if Restore strategy; no action if Fixed

### Supported platforms

| Platform | IM switch | IM query (Restore) | Download target |
|---|---|---|---|
| Linux x86_64 | `im-switch set <im>` | `im-switch get` | `x86_64-unknown-linux-musl` |
| Linux aarch64 | `im-switch set <im>` | `im-switch get` | `aarch64-unknown-linux-musl` |
| macOS x86_64 | `im-switch set <im>` | `im-switch get` | `x86_64-apple-darwin` |
| macOS aarch64 | `im-switch set <im>` | `im-switch get` | `aarch64-apple-darwin` |
| WSL2 | `im-switch.exe ime <val>` | Not yet supported | `x86_64-pc-windows-msvc` |
| Windows | `im-switch.exe ime <val>` | Not yet supported | `x86_64-pc-windows-msvc` |

On platforms where IM query is not supported, the Restore strategy silently falls back to Fixed-like behavior.

## Troubleshooting

The plugin logs to zellij's log file. To find the log location:

```sh
zellij setup --check
```

Typical log path: `/tmp/zellij-<UID>/zellij-log/zellij.log`

Look for lines prefixed with `im-switch:` for plugin-specific messages.

## Development

```sh
# Build (requires wasm32-wasip1 target)
cargo build --release --target wasm32-wasip1

# With nix
nix develop --command cargo build --release --target wasm32-wasip1

# Run tests
cargo test

# Load for testing
zellij plugin -- file:target/wasm32-wasip1/release/im-switch-zellij.wasm
```

## License

MIT

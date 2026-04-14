# im-switch.zellij

Zellij plugin that automatically switches input methods on mode change. Runs as a background daemon with no visible UI.

## Build

```sh
cargo build --release --target wasm32-wasip1
```

Load for development:
```sh
zellij plugin -- file:target/wasm32-wasip1/release/im-switch-zellij.wasm
```

## Architecture

Background daemon plugin (`zellij-tile = "0.44.0"`). On mode change, executes IM switching commands via `run_command`.

### Lifecycle

```
zellij startup (layout load)
  → load(): parse config (strategy, default_im, custom commands), request permissions, subscribe to events
  → PermissionRequestResult(Granted): hide_self(), start CLI setup (or skip if custom commands set)
  → CLI setup complete: enter ready state
  → ModeUpdate / PaneUpdate / TabUpdate events: execute IM switching (only in ready state)
```

### CLI auto-download

The plugin uses `im-switch` CLI (https://github.com/drop-stones/im-switch) for cross-platform IM control. The CLI binary is automatically downloaded from GitHub Releases when needed.

#### Flow

```
PermissionRequestResult(Granted)
  → detect platform: run_command(&["uname", "-sm"])
  → resolve install dir (platform-dependent)
  → run_command(&[CLI_PATH, "--version"])
     - success → parse version string
       - >= REQUIRED_CLI_VERSION → ready
       - <  REQUIRED_CLI_VERSION → download flow
     - failure (CLI not found) → download flow

download flow:
  1. create directory:  run_command(&["mkdir", "-p", INSTALL_DIR])
  2. download:          run_command(&["curl", "-L", "-o", ARCHIVE_PATH, DOWNLOAD_URL])
  3. extract:           run_command(&["tar", "xzf", ARCHIVE_PATH, "-C", INSTALL_DIR])
  4. chmod (Unix only): run_command(&["chmod", "+x", CLI_PATH])
  5. ready
```

#### Paths

```
INSTALL_DIR:  ~/.local/share/im-switch.zellij/        (Linux/macOS)
              %LOCALAPPDATA%\im-switch.zellij\         (Windows)
CLI_PATH:     INSTALL_DIR/im-switch                    (Linux/macOS)
              INSTALL_DIR/im-switch.exe                (Windows/WSL2)
```

#### Version management

```rust
const REQUIRED_CLI_VERSION: &str = "0.1.0";
```

- On startup, run `im-switch --version` to get installed CLI version
- Compare against `REQUIRED_CLI_VERSION` (compile-time const)
  - CLI version >= required → use as-is
  - CLI version < required → download latest
  - CLI not found → download latest
- No version files, no periodic network checks
- CLI manually installed by user is also respected (as long as version is sufficient)

#### Download URL pattern

```
https://github.com/drop-stones/im-switch/releases/latest/download/im-switch-{target}.tar.gz
```

Where `{target}` is mapped from `uname -sm` output:
- `Linux x86_64`  → `x86_64-unknown-linux-musl`
- `Linux aarch64` → `aarch64-unknown-linux-musl`
- `Darwin x86_64` → `x86_64-apple-darwin`
- `Darwin arm64`  → `aarch64-apple-darwin`
- WSL2/Windows    → `x86_64-pc-windows-msvc` / `aarch64-pc-windows-msvc`

### Strategies

#### Fixed

Always switch to `default_im` when zellij mode crosses the base-mode boundary.
No IM query, no state tracking.

#### Restore (default)

Captures the current IM before switching and restores it on return.
IM state is tracked per terminal pane via `pane_ims: BTreeMap<u32, String>`.

Uses a reconcile-based state machine:
- `committed: Committed` — what IM state was last applied (Unknown, DefaultIm, PaneIm(id))
- `desired_state()` — what IM state should be based on current mode and focused pane
- `reconcile()` — if desired != committed, issue get/set commands to converge
- `io_busy` / `pending_recheck` — serialize async operations, re-evaluate after completion

Key flows:
- **Base → non-base**: `get` (capture focused pane's IM) → `set default_im`
- **Non-base → base**: `set pane_ims[focused]` (if known)
- **Pane focus change in base mode**: `get` (capture old) → `set pane_ims[new]` (if known)
- **Pane focus change in non-base mode**: update `focused_pane` only, no IM action

Focus determination:
- Active tab from `TabUpdate` (`TabInfo.active`)
- Focused terminal pane from `PaneUpdate` (`PaneInfo.is_focused && !is_plugin`)
- Floating vs tiled resolved via `TabInfo.are_floating_panes_visible`

Windows/WSL2 use `ime get`/`ime enable`/`ime disable` subcommands instead of `get`/`set <name>`. The captured value (`enable`/`disable`) is passed directly to `switch_command` for restoration.

### Permissions

- `RunCommands` — execute im-switch CLI and download commands
- `ReadApplicationState` — receive ModeUpdate, TabUpdate, PaneUpdate events

### Events

- `PermissionRequestResult` — start CLI setup after granted
- `ModeUpdate` — trigger IM switching
- `TabUpdate` — track active tab for focus determination
- `PaneUpdate` — track focused pane for per-pane IM state
- `RunCommandResult` — handle CLI download steps, version check, get/set results

### Error handling

All errors are logged via `eprintln!()`, which goes to zellij's log file (`/tmp/zellij-<UID>/zellij-log/zellij.log`). This is not visible in the UI but is appropriate for a background daemon:
- Errors are non-fatal (worst case: IM doesn't switch)
- Users can check logs via `zellij setup --check` if something goes wrong
- Floating error panes would be disruptive for a daemon that should stay invisible

## User Configuration

```kdl
plugin location="https://github.com/drop-stones/im-switch.zellij/releases/latest/download/im-switch.wasm" {
    default_im "keyboard-us"
    // strategy "restore"  // default: capture & restore IM per pane
    // strategy "fixed"    // always switch to default_im, no restore
    // get_im_command "fcitx5-remote -n"  // custom get command (Linux only)
    // set_im_command "fcitx5-remote -s"  // custom set command (Linux only)
}
```

Platform-specific config keys:
- `default_im` — Linux
- `default_im_mac` — macOS
- Windows/WSL2 — no config needed (always `ime disable`)

Custom IM commands (`get_im_command` / `set_im_command`):
- Linux only; both must be specified together (ignored if only one is set)
- When set, the im-switch CLI auto-download is skipped
- `get_im_command` runs as-is; stdout is the current IM name
- `set_im_command` has the IM name appended as the last argument

## Source files

- `src/main.rs` — Plugin state, event handling, reconcile state machine
- `src/config.rs` — Configuration parsing (default_im, strategy, custom commands)
- `src/cli.rs` — CLI download state machine, version management, command context constants
- `src/platform/mod.rs` — Platform enum, detection, install dir resolution
- `src/platform/linux.rs` — Linux-specific: musl download target, `set`/`get` commands
- `src/platform/macos.rs` — macOS-specific: darwin download target, `set`/`get` commands
- `src/platform/wsl2.rs` — WSL2-specific: windows-msvc target, `ime` subcommands
- `src/platform/windows.rs` — Native Windows: LOCALAPPDATA install dir, `ime` subcommands

## Future work

- [ ] Windows/WSL2: real device testing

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
  → load(): request permissions, subscribe to events
  → PermissionRequestResult(Granted): hide_self(), start CLI setup
  → CLI setup complete: enter ready state
  → ModeUpdate events: execute IM switching (only in ready state)
```

### CLI auto-download

The plugin uses `im-switch` CLI (https://github.com/drop-stones/im-switch) for cross-platform IM control. The CLI binary is automatically downloaded from GitHub Releases when needed.

#### Flow

```
PermissionRequestResult(Granted)
  → run_command(&[CLI_PATH, "--version"])
     - success → parse version string
       - >= REQUIRED_CLI_VERSION → ready
       - <  REQUIRED_CLI_VERSION → download flow
     - failure (CLI not found) → download flow

download flow:
  1. detect platform:   run_command(&["uname", "-sm"])
  2. create directory:   run_command(&["mkdir", "-p", INSTALL_DIR])
  3. download:          run_command(&["curl", "-L", "-o", ARCHIVE_PATH, DOWNLOAD_URL])
  4. extract:           run_command(&["tar", "xzf", ARCHIVE_PATH, "-C", INSTALL_DIR])
  5. chmod:             run_command(&["chmod", "+x", CLI_PATH])
  6. ready
```

#### Paths

```
INSTALL_DIR:  ~/.local/share/im-switch.zellij/
CLI_PATH:     ~/.local/share/im-switch.zellij/im-switch
```

#### Version management

```rust
const REQUIRED_CLI_VERSION: &str = "0.1.0";  // minimum CLI version this plugin requires
```

- On startup, run `im-switch --version` to get installed CLI version
- Compare against `REQUIRED_CLI_VERSION` (compile-time const)
  - CLI version >= required → use as-is
  - CLI version < required → download latest
  - CLI not found → download latest
- Plugin author bumps `REQUIRED_CLI_VERSION` when releasing a new plugin version that needs newer CLI features
- No version files, no periodic network checks
- CLI manually installed by user is also respected (as long as version is sufficient)

#### Download URL pattern

```
https://github.com/drop-stones/im-switch/releases/latest/download/im-switch-{target}.tar.gz
```

Where `{target}` is mapped from `uname -sm` output:
- `Linux x86_64`  → `x86_64-unknown-linux-gnu`
- `Linux aarch64` → `aarch64-unknown-linux-gnu`
- `Darwin x86_64` → `x86_64-apple-darwin`
- `Darwin arm64`  → `aarch64-apple-darwin`
- Windows/WSL2: TBD (detect via `uname` or environment)

### IM switching

**Fixed mode** only (v1): Always switch to a specified IM when entering a zellij mode.

- Example: Normal mode always uses `keyboard-us`
- On entering: `run_command(&[CLI_PATH, "set", "<im>"])`
- Modes without a config entry: no IM switching (do nothing)

#### State tracking

```rust
struct State {
    ready: bool,
    cli_path: String,
    current_mode: InputMode,
    mode_configs: BTreeMap<InputMode, String>,  // mode → fixed IM name
}
```

#### Mode change flow

```
ModeUpdate(new_mode) [ready == true]
  → lookup mode_configs[new_mode]
     - Found(im): run_command(&[cli_path, "set", &im])
     - Not found: do nothing
  → current_mode = new_mode
```

### Permissions

- `RunCommands` — execute im-switch CLI and download commands
- `ReadApplicationState` — receive ModeUpdate events

### Events

- `PermissionRequestResult` — start CLI setup after granted
- `ModeUpdate` — trigger IM switching
- `RunCommandResult` — handle CLI download steps and version check

## User Configuration

```kdl
plugin location="https://github.com/drop-stones/im-switch.zellij/releases/latest/download/im-switch.wasm" {
    normal "keyboard-us"       // fixed: always switch to this IM
    locked "keyboard-us"       // fixed
    // modes without entries: no IM switching
}
```

- Available mode names: normal, locked, resize, pane, tab, scroll, search, enter_search, rename_tab, rename_pane, session, move, prompt, tmux

## Source files

- `src/main.rs` — Plugin state, event handling, mode switching logic
- `src/config.rs` — Configuration parsing (mode rules)
- `src/cli.rs` — CLI download, platform detection, version management

## Future work

- [ ] **Restore mode**: Restore previous IM when entering a mode (with per-pane/tab state tracking)
- [ ] Windows/WSL2 platform detection and download support
- [ ] Error handling UX (notify user if download fails, CLI not found, etc.)

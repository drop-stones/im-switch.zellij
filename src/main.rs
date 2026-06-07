mod backend;
mod cli;
mod config;
mod platform;

use std::collections::BTreeMap;
use zellij_tile::prelude::*;

use backend::Backend;
use cli::{
    CliSetupPhase, CMD_CHECK_VERSION, CMD_CHMOD, CMD_DETECT_PLATFORM, CMD_DOWNLOAD, CMD_EXTRACT,
    CMD_FALLBACK_KEY, CMD_GET_IM, CMD_KEY, CMD_MKDIR, CMD_RESOLVE_HOME, CMD_RESOLVE_WIN_DATA_DIR,
    CMD_START_DAEMON, CMD_SWITCH_IM, REQUIRED_CLI_VERSION,
};
use config::Strategy;
use platform::{InstallDirResolution, Platform};

/// Represents the input method state this plugin has last committed.
///
/// Used only by the Restore strategy to decide whether the current IM
/// needs to be captured (before switching away from a known per-pane
/// state) and what to restore.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Committed {
    /// No action has been taken yet; we don't know the current IM.
    Unknown,
    /// The IM was last set to the configured `default_im`.
    DefaultIm,
    /// The IM reflects the state captured for this terminal pane.
    PaneIm(u32),
}

struct State {
    // CLI setup
    setup_phase: CliSetupPhase,
    platform: Option<Platform>,
    install_dir: String,
    cli_path: String,
    default_im: Option<String>,
    strategy: Strategy,
    wsl2_server: bool,
    /// WSL2 fast path: resolved path to the Windows server `im-switch.exe`.
    windows_server_path: String,
    /// How IME get/set is executed; resolved at `become_ready`.
    backend: Option<Backend>,
    /// Fallback command for the in-flight IME operation, run if the primary
    /// fails with a transport error. Generic: set from the backend's command.
    pending_fallback: Option<Vec<String>>,
    raw_config: BTreeMap<String, String>,

    // Custom IM commands (Linux only, overrides im-switch CLI)
    custom_get_command: Option<Vec<String>>,
    custom_set_command: Option<Vec<String>>,

    // Mode tracking
    current_mode: InputMode,
    base_mode: InputMode,
    mode_info: Option<ModeInfo>,

    // Focus tracking (used by Restore strategy)
    tab_infos: Vec<TabInfo>,
    pane_manifest: PaneManifest,
    focused_pane: Option<u32>,

    // Restore strategy state machine
    pane_ims: BTreeMap<u32, String>,
    committed: Committed,
    capture_done_for: Option<u32>,
    io_busy: bool,
    pending_recheck: bool,
    get_target: Option<u32>,
    set_target: Option<Committed>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            setup_phase: CliSetupPhase::Idle,
            platform: None,
            install_dir: String::new(),
            cli_path: String::new(),
            default_im: None,
            strategy: Strategy::default(),
            wsl2_server: false,
            windows_server_path: String::new(),
            backend: None,
            pending_fallback: None,
            raw_config: BTreeMap::new(),
            custom_get_command: None,
            custom_set_command: None,
            current_mode: InputMode::Normal,
            base_mode: InputMode::Normal,
            mode_info: None,
            tab_infos: Vec::new(),
            pane_manifest: PaneManifest::default(),
            focused_pane: None,
            pane_ims: BTreeMap::new(),
            committed: Committed::Unknown,
            capture_done_for: None,
            io_busy: false,
            pending_recheck: false,
            get_target: None,
            set_target: None,
        }
    }
}

impl State {
    fn resolve_base_mode(&self) -> InputMode {
        self.mode_info
            .as_ref()
            .and_then(|mi| mi.base_mode)
            .unwrap_or(InputMode::Normal)
    }

    fn in_base_mode(&self) -> bool {
        self.current_mode == self.base_mode
    }

    /// Whether the WSL2 IPC fast path is in use (opted in via config and
    /// running on WSL2).
    fn is_fast_path(&self) -> bool {
        self.wsl2_server && matches!(self.platform, Some(Platform::Wsl2(_)))
    }

    /// Whether IME actions may run now. Once ready, the backend is resolved and
    /// any unreachable daemon is handled reactively via the command fallback.
    fn ime_ready(&self) -> bool {
        self.setup_phase == CliSetupPhase::Ready
    }

    fn crosses_base_boundary(&self, old_mode: InputMode, new_mode: InputMode) -> bool {
        let base = self.base_mode;
        old_mode == base || new_mode == base
    }

    /// Determine the focused terminal pane id (ignoring plugin panes)
    /// based on the latest TabUpdate and PaneUpdate state.
    fn compute_focused_pane(&self) -> Option<u32> {
        let active_tab = self.tab_infos.iter().find(|t| t.active)?;
        let panes = self.pane_manifest.panes.get(&active_tab.position)?;
        let want_floating = active_tab.are_floating_panes_visible;
        panes
            .iter()
            .find(|p| !p.is_plugin && p.is_focused && p.is_floating == want_floating)
            .map(|p| p.id)
    }

    fn cleanup_pane_ims(&mut self) {
        let mut alive: std::collections::BTreeSet<u32> = std::collections::BTreeSet::new();
        for panes in self.pane_manifest.panes.values() {
            for p in panes {
                if !p.is_plugin {
                    alive.insert(p.id);
                }
            }
        }
        self.pane_ims.retain(|k, _| alive.contains(k));
    }

    // ============================================================
    // Fixed strategy
    // ============================================================

    fn fixed_switch_to_default(&mut self) {
        if !self.ime_ready() {
            return;
        }
        let Some(im_value) = self.default_im.clone() else {
            return;
        };
        self.run_apply(&im_value);
    }

    /// Dispatch a "set IME to `value`" command via the backend, stashing its
    /// fallback for the generic transport-failure retry.
    fn run_apply(&mut self, value: &str) {
        let cmd = self.backend.as_ref().expect("backend ready").apply_im(value);
        self.pending_fallback = cmd.fallback;
        let cmd_refs: Vec<&str> = cmd.primary.iter().map(|s| s.as_str()).collect();
        run_command(&cmd_refs, cli::make_context(CMD_SWITCH_IM));
    }

    /// Dispatch a "read current IME" command via the backend, stashing its
    /// fallback for the generic transport-failure retry.
    fn run_read(&mut self) {
        let cmd = self.backend.as_ref().expect("backend ready").read_im();
        self.pending_fallback = cmd.fallback;
        let cmd_refs: Vec<&str> = cmd.primary.iter().map(|s| s.as_str()).collect();
        run_command(&cmd_refs, cli::make_context(CMD_GET_IM));
    }

    // ============================================================
    // Restore strategy
    // ============================================================

    fn desired_state(&self) -> Committed {
        if !self.in_base_mode() {
            return Committed::DefaultIm;
        }
        match self.focused_pane {
            Some(p) => Committed::PaneIm(p),
            None => Committed::Unknown,
        }
    }

    fn reconcile(&mut self) {
        if !self.ime_ready() {
            return;
        }
        if self.io_busy {
            self.pending_recheck = true;
            return;
        }
        self.pending_recheck = false;

        let desired = self.desired_state();
        if desired == Committed::Unknown {
            return;
        }
        if desired == self.committed {
            self.capture_done_for = None;
            return;
        }

        // Leaving a known PaneIm state: capture first (once per transition).
        if let Committed::PaneIm(x) = self.committed {
            if self.capture_done_for != Some(x) {
                self.start_get(x);
                return;
            }
        }

        // Execute the transition to `desired`.
        match desired {
            Committed::DefaultIm => {
                if let Some(im) = self.default_im.clone() {
                    self.start_set(desired, im);
                }
            }
            Committed::PaneIm(y) => {
                if let Some(im) = self.pane_ims.get(&y).cloned() {
                    self.start_set(desired, im);
                } else {
                    // No recorded IM for this pane: accept the current IM
                    // as-is and mark committed synchronously.
                    self.committed = Committed::PaneIm(y);
                    self.capture_done_for = None;
                }
            }
            Committed::Unknown => {}
        }
    }

    fn start_get(&mut self, pane: u32) {
        self.io_busy = true;
        self.get_target = Some(pane);
        self.run_read();
    }

    fn start_set(&mut self, target: Committed, im_value: String) {
        self.io_busy = true;
        self.set_target = Some(target);
        self.run_apply(&im_value);
    }

    // ============================================================
    // CLI setup state machine
    // ============================================================

    fn start_setup(&mut self) {
        // Custom commands bypass CLI setup entirely
        if self.custom_get_command.is_some() && self.custom_set_command.is_some() {
            self.default_im = config::parse_default_im(&self.raw_config, "");
            self.become_ready();
            return;
        }

        self.setup_phase = CliSetupPhase::DetectingPlatform;
        run_command(
            &["uname", "-sm"],
            cli::make_context(CMD_DETECT_PLATFORM),
        );
    }

    fn check_version(&mut self) {
        // Fast path queries the native Linux client (no `.exe`); otherwise the
        // platform's own CLI binary.
        let filename = if self.is_fast_path() {
            platform::LINUX_CLIENT_FILENAME
        } else {
            self.platform.as_ref().unwrap().cli_filename()
        };
        self.cli_path = format!("{}/{}", self.install_dir, filename);

        self.setup_phase = CliSetupPhase::CheckingVersion;
        run_command(
            &[&self.cli_path, "--version"],
            cli::make_context(CMD_CHECK_VERSION),
        );
    }

    fn start_download(&mut self) {
        let platform = self.platform.as_ref().unwrap();
        let cmd = platform.mkdir_command(&self.install_dir);
        let cmd_refs: Vec<&str> = cmd.iter().map(|s| s.as_str()).collect();
        self.setup_phase = CliSetupPhase::CreatingDirectory;
        run_command(&cmd_refs, cli::make_context(CMD_MKDIR));
    }

    fn handle_command_result(
        &mut self,
        exit_code: Option<i32>,
        stdout: &[u8],
        stderr: &[u8],
        context: &BTreeMap<String, String>,
    ) {
        let Some(cmd) = context.get(CMD_KEY) else {
            return;
        };

        match cmd.as_str() {
            CMD_DETECT_PLATFORM => self.handle_detect_platform(exit_code, stdout),
            CMD_RESOLVE_HOME => self.handle_resolve_home(exit_code, stdout),
            CMD_RESOLVE_WIN_DATA_DIR => self.handle_resolve_win_data_dir(exit_code, stdout),
            CMD_CHECK_VERSION => self.handle_check_version(exit_code, stdout),
            CMD_MKDIR => self.handle_mkdir(exit_code),
            CMD_DOWNLOAD => self.handle_download(exit_code, stderr),
            CMD_EXTRACT => self.handle_extract(exit_code),
            CMD_CHMOD => self.handle_chmod(exit_code),
            CMD_GET_IM => {
                if !self.try_fallback(CMD_GET_IM, exit_code, context) {
                    self.handle_get_im_result(exit_code, stdout);
                }
            }
            CMD_SWITCH_IM => {
                if !self.try_fallback(CMD_SWITCH_IM, exit_code, context) {
                    self.handle_switch_im_result(exit_code, stderr);
                }
            }
            _ => {}
        }
    }

    fn handle_detect_platform(&mut self, exit_code: Option<i32>, stdout: &[u8]) {
        let uname = std::str::from_utf8(stdout).unwrap_or("");
        let Some(platform) = Platform::detect_from_uname(exit_code, uname) else {
            eprintln!("im-switch: unsupported platform (uname: {:?})", uname.trim());
            self.setup_phase = CliSetupPhase::Failed;
            return;
        };

        self.default_im = platform.resolve_default_im(&self.raw_config);

        match platform.resolve_install_dir() {
            InstallDirResolution::Resolved(dir) => {
                self.install_dir = dir;
                self.platform = Some(platform);
                self.check_version();
            }
            InstallDirResolution::NeedsCommand(cmd) => {
                self.platform = Some(platform);
                self.setup_phase = CliSetupPhase::ResolvingHome;
                let cmd_refs: Vec<&str> = cmd.iter().map(|s| s.as_str()).collect();
                run_command(&cmd_refs, cli::make_context(CMD_RESOLVE_HOME));
            }
        }
    }

    fn handle_resolve_home(&mut self, exit_code: Option<i32>, stdout: &[u8]) {
        if exit_code != Some(0) {
            eprintln!("im-switch: failed to resolve home directory");
            self.setup_phase = CliSetupPhase::Failed;
            return;
        }
        let output = std::str::from_utf8(stdout).unwrap_or("");
        let platform = self.platform.as_ref().unwrap();
        let Some(dir) = platform.install_dir_from_output(output) else {
            eprintln!("im-switch: home directory is empty");
            self.setup_phase = CliSetupPhase::Failed;
            return;
        };
        self.install_dir = dir;
        if self.is_fast_path() {
            self.resolve_win_data_dir();
        } else {
            self.check_version();
        }
    }

    /// WSL2 fast path: resolve the Windows-side data dir (where the server
    /// `im-switch.exe` lives) before checking the Linux client version.
    fn resolve_win_data_dir(&mut self) {
        self.setup_phase = CliSetupPhase::ResolvingWinDataDir;
        let cmd = platform::win_data_dir_command();
        let cmd_refs: Vec<&str> = cmd.iter().map(|s| s.as_str()).collect();
        run_command(&cmd_refs, cli::make_context(CMD_RESOLVE_WIN_DATA_DIR));
    }

    fn handle_resolve_win_data_dir(&mut self, exit_code: Option<i32>, stdout: &[u8]) {
        if exit_code != Some(0) {
            eprintln!("im-switch: failed to resolve Windows data directory");
            self.setup_phase = CliSetupPhase::Failed;
            return;
        }
        let output = std::str::from_utf8(stdout).unwrap_or("");
        let Some(server_path) = platform::windows_server_path(output) else {
            eprintln!("im-switch: Windows data directory is empty");
            self.setup_phase = CliSetupPhase::Failed;
            return;
        };
        self.windows_server_path = server_path;
        self.check_version();
    }

    fn handle_check_version(&mut self, exit_code: Option<i32>, stdout: &[u8]) {
        if exit_code == Some(0) {
            if let Some(version) = cli::parse_cli_version(stdout) {
                if cli::version_satisfies(version, REQUIRED_CLI_VERSION) {
                    self.become_ready();
                    return;
                }
                eprintln!(
                    "im-switch: CLI version {}.{}.{} < required {}, downloading latest",
                    version.0, version.1, version.2, REQUIRED_CLI_VERSION
                );
            }
        }
        // Fast path does not yet auto-download its two binaries (deferred);
        // for now the user pre-places them. Fail clearly instead of running the
        // single-binary download flow, which would install the wrong layout.
        if self.is_fast_path() {
            eprintln!(
                "im-switch: fast path client not found or too old at {} (auto-download not yet implemented; pre-place the binary)",
                self.cli_path
            );
            self.setup_phase = CliSetupPhase::Failed;
            return;
        }
        self.start_download();
    }

    fn handle_mkdir(&mut self, exit_code: Option<i32>) {
        if exit_code != Some(0) {
            eprintln!("im-switch: failed to create install directory");
            self.setup_phase = CliSetupPhase::Failed;
            return;
        }
        let target = self.platform.as_ref().unwrap().download_target();
        let url = cli::download_url(target, REQUIRED_CLI_VERSION);
        let archive = format!("{}/im-switch.tar.gz", self.install_dir);
        self.setup_phase = CliSetupPhase::Downloading;
        run_command(
            &["curl", "-L", "-o", &archive, &url],
            cli::make_context(CMD_DOWNLOAD),
        );
    }

    fn handle_download(&mut self, exit_code: Option<i32>, stderr: &[u8]) {
        if exit_code != Some(0) {
            let err = std::str::from_utf8(stderr).unwrap_or("");
            eprintln!("im-switch: download failed: {}", err);
            self.setup_phase = CliSetupPhase::Failed;
            return;
        }
        let archive = format!("{}/im-switch.tar.gz", self.install_dir);
        self.setup_phase = CliSetupPhase::Extracting;
        run_command(
            &["tar", "xzf", &archive, "-C", &self.install_dir],
            cli::make_context(CMD_EXTRACT),
        );
    }

    fn handle_extract(&mut self, exit_code: Option<i32>) {
        if exit_code != Some(0) {
            eprintln!("im-switch: extraction failed");
            self.setup_phase = CliSetupPhase::Failed;
            return;
        }
        let platform = self.platform.as_ref().unwrap();
        if let Some(cmd) = platform.post_extract_command(&self.cli_path) {
            self.setup_phase = CliSetupPhase::SettingPermissions;
            let cmd_refs: Vec<&str> = cmd.iter().map(|s| s.as_str()).collect();
            run_command(&cmd_refs, cli::make_context(CMD_CHMOD));
        } else {
            self.become_ready();
        }
    }

    fn handle_chmod(&mut self, exit_code: Option<i32>) {
        if exit_code != Some(0) {
            eprintln!("im-switch: chmod failed");
            self.setup_phase = CliSetupPhase::Failed;
            return;
        }
        self.become_ready();
    }

    /// Construct the execution backend from the resolved setup state.
    fn build_backend(&self) -> Backend {
        if let (Some(get), Some(set)) = (&self.custom_get_command, &self.custom_set_command) {
            return Backend::Custom {
                get: get.clone(),
                set: set.clone(),
            };
        }
        if self.is_fast_path() {
            return Backend::Wsl2Fast {
                client_path: self.cli_path.clone(),
                server_path: self.windows_server_path.clone(),
            };
        }
        Backend::Direct {
            platform: self.platform.clone().expect("platform detected"),
            cli_path: self.cli_path.clone(),
        }
    }

    /// If the in-flight IME command failed with a transport error (exit 2) and a
    /// fallback was provided, run the fallback once instead of the normal result
    /// handler. Generic: knows nothing about the daemon or `--remote`.
    ///
    /// Returns true when a fallback was issued — its result (marked with
    /// `CMD_FALLBACK_KEY`) is handled normally when it arrives.
    fn try_fallback(
        &mut self,
        cmd: &str,
        exit_code: Option<i32>,
        context: &BTreeMap<String, String>,
    ) -> bool {
        let already = context.contains_key(CMD_FALLBACK_KEY);
        if !cli::wants_fallback(exit_code, already) {
            return false;
        }
        let Some(fallback) = self.pending_fallback.take() else {
            return false;
        };
        eprintln!("im-switch: primary command unreachable, retrying via fallback");
        let cmd_refs: Vec<&str> = fallback.iter().map(|s| s.as_str()).collect();
        let mut ctx = cli::make_context(cmd);
        ctx.insert(CMD_FALLBACK_KEY.to_string(), "1".to_string());
        run_command(&cmd_refs, ctx);
        true
    }

    fn become_ready(&mut self) {
        self.setup_phase = CliSetupPhase::Ready;
        let backend = self.build_backend();

        // Run the backend's one-time warm-up (e.g. start the WSL2 daemon).
        if let Some(cmd) = backend.warmup() {
            let cmd_refs: Vec<&str> = cmd.iter().map(|s| s.as_str()).collect();
            run_command(&cmd_refs, cli::make_context(CMD_START_DAEMON));
        }
        self.backend = Some(backend);

        if self.custom_get_command.is_some() {
            eprintln!("im-switch: ready (custom commands)");
        } else if self.is_fast_path() {
            eprintln!(
                "im-switch: ready (wsl2 fast path; client: {}, server: {})",
                self.cli_path, self.windows_server_path
            );
        } else {
            eprintln!("im-switch: ready (cli: {})", self.cli_path);
        }

        match self.strategy {
            Strategy::Fixed => {
                if !self.in_base_mode() {
                    self.fixed_switch_to_default();
                }
            }
            Strategy::Restore => self.reconcile(),
        }
    }

    // ============================================================
    // Restore result handlers
    // ============================================================

    fn handle_get_im_result(&mut self, exit_code: Option<i32>, stdout: &[u8]) {
        let pane = self.get_target.take();
        self.io_busy = false;

        if let Some(p) = pane {
            if exit_code == Some(0) {
                let im = std::str::from_utf8(stdout).unwrap_or("").trim();
                if !im.is_empty() {
                    self.pane_ims.insert(p, im.to_string());
                }
            } else {
                eprintln!("im-switch: get failed");
            }
            // Mark capture attempted (success or failure) so reconcile
            // doesn't loop retrying.
            self.capture_done_for = Some(p);
        }

        self.reconcile();
    }

    fn handle_switch_im_result(&mut self, exit_code: Option<i32>, stderr: &[u8]) {
        if let Some(target) = self.set_target.take() {
            // Restore-strategy set: update committed state.
            self.io_busy = false;
            if exit_code == Some(0) {
                self.committed = target;
                self.capture_done_for = None;
            } else {
                let err = std::str::from_utf8(stderr).unwrap_or("");
                eprintln!("im-switch: IM set failed: {}", err);
            }
            if self.pending_recheck {
                self.reconcile();
            }
        } else {
            // Fixed-strategy fire-and-forget set: only log errors.
            if exit_code != Some(0) {
                let err = std::str::from_utf8(stderr).unwrap_or("");
                eprintln!("im-switch: IM switch failed: {}", err);
            }
        }
    }

    // ============================================================
    // Event handling
    // ============================================================

    fn on_mode_update(&mut self, mode_info: ModeInfo) {
        let old_mode = self.current_mode;
        let new_mode = mode_info.mode;
        self.mode_info = Some(mode_info);
        self.base_mode = self.resolve_base_mode();
        self.current_mode = new_mode;

        match self.strategy {
            Strategy::Fixed => {
                if self.crosses_base_boundary(old_mode, new_mode) {
                    self.fixed_switch_to_default();
                }
            }
            Strategy::Restore => self.reconcile(),
        }
    }

    fn on_tab_update(&mut self, tabs: Vec<TabInfo>) {
        self.tab_infos = tabs;
        self.recompute_focus_and_reconcile();
    }

    fn on_pane_update(&mut self, manifest: PaneManifest) {
        self.pane_manifest = manifest;
        self.cleanup_pane_ims();
        self.recompute_focus_and_reconcile();
    }

    fn recompute_focus_and_reconcile(&mut self) {
        let new_focus = self.compute_focused_pane();
        if new_focus == self.focused_pane {
            return;
        }
        self.focused_pane = new_focus;
        if self.strategy == Strategy::Restore {
            self.reconcile();
        }
    }
}

register_plugin!(State);

impl ZellijPlugin for State {
    fn load(&mut self, configuration: BTreeMap<String, String>) {
        self.strategy = config::parse_strategy(&configuration);
        self.wsl2_server = config::parse_wsl2_server(&configuration);
        if let Some((get_cmd, set_cmd)) = config::parse_custom_commands(&configuration) {
            self.custom_get_command = Some(get_cmd);
            self.custom_set_command = Some(set_cmd);
        }
        self.raw_config = configuration;

        request_permission(&[
            PermissionType::RunCommands,
            PermissionType::ReadApplicationState,
        ]);
        subscribe(&[
            EventType::PermissionRequestResult,
            EventType::ModeUpdate,
            EventType::TabUpdate,
            EventType::PaneUpdate,
            EventType::RunCommandResult,
        ]);
    }

    fn update(&mut self, event: Event) -> bool {
        match event {
            Event::PermissionRequestResult(result) => {
                if result == PermissionStatus::Granted {
                    hide_self();
                    self.start_setup();
                }
            }
            Event::RunCommandResult(exit_code, ref stdout, ref stderr, ref context) => {
                self.handle_command_result(exit_code, stdout, stderr, context);
            }
            Event::ModeUpdate(mode_info) => self.on_mode_update(mode_info),
            Event::TabUpdate(tabs) => self.on_tab_update(tabs),
            Event::PaneUpdate(manifest) => self.on_pane_update(manifest),
            _ => {}
        }
        false // no UI to render
    }

    fn render(&mut self, _rows: usize, _cols: usize) {
        // Background daemon — no UI
    }
}

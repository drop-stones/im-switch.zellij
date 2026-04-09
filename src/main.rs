mod cli;
mod config;
mod platform;

use std::collections::BTreeMap;
use zellij_tile::prelude::*;

use cli::{
    CliSetupPhase, CMD_CHECK_VERSION, CMD_CHMOD, CMD_DETECT_PLATFORM, CMD_DOWNLOAD, CMD_EXTRACT,
    CMD_KEY, CMD_MKDIR, CMD_RESOLVE_HOME, CMD_SWITCH_IM, REQUIRED_CLI_VERSION,
};
use platform::{InstallDirResolution, Platform};

struct State {
    setup_phase: CliSetupPhase,
    platform: Option<Platform>,
    install_dir: String,
    cli_path: String,
    default_im: Option<String>,
    current_mode: InputMode,
    base_mode: InputMode,
    mode_info: Option<ModeInfo>,
    raw_config: BTreeMap<String, String>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            setup_phase: CliSetupPhase::Idle,
            platform: None,
            install_dir: String::new(),
            cli_path: String::new(),
            default_im: None,
            current_mode: InputMode::Normal,
            base_mode: InputMode::Normal,
            mode_info: None,
            raw_config: BTreeMap::new(),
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

    fn switch_im(&self) {
        if self.setup_phase != CliSetupPhase::Ready {
            return;
        }
        let Some(platform) = &self.platform else {
            return;
        };
        let Some(im_value) = &self.default_im else {
            return;
        };
        let cmd = platform.switch_command(&self.cli_path, im_value);
        let cmd_refs: Vec<&str> = cmd.iter().map(|s| s.as_str()).collect();
        run_command(&cmd_refs, cli::make_context(CMD_SWITCH_IM));
    }

    fn should_switch_im(&self, old_mode: InputMode, new_mode: InputMode) -> bool {
        let base = self.base_mode;
        old_mode == base || new_mode == base
    }

    fn start_setup(&mut self) {
        self.setup_phase = CliSetupPhase::DetectingPlatform;
        run_command(
            &["uname", "-sm"],
            cli::make_context(CMD_DETECT_PLATFORM),
        );
    }

    /// Called after install_dir is resolved. Sets cli_path and checks CLI version.
    fn check_version(&mut self) {
        let platform = self.platform.as_ref().unwrap();
        self.cli_path = format!("{}/{}", self.install_dir, platform.cli_filename());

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
            CMD_CHECK_VERSION => self.handle_check_version(exit_code, stdout),
            CMD_MKDIR => self.handle_mkdir(exit_code),
            CMD_DOWNLOAD => self.handle_download(exit_code, stderr),
            CMD_EXTRACT => self.handle_extract(exit_code),
            CMD_CHMOD => self.handle_chmod(exit_code),
            CMD_SWITCH_IM => {
                if exit_code != Some(0) {
                    let err = std::str::from_utf8(stderr).unwrap_or("");
                    eprintln!("im-switch: IM switch failed: {}", err);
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

        self.default_im = config::parse_default_im(&self.raw_config, platform.config_suffix());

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
        self.start_download();
    }

    fn handle_mkdir(&mut self, exit_code: Option<i32>) {
        if exit_code != Some(0) {
            eprintln!("im-switch: failed to create install directory");
            self.setup_phase = CliSetupPhase::Failed;
            return;
        }
        let target = self.platform.as_ref().unwrap().download_target();
        let url = cli::download_url(target);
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

    fn become_ready(&mut self) {
        self.setup_phase = CliSetupPhase::Ready;
        eprintln!("im-switch: ready (cli: {})", self.cli_path);
        if self.current_mode != self.base_mode {
            self.switch_im();
        }
    }
}

register_plugin!(State);

impl ZellijPlugin for State {
    fn load(&mut self, configuration: BTreeMap<String, String>) {
        self.raw_config = configuration;

        request_permission(&[
            PermissionType::RunCommands,
            PermissionType::ReadApplicationState,
        ]);
        subscribe(&[
            EventType::PermissionRequestResult,
            EventType::ModeUpdate,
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
            Event::ModeUpdate(mode_info) => {
                let old_mode = self.current_mode;
                let new_mode = mode_info.mode;
                self.mode_info = Some(mode_info);
                self.base_mode = self.resolve_base_mode();
                self.current_mode = new_mode;

                if self.should_switch_im(old_mode, new_mode) {
                    self.switch_im();
                }
            }
            _ => {}
        }
        false // no UI to render
    }

    fn render(&mut self, _rows: usize, _cols: usize) {
        // Background daemon — no UI
    }
}

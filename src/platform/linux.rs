use super::Arch;

pub fn download_target(arch: &Arch) -> &'static str {
    match arch {
        Arch::X86_64 => "x86_64-unknown-linux-musl",
        Arch::Aarch64 => "aarch64-unknown-linux-musl",
    }
}

pub fn cli_filename() -> &'static str {
    "im-switch"
}

pub fn config_suffix() -> &'static str {
    ""
}

pub fn switch_command(cli_path: &str, im_value: &str) -> Vec<String> {
    vec![
        cli_path.to_string(),
        "set".to_string(),
        im_value.to_string(),
    ]
}

pub fn get_command(cli_path: &str) -> Vec<String> {
    vec![cli_path.to_string(), "get".to_string()]
}

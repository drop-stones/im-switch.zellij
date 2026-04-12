use super::Arch;

pub fn download_target(arch: &Arch) -> &'static str {
    match arch {
        Arch::X86_64 => "x86_64-pc-windows-msvc",
        Arch::Aarch64 => "aarch64-pc-windows-msvc",
    }
}

pub fn cli_filename() -> &'static str {
    "im-switch.exe"
}

pub fn default_im() -> &'static str {
    "disable"
}

/// Windows switch command: `im-switch.exe ime <enable|disable>`
pub fn switch_command(cli_path: &str, im_value: &str) -> Vec<String> {
    vec![
        cli_path.to_string(),
        "ime".to_string(),
        im_value.to_string(),
    ]
}

pub fn get_command(cli_path: &str) -> Vec<String> {
    vec![
        cli_path.to_string(),
        "ime".to_string(),
        "get".to_string(),
    ]
}

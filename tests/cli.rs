//! Exercise the actual entry point without opening a window or writing documents.
use std::process::Command;
fn run(arguments: &[&str]) -> std::process::Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_hmi-migration-tool"));
    command.args(arguments);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000);
    }
    command.output().unwrap()
}
#[test]
fn command_line_version_help_and_invalid_routes_exit_before_gui_startup() {
    let version = run(&["--version"]);
    assert!(version.status.success());
    assert!(String::from_utf8_lossy(&version.stdout).contains(env!("CARGO_PKG_VERSION")));
    let help = run(&["--help"]);
    assert!(help.status.success());
    assert!(String::from_utf8_lossy(&help.stdout).contains("--self-test"));
    for arguments in [
        &["--unknown-option"][..],
        &["--page", "0", "--inspect", "unused", "missing.pdf"][..],
        &["--self-test", "unused", "--ui-smoke", "unused"][..],
        &["--session", "saved.pivision", "input.pdf"][..],
    ] {
        assert!(!run(arguments).status.success());
    }
}

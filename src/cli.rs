use clap::Parser;
use std::path::PathBuf;

#[derive(Parser)]
#[command(
    version,
    name = "hmi-migration-tool",
    about = "HMI Migration Tool — preparação offline de displays industriais (JPG e PNG)"
)]
pub struct Cli {
    /// Run offline acceptance checks without opening the GUI; requires a new directory.
    #[arg(long, conflicts_with_all = ["files", "session", "step", "ui_smoke", "screenshot", "inspect", "page"])]
    pub self_test: Option<PathBuf>,
    /// Inspect one real source page through the GUI's OCR and full-detail preview pipeline.
    #[arg(long, requires = "files", conflicts_with_all = ["session", "step", "ui_smoke", "screenshot"])]
    pub inspect: Option<PathBuf>,
    /// One-based page number used with --inspect (defaults to 1).
    #[arg(long, requires = "inspect", value_parser = clap::value_parser!(u16).range(1..))]
    pub page: Option<u16>,
    /// Input files opened in the graphical workflow.
    pub files: Vec<PathBuf>,
    #[arg(long, conflicts_with = "files")]
    pub session: Option<PathBuf>,
    #[arg(long, value_parser = clap::value_parser!(u8).range(0..=3))]
    pub step: Option<u8>,
    #[arg(long)]
    pub ui_smoke: Option<PathBuf>,
    #[arg(long)]
    pub screenshot: Option<PathBuf>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ci_acceptance_command_is_supported_and_headless() {
        let cli = Cli::try_parse_from(["hmi-migration-tool", "--self-test", "evidence/check"])
            .expect("CI acceptance invocation must remain supported");
        assert_eq!(cli.self_test, Some(PathBuf::from("evidence/check")));
        assert!(Cli::try_parse_from([
            "hmi-migration-tool",
            "--self-test",
            "check",
            "--ui-smoke",
            "screens"
        ])
        .is_err());
        assert!(
            Cli::try_parse_from(["hmi-migration-tool", "--self-test", "check", "input.pdf"])
                .is_err()
        );
    }
}

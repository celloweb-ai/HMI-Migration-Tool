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
    /// Check every required OCR occurrence against a separate JSON reference.
    #[arg(long, requires = "inspect")]
    pub ocr_reference: Option<PathBuf>,
    /// One-based page number used with --inspect (defaults to 1).
    #[arg(long, requires = "inspect", value_parser = clap::value_parser!(u16).range(1..))]
    pub page: Option<u16>,
    /// Export a saved review to a new ZIP. QA findings are reported as warnings.
    #[arg(long, requires = "session", conflicts_with_all = ["files","inspect","self_test","step","ui_smoke","screenshot"])]
    pub export: Option<PathBuf>,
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

pub fn export_session(path: &std::path::Path, destination: &std::path::Path) -> anyhow::Result<()> {
    use anyhow::{ensure, Context};
    let saved = crate::session::load_validated_session(path)?;
    ensure!(
        saved.version == crate::versions::SESSION_SCHEMA,
        "Revalide a sessão na interface."
    );
    let approved = saved
        .workflow
        .as_ref()
        .filter(|w| w.step == 3)
        .and_then(|w| w.approval.as_deref())
        .context("Salve a sessão após validar a revisão na etapa Exportar.")?;
    let pages = crate::model::selected_pages(&saved.pages);
    // The saved stamp binds the reviewed inputs. Regional findings are
    // reported by the renderer just as they are for an interactive export.
    let report = crate::export::export_reviewed(
        pages,
        saved.settings,
        destination,
        Default::default(),
        |_, _, _| {},
        approved,
    )?;
    println!("{}", serde_json::to_string(&report)?);
    Ok(())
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

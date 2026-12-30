//! Shared application core for the native UI, CLI, and test harness.
mod app;
#[cfg(test)]
mod audit_fixes;
mod bounded_io;
mod branding;
mod cache;
mod cli;
mod cv;
mod domain_profile;
mod experion_theme;
mod export;
mod history;
mod image_geometry;
mod ingest;
mod inventory;
mod localization;
mod metrics;
mod model;
mod neutral_fill;
mod numeric;
mod ocr;
mod pixel_ops;
mod preferences;
mod privacy;
mod processing;
mod pump_modes;
mod quality;
mod review;
mod safety;
mod self_test;
mod session;
#[cfg(test)]
mod templates;
mod ui_kit;
mod versions;
mod viewer;
mod worker;

/// Dispatch the native application with the process arguments.
/// Initialize the Windows DLL search policy before CLI, UI or runtime loading.
pub fn run() -> anyhow::Result<()> {
    // Affect all subsequent loads, including libraries opened by third parties.
    // Exclude the working directory and PATH before initializing the CLI or UI.
    #[cfg(windows)]
    {
        use windows::Win32::System::LibraryLoader::{
            SetDefaultDllDirectories, LOAD_LIBRARY_SEARCH_DEFAULT_DIRS,
        };
        // SAFETY: supported on all target systems; no pointers or retained handles.
        unsafe { SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_DEFAULT_DIRS) }?;
    }
    use clap::Parser;
    let cli = cli::Cli::parse();
    if let (Some(session), Some(destination)) = (&cli.session, &cli.export) {
        return cli::export_session(session, destination);
    }
    if let Some(directory) = cli.inspect {
        anyhow::ensure!(
            cli.files.len() == 1,
            "Informe um único arquivo para inspeção"
        );
        return quality::inspect(
            &cli.files[0],
            cli.page.unwrap_or(1),
            &directory,
            cli.ocr_reference.as_deref(),
        );
    }
    if let Some(directory) = cli.self_test {
        return self_test::run(&directory);
    }
    let files = cli.files;
    let screenshot = cli.screenshot;
    let step = cli.step.map(usize::from);
    let session = cli.session;
    let ui_smoke = cli.ui_smoke;
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_inner_size([1360., 900.])
            .with_min_inner_size([1120., 740.])
            .with_icon(branding::icon())
            .with_title(format!(
                "{} {}",
                branding::APP_NAME,
                env!("CARGO_PKG_VERSION")
            )),
        renderer: eframe::Renderer::Glow,
        ..Default::default()
    };
    eframe::run_native(
        branding::APP_NAME,
        options,
        Box::new(move |cc| {
            let mut app = app::App::new(cc, files, screenshot);
            app.configure_start(step, session);
            if let Some(directory) = ui_smoke {
                app.configure_ui_smoke(&cc.egui_ctx, directory)?;
            }
            Ok(Box::new(app))
        }),
    )
    .map_err(|e| anyhow::anyhow!("{e}"))?;
    Ok(())
}

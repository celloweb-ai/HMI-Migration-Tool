#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod app;
#[cfg(test)]
mod audit_fixes;
mod bounded_io;
mod branding;
mod cache;
mod cli;
mod cv;
mod experion_theme;
mod export;
mod history;
mod ingest;
mod inventory;
mod localization;
mod metrics;
mod model;
mod neutral_fill;
mod numeric;
mod ocr;
mod preferences;
mod privacy;
mod processing;
mod quality;
mod review;
mod safety;
mod self_test;
mod session;
#[cfg(test)]
mod templates;
mod ui_kit;
mod viewer;
mod worker;

#[cfg(all(windows, not(debug_assertions)))]
fn attach_parent_console() {
    const ATTACH_PARENT_PROCESS: u32 = u32::MAX;
    #[link(name = "kernel32")]
    extern "system" {
        fn AttachConsole(dw_process_id: u32) -> i32;
    }
    if std::env::args_os().len() > 1 {
        unsafe {
            let _ = AttachConsole(ATTACH_PARENT_PROCESS);
        }
    }
}

fn main() -> anyhow::Result<()> {
    #[cfg(all(windows, not(debug_assertions)))]
    attach_parent_console();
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

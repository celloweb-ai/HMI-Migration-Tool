#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod app;
mod branding;
mod cache;
mod cli;
mod experion_theme;
mod export;
mod ingest;
mod localization;
mod metrics;
mod model;
mod numeric;
mod ocr;
mod preferences;
mod processing;
mod quality;
mod self_test;
mod ui_kit;
mod viewer;
mod worker;

fn main() -> anyhow::Result<()> {
    use clap::Parser;
    let cli = cli::Cli::parse();
    if let Some(directory) = cli.inspect {
        anyhow::ensure!(
            cli.files.len() == 1,
            "Informe um único arquivo para inspeção"
        );
        return quality::inspect(&cli.files[0], cli.page.unwrap_or(1), &directory);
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

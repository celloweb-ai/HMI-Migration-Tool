#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod app;
mod batch_validation;
mod branding;
mod cache;
mod export;
mod ingest;
mod localization;
mod metrics;
mod model;
mod ocr;
mod preferences;
mod processing;
mod validation;
mod viewer;
mod worker;
fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().is_some_and(|a| a == "--batch-check") {
        let dir = std::path::PathBuf::from(
            args.get(1)
                .map(String::as_str)
                .unwrap_or("evidence/batch-check"),
        );
        std::fs::create_dir_all(&dir)?;
        let result = validation::batch_check(&dir).and_then(|()| {
            if let Some(path) = args.get(2) {
                batch_validation::real_pdf(std::path::Path::new(path), &dir)
            } else {
                Ok(())
            }
        });
        if let Err(ref error) = result {
            std::fs::write(dir.join("batch-error.txt"), format!("{error:#}"))?;
        }
        return result;
    }
    if args.first().is_some_and(|a| a == "--quality-check") {
        let source = std::path::PathBuf::from(
            args.get(1)
                .ok_or_else(|| anyhow::anyhow!("Informe o PDF"))?,
        );
        let dir = std::path::PathBuf::from(
            args.get(2)
                .ok_or_else(|| anyhow::anyhow!("Informe a pasta de resultados"))?,
        );
        std::fs::create_dir_all(&dir)?;
        let result = validation::quality_check(&source, &dir);
        if let Err(ref error) = result {
            std::fs::write(dir.join("quality-error.txt"), format!("{error:#}"))?;
        }
        return result;
    }
    if args.first().is_some_and(|a| a == "--benchmark-pdf") {
        let pdf = std::path::PathBuf::from(
            args.get(1)
                .ok_or_else(|| anyhow::anyhow!("Informe o PDF"))?,
        );
        let dir = std::path::PathBuf::from(
            args.get(2)
                .ok_or_else(|| anyhow::anyhow!("Informe a pasta de resultados"))?,
        );
        std::fs::create_dir_all(&dir)?;
        let result = validation::benchmark_pdf(&pdf, &dir);
        if let Err(ref error) = result {
            std::fs::write(dir.join("benchmark-error.txt"), format!("{error:#}"))?;
        }
        return result;
    }
    if args.first().is_some_and(|a| a == "--self-test") {
        let dir = std::path::PathBuf::from(args.get(1).map(String::as_str).unwrap_or("evidence"));
        std::fs::create_dir_all(&dir)?;
        let result = validation::run(&dir);
        if let Err(ref e) = result {
            std::fs::write(dir.join("self-test-error.txt"), format!("{e:#}"))?;
        }
        return result;
    }
    let mut files = vec![];
    let mut screenshot = None;
    let mut step = None;
    let mut session = None;
    let mut ui_smoke = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--ui-smoke" => {
                i += 1;
                ui_smoke = args.get(i).map(std::path::PathBuf::from);
            }
            "--screenshot" => {
                i += 1;
                screenshot = args.get(i).map(Into::into);
            }
            "--step" => {
                i += 1;
                step = args.get(i).and_then(|s| s.parse::<usize>().ok());
            }
            "--session" => {
                i += 1;
                session = args.get(i).map(std::path::PathBuf::from);
            }
            _ => files.push(std::path::PathBuf::from(&args[i])),
        }
        i += 1;
    }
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
        "PI Vision Display Extractor",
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

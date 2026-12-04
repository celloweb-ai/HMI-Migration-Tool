pub const APP_NAME: &str = "HMI Migration Tool";
pub const DEVELOPER: &str = "Marcus Vasconcellos";
pub const LIBRARIES: &[(&str, &str)] = &[
    ("egui / eframe", "0.33.3"),
    ("PDFium / pdfium-render", "7616 / 0.8.37"),
    ("image", "0.25.10"),
    ("imageproc", "0.27.0"),
    ("fast_image_resize", "6.1.0"),
    ("oar-ocr / ONNX Runtime (PP-OCRv5)", "0.11.0 / 1.23.2"),
    ("ocrs / RTen", "0.14.0 / 0.28.0"),
    ("windows-rs / Windows OCR", "0.58.0"),
    ("rust_xlsxwriter", "0.104.0"),
    ("quick-xml", "0.41.0"),
    ("zip", "9.9.0"),
    ("serde", "1.0.229"),
    ("serde_json", "1.0.154"),
    ("rfd", "0.15.4"),
    ("regex", "1.13.2"),
    ("anyhow", "1.0.105"),
];
pub fn icon() -> eframe::egui::IconData {
    let image = image::load_from_memory(include_bytes!("../assets/app-icon.png"))
        .expect("Bundled app icon must decode")
        .to_rgba8();
    eframe::egui::IconData {
        width: image.width(),
        height: image.height(),
        rgba: image.into_raw(),
    }
}

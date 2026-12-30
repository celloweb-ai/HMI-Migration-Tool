use crate::localization::{self, Language};
use eframe::egui::{self, Color32};
use serde::{Deserialize, Serialize};
use std::{
    cell::Cell,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

/// Use the OS configuration directory. Keep the existing LOCALAPPDATA
/// location on Windows so existing projects and preferences remain readable.
pub fn app_data_dir() -> PathBuf {
    fn absolute(key: &str) -> Option<PathBuf> {
        std::env::var_os(key)
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
    }
    #[cfg(target_os = "windows")]
    let root = absolute("LOCALAPPDATA").or_else(|| absolute("APPDATA"));
    #[cfg(target_os = "macos")]
    let root = absolute("HOME").map(|p| p.join("Library/Application Support"));
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    let root = absolute("XDG_CONFIG_HOME").or_else(|| absolute("HOME").map(|p| p.join(".config")));
    root.unwrap_or_else(std::env::temp_dir)
        .join(crate::branding::APP_NAME)
}

/// Generates a process- and thread-unique temporary path alongside `target`.
pub fn unique_temp_path(target: &Path) -> PathBuf {
    let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let mut os = target.as_os_str().to_os_string();
    os.push(format!(".{}.{seq}.tmp", std::process::id()));
    PathBuf::from(os)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Theme {
    #[default]
    #[serde(rename = "light")]
    Light,
    #[serde(rename = "dark")]
    Dark,
}
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Preferences {
    pub language: Language,
    pub theme: Theme,
    pub ram_only_cache: bool,
}
/// Create exclusively. A name collision must never delete the other writer's file.
pub(crate) fn write_new(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)?;
    if let Err(error) = file.write_all(bytes) {
        drop(file);
        let _ = std::fs::remove_file(path);
        return Err(error);
    }
    Ok(())
}

impl Preferences {
    pub fn path() -> PathBuf {
        app_data_dir().join("preferences.json")
    }
    pub fn load(path: &Path) -> anyhow::Result<Self> {
        use std::io::Read;
        const LIMIT: u64 = 16_384;
        let file = match std::fs::File::open(path) {
            Ok(file) => file,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(e) => return Err(e.into()),
        };
        anyhow::ensure!(
            file.metadata()?.len() <= LIMIT,
            "Arquivo de preferências inválido"
        );
        let mut bytes = Vec::new();
        file.take(LIMIT + 1).read_to_end(&mut bytes)?;
        anyhow::ensure!(
            bytes.len() as u64 <= LIMIT,
            "Arquivo de preferências inválido"
        );
        Ok(serde_json::from_slice(&bytes)?)
    }
    pub fn save(&self, path: &Path) -> anyhow::Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let temporary = unique_temp_path(path);
        write_new(&temporary, &serde_json::to_vec_pretty(self)?)?;
        if let Err(e) = std::fs::rename(&temporary, path) {
            let _ = std::fs::remove_file(&temporary);
            return Err(e.into());
        }
        Ok(())
    }
    pub fn apply(&self, ctx: &egui::Context) {
        crate::privacy::configure(self.ram_only_cache);
        localization::set_language(self.language);
        THEME.with(|theme| theme.set(self.theme));
        let colors = palette();
        let mut style = (*ctx.style()).clone();
        style.interaction.show_tooltips_only_when_still = false;
        style.interaction.tooltip_delay = 0.25;
        style.animation_time = 0.12;
        style.visuals = if self.theme == Theme::Dark {
            egui::Visuals::dark()
        } else {
            egui::Visuals::light()
        };
        style.spacing.button_padding = egui::vec2(12., 8.);
        style.spacing.interact_size.y = 32.;
        style.spacing.scroll.bar_width = 10.;
        style.spacing.scroll.handle_min_length = 28.;
        style.visuals.override_text_color = Some(colors.text);
        style.visuals.panel_fill = colors.panel;
        style.visuals.window_fill = colors.panel;
        style.visuals.extreme_bg_color = colors.input_bg;
        style.visuals.faint_bg_color = colors.subtle;
        style.visuals.window_stroke = egui::Stroke::new(0.7_f32, colors.border);
        style.visuals.window_corner_radius = egui::CornerRadius::same(18);
        style.visuals.menu_corner_radius = egui::CornerRadius::same(12);
        style.visuals.window_shadow = egui::epaint::Shadow {
            offset: [6, 9],
            blur: 28,
            spread: 0,
            color: colors.shadow_dark,
        };
        style.visuals.popup_shadow = egui::epaint::Shadow {
            offset: [3, 5],
            blur: 16,
            spread: 0,
            color: colors.shadow_dark,
        };
        style.visuals.selection.bg_fill = colors.active;
        style.visuals.selection.stroke = egui::Stroke::new(1.5_f32, colors.accent);
        let radius = egui::CornerRadius::same(6);
        style.visuals.widgets.noninteractive.corner_radius = radius;
        style.visuals.widgets.noninteractive.bg_fill = colors.panel;
        style.visuals.widgets.noninteractive.bg_stroke = egui::Stroke::new(0.7_f32, colors.border);
        style.visuals.widgets.noninteractive.fg_stroke = egui::Stroke::new(1.0_f32, colors.muted);
        for (widget, fill) in [
            (&mut style.visuals.widgets.inactive, colors.inactive),
            (&mut style.visuals.widgets.hovered, colors.hover),
            (&mut style.visuals.widgets.active, colors.active),
            (&mut style.visuals.widgets.open, colors.active),
        ] {
            widget.bg_fill = fill;
            widget.weak_bg_fill = fill;
            widget.corner_radius = radius;
            widget.bg_stroke = egui::Stroke::new(0.7_f32, colors.border);
            widget.fg_stroke = egui::Stroke::new(1.5_f32, colors.text);
        }
        style.visuals.widgets.hovered.bg_stroke = egui::Stroke::new(1.0_f32, colors.control_edge);
        style.visuals.widgets.active.bg_stroke = egui::Stroke::new(1.2_f32, colors.accent);
        style.visuals.widgets.open.bg_stroke = egui::Stroke::new(1.2_f32, colors.accent);
        let egui_theme = if self.theme == Theme::Dark {
            egui::Theme::Dark
        } else {
            egui::Theme::Light
        };
        ctx.set_style_of(egui_theme, style.clone());
        ctx.set_theme(egui_theme);
        ctx.set_style(style);
        ctx.request_repaint();
    }
}
thread_local! {static THEME:Cell<Theme> = const{Cell::new(Theme::Light)};}
pub struct Palette {
    pub text: Color32,
    pub muted: Color32,
    pub accent: Color32,
    pub accent_alt: Color32,
    pub emerald: Color32,
    pub amber: Color32,
    pub violet: Color32,
    pub header_top: Color32,
    pub panel: Color32,
    pub background: Color32,
    pub canvas: Color32,
    pub border: Color32,
    pub inactive: Color32,
    pub hover: Color32,
    pub active: Color32,
    pub warning: Color32,
    pub danger: Color32,
    pub success: Color32,
    pub input_bg: Color32,
    pub subtle: Color32,
    pub shadow_dark: Color32,
    pub control_edge: Color32,
}
pub fn palette() -> Palette {
    match THEME.with(Cell::get) {
        Theme::Light => Palette {
            text: rgb(39, 54, 74),
            muted: rgb(78, 93, 113),
            accent: rgb(0, 99, 106),
            accent_alt: rgb(66, 83, 174),
            emerald: rgb(0, 104, 72),
            amber: rgb(134, 71, 8),
            violet: rgb(111, 66, 166),
            header_top: rgb(232, 236, 242),
            panel: rgb(232, 236, 242),
            background: rgb(232, 236, 242),
            canvas: rgb(218, 225, 235),
            border: rgb(182, 194, 210),
            inactive: rgb(232, 236, 242),
            hover: rgb(239, 243, 247),
            active: rgb(209, 227, 231),
            warning: rgb(134, 71, 8),
            danger: rgb(174, 44, 65),
            success: rgb(218, 237, 229),
            input_bg: rgb(222, 229, 238),
            subtle: rgb(235, 239, 244),
            shadow_dark: Color32::from_rgba_unmultiplied(157, 174, 197, 175),
            control_edge: rgb(114, 132, 154),
        },
        Theme::Dark => Palette {
            text: rgb(232, 239, 247),
            muted: rgb(173, 189, 208),
            accent: rgb(87, 222, 207),
            accent_alt: rgb(153, 172, 255),
            emerald: rgb(109, 224, 174),
            amber: rgb(245, 197, 119),
            violet: rgb(199, 170, 255),
            header_top: rgb(38, 46, 59),
            panel: rgb(38, 46, 59),
            background: rgb(38, 46, 59),
            canvas: rgb(27, 34, 45),
            border: rgb(73, 87, 107),
            inactive: rgb(38, 46, 59),
            hover: rgb(47, 58, 74),
            active: rgb(34, 65, 73),
            warning: rgb(245, 197, 119),
            danger: rgb(255, 146, 158),
            success: rgb(32, 67, 58),
            input_bg: rgb(30, 38, 50),
            subtle: rgb(40, 49, 63),
            shadow_dark: Color32::from_rgba_unmultiplied(4, 9, 17, 180),
            control_edge: rgb(128, 150, 178),
        },
    }
}
fn rgb(r: u8, g: u8, b: u8) -> Color32 {
    Color32::from_rgb(r, g, b)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preferences_roundtrip_and_corruption_is_reported() {
        let dir = std::env::temp_dir().join(format!("hmi-prefs-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("preferences.json");
        let prefs = Preferences {
            ram_only_cache: false,
            language: Language::English,
            theme: Theme::Dark,
        };
        prefs.save(&path).unwrap();
        assert_eq!(Preferences::load(&path).unwrap(), prefs);
        Preferences::default().save(&path).unwrap();
        assert_eq!(Preferences::load(&path).unwrap(), Preferences::default());
        let legacy: Preferences = serde_json::from_str(r#"{"reduce_motion":true}"#).unwrap();
        assert_eq!(legacy, Preferences::default());
        assert!(!serde_json::to_string(&legacy)
            .unwrap()
            .contains("reduce_motion"));
        std::fs::write(&path, b"not json").unwrap();
        assert!(Preferences::load(&path).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
    #[test]
    fn both_themes_apply_and_text_has_readable_contrast() {
        let ctx = egui::Context::default();
        for theme in [Theme::Light, Theme::Dark] {
            Preferences {
                theme,
                ..Default::default()
            }
            .apply(&ctx);
            let p = palette();
            let contrast = (p.text.r() as i32 - p.panel.r() as i32).abs();
            assert!(contrast > 150);
            assert_eq!(ctx.style().visuals.dark_mode, theme == Theme::Dark);
        }
    }
}

#[test]
fn preferences_refuse_oversized_input_and_never_replace_a_temp_collision() {
    let path = unique_temp_path(&std::env::temp_dir().join("preferences-test"));
    write_new(&path, &vec![b' '; 16385]).unwrap();
    assert_eq!(
        write_new(&path, b"{}").unwrap_err().kind(),
        std::io::ErrorKind::AlreadyExists
    );
    assert!(Preferences::load(&path)
        .unwrap_err()
        .to_string()
        .contains("inválido"));
    assert_eq!(std::fs::metadata(&path).unwrap().len(), 16385);
    std::fs::remove_file(path).unwrap();
}

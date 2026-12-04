use crate::localization::{self, Language};
use eframe::egui::{self, Color32};
use serde::{Deserialize, Serialize};
use std::{
    cell::Cell,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

/// Returns the per-user application data directory under `%LOCALAPPDATA%` (or temp dir fallback).
pub fn app_data_dir() -> PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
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
}
impl Preferences {
    pub fn path() -> PathBuf {
        app_data_dir().join("preferences.json")
    }
    pub fn load(path: &Path) -> anyhow::Result<Self> {
        if !path.exists() {
            // Import the previous app's preferences without overwriting the old file.
            if path == Self::path() {
                if let Some(base) = path.parent().and_then(Path::parent) {
                    for prev in ["HMI MIgration Tool", "PI Vision Display Extractor"] {
                        let legacy = base.join(prev).join("preferences.json");
                        if legacy.is_file() {
                            return Self::load(&legacy);
                        }
                    }
                }
            }
            return Ok(Self::default());
        }
        if path.metadata()?.len() > 16384 {
            anyhow::bail!("Arquivo de preferências inválido");
        }
        Ok(serde_json::from_slice(&std::fs::read(path)?)?)
    }
    pub fn save(&self, path: &Path) -> anyhow::Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let temporary = unique_temp_path(path);
        let result = (|| -> anyhow::Result<()> {
            std::fs::write(&temporary, serde_json::to_vec_pretty(self)?)?;
            std::fs::rename(&temporary, path)?;
            Ok(())
        })();
        if result.is_err() {
            let _ = std::fs::remove_file(&temporary);
        }
        result
    }
    pub fn apply(&self, ctx: &egui::Context) {
        localization::set_language(self.language);
        THEME.with(|theme| theme.set(self.theme));
        let colors = palette();
        let mut style = (*ctx.style()).clone();
        style.visuals = if self.theme == Theme::Dark {
            egui::Visuals::dark()
        } else {
            egui::Visuals::light()
        };
        style.visuals.override_text_color = Some(colors.text);
        style.visuals.panel_fill = colors.panel;
        style.visuals.window_fill = colors.panel;
        style.visuals.extreme_bg_color = colors.input_bg;
        style.visuals.window_stroke = egui::Stroke::new(1.0_f32, colors.border);
        style.visuals.window_corner_radius = egui::CornerRadius::same(12);
        style.visuals.menu_corner_radius = egui::CornerRadius::same(8);
        style.visuals.selection.bg_fill = if self.theme == Theme::Dark {
            Color32::from_rgb(13, 112, 119)
        } else {
            Color32::from_rgb(194, 229, 226)
        };
        style.visuals.selection.stroke = egui::Stroke::new(1.0_f32, colors.text);
        let radius = egui::CornerRadius::same(6);
        style.visuals.widgets.noninteractive.corner_radius = radius;
        style.visuals.widgets.noninteractive.bg_stroke = egui::Stroke::new(1.0_f32, colors.border);
        style.visuals.widgets.inactive.bg_fill = colors.inactive;
        style.visuals.widgets.inactive.weak_bg_fill = colors.inactive;
        style.visuals.widgets.inactive.corner_radius = radius;
        style.visuals.widgets.inactive.bg_stroke = egui::Stroke::new(1.0_f32, colors.border);
        style.visuals.widgets.hovered.bg_fill = colors.hover;
        style.visuals.widgets.hovered.weak_bg_fill = colors.hover;
        style.visuals.widgets.hovered.corner_radius = radius;
        style.visuals.widgets.hovered.bg_stroke = egui::Stroke::new(1.0_f32, colors.accent);
        style.visuals.widgets.active.bg_fill = colors.active;
        style.visuals.widgets.active.weak_bg_fill = colors.active;
        style.visuals.widgets.active.corner_radius = radius;
        style.visuals.widgets.active.bg_stroke = egui::Stroke::new(1.5_f32, colors.accent);
        style.visuals.widgets.open.corner_radius = radius;
        style.visuals.widgets.open.bg_stroke = egui::Stroke::new(1.0_f32, colors.accent);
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
}
pub fn palette() -> Palette {
    match THEME.with(Cell::get) {
        Theme::Light => Palette {
            text: rgb(18, 40, 48),
            muted: rgb(88, 108, 120),
            accent: rgb(11, 127, 138),
            accent_alt: rgb(59, 91, 219),
            emerald: rgb(14, 159, 110),
            amber: rgb(217, 119, 6),
            violet: rgb(124, 58, 237),
            header_top: rgb(14, 38, 49),
            panel: Color32::WHITE,
            background: rgb(242, 246, 250),
            canvas: rgb(230, 237, 243),
            border: rgb(206, 219, 229),
            inactive: rgb(238, 244, 248),
            hover: rgb(210, 237, 239),
            active: rgb(186, 226, 229),
            warning: rgb(180, 83, 9),
            danger: rgb(205, 50, 50),
            success: rgb(222, 247, 236),
            input_bg: rgb(252, 253, 255),
            subtle: rgb(235, 242, 247),
        },
        Theme::Dark => Palette {
            text: rgb(232, 241, 246),
            muted: rgb(155, 178, 194),
            accent: rgb(56, 217, 200),
            accent_alt: rgb(116, 143, 252),
            emerald: rgb(52, 211, 153),
            amber: rgb(251, 191, 36),
            violet: rgb(167, 139, 250),
            header_top: rgb(12, 24, 34),
            panel: rgb(22, 34, 50),
            background: rgb(14, 22, 33),
            canvas: rgb(29, 43, 61),
            border: rgb(55, 76, 98),
            inactive: rgb(31, 47, 66),
            hover: rgb(38, 72, 86),
            active: rgb(26, 92, 102),
            warning: rgb(251, 191, 36),
            danger: rgb(248, 113, 113),
            success: rgb(20, 64, 54),
            input_bg: rgb(17, 27, 40),
            subtle: rgb(27, 41, 59),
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
            language: Language::English,
            theme: Theme::Dark,
        };
        prefs.save(&path).unwrap();
        assert_eq!(Preferences::load(&path).unwrap(), prefs);
        Preferences::default().save(&path).unwrap();
        assert_eq!(Preferences::load(&path).unwrap(), Preferences::default());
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

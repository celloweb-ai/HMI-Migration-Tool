use crate::localization::{self, Language};
use eframe::egui::{self, Color32};
use serde::{Deserialize, Serialize};
use std::{
    cell::Cell,
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Theme {
    #[default]
    #[serde(rename = "light")]
    Light,
    #[serde(rename = "dark")]
    Dark,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Preferences {
    pub language: Language,
    pub theme: Theme,
}
impl Preferences {
    pub fn path() -> PathBuf {
        std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir)
            .join("PI Vision Display Extractor/preferences.json")
    }
    pub fn load(path: &Path) -> anyhow::Result<Self> {
        if !path.exists() {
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
        let temporary = path.with_extension(format!("{}.tmp", std::process::id()));
        std::fs::write(&temporary, serde_json::to_vec_pretty(self)?)?;
        std::fs::rename(temporary, path)?;
        Ok(())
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
        style.visuals.selection.bg_fill = if self.theme == Theme::Dark {
            Color32::from_rgb(13, 112, 119)
        } else {
            Color32::from_rgb(194, 229, 226)
        };
        style.visuals.selection.stroke = egui::Stroke::new(1.0_f32, colors.text);
        style.visuals.widgets.inactive.bg_fill = colors.inactive;
        style.visuals.widgets.inactive.weak_bg_fill = colors.inactive;
        style.visuals.widgets.hovered.bg_fill = colors.hover;
        style.visuals.widgets.hovered.weak_bg_fill = colors.hover;
        style.visuals.widgets.active.bg_fill = colors.active;
        style.visuals.widgets.active.weak_bg_fill = colors.active;
        ctx.set_theme(if self.theme == Theme::Dark {
            egui::Theme::Dark
        } else {
            egui::Theme::Light
        });
        ctx.set_style(style);
        ctx.request_repaint();
    }
}
thread_local! {static THEME:Cell<Theme> = const{Cell::new(Theme::Light)};}
pub struct Palette {
    pub text: Color32,
    pub muted: Color32,
    pub accent: Color32,
    pub panel: Color32,
    pub background: Color32,
    pub canvas: Color32,
    pub border: Color32,
    pub inactive: Color32,
    pub hover: Color32,
    pub active: Color32,
    pub warning: Color32,
    pub success: Color32,
}
pub fn palette() -> Palette {
    match THEME.with(Cell::get) {
        Theme::Light => Palette {
            text: rgb(22, 45, 51),
            muted: rgb(93, 114, 120),
            accent: rgb(13, 112, 119),
            panel: Color32::WHITE,
            background: rgb(245, 248, 248),
            canvas: rgb(232, 238, 239),
            border: rgb(213, 225, 227),
            inactive: rgb(241, 246, 246),
            hover: rgb(217, 239, 238),
            active: rgb(194, 229, 226),
            warning: rgb(170, 83, 22),
            success: rgb(226, 245, 237),
        },
        Theme::Dark => Palette {
            text: rgb(229, 238, 241),
            muted: rgb(159, 180, 190),
            accent: rgb(103, 218, 204),
            panel: rgb(28, 39, 49),
            background: rgb(17, 25, 33),
            canvas: rgb(35, 48, 60),
            border: rgb(62, 81, 94),
            inactive: rgb(36, 51, 64),
            hover: rgb(45, 76, 83),
            active: rgb(35, 95, 99),
            warning: rgb(246, 186, 113),
            success: rgb(24, 62, 53),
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
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join(format!("evidence/preferences-{}.json", std::process::id()));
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

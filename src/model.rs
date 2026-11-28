use anyhow::{bail, Result};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeSet, path::PathBuf};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Source {
    Image(PathBuf),
    Pdf { path: PathBuf, page: u16 },
    Docx { path: PathBuf, member: String },
}
impl Source {
    pub fn path(&self) -> &PathBuf {
        match self {
            Self::Image(p) => p,
            Self::Pdf { path, .. } | Self::Docx { path, .. } => path,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct BoxN {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}
impl Default for BoxN {
    fn default() -> Self {
        Self {
            x: 0.,
            y: 0.,
            w: 1.,
            h: 1.,
        }
    }
}
impl BoxN {
    pub fn valid(self) -> bool {
        [self.x, self.y, self.w, self.h]
            .iter()
            .all(|v| v.is_finite())
            && self.x >= 0.
            && self.y >= 0.
            && self.w >= 0.005
            && self.h >= 0.005
            && self.x + self.w <= 1.001
            && self.y + self.h <= 1.001
    }
    pub fn contains(self, x: f32, y: f32) -> bool {
        x >= self.x && x <= self.x + self.w && y >= self.y && y <= self.y + self.h
    }
    pub fn local(self, parent: Self) -> Self {
        Self {
            x: (self.x - parent.x) / parent.w,
            y: (self.y - parent.y) / parent.h,
            w: self.w / parent.w,
            h: self.h / parent.h,
        }
    }
    pub fn global(self, parent: Self) -> Self {
        Self {
            x: parent.x + self.x * parent.w,
            y: parent.y + self.y * parent.h,
            w: self.w * parent.w,
            h: self.h * parent.h,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Kind {
    Label,
    Tag,
    Value,
    Unit,
    Protect,
}
impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Self::Label => "Rótulo",
            Self::Tag => "Tag",
            Self::Value => "Remover",
            Self::Unit => "Unidade",
            Self::Protect => "Proteger",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Region {
    #[serde(default)]
    pub manual: bool,
    #[serde(default = "remove_default")]
    pub remove: bool,
    pub text: String,
    pub rect: BoxN,
    pub kind: Kind,
}
fn remove_default() -> bool {
    true
}
impl Region {
    pub fn numeric_value(&self) -> bool {
        self.kind == Kind::Value && self.text.chars().any(|c| c.is_ascii_digit())
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Page {
    pub id: usize,
    pub label: String,
    pub source: Source,
    pub selected: bool,
    pub crop: BoxN,
    pub regions: Vec<Region>,
    pub analyzed: bool,
    pub angle: f32,
    pub warnings: Vec<String>,
}
impl Page {
    pub fn new(id: usize, label: String, source: Source) -> Self {
        Self {
            id,
            label,
            source,
            selected: true,
            crop: BoxN::default(),
            regions: vec![],
            analyzed: false,
            angle: 0.,
            warnings: vec![],
        }
    }
    pub fn set_crop(&mut self, crop: BoxN) {
        if crop.valid() && self.crop != crop {
            self.crop = crop;
            self.regions.retain(|region| region.manual);
            self.analyzed = false;
            self.angle = 0.;
        }
    }
    /// Keep explicit user decisions when recognition is run again or on export.
    pub fn replace_ocr_regions(&mut self, mut detected: Vec<Region>) {
        let manual: Vec<_> = self.regions.iter().filter(|r| r.manual).cloned().collect();
        detected.retain(|r| {
            !manual.iter().any(|m| {
                m.rect
                    .contains(r.rect.x + r.rect.w / 2., r.rect.y + r.rect.h / 2.)
                    && (m.kind != Kind::Value || !m.text.is_empty())
            })
        });
        detected.extend(manual);
        self.regions = detected;
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum OutputFormat {
    #[default]
    Jpeg,
    Png,
    Both,
}
impl OutputFormat {
    pub fn jpeg(self) -> bool {
        self != Self::Png
    }
    pub fn png(self) -> bool {
        self != Self::Jpeg
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::Jpeg => "JPG compacto",
            Self::Png => "PNG sem perdas",
            Self::Both => "JPG + PNG sem perdas",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub background: Option<[u8; 3]>,
    pub keep_units: bool,
    pub contrast: bool,
    pub denoise: bool,
    pub deskew: bool,
    pub sharpness: bool,
    pub detail: u8,
    pub pdf_supersampling: bool,
    pub output_format: OutputFormat,
    pub resolution: usize,
    pub quality: u8,
    pub txt: bool,
    pub xlsx: bool,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            background: Some([217, 217, 217]),
            keep_units: true,
            contrast: true,
            denoise: false,
            deskew: true,
            sharpness: true,
            detail: 40,
            pdf_supersampling: true,
            output_format: OutputFormat::Jpeg,
            resolution: 0,
            quality: 95,
            txt: true,
            xlsx: true,
        }
    }
}
impl Settings {
    pub fn size(&self) -> (u32, u32) {
        match self.resolution {
            1 => (2560, 1440),
            2 => (3840, 2160),
            _ => (1920, 1080),
        }
    }
}

pub fn parse_range(text: &str, count: usize) -> Result<BTreeSet<usize>> {
    let mut out = BTreeSet::new();
    if text.trim().is_empty() {
        return Ok(out);
    }
    for token in text.split(',') {
        let parts: Vec<_> = token.trim().split('-').collect();
        let a: usize = parts[0]
            .trim()
            .parse()
            .map_err(|_| anyhow::anyhow!("Intervalo inválido: {token}"))?;
        let b = if parts.len() == 1 {
            a
        } else if parts.len() == 2 {
            parts[1].trim().parse()?
        } else {
            bail!("Intervalo inválido: {token}")
        };
        if a == 0 || b < a || b > count {
            bail!("Use números de 1 a {count}, em ordem crescente em cada intervalo.");
        }
        out.extend((a - 1)..b);
    }
    Ok(out)
}
pub fn range_text(pages: &[Page]) -> String {
    let ids: Vec<_> = pages
        .iter()
        .enumerate()
        .filter(|(_, p)| p.selected)
        .map(|(i, _)| i + 1)
        .collect();
    let mut parts = vec![];
    let mut i = 0;
    while i < ids.len() {
        let start = ids[i];
        let mut end = start;
        i += 1;
        while i < ids.len() && ids[i] == end + 1 {
            end = ids[i];
            i += 1;
        }
        parts.push(if start == end {
            start.to_string()
        } else {
            format!("{start}-{end}")
        });
    }
    parts.join(", ")
}
pub fn selected_pages(pages: &[Page]) -> Vec<Page> {
    pages.iter().filter(|p| p.selected).cloned().collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn value_choices_survive_session_crop_and_repeated_ocr() {
        let old = serde_json::json!({"text":"14.85","kind":"Value","rect":{"x":0.4,"y":0.4,"w":0.1,"h":0.05}});
        let mut selected: Region = serde_json::from_value(old).unwrap();
        assert!(selected.remove);
        assert!(!selected.manual);
        assert!(selected.numeric_value());
        let detected = selected.clone();
        selected.remove = false;
        selected.manual = true;
        let mut page = Page::new(0, "source".into(), Source::Image("source.jpg".into()));
        page.regions = vec![selected];
        let saved = serde_json::to_vec(&page).unwrap();
        let mut page: Page = serde_json::from_slice(&saved).unwrap();
        for _ in 0..2 {
            page.replace_ocr_regions(vec![detected.clone()]);
            assert_eq!(page.regions.len(), 1);
            assert!(!page.regions[0].remove);
        }
        page.set_crop(BoxN {
            x: 0.2,
            y: 0.2,
            w: 0.6,
            h: 0.6,
        });
        assert_eq!(page.regions.len(), 1);
        assert_eq!(page.regions[0].rect, detected.rect);
        assert!(!page.regions[0].remove);
        let mut state = detected.clone();
        state.text = "RUNNING".into();
        assert!(!state.numeric_value());
        state.text = "PT-201A".into();
        state.kind = Kind::Tag;
        assert!(!state.numeric_value());
    }
    #[test]
    fn old_sessions_receive_quality_defaults_without_changing_existing_values() {
        let old = serde_json::json!({"background":[217,217,217],"keep_units":true,"contrast":true,"denoise":false,"deskew":true,"sharpness":true,"resolution":0,"quality":94,"txt":true,"xlsx":true});
        let restored: Settings = serde_json::from_value(old).unwrap();
        assert_eq!(restored.quality, 94);
        assert_eq!(restored.detail, 40);
        assert!(restored.pdf_supersampling);
        assert_eq!(restored.output_format, OutputFormat::Jpeg);
    }
    #[test]
    fn ranges_are_bounded_and_deduplicated() {
        assert_eq!(
            parse_range("1, 3-5, 3", 5)
                .unwrap()
                .into_iter()
                .collect::<Vec<_>>(),
            vec![0, 2, 3, 4]
        );
        for bad in ["0", "6", "4-2", "1-2-3", "1,", "999999999999999999999"] {
            assert!(parse_range(bad, 5).is_err(), "{bad}");
        }
    }
    #[test]
    fn normalized_coordinates_roundtrip() {
        let p = BoxN {
            x: 0.1,
            y: 0.2,
            w: 0.7,
            h: 0.5,
        };
        let r = BoxN {
            x: 0.2,
            y: 0.4,
            w: 0.2,
            h: 0.1,
        };
        let q = r.local(p).global(p);
        assert!((q.x - r.x).abs() < 1e-6);
        assert!((q.h - r.h).abs() < 1e-6);
        assert!(!BoxN { x: f32::NAN, ..p }.valid());
    }
}

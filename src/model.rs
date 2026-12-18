mod resolution;
mod source_path;
mod source_revision;
use anyhow::{bail, Result};
pub use resolution::OutputResolution;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeSet, path::PathBuf, time::SystemTime};

pub const PIPELINE_VERSION: u32 = 15;

/// Binds saved OCR to the on-disk revision of its source, independently of crop/settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct SourceVersion {
    length: u64,
    modified: Option<SystemTime>,
    #[serde(default)]
    sha256: Option<[u8; 32]>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct DocxTransform {
    pub crop: [i32; 4],
    pub rotation: i32,
    pub flip_horizontal: bool,
    pub flip_vertical: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Source {
    Image(#[serde(serialize_with = "source_path::serialize")] PathBuf),
    Pdf {
        #[serde(serialize_with = "source_path::serialize")]
        path: PathBuf,
        page: u16,
    },
    Docx {
        #[serde(serialize_with = "source_path::serialize")]
        path: PathBuf,
        member: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        occurrence: Option<usize>,
        #[serde(default)]
        transform: DocxTransform,
    },
}
impl Source {
    pub fn version(&self) -> std::io::Result<SourceVersion> {
        source_revision::read(self.path())
    }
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
            && self.w >= 0.00001
            && self.h >= 0.00001
            && self.x + self.w <= 1.001
            && self.y + self.h <= 1.001
    }
    pub fn contains(self, x: f32, y: f32) -> bool {
        x >= self.x && x <= self.x + self.w && y >= self.y && y <= self.y + self.h
    }
    pub fn contains_center(self, other: Self) -> bool {
        self.contains(other.x + other.w * 0.5, other.y + other.h * 0.5)
    }
    pub fn iou(self, other: Self) -> f32 {
        let ix0 = self.x.max(other.x);
        let iy0 = self.y.max(other.y);
        let ix1 = (self.x + self.w).min(other.x + other.w);
        let iy1 = (self.y + self.h).min(other.y + other.h);
        let iw = (ix1 - ix0).max(0.);
        let ih = (iy1 - iy0).max(0.);
        let inter = iw * ih;
        if inter <= 0. {
            return 0.;
        }
        let union = self.w * self.h + other.w * other.h - inter;
        if union <= 0. {
            0.
        } else {
            inter / union
        }
    }
    pub fn local(self, parent: Self) -> Self {
        let pw = parent.w.max(1e-6);
        let ph = parent.h.max(1e-6);
        Self {
            x: (self.x - parent.x) / pw,
            y: (self.y - parent.y) / ph,
            w: self.w / pw,
            h: self.h / ph,
        }
    }
    /// Visible portion of a global box, expressed in coordinates of a cropped display.
    pub fn clipped_local(self, parent: Self) -> Option<Self> {
        if !self.valid() || !parent.valid() {
            return None;
        }
        let x = self.x.max(parent.x);
        let y = self.y.max(parent.y);
        let visible = Self {
            x,
            y,
            w: (self.x + self.w).min(parent.x + parent.w) - x,
            h: (self.y + self.h).min(parent.y + parent.h) - y,
        };
        let local = visible.local(parent);
        local.valid().then_some(local)
    }
    pub fn global(self, parent: Self) -> Self {
        Self {
            x: parent.x + self.x * parent.w,
            y: parent.y + self.y * parent.h,
            w: self.w * parent.w,
            h: self.h * parent.h,
        }
    }
    /// Converts normalized coordinates into bounded pixel bounds `(x0, y0, x1, y1)`.
    pub fn to_pixel_rect(self, width: u32, height: u32) -> (u32, u32, u32, u32) {
        if width == 0 || height == 0 {
            return (0, 0, 0, 0);
        }
        let wf = width as f32;
        let hf = height as f32;
        let x0 = (self.x * wf).floor().clamp(0., wf.saturating_sub_pixel()) as u32;
        let y0 = (self.y * hf).floor().clamp(0., hf.saturating_sub_pixel()) as u32;
        let x1 = ((self.x + self.w) * wf).ceil().clamp((x0 + 1) as f32, wf) as u32;
        let y1 = ((self.y + self.h) * hf).ceil().clamp((y0 + 1) as f32, hf) as u32;
        (x0, y0, x1, y1)
    }
}

trait SubOnePixel {
    fn saturating_sub_pixel(self) -> Self;
}
impl SubOnePixel for f32 {
    fn saturating_sub_pixel(self) -> Self {
        (self - 1.0).max(0.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Kind {
    Label,
    Tag,
    Value,
    Unit,
    Status,
    Alarm,
    Interlock,
    Protect,
}
impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Self::Label => "Rótulo",
            Self::Tag => "Tag",
            Self::Value => "Valor",
            Self::Unit => "Unidade",
            Self::Status => "Status",
            Self::Alarm => "Limite / Alarme",
            Self::Interlock => "Interlock / Selo",
            Self::Protect => "Proteger",
        }
    }
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Region {
    #[serde(default = "new_region_id", deserialize_with = "read_region_id")]
    pub uid: u64,
    #[serde(default)]
    pub removal_requested: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub review_choice: Option<ReviewChoice>,
    #[serde(default)]
    pub manual: bool,
    #[serde(default = "remove_default")]
    pub remove: bool,
    #[serde(default)]
    pub numeric_only: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub number_bbox: Option<BoxN>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confidence: Option<f32>,
    /// Independent cropped recognition or native PDF character geometry.
    #[serde(default, alias = "engines_agreed")]
    pub independently_confirmed: bool,
    pub text: String,
    pub rect: BoxN,
    pub kind: Kind,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum ReviewChoice {
    Keep,
    Remove,
    Pending,
}
static NEXT_REGION_ID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
pub fn new_region_id() -> u64 {
    NEXT_REGION_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}
fn read_region_id<'de, D: serde::Deserializer<'de>>(d: D) -> Result<u64, D::Error> {
    let id = u64::deserialize(d)?;
    if id == 0 || id >= u64::MAX - 1 {
        return Err(serde::de::Error::custom("Identidade de região inválida"));
    }
    NEXT_REGION_ID.fetch_max(id + 1, std::sync::atomic::Ordering::Relaxed);
    Ok(id)
}
fn remove_default() -> bool {
    true
}
impl Region {
    pub fn choose(&mut self, choice: ReviewChoice) {
        self.removal_requested = match choice {
            ReviewChoice::Remove => true,
            ReviewChoice::Keep => false,
            ReviewChoice::Pending => self.removal_requested || self.remove,
        };
        self.review_choice = Some(choice);
        self.remove = choice == ReviewChoice::Remove;
        self.manual = true;
    }
    pub fn revision(&self) -> String {
        use sha2::{Digest, Sha256};
        format!(
            "{:x}",
            Sha256::digest(serde_json::to_vec(self).expect("region serialization"))
        )
    }
    pub fn numeric_value(&self) -> bool {
        self.kind == Kind::Value && crate::numeric::parse_numeric_reading(&self.text).is_some()
    }
    pub fn effective_numeric_rect(&self) -> BoxN {
        self.number_bbox
            .filter(|b| b.valid() && (self.rect.contains_center(*b) || b.iou(self.rect) >= 0.35))
            .map(|b| {
                let x = b.x.max(self.rect.x);
                let y = b.y.max(self.rect.y);
                BoxN {
                    x,
                    y,
                    w: (b.x + b.w).min(self.rect.x + self.rect.w) - x,
                    h: (b.y + b.h).min(self.rect.y + self.rect.h) - y,
                }
            })
            .filter(|b| b.valid())
            .unwrap_or(self.rect)
    }
    pub fn authorized_for_removal(&self) -> bool {
        self.kind == Kind::Value
            && self.remove
            && self.numeric_only
            && crate::numeric::parse_numeric_reading(&self.text).is_some()
    }
    pub fn blocks_export(&self) -> bool {
        self.kind == Kind::Value && self.remove && !self.authorized_for_removal()
    }
    pub fn refresh_numeric_confirmation(&mut self) {
        if self.kind == Kind::Value && crate::numeric::is_standalone_numeric(&self.text) {
            self.numeric_only = true;
            let keep = self.number_bbox.filter(|nb| {
                nb.valid() && (self.rect.contains_center(*nb) || nb.iou(self.rect) >= 0.35)
            });
            if keep.is_none() {
                self.number_bbox = Some(self.rect);
            }
        } else {
            self.numeric_only = false;
            self.number_bbox = None;
        }
    }
}

fn matches_manual_value(region: &Region, area: BoxN) -> bool {
    region.kind == Kind::Value
        && region.numeric_only
        && (area.contains_center(region.rect)
            || area.iou(region.rect) >= 0.35
            || region.rect.contains_center(area))
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CropApproval {
    crop: BoxN,
    source_version: SourceVersion,
    manual_angle: Option<f32>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Page {
    pub id: usize,
    pub label: String,
    pub source: Source,
    pub selected: bool,
    pub crop: BoxN,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub crop_approval: Option<CropApproval>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub readout_links: Vec<crate::review::ReadoutLink>,
    pub regions: Vec<Region>,
    pub analyzed: bool,
    #[serde(default)]
    pub pipeline_version: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub analysis_source_version: Option<SourceVersion>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub analysis_crop: Option<BoxN>,
    pub angle: f32,
    #[serde(default)]
    pub manual_angle: bool,
    pub warnings: Vec<String>,
}
impl Page {
    pub fn new(id: usize, label: String, source: Source) -> Self {
        let source_version = source.version().ok();
        Self {
            id,
            label,
            source,
            selected: false,
            crop: BoxN::default(),
            crop_approval: None,
            readout_links: Vec::new(),
            regions: vec![],
            analyzed: false,
            pipeline_version: PIPELINE_VERSION,
            analysis_source_version: source_version,
            analysis_crop: None,
            angle: 0.,
            manual_angle: false,
            warnings: vec![],
        }
    }
    pub fn crop_confirmed(&self) -> bool {
        self.crop_approval.as_ref().is_some_and(|approval| {
            self.crop == approval.crop
                && self.source.version().ok() == Some(approval.source_version)
                && self.manual_angle.then_some(self.angle) == approval.manual_angle
        })
    }
    pub fn confirm_crop(&mut self) -> bool {
        let Ok(source_version) = self.source.version() else {
            return false;
        };
        if !self.crop.valid() {
            return false;
        }
        self.crop_approval = Some(CropApproval {
            crop: self.crop,
            source_version,
            manual_angle: self.manual_angle.then_some(self.angle),
        });
        true
    }
    pub fn normalize_loaded_session(&mut self) {
        let mut ids = std::collections::HashSet::new();
        for region in &mut self.regions {
            if self.pipeline_version < 15
                && region.manual
                && region.kind == Kind::Value
                && !region.numeric_only
                && region.review_choice == Some(ReviewChoice::Pending)
            {
                region.removal_requested = true;
            }
            if !ids.insert(region.uid) {
                region.uid = new_region_id();
                ids.insert(region.uid);
            }
            if let Some(choice) = region.review_choice {
                region.choose(choice);
            }
        }
        if self.analysis_source_version.is_none() && self.angle.is_finite() && self.angle != 0. {
            self.manual_angle = true;
        }
        if self.pipeline_version != PIPELINE_VERSION {
            self.analyzed = false;
            let notice =
                "Sessão de versão anterior: execute o OCR novamente para validar os limites numéricos.";
            if !self.warnings.iter().any(|w| w == notice) {
                self.warnings.push(notice.into());
            }
        } else if self.analyzed && self.analysis_source_version.is_none() {
            self.analyzed = false;
            self.warnings.push(
                "Sessão sem identificação da origem analisada: o OCR será validado novamente."
                    .into(),
            );
        }
    }
    pub fn needs_ocr(&self) -> bool {
        !self.analyzed
            || self.analysis_crop.is_some_and(|crop| crop != self.crop)
            || self.pipeline_version != PIPELINE_VERSION
            || self
                .source
                .version()
                .is_ok_and(|current| self.analysis_source_version != Some(current))
    }

    /// Reapply a keep/remove decision to newly recognized values instead of retaining
    /// a stale manually selected number from a replaced source document.
    pub fn prepare_changed_source(&mut self, current: SourceVersion) -> bool {
        let changed = self
            .analysis_source_version
            .map_or(!self.regions.is_empty(), |old| old != current);
        if changed {
            self.readout_links.clear();
            for region in &mut self.regions {
                if region.manual && region.kind == Kind::Value {
                    region.text.clear();
                    region.number_bbox = None;
                    region.numeric_only = false;
                    region.independently_confirmed = false;
                    region.confidence = None;
                }
            }
        }
        changed
    }
    pub fn apply_ocr_result(
        &mut self,
        regions: Vec<Region>,
        detected_angle: f32,
        source_version: SourceVersion,
    ) {
        let changed_source = self.prepare_changed_source(source_version);
        self.replace_ocr_regions(regions);
        if !self.manual_angle || !self.angle.is_finite() {
            self.angle = if detected_angle.is_finite() {
                detected_angle.clamp(-5., 5.)
            } else {
                0.
            };
        }
        self.analyzed = true;
        self.analysis_source_version = Some(source_version);
        self.analysis_crop = Some(self.crop);
        self.warnings.clear();
        if changed_source {
            self.warnings.push(
                "Origem revalidada: confira recortes e decisões manuais após atualizar o OCR."
                    .into(),
            );
        }
        if self.regions.is_empty() {
            self.warnings
                .push("OCR não encontrou texto; revise as áreas manualmente.".into());
        }
    }
    /// Marks the OCR numeric regions under `rect` for removal WITHOUT creating a placeholder
    /// region when nothing matches (the caller decides how to handle the miss).
    pub fn match_manual_value_area(&mut self, rect: BoxN, remove: bool) -> usize {
        let mut matched = 0usize;
        for region in &mut self.regions {
            if matches_manual_value(region, rect) {
                region.remove = remove;
                region.manual = true;
                matched += 1;
            }
        }
        matched
    }
    pub fn set_crop(&mut self, crop: BoxN) {
        if crop.valid() && self.crop != crop {
            self.readout_links.clear();
            self.crop = crop;
            self.regions.retain(|region| region.manual);
            self.analyzed = false;
            self.angle = 0.;
            self.manual_angle = false;
        }
    }
    /// Keep explicit user decisions and resolve legacy/generic manual value masks into OCR numbers.
    pub fn replace_ocr_regions(&mut self, mut detected: Vec<Region>) {
        let manual: Vec<_> = self.regions.iter().filter(|r| r.manual).cloned().collect();
        // Preserve the worker's identities when delivering the same recognition to
        // the UI, but never collide with an unrelated manual/cache occurrence.
        let mut used: std::collections::HashSet<_> = manual.iter().map(|r| r.uid).collect();
        for r in &mut detected {
            if !used.insert(r.uid) {
                r.uid = new_region_id();
                used.insert(r.uid);
            }
        }
        let mut unresolved_manual = Vec::new();
        let mut keep_manual = Vec::new();
        for m in manual {
            if m.kind == Kind::Value && !m.numeric_only {
                let matches: Vec<_> = detected
                    .iter()
                    .enumerate()
                    .filter(|(_, r)| matches_manual_value(r, m.rect))
                    .map(|(i, _)| i)
                    .collect();
                let resolved_any = matches.len() == 1;
                if let [index] = matches.as_slice() {
                    let r = &mut detected[*index];
                    r.uid = m.uid;
                    r.removal_requested = m.removal_requested;
                    r.remove = m.remove;
                    r.manual = true;
                    r.review_choice = m.review_choice;
                }
                if !resolved_any {
                    let mut pending = m;
                    pending.choose(ReviewChoice::Pending);
                    unresolved_manual.push(pending);
                }
            } else {
                keep_manual.push(m);
            }
        }
        detected.retain(|r| {
            !keep_manual.iter().any(|m| {
                m.rect
                    .contains(r.rect.x + r.rect.w / 2., r.rect.y + r.rect.h / 2.)
                    && (m.kind != Kind::Value || !m.text.is_empty())
            })
        });
        detected.extend(keep_manual);
        detected.extend(unresolved_manual);
        self.regions = detected;
        self.pipeline_version = PIPELINE_VERSION;
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum OutputFormat {
    #[default]
    #[serde(alias = "Both")]
    Png,
    Jpeg,
}
impl OutputFormat {
    pub fn jpeg(self) -> bool {
        self == Self::Jpeg
    }
    pub fn png(self) -> bool {
        self == Self::Png
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::Jpeg => "JPG",
            Self::Png => "PNG sem perdas",
        }
    }
}

fn yes() -> bool {
    true
}

/// Persist only the preference. Legacy Auto and ForceOn both mean enabled.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum OnnxSegMode {
    #[default]
    ForceOn,
    Off,
}
impl Serialize for OnnxSegMode {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_bool(*self != Self::Off)
    }
}
impl<'de> Deserialize<'de> for OnnxSegMode {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Stored {
            Enabled(bool),
            Legacy(String),
        }
        match Stored::deserialize(d)? {
            Stored::Enabled(true) => Ok(Self::ForceOn),
            Stored::Enabled(false) => Ok(Self::Off),
            Stored::Legacy(name) if name == "Auto" || name == "ForceOn" => Ok(Self::ForceOn),
            Stored::Legacy(name) if name == "Off" => Ok(Self::Off),
            _ => Err(serde::de::Error::custom(
                "Preferência de segmentação desconhecida",
            )),
        }
    }
}
fn default_onnx_seg_threshold() -> f32 {
    crate::hmi_seg::MIN_CONFIDENCE
}
fn fixed_seg_threshold<'de, D: serde::Deserializer<'de>>(d: D) -> Result<f32, D::Error> {
    let _legacy = f32::deserialize(d)?;
    Ok(default_onnx_seg_threshold())
}
fn fixed_quality<'de, D: serde::Deserializer<'de>>(d: D) -> Result<u8, D::Error> {
    let _legacy = u8::deserialize(d)?;
    Ok(95)
}

fn default_denoise_strength() -> u8 {
    35
}

fn default_unsharp_radius() -> f32 {
    1.1
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ValuePlaceholder {
    #[default]
    Off,
    Outline,
    Filled,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    #[serde(default)]
    pub onnx_seg_mode: OnnxSegMode,
    #[serde(
        default = "default_onnx_seg_threshold",
        deserialize_with = "fixed_seg_threshold",
        skip_serializing
    )]
    pub onnx_seg_threshold: f32,
    pub background: Option<[u8; 3]>,
    pub background_snap: bool,
    pub value_placeholder: ValuePlaceholder,
    pub placeholder_color: [u8; 3],
    #[serde(default = "yes")]
    pub remove_values: bool,
    #[serde(default)]
    pub remove_units: bool,
    #[serde(default = "yes")]
    pub remove_dynamic_status: bool,
    #[serde(default = "yes")]
    pub remove_colored_borders: bool,
    #[serde(default)]
    pub safety_seals: crate::safety::SealPolicy,
    #[serde(default = "yes")]
    pub preserve_static_labels: bool,
    #[serde(default)]
    pub experion_monochrome: bool,
    #[serde(default = "yes")]
    pub trim_system_chrome: bool,
    #[serde(default = "yes")]
    pub clean_experion_controls: bool,
    pub interactive_controls: Vec<String>,
    pub contrast: bool,
    pub denoise: bool,
    #[serde(default = "default_denoise_strength")]
    pub denoise_strength: u8,
    #[serde(default)]
    pub dark_boost: u8,
    pub deskew: bool,
    pub sharpness: bool,
    pub detail: u8,
    #[serde(default = "default_unsharp_radius")]
    pub unsharp_radius: f32,
    pub output_format: OutputFormat,
    #[serde(deserialize_with = "resolution::pi_vision_only")]
    pub resolution: OutputResolution,
    #[serde(deserialize_with = "fixed_quality")]
    pub quality: u8,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            onnx_seg_mode: OnnxSegMode::ForceOn,
            onnx_seg_threshold: default_onnx_seg_threshold(),
            background: None,
            background_snap: false,
            value_placeholder: ValuePlaceholder::Off,
            placeholder_color: [150; 3],
            remove_values: true,
            remove_units: false,
            remove_dynamic_status: true,
            remove_colored_borders: true,
            safety_seals: crate::safety::SealPolicy::Preserve,
            preserve_static_labels: true,
            experion_monochrome: false,
            trim_system_chrome: true,
            clean_experion_controls: true,
            interactive_controls: vec![
                "CTRL:*".into(),
                "SHOW *".into(),
                "LOCAL".into(),
                "REMOTE".into(),
            ],
            contrast: true,
            denoise: false,
            denoise_strength: default_denoise_strength(),
            dark_boost: 0,
            deskew: true,
            sharpness: false,
            detail: 0,
            unsharp_radius: default_unsharp_radius(),
            output_format: OutputFormat::Png,
            resolution: OutputResolution::PiVision3072x1806,
            quality: 95,
        }
    }
}
impl Settings {
    pub fn size(&self) -> (u32, u32) {
        OutputResolution::PiVision3072x1806.size()
    }

    pub fn reset_post_filters(&mut self) {
        self.denoise = false;
        self.denoise_strength = default_denoise_strength();
        self.dark_boost = 0;
        self.sharpness = false;
        self.detail = 0;
        self.unsharp_radius = default_unsharp_radius();
        self.deskew = true;
        self.background_snap = false;
    }

    pub fn apply_preset_original(&mut self) {
        self.background = None;
        self.background_snap = false;
        self.value_placeholder = ValuePlaceholder::Off;
        self.onnx_seg_mode = OnnxSegMode::Off;
        self.remove_values = false;
        self.remove_units = false;
        self.remove_dynamic_status = false;
        self.remove_colored_borders = false;
        self.safety_seals = crate::safety::SealPolicy::Preserve;
        self.preserve_static_labels = true;
        self.experion_monochrome = false;
        self.trim_system_chrome = false;
        self.clean_experion_controls = false;
        self.contrast = false;
        self.reset_post_filters();
        self.deskew = false;
    }

    /// Legacy effects remain explicit and unchanged until the operator resets them.
    pub fn legacy_effects(&self) -> Vec<&'static str> {
        let mut effects = Vec::new();
        if self.safety_seals != crate::safety::SealPolicy::Preserve {
            effects.push("Neutralização de selos");
        }
        if !self.preserve_static_labels {
            effects.push("Remoção de limites estáticos");
        }
        if self.remove_units {
            effects.push("Remoção global de unidades");
        }
        if self.experion_monochrome {
            effects.push("Paleta monocromática");
        }
        if self.background_snap {
            effects.push("Uniformização de fundo");
        }
        if self.dark_boost > 0 {
            effects.push("Reforço de escuros");
        }
        if self.value_placeholder != ValuePlaceholder::Off {
            effects.push("Placeholders de leituras");
        }
        if self.sharpness {
            effects.push(if self.detail == 0 {
                "Nitidez legada sem efeito (força zero)"
            } else {
                "Nitidez legada ativa"
            });
        }
        if self.denoise && self.denoise_strength != 15 {
            effects.push("Intensidade bilateral legada");
        }
        effects
    }
    pub fn reset_image_adjustments(&mut self) {
        self.reset_post_filters();
        self.background = None;
        self.contrast = true;
        self.safety_seals = crate::safety::SealPolicy::Preserve;
        self.preserve_static_labels = true;
        self.remove_units = false;
        self.experion_monochrome = false;
        self.value_placeholder = ValuePlaceholder::Off;
        self.onnx_seg_mode = OnnxSegMode::ForceOn;
    }

    pub fn applied_filters_summary(&self, bg: Option<[u8; 3]>, upscaled: bool) -> Vec<String> {
        let background = bg
            .or(self.background)
            .map(|c| format!("#{:02X}{:02X}{:02X}", c[0], c[1], c[2]))
            .unwrap_or_else(|| "cor original".into());
        let mut list = Vec::new();
        if self.remove_values || self.remove_dynamic_status {
            list.push("Area Filter (escala da tela)".to_owned());
        }
        if self.denoise && self.denoise_strength > 0 {
            list.push(format!("Denoise Bilateral ({}%)", self.denoise_strength));
        }
        if self.dark_boost > 0 {
            list.push(format!("Dark-Boost ({}%)", self.dark_boost));
        }
        if self.sharpness && self.detail > 0 {
            let sigma = if self.unsharp_radius.is_finite() {
                self.unsharp_radius.clamp(0.5, 2.)
            } else {
                default_unsharp_radius()
            };
            list.push(format!(
                "Unsharp Mask (força {}%, σ={sigma:.1})",
                self.detail.min(100)
            ));
        }
        if self.experion_monochrome {
            list.push("Grayscale Guard (AA neutro)".into());
        }
        if self.background_snap {
            list.push(format!("Background Snap ({background} / paleta ±4)"));
        }
        list.push(
            if upscaled {
                "Lanczos3"
            } else {
                "Escala nativa / Lanczos3"
            }
            .into(),
        );
        list
    }
}

pub fn parse_range(text: &str, count: usize) -> Result<BTreeSet<usize>> {
    let mut out = BTreeSet::new();
    if text.trim().is_empty() {
        return Ok(out);
    }
    if count == 0 {
        bail!("Nenhuma tela carregada.");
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
            parts[1]
                .trim()
                .parse()
                .map_err(|_| anyhow::anyhow!("Intervalo inválido: {token}"))?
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
    fn legacy_engine_confirmation_survives_the_single_engine_schema_migration() {
        let region: Region = serde_json::from_value(serde_json::json!({
            "text":"28","kind":"Value","rect":{"x":0.1,"y":0.1,"w":0.1,"h":0.1},
            "numeric_only":true,"engines_agreed":true
        }))
        .unwrap();
        assert!(region.independently_confirmed);
        let saved = serde_json::to_value(region).unwrap();
        assert_eq!(saved["independently_confirmed"], true);
        assert!(saved.get("engines_agreed").is_none());
    }

    fn audit_reading() -> Region {
        let rect = BoxN {
            x: 0.2,
            y: 0.2,
            w: 0.1,
            h: 0.05,
        };
        Region {
            text: "28".into(),
            rect,
            number_bbox: Some(rect),
            kind: Kind::Value,
            numeric_only: true,
            manual: true,
            remove: false,
            confidence: Some(0.9),
            independently_confirmed: true,
            uid: crate::model::new_region_id(),
            removal_requested: false,
            review_choice: None,
        }
    }

    #[test]
    fn analyzed_pages_are_invalidated_when_the_source_revision_changes() {
        let path = std::env::temp_dir().join(format!(
            "hmi-source-version-{}-{}.dat",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::write(&path, b"original").unwrap();
        let mut page = Page::new(0, "screen".into(), Source::Image(path.clone()));
        page.analyzed = true;
        assert!(!page.needs_ocr());
        std::fs::write(&path, b"replacement revision with changed data").unwrap();
        assert!(
            page.needs_ocr(),
            "An analyzed flag cannot authorize stale regions on a replaced file"
        );
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn changed_or_legacy_sources_rebind_manual_choices_to_the_new_reading() {
        for legacy in [false, true] {
            let mut page = Page::new(0, "screen".into(), Source::Image("unused.png".into()));
            page.analysis_source_version = (!legacy).then_some(SourceVersion {
                length: 1,
                modified: None,
                sha256: None,
            });
            page.regions.push(audit_reading());
            page.angle = 1.7;
            page.manual_angle = true;
            let mut detected = audit_reading();
            detected.text = "35".into();
            detected.manual = false;
            detected.remove = true;
            page.apply_ocr_result(
                vec![detected],
                -0.4,
                SourceVersion {
                    length: 2,
                    modified: None,
                    sha256: None,
                },
            );
            assert_eq!(page.regions.len(), 1);
            assert_eq!(page.regions[0].text, "35");
            assert!(page.regions[0].manual && !page.regions[0].remove);
            assert_eq!(
                page.angle, 1.7,
                "Recognition must not overwrite a user's rotation"
            );
            assert!(page.analyzed);
        }
    }

    #[test]
    fn numeric_sub_boxes_cannot_escape_the_reviewed_region() {
        let mut region = audit_reading();
        region.number_bbox = Some(BoxN {
            x: 0.7,
            y: 0.7,
            w: 0.1,
            h: 0.05,
        });
        assert_eq!(region.effective_numeric_rect(), region.rect);
        region.number_bbox = Some(BoxN {
            x: 0.15,
            y: 0.18,
            w: 0.2,
            h: 0.1,
        });
        let bounded = region.effective_numeric_rect();
        assert!(bounded.x >= region.rect.x && bounded.y >= region.rect.y);
        assert!(bounded.x + bounded.w <= region.rect.x + region.rect.w + 1e-6);
        assert!(bounded.y + bounded.h <= region.rect.y + region.rect.h + 1e-6);
    }

    #[test]
    fn segmentation_saves_only_boolean_and_maps_all_legacy_modes_to_fixed_confidence() {
        for (stored, expected) in [
            (serde_json::json!("Auto"), true),
            (serde_json::json!("ForceOn"), true),
            (serde_json::json!("Off"), false),
            (serde_json::json!(true), true),
            (serde_json::json!(false), false),
        ] {
            let loaded: Settings = serde_json::from_value(
                serde_json::json!({"onnx_seg_mode":stored,"onnx_seg_threshold":0.51}),
            )
            .unwrap();
            assert_eq!(loaded.onnx_seg_mode != OnnxSegMode::Off, expected);
            assert_eq!(loaded.onnx_seg_threshold, 0.95);
            let saved = serde_json::to_value(&loaded).unwrap();
            assert_eq!(saved["onnx_seg_mode"], expected);
            assert!(saved.get("onnx_seg_threshold").is_none());
            let reopened: Settings = serde_json::from_value(saved).unwrap();
            assert_eq!(reopened, loaded);
        }
        let settings: Settings = serde_json::from_str("{}").unwrap();
        assert_eq!(settings.onnx_seg_mode, OnnxSegMode::ForceOn);
        assert!(!settings.background_snap);
        assert_eq!(settings.safety_seals, crate::safety::SealPolicy::Preserve);
    }
    #[test]
    fn every_legacy_resolution_uses_fixed_pipeline_size_without_changing_crop() {
        for resolution in OutputResolution::ALL {
            let settings = Settings {
                resolution,
                ..Settings::default()
            };
            assert_eq!(settings.size(), (3072, 1806));
            let saved = serde_json::to_value(settings).unwrap();
            let loaded: Settings = serde_json::from_value(saved).unwrap();
            assert_eq!(loaded.resolution, OutputResolution::PiVision3072x1806);
        }
    }
    #[test]
    fn match_manual_value_area_never_adds_placeholder_regions() {
        let mut page = Page::new(0, "p".into(), Source::Image("x".into()));
        let rect = BoxN {
            x: 0.1,
            y: 0.1,
            w: 0.1,
            h: 0.1,
        };
        assert_eq!(page.match_manual_value_area(rect, true), 0);
        assert!(page.regions.is_empty());
        let zero_parent = BoxN {
            x: 0.5,
            y: 0.5,
            w: 0.0,
            h: 0.0,
        };
        let loc = rect.local(zero_parent);
        assert!(loc.x.is_finite() && loc.y.is_finite() && loc.w.is_finite() && loc.h.is_finite());
        let s_zero = Settings {
            sharpness: true,
            detail: 0,
            ..Settings::default()
        };
        assert!(!s_zero
            .applied_filters_summary(None, false)
            .iter()
            .any(|f| f.contains("Unsharp")));
    }
    #[test]
    fn value_choices_survive_session_crop_and_repeated_ocr() {
        let old = serde_json::json!({"text":"14.85","kind":"Value","rect":{"x":0.4,"y":0.4,"w":0.1,"h":0.05}});
        let mut selected: Region = serde_json::from_value(old).unwrap();
        assert!(selected.remove);
        assert!(!selected.manual);
        assert!(!selected.numeric_only);
        assert!(!selected.authorized_for_removal());
        assert!(selected.blocks_export());
        assert!(selected.numeric_value());
        let mut detected = selected.clone();
        detected.numeric_only = true;
        detected.number_bbox = Some(detected.rect);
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
            assert!(page.regions[0].numeric_only);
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
    fn old_sessions_receive_current_quality_and_preserve_other_legacy_effects() {
        let old = serde_json::json!({"background":[217,217,217],"keep_units":true,"contrast":true,"denoise":false,"deskew":true,"sharpness":true,"resolution":0,"quality":94,"txt":true,"xlsx":true});
        let restored: Settings = serde_json::from_value(old).unwrap();
        assert_eq!(restored.quality, 95);
        assert_eq!(restored.detail, 0);
        assert_eq!(restored.output_format, OutputFormat::Png);
        let legacy: Settings = serde_json::from_str(
            r#"{"resolution":3,"output_format":"Both","txt":true,"xlsx":true}"#,
        )
        .unwrap();
        assert_eq!(legacy.resolution, OutputResolution::PiVision3072x1806);
        assert_eq!(legacy.output_format, OutputFormat::Png);
        let saved = serde_json::to_value(legacy).unwrap();
        assert!(saved.get("txt").is_none() && saved.get("xlsx").is_none());
    }

    #[test]
    fn reframing_keeps_manual_regions_outside_the_current_crop_for_a_later_return() {
        let mut page = Page::new(0, "source".into(), Source::Image("source.png".into()));
        let mut reading = audit_reading();
        reading.manual = true;
        reading.rect = BoxN {
            x: 0.8,
            y: 0.8,
            w: 0.1,
            h: 0.1,
        };
        reading.number_bbox = Some(reading.rect);
        page.regions = vec![reading.clone()];
        page.set_crop(BoxN {
            x: 0.,
            y: 0.,
            w: 0.4,
            h: 0.4,
        });
        assert_eq!(page.regions, vec![reading.clone()]);
        assert_eq!(crate::export::blocking_regions(&page), 0);
        page.set_crop(BoxN::default());
        assert_eq!(page.regions, vec![reading]);
    }

    #[test]
    fn original_preset_resets_every_cleanup_and_filter_switch() {
        let mut settings = Settings {
            remove_units: true,
            experion_monochrome: true,
            denoise: true,
            dark_boost: 90,
            sharpness: true,
            detail: 80,
            ..Settings::default()
        };
        settings.apply_preset_original();
        assert!(
            !settings.remove_values
                && !settings.remove_units
                && !settings.remove_dynamic_status
                && !settings.remove_colored_borders
        );
        assert!(
            !settings.experion_monochrome
                && !settings.trim_system_chrome
                && !settings.clean_experion_controls
        );
        assert!(
            !settings.background_snap
                && !settings.sharpness
                && !settings.denoise
                && !settings.deskew
        );
        assert_eq!(settings.dark_boost, 0);
        assert_eq!(settings.detail, 0);
        assert_eq!(settings.onnx_seg_mode, OnnxSegMode::Off);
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
    #[test]
    fn imported_pages_start_unselected_by_default() {
        let p = Page::new(0, "Tela 1".into(), Source::Image("a.png".into()));
        assert!(!p.selected);
        assert_eq!(range_text(&[p]), "");
    }
    #[test]
    fn multi_page_import_selection_starts_at_none() {
        let pages: Vec<Page> = (0..5)
            .map(|i| {
                Page::new(
                    i,
                    format!("Doc.pdf · Pág. {}", i + 1),
                    Source::Pdf {
                        path: "doc.pdf".into(),
                        page: i as u16,
                    },
                )
            })
            .collect();
        assert_eq!(pages.iter().filter(|p| p.selected).count(), 0);
        assert!(selected_pages(&pages).is_empty());
        assert_eq!(range_text(&pages), "");
    }
    #[test]
    fn legacy_session_invalidates_and_manual_area_resolves_to_ocr_numbers() {
        let mut legacy = Page::new(0, "Legacy".into(), Source::Image("a.png".into()));
        legacy.pipeline_version = 1;
        legacy.analyzed = true;
        legacy.normalize_loaded_session();
        assert!(!legacy.analyzed);
        assert!(!legacy.warnings.is_empty());

        let mut page = Page::new(0, "P".into(), Source::Image("a.png".into()));
        let mut pending = audit_reading();
        pending.rect = BoxN {
            x: 0.2,
            y: 0.2,
            w: 0.2,
            h: 0.08,
        };
        pending.manual = true;
        pending.remove = true;
        pending.text.clear();
        pending.number_bbox = None;
        pending.numeric_only = false;
        page.regions.push(pending);
        assert!(!page.regions[0].numeric_only);
        assert!(page.regions[0].blocks_export());

        // Subsequent OCR detects exact number inside that drawn manual area -> resolves!
        let mut ocr_num = Region {
            manual: false,
            remove: false,
            numeric_only: true,
            number_bbox: Some(BoxN {
                x: 0.25,
                y: 0.22,
                w: 0.08,
                h: 0.04,
            }),
            confidence: Some(0.95),
            independently_confirmed: true,
            uid: crate::model::new_region_id(),
            removal_requested: false,
            review_choice: None,
            text: "28".into(),
            rect: BoxN {
                x: 0.25,
                y: 0.22,
                w: 0.08,
                h: 0.04,
            },
            kind: Kind::Value,
        };
        page.replace_ocr_regions(vec![ocr_num.clone()]);
        assert_eq!(page.regions.len(), 1);
        assert!(page.regions[0].numeric_only);
        assert!(page.regions[0].remove);
        assert!(page.regions[0].manual);
        assert!(!page.regions[0].blocks_export());

        // Drawing directly over existing OCR numeric region updates it without creating a generic rectangle.
        ocr_num.remove = false;
        page.regions = vec![ocr_num];
        let hit = page.match_manual_value_area(
            BoxN {
                x: 0.24,
                y: 0.21,
                w: 0.10,
                h: 0.06,
            },
            true,
        );
        assert_eq!(hit, 1);
        assert_eq!(page.regions.len(), 1);
        assert!(page.regions[0].remove);
    }
}

pub(crate) mod readouts;
mod recognition_merge;
pub(crate) mod seals;
pub(crate) mod spatial;
pub(crate) use crate::domain_profile::{is_control_valve_tag, is_valve_tag};
use crate::domain_profile::{ASUO, MOS, MSUO};
mod resolution;
mod source_path;
pub(crate) mod source_revision;
use anyhow::{bail, Result};
pub use resolution::OutputResolution;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeSet, path::PathBuf, time::SystemTime};

#[cfg(test)]
mod operational_policy_tests {
    use super::*;
    fn region(kind: Kind, text: &str) -> Region {
        Region {
            uid: new_region_id(),
            kind,
            text: text.into(),
            rect: BoxN::default(),
            remove: false,
            manual: false,
            numeric_only: kind == Kind::Value,
            number_bbox: None,
            confidence: Some(0.99),
            independently_confirmed: true,
            removal_requested: false,
            review_choice: None,
        }
    }
    #[test]
    fn operational_units_override_legacy_removal_and_shortcuts_without_changing_identity() {
        let mut automatic = region(Kind::Unit, "L/h");
        let uid = automatic.uid;
        automatic.remove = true;
        automatic.review_choice = Some(ReviewChoice::Remove);
        assert!(automatic.apply_operational_policy());
        assert!(!automatic.manual && !automatic.remove && !automatic.removal_requested);
        assert_eq!(automatic.uid, uid);
        assert_eq!(automatic.review_choice, Some(ReviewChoice::Keep));
        automatic.choose(ReviewChoice::Remove);
        assert_eq!(automatic.review_choice, Some(ReviewChoice::Keep));
        assert!(!automatic.remove);
        assert!(!automatic.apply_operational_policy());
    }
    #[test]
    fn operational_indicators_respect_manual_keep_and_preserve_static_spellings() {
        for text in ["M", "M*", "SBY", "DTY"] {
            let mut r = region(Kind::Status, text);
            let uid = r.uid;
            r.choose(ReviewChoice::Keep);
            assert!(!r.apply_operational_policy());
            assert_eq!(r.uid, uid);
            assert!(!r.remove);
            assert_eq!(r.review_choice, Some(ReviewChoice::Keep));
            r.manual = false;
            assert!(r.apply_operational_policy());
            assert!(r.remove);
        }
        for kind in [Kind::Label, Kind::Tag, Kind::Protect, Kind::Interlock] {
            let mut r = region(kind, "ASUO TIMER");
            let before = r.clone();
            assert!(!r.apply_operational_policy());
            assert_eq!(r, before);
        }
    }
    #[test]
    fn override_badges_are_kept_on_load_and_during_review() {
        for text in ["MOS", "ASUO", "MSUO", " msuo ", "asuo"] {
            for kind in [Kind::Status, Kind::Label, Kind::Tag] {
                for choice in [None, Some(ReviewChoice::Remove)] {
                    let mut r = region(kind, text);
                    let uid = r.uid;
                    r.remove = true;
                    r.removal_requested = true;
                    r.review_choice = choice;
                    r.manual = choice.is_some();
                    let mut page =
                        Page::new(0, "badges".into(), Source::Image("unused.png".into()));
                    page.pipeline_version = crate::versions::PAGE_ANALYSIS - 1;
                    page.regions.push(r);
                    page.normalize_loaded_session();
                    let r = &mut page.regions[0];
                    assert_eq!(r.uid, uid);
                    assert_eq!(r.kind, kind);
                    assert_eq!(r.manual, choice.is_some());
                    assert!(
                        !r.automatic_indicator() && !crate::model::seals::optional_indicator(r)
                    );
                    assert!(!r.remove && !r.removal_requested);
                    assert_eq!(r.review_choice, Some(ReviewChoice::Keep));
                    assert!(!r.apply_operational_policy());
                    r.choose(ReviewChoice::Remove);
                    assert_eq!(r.review_choice, Some(ReviewChoice::Keep));
                    assert!(!r.remove && !r.removal_requested);
                    assert!(crate::review::issue(&page, 0).is_none());
                }
            }
        }
    }
    #[test]
    fn legacy_duty_standby_labels_become_automatic_states_without_promoting_prose_or_units() {
        for text in ["SBY", "DTY"] {
            let mut r = region(Kind::Label, text);
            let uid = r.uid;
            r.review_choice = Some(ReviewChoice::Keep);
            assert!(r.apply_operational_policy());
            assert_eq!(r.kind, Kind::Status);
            assert!(r.remove && r.removal_requested);
            assert_eq!(r.uid, uid);
            let mut unit = region(Kind::Unit, text);
            unit.apply_operational_policy();
            assert!(!unit.remove);
            let mut prose = region(Kind::Label, &format!("{text} PUMP DESCRIPTION"));
            assert!(!prose.apply_operational_policy());
            assert_eq!(prose.kind, Kind::Label);
        }
    }
    #[test]
    fn alarm_limits_are_preserved_in_new_and_legacy_sessions_without_changing_units() {
        for text in ["L", "LL", "H", "HH"] {
            for choice in [
                None,
                Some(ReviewChoice::Remove),
                Some(ReviewChoice::Pending),
                Some(ReviewChoice::Keep),
            ] {
                let mut r = region(Kind::Alarm, text);
                r.remove = true;
                r.removal_requested = true;
                r.review_choice = choice;
                let uid = r.uid;
                let mut page = Page::new(0, "limits".into(), Source::Image("unused.png".into()));
                page.regions.push(r);
                page.pipeline_version = crate::versions::PAGE_ANALYSIS - 1;
                page.normalize_loaded_session();
                let r = &page.regions[0];
                assert_eq!(r.uid, uid);
                assert!(!r.remove && !r.removal_requested && !r.automatic_indicator());
                assert_eq!(r.review_choice, Some(ReviewChoice::Keep));
                assert!(!crate::safety::removable(
                    r,
                    &Settings {
                        preserve_static_labels: false,
                        ..Settings::default()
                    }
                ));
                assert!(crate::review::issue(&page, 0).is_none());
            }
        }
        let mut liter = region(Kind::Unit, "L");
        liter.apply_operational_policy();
        assert!(!liter.remove && !crate::safety::preserved_alarm_limit(&liter));
    }
    #[test]
    fn operational_numeric_policy_does_not_promote_unanchored_static_numbers_or_generic_masks() {
        let mut r = region(Kind::Value, "25");
        assert!(!r.apply_operational_policy());
        assert!(!r.remove, "A bare OCR number is not field evidence");
        r.numeric_only = false;
        r.remove = true;
        r.removal_requested = true;
        r.apply_operational_policy();
        assert!(
            r.blocks_export(),
            "Generic requested rectangles remain blocked"
        );
        r.numeric_only = true;
        r.text = "25 Barg".into();
        assert!(
            !r.authorized_for_removal(),
            "A compound cannot erase its unit"
        );
    }
    #[test]
    fn operational_settings_are_mandatory_without_mutating_reference_settings() {
        let mut raw = Settings::default();
        raw.apply_preset_original();
        raw.remove_units = true;
        raw.background = Some([200, 100, 50]);
        let operational = raw.operational();
        assert!(operational.remove_values && operational.remove_dynamic_status);
        assert!(!operational.remove_units && operational.preserve_static_labels);
        assert_eq!(
            operational.background,
            Some([crate::pixel_ops::luma([200, 100, 50]); 3])
        );
        assert_eq!(raw.background, Some([200, 100, 50]));
        assert!(!raw.remove_values && !raw.remove_dynamic_status && raw.remove_units);
    }
    #[test]
    fn operational_analysis_pending_survives_repeated_policy_and_session_normalization() {
        for (kind, text) in [
            (Kind::Value, "0"),
            (Kind::Status, "M*"),
            (Kind::Label, ") m3/hr"),
        ] {
            let mut r = region(kind, text);
            r.choose(ReviewChoice::Remove);
            r.choose(ReviewChoice::Pending);
            let uid = r.uid;
            let mut page = Page::new(0, "ambiguous".into(), Source::Image("unused.png".into()));
            page.regions = vec![r];
            for _ in 0..2 {
                page.apply_operational_policy();
                page.normalize_loaded_session();
                assert_eq!(page.regions[0].uid, uid);
                assert_eq!(page.regions[0].review_choice, Some(ReviewChoice::Pending));
                assert!(!page.regions[0].remove);
                assert!(crate::review::issue(&page, 0).is_some());
            }
        }
    }
    #[test]
    fn operational_explicit_analysis_confirmation_requires_safe_current_evidence() {
        let mut r = region(Kind::Value, "");
        r.numeric_only = false;
        r.choose(ReviewChoice::Remove);
        r.choose(ReviewChoice::Pending);
        assert!(!r.confirm_analysis());
        assert_eq!(r.review_choice, Some(ReviewChoice::Pending));
        r.text = "0 %".into();
        r.numeric_only = true;
        assert!(
            !r.confirm_analysis(),
            "A unit still needs separate geometry"
        );
        r.text = "0".into();
        r.refresh_numeric_confirmation();
        assert!(r.confirm_analysis());
        assert!(r.remove && r.authorized_for_removal());
        assert_eq!(r.review_choice, Some(ReviewChoice::Remove));
        let mut label = region(Kind::Label, "STATIC");
        label.choose(ReviewChoice::Remove);
        label.choose(ReviewChoice::Pending);
        assert!(label.confirm_analysis());
        assert!(!label.remove && !label.removal_requested);
        assert_eq!(label.review_choice, Some(ReviewChoice::Keep));
    }
}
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

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Kind {
    Label,
    Tag,
    Value,
    Unit,
    Status,
    Alarm,
    ActiveAlarm,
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
            Self::ActiveAlarm => "Alarme ativo",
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
        let choice = if self.kind == Kind::Unit || seals::preserved_badge(self) {
            ReviewChoice::Keep
        } else {
            choice
        };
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
    /// Both review editors share this transaction; splitting does not request erasure.
    pub fn split_reading(&mut self, number: String, unit: String, nb: BoxN, ub: BoxN) -> Self {
        let choice = self.review_choice.unwrap_or(if self.remove {
            ReviewChoice::Remove
        } else {
            ReviewChoice::Keep
        });
        let mut engineering = self.clone();
        engineering.uid = new_region_id();
        engineering.kind = Kind::Unit;
        engineering.text = unit;
        engineering.rect = ub;
        engineering.number_bbox = None;
        engineering.numeric_only = false;
        engineering.choose(ReviewChoice::Keep);
        self.kind = Kind::Value;
        self.text = number;
        self.rect = nb;
        self.number_bbox = Some(nb);
        self.numeric_only = true;
        self.choose(choice);
        engineering
    }
    pub fn numeric_value(&self) -> bool {
        self.kind == Kind::Value && crate::numeric::parse_numeric_reading(&self.text).is_some()
    }
    /// A text edit cannot turn the pixels of a compound reading into a
    /// number-only field. Only split_reading may discard the suffix after
    /// proving and saving a separate engineering-unit rectangle.
    pub(crate) fn drops_unit_suffix(&self, edited_text: &str) -> bool {
        self.text != edited_text
            && crate::numeric::parse_numeric_reading(&self.text)
                .is_some_and(|reading| reading.has_unit_suffix)
            && !crate::numeric::parse_numeric_reading(edited_text)
                .is_some_and(|reading| reading.has_unit_suffix)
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
            && self.numeric_unit_is_separated()
    }
    /// A compound readout never grants erasure of its engineering suffix.
    pub fn numeric_unit_is_separated(&self) -> bool {
        let Some(parsed) = crate::numeric::parse_numeric_reading(&self.text) else {
            return false;
        };
        !parsed.has_unit_suffix
            || self.number_bbox.is_some_and(|number| {
                number.valid()
                    && self.rect.contains_center(number)
                    && number.x >= self.rect.x
                    && number.x + number.w < self.rect.x + self.rect.w - self.rect.w * 0.02
                    && number.y >= self.rect.y - self.rect.h * 0.05
                    && number.y + number.h <= self.rect.y + self.rect.h * 1.05
            })
    }
    pub fn automatic_indicator(&self) -> bool {
        self.kind == Kind::Status
            && matches!(
                self.text.trim().to_ascii_uppercase().as_str(),
                "M" | "M*" | "SBY" | "DTY"
            )
    }
    /// Product policy, independent of legacy flags and imported decisions.
    /// Kind/confirmed numeric geometry remain evidence; spellings never promote
    /// a static Label/Tag or a generic numeric rectangle into removable ink.
    pub fn apply_operational_policy(&mut self) -> bool {
        let before = (self.remove, self.review_choice, self.removal_requested);
        if self.manual && self.review_choice == Some(ReviewChoice::Keep) {
            self.remove = false;
            self.removal_requested = false;
            return before != (self.remove, self.review_choice, self.removal_requested);
        }
        if self.kind == Kind::ActiveAlarm && self.review_choice == Some(ReviewChoice::Pending) {
            self.remove = false;
            return before != (self.remove, self.review_choice, self.removal_requested);
        }
        // Old OCR classified these exact equipment states as static labels.
        // Reclassify only recognized occurrences, never prose, tags or units.
        if self.kind == Kind::Label
            && !self.manual
            && self.confidence.unwrap_or(0.) >= 0.85
            && matches!(
                self.text.trim().to_ascii_uppercase().as_str(),
                "SBY" | "DTY"
            )
        {
            self.kind = Kind::Status;
        }
        if seals::preserved_alarm_limit(self) || seals::preserved_badge(self) {
            self.remove = false;
            self.review_choice = Some(ReviewChoice::Keep);
            self.removal_requested = false;
        } else if self.review_choice == Some(ReviewChoice::Pending)
            && matches!(
                self.kind,
                Kind::Value | Kind::Status | Kind::Alarm | Kind::Label
            )
        {
            // Pending is an unresolved analysis, not an optional cleanup switch.
            // Only a new unique recognition or an explicit correction may clear it.
            self.remove = false;
        } else if self.kind == Kind::Unit
            || (matches!(
                self.kind,
                Kind::Label | Kind::Tag | Kind::Protect | Kind::Interlock
            ) && (self.remove
                || self.removal_requested
                || matches!(
                    self.review_choice,
                    Some(ReviewChoice::Remove | ReviewChoice::Pending)
                )))
        {
            self.remove = false;
            self.review_choice = Some(ReviewChoice::Keep);
            self.removal_requested = false;
        } else if (self.automatic_indicator() && seals::confirmed(self))
            || (self.kind == Kind::Value
                && self.numeric_only
                && crate::numeric::parse_numeric_reading(&self.text).is_some()
                && (self.remove
                    || self.removal_requested
                    || self.review_choice == Some(ReviewChoice::Remove)
                    || crate::numeric::parse_numeric_reading(&self.text)
                        .is_some_and(|p| p.has_unit_suffix)))
        {
            self.remove = true;
            self.review_choice = Some(ReviewChoice::Remove);
            self.removal_requested = true;
        }
        before != (self.remove, self.review_choice, self.removal_requested)
    }
    /// Finish an explicit analysis correction without offering a cleanup choice.
    /// A generic rectangle or an unseparated engineering suffix is still unsafe.
    pub fn confirm_analysis(&mut self) -> bool {
        let valid = self.manual
            && self.rect.valid()
            && match self.kind {
                Kind::Value => {
                    self.numeric_only
                        && crate::numeric::parse_numeric_reading(&self.text).is_some()
                        && self.numeric_unit_is_separated()
                }
                Kind::Status => {
                    self.automatic_indicator()
                        || seals::preserved_badge(self)
                        || crate::numeric::is_dynamic_status_text(&self.text)
                        || (self.independently_confirmed
                            && self.text.trim().eq_ignore_ascii_case("NORMAL"))
                }
                Kind::ActiveAlarm => false,
                Kind::Alarm => seals::preserved_alarm_limit(self),
                Kind::Label | Kind::Tag | Kind::Unit | Kind::Interlock | Kind::Protect => true,
            };
        if !valid {
            return false;
        }
        if self.review_choice == Some(ReviewChoice::Pending) {
            self.review_choice = None;
        }
        self.apply_operational_policy();
        true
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
    fn invalidate_active_alarm_proof(&mut self) {
        if self.kind == Kind::ActiveAlarm {
            self.independently_confirmed = false;
            if self.review_choice != Some(ReviewChoice::Keep) {
                self.choose(ReviewChoice::Pending);
            }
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

#[derive(Clone, Copy)]
struct DecisionBinding {
    target: usize,
    unit: Option<usize>,
}

fn modal_family(text: &str) -> Option<&'static str> {
    match text.trim().to_ascii_uppercase().as_str() {
        "M" | "M*" => Some("M"),
        "A" | "A*" => Some("A"),
        MOS => Some(MOS),
        ASUO => Some(ASUO),
        MSUO => Some(MSUO),
        _ => None,
    }
}

fn covered_fraction(area: BoxN, covering: BoxN) -> f32 {
    let width = ((area.x + area.w).min(covering.x + covering.w) - area.x.max(covering.x)).max(0.);
    let height = ((area.y + area.h).min(covering.y + covering.h) - area.y.max(covering.y)).max(0.);
    width * height / (area.w * area.h).max(f32::EPSILON)
}

fn same_readout_row(a: BoxN, b: BoxN) -> bool {
    (a.y + a.h * 0.5 - b.y - b.h * 0.5).abs() <= a.h.max(b.h) * 0.35
        && b.h >= a.h * 0.6
        && b.h <= a.h * 1.7
}

fn unresolved_readout_unit(text: &str) -> Option<&str> {
    if crate::numeric::parse_numeric_reading(text).is_some() {
        return None;
    }
    let text = text.trim();
    let valid_prefix = |prefix: &str| {
        !prefix.is_empty()
            && prefix.chars().count() <= 8
            && prefix
                .chars()
                .all(|c| c.is_ascii_digit() || "Oo.,+-−()[]'`".contains(c))
    };
    let (prefix, unit) = text.split_once(char::is_whitespace).or_else(|| {
        text.char_indices().skip(1).find_map(|(i, _)| {
            let (prefix, unit) = text.split_at(i);
            (valid_prefix(prefix)
                && (crate::numeric::is_known_unit(unit) || matches!(unit, "m" | "lp")))
            .then_some((prefix, unit))
        })
    })?;
    let unit = unit.trim();
    (valid_prefix(prefix) && (crate::numeric::is_known_unit(unit) || matches!(unit, "m" | "lp")))
        .then_some(unit)
}

fn decision_bindings(manual: &Region, detected: &[Region]) -> Vec<DecisionBinding> {
    if manual.kind == Kind::ActiveAlarm {
        return detected
            .iter()
            .enumerate()
            .filter_map(|(index, region)| {
                (seals::proven_active_alarm(region)
                    && region.text == manual.text
                    && same_readout_row(manual.rect, region.rect)
                    && covered_fraction(manual.rect, region.rect) >= 0.8
                    && covered_fraction(region.rect, manual.rect) >= 0.8)
                    .then_some(DecisionBinding {
                        target: index,
                        unit: None,
                    })
            })
            .collect();
    }
    if manual.kind == Kind::Value
        && manual.numeric_only
        && manual.review_choice == Some(ReviewChoice::Pending)
    {
        return detected
            .iter()
            .enumerate()
            .filter_map(|(index, region)| {
                (region.kind == Kind::Value
                    && region.numeric_only
                    && crate::numeric::is_standalone_numeric(&region.text)
                    && same_readout_row(manual.rect, region.rect)
                    && (covered_fraction(manual.rect, region.rect) >= 0.8
                        || covered_fraction(region.rect, manual.rect) >= 0.8)
                    && region.rect.w <= manual.rect.w * 2.)
                    .then_some(DecisionBinding {
                        target: index,
                        unit: None,
                    })
            })
            .collect();
    }
    if manual.kind == Kind::Status {
        let Some(family) = modal_family(&manual.text) else {
            return vec![];
        };
        return detected
            .iter()
            .enumerate()
            .filter_map(|(index, region)| {
                (region.kind == Kind::Status
                    && modal_family(&region.text) == Some(family)
                    && same_readout_row(manual.rect, region.rect)
                    && covered_fraction(manual.rect, region.rect) >= 0.8
                    && region.rect.w <= manual.rect.w * 12.)
                    .then_some(DecisionBinding {
                        target: index,
                        unit: None,
                    })
            })
            .collect();
    }
    if manual.kind != Kind::Label || manual.review_choice.is_none() {
        return vec![];
    }
    // A prior MSU label can be the clipped spelling of this boxed override.
    // Only the newly proved, uniquely overlapping complete occurrence can
    // change its kind; MSU elsewhere remains a static label.
    if manual.text.trim().eq_ignore_ascii_case("MSU") {
        return detected
            .iter()
            .enumerate()
            .filter_map(|(index, region)| {
                (region.kind == Kind::Status
                    && region.text.trim().eq_ignore_ascii_case(MSUO)
                    && same_readout_row(manual.rect, region.rect)
                    && covered_fraction(manual.rect, region.rect) >= 0.8
                    && region.rect.w <= manual.rect.w * 1.8)
                    .then_some(DecisionBinding {
                        target: index,
                        unit: None,
                    })
            })
            .collect();
    }
    let Some(unit_text) = unresolved_readout_unit(&manual.text) else {
        return vec![];
    };
    let mut matches = Vec::new();
    for (value_index, value) in detected.iter().enumerate().filter(|(_, r)| {
        r.kind == Kind::Value && r.numeric_only && crate::numeric::is_standalone_numeric(&r.text)
    }) {
        let number = value.effective_numeric_rect();
        if !same_readout_row(manual.rect, number) || covered_fraction(number, manual.rect) < 0.1 {
            continue;
        }
        for (unit_index, unit) in detected
            .iter()
            .enumerate()
            .filter(|(_, r)| r.kind == Kind::Unit && r.text.trim().eq_ignore_ascii_case(unit_text))
        {
            let gap = unit.rect.x - number.x - number.w;
            if gap < -number.w.min(unit.rect.w) * 0.2
                || gap > manual.rect.w * 0.35
                || !same_readout_row(number, unit.rect)
                || covered_fraction(unit.rect, manual.rect) < 0.8
            {
                continue;
            }
            let left = number.x.min(unit.rect.x);
            let top = number.y.min(unit.rect.y);
            let full = BoxN {
                x: left,
                y: top,
                w: (number.x + number.w).max(unit.rect.x + unit.rect.w) - left,
                h: (number.y + number.h).max(unit.rect.y + unit.rect.h) - top,
            };
            if covered_fraction(manual.rect, full) >= 0.75
                && full.w <= manual.rect.w * 1.6
                && manual.rect.x - full.x <= manual.rect.w * 0.45
            {
                matches.push(DecisionBinding {
                    target: value_index,
                    unit: Some(unit_index),
                });
            }
        }
    }
    matches
}

/// Recognition can recover the other half of a clipped occurrence. Rebind only
/// unique, independently proved identities; generic protection/tag areas never
/// acquire the geometry of nearby OCR text.
fn migrate_recovered_decisions(
    manual: &mut Vec<Region>,
    detected: &mut [Region],
    reclassified: &mut std::collections::BTreeMap<u64, ReviewChoice>,
) {
    let bindings: Vec<_> = manual
        .iter()
        .map(|r| decision_bindings(r, detected))
        .collect();
    let mut claims = std::collections::HashMap::<usize, usize>::new();
    let mut owners = Vec::new();
    for (old, candidates) in manual.iter().zip(&bindings) {
        let mut claimed = std::collections::HashSet::new();
        for binding in candidates {
            claimed.insert(binding.target);
            claimed.extend(binding.unit);
        }
        // Existing manual Value/Unit decisions already own these pixels. A
        // recovered parent label must not manufacture another explicit owner.
        if matches!(old.kind, Kind::Value | Kind::Unit) {
            for (index, region) in detected.iter().enumerate() {
                if region.kind == old.kind
                    && same_readout_row(old.rect, region.rect)
                    && (covered_fraction(old.rect, region.rect) >= 0.8
                        || covered_fraction(region.rect, old.rect) >= 0.8)
                {
                    claimed.insert(index);
                }
            }
        }
        for &index in &claimed {
            *claims.entry(index).or_default() += 1;
        }
        owners.push(claimed);
    }
    let mut units = Vec::new();
    for ((old, candidates), owned) in manual.iter_mut().zip(bindings).zip(owners) {
        let confirmed = |index: usize| {
            detected[index].independently_confirmed
                && (seals::proven_active_alarm(&detected[index])
                    || detected[index].confidence.unwrap_or(0.) >= 0.9)
                && detected[index].review_choice != Some(ReviewChoice::Pending)
                && claims.get(&index) == Some(&1)
        };
        if let [binding] = candidates.as_slice() {
            let separated = binding.unit.is_none_or(|index| {
                let number = detected[binding.target].effective_numeric_rect();
                number.x + number.w <= detected[index].rect.x + 0.000001
            });
            if confirmed(binding.target) && binding.unit.is_none_or(confirmed) && separated {
                let mut recovered = detected[binding.target].clone();
                recovered.uid = old.uid;
                recovered.manual = true;
                recovered.remove = old.remove;
                recovered.removal_requested = old.removal_requested;
                recovered.review_choice = old.review_choice;
                if crate::domain_profile::override_badge(&recovered.text)
                    || seals::preserved_badge(&recovered)
                {
                    // The old occurrence may have requested removal before the
                    // full override badge was identified in a new OCR pass.
                    recovered.choose(ReviewChoice::Keep);
                } else if recovered.automatic_indicator()
                    || (recovered.kind == Kind::Value && recovered.numeric_only)
                {
                    // Current independent proof supersedes the old optional
                    // Keep/Pending decision, while retaining the occurrence UID.
                    recovered.remove = true;
                    recovered.removal_requested = true;
                    recovered.review_choice = Some(ReviewChoice::Remove);
                    if let Some(previous) = old.review_choice.filter(|c| *c != ReviewChoice::Remove)
                    {
                        reclassified.insert(old.uid, previous);
                    }
                }
                *old = recovered;
                if let Some(index) = binding.unit {
                    let mut unit = detected[index].clone();
                    // Keep this guard through the overlap merge, but the
                    // operator never selected the recovered unit itself.
                    unit.manual = false;
                    unit.apply_operational_policy();
                    units.push(unit);
                }
                continue;
            }
        }
        let conflicting: Vec<_> = owned
            .into_iter()
            .filter(|index| claims[index] > 1)
            .collect();
        if !candidates.is_empty() || !conflicting.is_empty() {
            // Ambiguity must not leave a newly widened automatic removal on
            // top of an older narrow Keep/Pending occurrence.
            if old.remove || matches!(old.kind, Kind::Value | Kind::Status | Kind::Alarm) {
                old.choose(ReviewChoice::Pending);
            }
            for index in conflicting.into_iter().chain(
                candidates
                    .into_iter()
                    .flat_map(|binding| std::iter::once(binding.target).chain(binding.unit)),
            ) {
                detected[index].choose(ReviewChoice::Pending);
            }
        }
    }
    manual.extend(units);
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CropApproval {
    crop: BoxN,
    source_version: SourceVersion,
    manual_angle: Option<f32>,
}

/// A decision on a located QA residue, never a freely drawn erase rectangle.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PixelCleanup {
    #[serde(default)]
    pub component: Option<[u8; 32]>,
    #[serde(default)]
    pub keep: bool,
    pub rect: BoxN,
    pub reason: String,
    pub source: Source,
    pub version: SourceVersion,
    pub crop: BoxN,
}
impl PixelCleanup {
    pub(crate) fn same_target(&self, prior: &Self) -> bool {
        self.component == prior.component
            && self.rect == prior.rect
            && self.reason == prior.reason
            && self.source == prior.source
            && self.version == prior.version
            && self.crop == prior.crop
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Page {
    #[serde(skip)]
    pub review_epoch: u64,
    pub id: usize,
    pub label: String,
    pub source: Source,
    pub selected: bool,
    pub crop: BoxN,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub crop_approval: Option<CropApproval>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub readout_links: Vec<readouts::ReadoutLink>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pixel_cleanups: Vec<PixelCleanup>,
    /// The original decision before a verified OCR recovery changed the action.
    /// Keep the stable occurrence ID, without attributing the new action to the user.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub(crate) ocr_reclassifications: std::collections::BTreeMap<u64, ReviewChoice>,
    pub regions: Vec<Region>,
    pub analyzed: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub analysis_recognition: Option<Vec<u8>>,
    #[serde(default)]
    pub pipeline_version: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub analysis_source_version: Option<SourceVersion>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub analysis_crop: Option<BoxN>,
    /// RGB bytes of the prepared image, including pages prepared off-screen.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) preview_pixels: Option<[u8; 32]>,
    pub angle: f32,
    #[serde(default)]
    pub manual_angle: bool,
    pub warnings: Vec<String>,
}
static NEXT_REVIEW_EPOCH: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
impl Page {
    pub fn touch_review(&mut self) {
        self.review_epoch = NEXT_REVIEW_EPOCH.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }
    pub(crate) fn from_source(id: usize, label: String, source: Source) -> Self {
        let source_version = source.version().ok();
        Self {
            review_epoch: NEXT_REVIEW_EPOCH.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            id,
            label,
            source,
            selected: false,
            crop: BoxN::default(),
            crop_approval: None,
            readout_links: Vec::new(),
            pixel_cleanups: Vec::new(),
            ocr_reclassifications: Default::default(),
            regions: vec![],
            analyzed: false,
            analysis_recognition: None,
            pipeline_version: crate::versions::PAGE_ANALYSIS,
            analysis_source_version: source_version,
            analysis_crop: None,
            preview_pixels: None,
            angle: 0.,
            manual_angle: false,
            warnings: vec![],
        }
    }
    pub fn crop_confirmed(&self) -> bool {
        self.crop_confirmed_at(self.source.version().ok())
    }
    pub(crate) fn crop_confirmed_at(&self, version: Option<SourceVersion>) -> bool {
        self.crop_approval.as_ref().is_some_and(|approval| {
            self.crop == approval.crop
                && version == Some(approval.source_version)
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
    pub(crate) fn source_warning_once(&mut self, message: &str) {
        // Older save/reopen cycles may already contain multiple copies.
        let mut seen = false;
        self.warnings
            .retain(|warning| warning != message || !std::mem::replace(&mut seen, true));
        if !seen {
            self.warnings.push(message.to_owned());
        }
    }

    pub fn normalize_loaded_session(&mut self) {
        self.touch_review();
        // Old sessions could append contradictory decisions for one component.
        // Keep the last decision without changing the order of other targets.
        if self.pixel_cleanups.len() > 1 {
            let mut unique = Vec::with_capacity(self.pixel_cleanups.len());
            for decision in self.pixel_cleanups.drain(..).rev() {
                if !unique.iter().any(|prior| decision.same_target(prior)) {
                    unique.push(decision);
                }
            }
            unique.reverse();
            self.pixel_cleanups = unique;
        }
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
                let manual = region.manual;
                region.choose(choice);
                region.manual = manual;
            }
        }
        if self.analysis_source_version.is_none() && self.angle.is_finite() && self.angle != 0. {
            self.manual_angle = true;
        }
        if self.pipeline_version != crate::versions::PAGE_ANALYSIS {
            self.analyzed = false;
            self.pixel_cleanups.clear();
            self.crop_approval = None;
            let notice =
                "Sessão de versão anterior: execute o OCR novamente para validar os limites numéricos.";
            if !self.warnings.iter().any(|w| w == notice) {
                self.warnings.push(notice.into());
            }
        } else if self.analyzed && self.analysis_source_version.is_none() {
            self.analyzed = false;
            self.source_warning_once(
                "Sessão sem identificação da origem analisada: o OCR será validado novamente.",
            );
        }
        self.apply_operational_policy();
    }

    pub fn apply_operational_policy(&mut self) -> bool {
        let mut changed = false;
        let mut legacy = false;
        let anchored: std::collections::HashSet<_> = readouts::occurrences(self)
            .into_iter()
            .filter(|link| link.tag.is_some() && link.unit.is_some())
            .map(|link| link.value)
            .collect();
        for (index, region) in self.regions.iter_mut().enumerate() {
            let before = (
                region.remove,
                region.review_choice,
                region.removal_requested,
            );
            let previous = region.review_choice;
            let removed_unit = region.kind == Kind::Unit && region.remove;
            if anchored.contains(&index)
                && region.kind == Kind::Value
                && region.numeric_only
                && region.independently_confirmed
                && region.numeric_value()
            {
                region.removal_requested = true;
            }
            region.apply_operational_policy();
            if before
                != (
                    region.remove,
                    region.review_choice,
                    region.removal_requested,
                )
            {
                changed = true;
                legacy |= removed_unit || previous.is_some();
            }
        }
        if legacy {
            let notice = "Política automática aplicada: unidades sempre mantidas; decisões antigas sobre leituras confirmadas, modos e alarmes foram atualizadas.";
            if !self.warnings.iter().any(|warning| warning == notice) {
                self.warnings.push(notice.into());
            }
        }
        if changed {
            self.touch_review();
        }
        changed
    }
    /// Invalidate source-bound evidence before matching prior decisions against
    /// a fresh recognition. Retain old text only for the identity comparison.
    pub fn prepare_changed_source(&mut self, current: SourceVersion) -> bool {
        let changed = self
            .analysis_source_version
            .map_or(!self.regions.is_empty(), |old| old != current);
        if changed {
            self.pixel_cleanups.clear();
            self.readout_links.clear();
            for region in &mut self.regions {
                if region.manual {
                    region.invalidate_active_alarm_proof();
                }
            }
        }
        changed
    }
    pub fn set_crop(&mut self, crop: BoxN) {
        if crop.valid() && self.crop != crop {
            self.readout_links.clear();
            self.pixel_cleanups.clear();
            self.touch_review();
            self.crop_approval = None;
            self.crop = crop;
            self.regions.retain(|region| region.manual);
            for region in &mut self.regions {
                region.invalidate_active_alarm_proof();
            }
            self.analyzed = false;
            self.angle = 0.;
            self.manual_angle = false;
        }
    }
    /// Keep explicit user decisions and resolve legacy/generic manual value masks into OCR numbers.
    pub fn replace_ocr_regions(&mut self, mut detected: Vec<Region>) {
        self.touch_review();
        let mut manual: Vec<_> = self.regions.iter().filter(|r| r.manual).cloned().collect();
        for region in &mut manual {
            if region.kind == Kind::ActiveAlarm {
                // A new OCR pass must supply current slot proof. The old choice
                // alone cannot preserve evidence from another image or model.
                region.independently_confirmed = false;
            }
        }
        // Preserve the worker's identities when delivering the same recognition to
        // the UI, but never collide with an unrelated manual/cache occurrence.
        let mut used: std::collections::HashSet<_> = manual.iter().map(|r| r.uid).collect();
        for r in &mut detected {
            if !used.insert(r.uid) {
                r.uid = new_region_id();
                used.insert(r.uid);
            }
        }
        migrate_recovered_decisions(&mut manual, &mut detected, &mut self.ocr_reclassifications);
        let mut unresolved_manual = Vec::new();
        let mut keep_manual = Vec::new();
        // A single match for each mask is still ambiguous when two masks
        // refer to the same OCR glyph. Claim both ways before changing UIDs.
        let generic: Vec<_> = manual
            .iter()
            .filter(|r| r.kind == Kind::Value && !r.numeric_only)
            .map(|r| r.rect)
            .collect();
        let disputed: std::collections::HashSet<_> = detected
            .iter()
            .filter(|r| {
                generic.len() > 1
                    && generic
                        .iter()
                        .filter(|&&area| matches_manual_value(r, area))
                        .nth(1)
                        .is_some()
            })
            .map(|r| r.uid)
            .collect();
        for mut m in manual {
            if m.kind == Kind::ActiveAlarm
                && !seals::proven_active_alarm(&m)
                && m.review_choice != Some(ReviewChoice::Keep)
            {
                m.choose(ReviewChoice::Pending);
            }
            if m.kind == Kind::Value && !m.numeric_only {
                let matches: Vec<_> = detected
                    .iter()
                    .enumerate()
                    .filter(|(_, r)| matches_manual_value(r, m.rect))
                    .map(|(i, _)| i)
                    .collect();
                let unique = matches
                    .first()
                    .copied()
                    .filter(|&i| matches.len() == 1 && !disputed.contains(&detected[i].uid));
                if let Some(index) = unique {
                    let r = &mut detected[index];
                    let resolved_pending = m.review_choice == Some(ReviewChoice::Pending)
                        && r.review_choice != Some(ReviewChoice::Pending)
                        && r.independently_confirmed
                        && r.confidence.unwrap_or(0.) >= 0.9
                        && crate::numeric::is_standalone_numeric(&r.text);
                    r.uid = m.uid;
                    r.removal_requested = m.removal_requested;
                    r.remove = m.remove;
                    r.manual = true;
                    r.review_choice = m.review_choice;
                    if resolved_pending {
                        self.ocr_reclassifications
                            .insert(m.uid, ReviewChoice::Pending);
                        r.remove = true;
                        r.removal_requested = true;
                        r.review_choice = Some(ReviewChoice::Remove);
                    }
                } else {
                    let mut pending = m;
                    pending.choose(ReviewChoice::Pending);
                    unresolved_manual.push(pending);
                }
            } else {
                keep_manual.push(m);
            }
        }
        detected.retain(|r| {
            !disputed.contains(&r.uid)
                && !keep_manual.iter().any(|m| {
                    m.rect
                        .contains(r.rect.x + r.rect.w / 2., r.rect.y + r.rect.h / 2.)
                        && (m.kind != Kind::Value || !m.text.is_empty())
                })
        });
        detected.extend(keep_manual);
        detected.extend(unresolved_manual);
        readouts::preserve_linked_ids(&self.regions, &self.readout_links, &mut detected);
        self.regions = detected;
        self.pipeline_version = crate::versions::PAGE_ANALYSIS;
        self.apply_operational_policy();
        self.prune_ocr_reclassifications();
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum OutputFormat {
    Png,
    Jpeg,
    #[default]
    Both,
}
impl OutputFormat {
    pub fn name(self) -> &'static str {
        match self {
            Self::Jpeg => "JPG",
            Self::Png => "PNG sem perdas + Excel",
            Self::Both => "PNG sem perdas + JPG + Excel",
        }
    }
}

fn yes() -> bool {
    true
}

fn bundle_format<'de, D: serde::Deserializer<'de>>(d: D) -> Result<OutputFormat, D::Error> {
    let _legacy = OutputFormat::deserialize(d)?;
    Ok(OutputFormat::Both)
}
fn fixed_quality<'de, D: serde::Deserializer<'de>>(d: D) -> Result<u8, D::Error> {
    let _legacy = u8::deserialize(d)?;
    Ok(100)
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
    pub safety_seals: seals::SealPolicy,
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
    #[serde(deserialize_with = "bundle_format")]
    pub output_format: OutputFormat,
    #[serde(deserialize_with = "resolution::pi_vision_only")]
    pub resolution: OutputResolution,
    /// Opt-in canvas. Legacy resolution values never change the baseline.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_canvas: Option<OutputResolution>,
    /// The historical format choice was ignored. Only this opt-in omits the JPEG copy.
    pub png_only: bool,
    #[serde(deserialize_with = "fixed_quality")]
    pub quality: u8,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            background: None,
            background_snap: false,
            value_placeholder: ValuePlaceholder::Off,
            placeholder_color: [150; 3],
            remove_values: true,
            remove_units: false,
            remove_dynamic_status: true,
            remove_colored_borders: true,
            safety_seals: seals::SealPolicy::Preserve,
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
            output_format: OutputFormat::Both,
            resolution: OutputResolution::PiVision3072x1806,
            output_canvas: None,
            png_only: false,
            quality: 100,
        }
    }
}
impl Settings {
    /// Mandatory operational policy. Reference rendering deliberately accepts
    /// literal settings so diagnostics can compare against preserved values.
    pub fn operational(&self) -> Self {
        let mut settings = self.clone();
        settings.remove_values = true;
        settings.remove_dynamic_status = true;
        settings.remove_units = false;
        settings.preserve_static_labels = true;
        settings.value_placeholder = ValuePlaceholder::Off;
        settings.remove_colored_borders = true;
        settings.trim_system_chrome = true;
        settings.clean_experion_controls = true;
        settings.background = settings
            .background
            .map(|color| [crate::pixel_ops::luma(color); 3]);
        settings
    }
    pub fn size(&self) -> (u32, u32) {
        self.output_canvas.unwrap_or_default().size()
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
        self.remove_values = false;
        self.remove_units = false;
        self.remove_dynamic_status = false;
        self.remove_colored_borders = false;
        self.safety_seals = seals::SealPolicy::Preserve;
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
        if self.safety_seals != seals::SealPolicy::Preserve {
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
        self.safety_seals = seals::SealPolicy::Preserve;
        self.preserve_static_labels = true;
        self.remove_units = false;
        self.experion_monochrome = false;
        self.value_placeholder = ValuePlaceholder::Off;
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

    fn audit_alarm() -> Region {
        let mut r = audit_reading();
        r.kind = Kind::ActiveAlarm;
        r.text = "L".into();
        r.numeric_only = false;
        r.number_bbox = None;
        r.confidence = None;
        r.choose(ReviewChoice::Remove);
        r
    }

    #[test]
    fn reviewed_alarm_reocr_renews_only_unique_current_slot_evidence() {
        for choice in [
            ReviewChoice::Keep,
            ReviewChoice::Pending,
            ReviewChoice::Remove,
        ] {
            for scenario in 0..8 {
                let mut old = audit_alarm();
                old.choose(choice);
                let uid = old.uid;
                let mut current = old.clone();
                current.uid = new_region_id();
                current.manual = false;
                current.remove = true;
                current.removal_requested = true;
                current.review_choice = None;
                match scenario {
                    2 => current.independently_confirmed = false,
                    3 => current.kind = Kind::Alarm,
                    4 => current.text = "H".into(),
                    5 => current.rect.x += 0.3,
                    7 => current.review_choice = Some(ReviewChoice::Pending),
                    _ => {}
                }
                let mut recognized = if scenario == 1 {
                    vec![]
                } else {
                    vec![current.clone()]
                };
                if scenario == 6 {
                    current.uid = new_region_id();
                    recognized.push(current);
                }
                let mut page = Page::new(
                    0,
                    "renew alarm evidence".into(),
                    Source::Image("unused.png".into()),
                );
                page.regions.push(old);
                page.replace_ocr_regions(recognized);
                let renewed = page.regions.iter().find(|r| r.uid == uid).unwrap();
                assert!(renewed.manual);
                if scenario == 0 {
                    assert!(crate::safety::proven_active_alarm(renewed));
                    let expected = match choice {
                        ReviewChoice::Pending => ReviewChoice::Pending,
                        _ => ReviewChoice::Keep,
                    };
                    assert_eq!(renewed.review_choice, Some(expected));
                    assert!(crate::safety::preserved_alarm_limit(renewed) && !renewed.remove);
                } else {
                    assert!(
                        !crate::safety::proven_active_alarm(renewed),
                        "{choice:?} scenario {scenario}"
                    );
                    assert!(!renewed.remove);
                    assert_eq!(
                        renewed.review_choice,
                        Some(if choice == ReviewChoice::Keep {
                            ReviewChoice::Keep
                        } else {
                            ReviewChoice::Pending
                        })
                    );
                }
            }
        }
    }

    #[test]
    fn changed_source_and_crop_invalidate_manual_alarm_proof_before_reocr() {
        for changed_source in [false, true] {
            let mut removed = audit_alarm();
            removed.choose(ReviewChoice::Remove);
            let mut kept = removed.clone();
            kept.uid = new_region_id();
            kept.rect.x += 0.3;
            kept.choose(ReviewChoice::Keep);
            let mut unit = removed.clone();
            unit.uid = new_region_id();
            unit.kind = Kind::Unit;
            unit.rect.x += 0.5;
            unit.choose(ReviewChoice::Keep);
            let original_unit = unit.clone();
            let mut current = removed.clone();
            current.uid = new_region_id();
            current.manual = false;
            current.review_choice = None;
            let mut page = Page::new(
                0,
                "changed alarm source".into(),
                Source::Image("unused.png".into()),
            );
            page.regions = vec![removed.clone(), kept.clone(), unit];
            page.analysis_source_version = Some(SourceVersion {
                length: 1,
                modified: None,
                sha256: Some([1; 32]),
            });
            if changed_source {
                assert!(page.prepare_changed_source(SourceVersion {
                    length: 2,
                    modified: None,
                    sha256: Some([2; 32])
                }));
            } else {
                page.set_crop(BoxN {
                    x: 0.05,
                    y: 0.,
                    w: 0.95,
                    h: 1.,
                });
            }
            assert!(!crate::safety::proven_active_alarm(&page.regions[0]));
            assert!(!crate::safety::proven_active_alarm(&page.regions[1]));
            assert_eq!(page.regions[0].review_choice, Some(ReviewChoice::Pending));
            assert_eq!(page.regions[1].review_choice, Some(ReviewChoice::Keep));
            assert_eq!(page.regions[2], original_unit);
            page.replace_ocr_regions(vec![current]);
            let renewed = page
                .regions
                .iter_mut()
                .find(|r| r.uid == removed.uid)
                .unwrap();
            assert!(crate::safety::proven_active_alarm(renewed));
            assert!(!renewed.remove);
            assert_eq!(renewed.review_choice, Some(ReviewChoice::Pending));
            renewed.choose(ReviewChoice::Remove);
            renewed.apply_operational_policy();
            assert!(crate::safety::preserved_alarm_limit(renewed) && !renewed.remove);
            let kept = page.regions.iter().find(|r| r.uid == kept.uid).unwrap();
            assert!(!kept.remove && kept.review_choice == Some(ReviewChoice::Keep));
        }
    }

    fn recovered_unit_fixture(choice: ReviewChoice) -> (Region, Region, Region) {
        let mut old = audit_reading();
        old.kind = Kind::Label;
        old.text = ") m3/hr".into();
        old.numeric_only = false;
        old.number_bbox = None;
        old.independently_confirmed = false;
        old.rect = BoxN {
            x: 1822. / 6152.,
            y: 2565. / 3379.,
            w: 129. / 6152.,
            h: 47. / 3379.,
        };
        old.choose(ReviewChoice::Remove);
        old.choose(choice);
        let mut value = audit_reading();
        value.manual = false;
        value.remove = true;
        value.confidence = Some(0.99);
        value.text = "0".into();
        value.rect = BoxN {
            x: 1803. / 6152.,
            y: 2567. / 3379.,
            w: 27. / 6152.,
            h: 40. / 3379.,
        };
        value.number_bbox = Some(value.rect);
        let mut unit = value.clone();
        unit.uid = new_region_id();
        unit.kind = Kind::Unit;
        unit.text = "m3/hr".into();
        unit.remove = false;
        unit.numeric_only = false;
        unit.number_bbox = None;
        unit.rect = BoxN {
            x: 1838. / 6152.,
            y: 2567. / 3379.,
            w: 108. / 6152.,
            h: 40. / 3379.,
        };
        (old, value, unit)
    }

    #[test]
    fn recovered_readout_migrates_a_clipped_label_identity_to_automatic_value_and_kept_unit() {
        for choice in [
            ReviewChoice::Keep,
            ReviewChoice::Pending,
            ReviewChoice::Remove,
        ] {
            let (old, value, unit) = recovered_unit_fixture(choice);
            assert!(
                !old.rect.contains_center(value.rect),
                "The real zero expands left of the old label"
            );
            let mut page = Page::new(0, "readout".into(), Source::Image("unused.png".into()));
            page.regions = vec![old.clone()];
            for _ in 0..2 {
                page.replace_ocr_regions(vec![value.clone(), unit.clone()]);
                assert_eq!(page.regions.len(), 2);
                let migrated = page.regions.iter().find(|r| r.kind == Kind::Value).unwrap();
                assert_eq!(migrated.uid, old.uid);
                assert_eq!(migrated.text, "0");
                assert_eq!(migrated.rect, value.rect);
                assert_eq!(migrated.review_choice, Some(ReviewChoice::Remove));
                assert!(migrated.remove && migrated.removal_requested);
                assert!(migrated.manual && migrated.numeric_only);
                assert_eq!(
                    page.ocr_reclassified(migrated),
                    choice != ReviewChoice::Remove
                );
                assert_eq!(
                    page.ocr_reclassifications.get(&old.uid).copied(),
                    (choice != ReviewChoice::Remove).then_some(choice)
                );
                let engineering = page.regions.iter().find(|r| r.kind == Kind::Unit).unwrap();
                assert_eq!(engineering.review_choice, Some(ReviewChoice::Keep));
                assert!(!engineering.manual && !engineering.remove);
                assert!(!engineering.removal_requested && !engineering.authorized_for_removal());
                assert_eq!(engineering.rect, unit.rect);
                assert_eq!(engineering.uid, unit.uid);
            }
            let mut restored: Page =
                serde_json::from_slice(&serde_json::to_vec(&page).unwrap()).unwrap();
            restored.clear_ocr_reclassification(old.uid);
            assert!(restored.ocr_reclassifications.is_empty());
        }
    }

    #[test]
    fn recovered_readout_does_not_apply_a_decision_to_the_neighboring_field() {
        let (old, value, unit) = recovered_unit_fixture(ReviewChoice::Keep);
        let mut neighbor = value.clone();
        neighbor.uid = new_region_id();
        neighbor.rect.x += 0.03;
        neighbor.number_bbox = Some(neighbor.rect);
        let mut neighbor_unit = unit.clone();
        neighbor_unit.uid = new_region_id();
        neighbor_unit.rect.x += 0.03;
        let mut page = Page::new(0, "readout".into(), Source::Image("unused.png".into()));
        page.regions = vec![old];
        page.replace_ocr_regions(vec![value, unit, neighbor.clone(), neighbor_unit]);
        let untouched = page.regions.iter().find(|r| r.uid == neighbor.uid).unwrap();
        assert!(untouched.remove && !untouched.manual);
        assert_eq!(untouched.review_choice, Some(ReviewChoice::Remove));
        assert_eq!(untouched.rect, neighbor.rect);
    }

    #[test]
    fn an_attached_ambiguous_prefix_migrates_only_with_a_unique_proved_number_and_unit() {
        assert_eq!(unresolved_readout_unit("OBar"), Some("Bar"));
        assert_eq!(unresolved_readout_unit("1lp"), Some("lp"));
        assert_eq!(unresolved_readout_unit("O Bar"), Some("Bar"));
        for text in ["OBAR-PUMP", "NORMAL", "MODULE1", "BAR", "PI-1001-01"] {
            assert!(unresolved_readout_unit(text).is_none());
        }
        for proved in [false, true] {
            let (mut old, mut value, mut unit) = recovered_unit_fixture(ReviewChoice::Keep);
            old.text = "OBar".into();
            unit.text = "Bar".into();
            value.text = "0".into();
            value.independently_confirmed = proved;
            let mut page = Page::new(0, "attached reading".into(), Source::Image("unused".into()));
            page.regions = vec![old.clone()];
            page.replace_ocr_regions(vec![value, unit]);
            let retained = page.regions.iter().find(|r| r.uid == old.uid).unwrap();
            assert_eq!(
                retained.kind,
                if proved { Kind::Value } else { Kind::Label }
            );
        }
    }

    #[test]
    fn ambiguous_or_unconfirmed_readout_pairs_remain_conservative() {
        for scenario in 0..3 {
            let (old, value, mut unit) = recovered_unit_fixture(ReviewChoice::Remove);
            let mut detected = vec![value, unit.clone()];
            if scenario == 0 {
                unit.uid = new_region_id();
                detected.push(unit);
            } else if scenario == 1 {
                detected[1].independently_confirmed = false;
            } else {
                detected[1].rect.x = detected[0].rect.x + detected[0].rect.w - 1. / 6152.;
            }
            let mut page = Page::new(0, "readout".into(), Source::Image("unused.png".into()));
            page.regions = vec![old.clone()];
            page.replace_ocr_regions(detected);
            assert_eq!(
                page.regions
                    .iter()
                    .filter(|r| r.kind == Kind::Value)
                    .count(),
                1
            );
            assert!(page
                .regions
                .iter()
                .filter(|r| r.kind == Kind::Value)
                .all(|r| { r.review_choice == Some(ReviewChoice::Pending) && !r.remove }));
            let conserved = page.regions.iter().find(|r| r.uid == old.uid).unwrap();
            assert_eq!(conserved.kind, Kind::Label);
            assert_eq!(conserved.rect, old.rect);
            assert_eq!(conserved.review_choice, Some(ReviewChoice::Pending));
            page.apply_operational_policy();
            assert!(page.regions.iter().all(|r| !r.remove));
            assert!(crate::review::first_requested_issue(&page, &Settings::default()).is_some());
        }
    }

    #[test]
    fn recovered_parent_cannot_override_an_existing_value_or_unit_decision_by_vector_order() {
        let (label, value, unit) = recovered_unit_fixture(ReviewChoice::Keep);
        let mut selected_value = value.clone();
        selected_value.uid = new_region_id();
        selected_value.choose(ReviewChoice::Remove);
        let mut kept_unit = unit.clone();
        kept_unit.uid = new_region_id();
        kept_unit.choose(ReviewChoice::Keep);
        let originals = [label.clone(), selected_value.clone(), kept_unit.clone()];
        let mut neighbor = value.clone();
        neighbor.uid = new_region_id();
        neighbor.rect.x += 0.03;
        neighbor.number_bbox = Some(neighbor.rect);
        let mut neighbor_unit = unit.clone();
        neighbor_unit.uid = new_region_id();
        neighbor_unit.rect.x += 0.03;
        for order in [[0, 1, 2], [2, 1, 0], [1, 0, 2]] {
            let mut page = Page::new(0, "conflict".into(), Source::Image("unused.png".into()));
            page.regions = order
                .into_iter()
                .map(|index| originals[index].clone())
                .collect();
            page.replace_ocr_regions(vec![
                value.clone(),
                unit.clone(),
                neighbor.clone(),
                neighbor_unit.clone(),
            ]);
            assert_eq!(page.regions.len(), 5);
            let conserved = page.regions.iter().find(|r| r.uid == label.uid).unwrap();
            assert_eq!(conserved.kind, Kind::Label);
            assert_eq!(conserved.rect, label.rect);
            assert_eq!(conserved.review_choice, Some(ReviewChoice::Keep));
            let pending = page
                .regions
                .iter()
                .find(|r| r.uid == selected_value.uid)
                .unwrap();
            assert_eq!(pending.rect, selected_value.rect);
            assert_eq!(pending.review_choice, Some(ReviewChoice::Pending));
            assert!(!pending.remove);
            let engineering = page
                .regions
                .iter()
                .find(|r| r.uid == kept_unit.uid)
                .unwrap();
            assert_eq!(engineering.rect, kept_unit.rect);
            assert_eq!(engineering.review_choice, Some(ReviewChoice::Keep));
            let untouched = page.regions.iter().find(|r| r.uid == neighbor.uid).unwrap();
            assert!(untouched.remove && !untouched.manual);
        }
    }

    #[test]
    fn recovered_pending_value_needs_unique_current_proof_before_automatic_removal() {
        for scenario in 0..4 {
            let mut old = audit_reading();
            old.choose(ReviewChoice::Remove);
            old.choose(ReviewChoice::Pending);
            let mut current = old.clone();
            current.uid = new_region_id();
            current.manual = false;
            current.text = "29".into();
            current.remove = true;
            current.review_choice = None;
            current.confidence = Some(0.99);
            if scenario == 1 {
                current.independently_confirmed = false;
            } else if scenario == 3 {
                current.choose(ReviewChoice::Pending);
                current.manual = false;
            }
            let mut neighbor = current.clone();
            neighbor.uid = new_region_id();
            neighbor.review_choice = None;
            neighbor.remove = true;
            neighbor.independently_confirmed = true;
            neighbor.rect.x += 0.2;
            neighbor.number_bbox = Some(neighbor.rect);
            let mut detected = vec![current.clone(), neighbor.clone()];
            if scenario == 2 {
                let mut duplicate = current.clone();
                duplicate.uid = new_region_id();
                detected.push(duplicate);
            }
            let mut page = Page::new(0, "retry".into(), Source::Image("unused.png".into()));
            page.regions = vec![old.clone()];
            page.replace_ocr_regions(detected);
            let migrated = page.regions.iter().find(|r| r.uid == old.uid).unwrap();
            assert_eq!(migrated.rect, old.rect);
            if scenario == 0 {
                assert_eq!(migrated.text, "29");
                assert!(migrated.authorized_for_removal());
                assert_eq!(migrated.review_choice, Some(ReviewChoice::Remove));
            } else {
                assert_eq!(migrated.text, old.text);
                assert!(!migrated.remove);
                assert_eq!(migrated.review_choice, Some(ReviewChoice::Pending));
                assert!(
                    crate::review::first_requested_issue(&page, &Settings::default()).is_some()
                );
            }
            let untouched = page.regions.iter().find(|r| r.uid == neighbor.uid).unwrap();
            assert!(!untouched.manual && untouched.remove);
            assert_eq!(untouched.text, neighbor.text);
        }
    }

    #[test]
    fn recovered_generic_pending_needs_independent_proof_and_keeps_unproved_analysis_pending() {
        for proved in [false, true] {
            let mut old = audit_reading();
            old.text.clear();
            old.numeric_only = false;
            old.number_bbox = None;
            old.choose(ReviewChoice::Remove);
            old.choose(ReviewChoice::Pending);
            let mut current = audit_reading();
            current.manual = false;
            current.confidence = Some(0.99);
            current.independently_confirmed = proved;
            let mut page = Page::new(0, "retry mask".into(), Source::Image("unused.png".into()));
            page.regions = vec![old.clone()];
            page.replace_ocr_regions(vec![current]);
            assert_eq!(page.regions.len(), 1);
            let migrated = &page.regions[0];
            assert_eq!(migrated.uid, old.uid);
            assert!(migrated.numeric_only);
            assert_eq!(migrated.remove, proved);
            assert_eq!(
                migrated.review_choice,
                Some(if proved {
                    ReviewChoice::Remove
                } else {
                    ReviewChoice::Pending
                })
            );
            assert_eq!(crate::review::issue(&page, 0).is_some(), !proved);
        }
    }

    #[test]
    fn colliding_generic_masks_do_not_overwrite_one_another_on_repeated_ocr() {
        let mut first = audit_reading();
        first.text.clear();
        first.numeric_only = false;
        first.number_bbox = None;
        first.choose(ReviewChoice::Remove);
        first.choose(ReviewChoice::Pending);
        let mut second = first.clone();
        second.uid = new_region_id();
        let mut detected = audit_reading();
        detected.manual = false;
        detected.remove = true;
        detected.confidence = Some(0.99);
        let mut neighbor = detected.clone();
        neighbor.uid = new_region_id();
        neighbor.rect.x += 0.3;
        neighbor.number_bbox = Some(neighbor.rect);
        for reverse in [false, true] {
            let mut page = Page::new(0, "overlap".into(), Source::Image("unused".into()));
            page.regions = vec![first.clone(), second.clone()];
            if reverse {
                page.regions.reverse();
            }
            for _ in 0..2 {
                page.replace_ocr_regions(vec![detected.clone(), neighbor.clone()]);
                for old in [&first, &second] {
                    let restored = page.regions.iter().find(|r| r.uid == old.uid).unwrap();
                    assert_eq!(restored.review_choice, Some(ReviewChoice::Pending));
                    assert!(!restored.remove && restored.manual);
                }
                assert!(page
                    .regions
                    .iter()
                    .all(|r| !r.remove || r.uid == neighbor.uid));
                let separate = page.regions.iter().find(|r| r.uid == neighbor.uid).unwrap();
                assert!(separate.authorized_for_removal() && !separate.manual);
                assert_eq!(page.regions.len(), 3);
            }
        }
    }

    #[test]
    fn kept_compound_without_visible_split_stays_kept_across_render_and_restore() {
        let original = image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(
            400,
            250,
            image::Rgb([192; 3]),
        ));
        for choice in [
            ReviewChoice::Keep,
            ReviewChoice::Pending,
            ReviewChoice::Remove,
        ] {
            let mut old = audit_reading();
            old.text = "28 bar".into();
            old.number_bbox = None;
            old.choose(ReviewChoice::Remove);
            old.choose(choice);
            let mut page = Page::new(0, "compound".into(), Source::Image("unused".into()));
            page.regions = vec![old.clone()];
            for _ in 0..2 {
                page.normalize_loaded_session();
                page = crate::processing::operational_page(&original, &page);
                assert_eq!(page.regions.len(), 1);
                let row = &page.regions[0];
                assert!(!row.remove && !row.authorized_for_removal());
                if choice == ReviewChoice::Keep {
                    assert_eq!(row, &old);
                    assert!(crate::review::issue(&page, 0).is_none());
                } else {
                    assert_eq!(row.review_choice, Some(ReviewChoice::Pending));
                    assert!(row.removal_requested && crate::review::issue(&page, 0).is_some());
                }
            }
        }
    }

    fn recovered_mode_fixture(choice: ReviewChoice) -> (Region, Region) {
        let mut old = audit_reading();
        old.kind = Kind::Status;
        old.text = "M".into();
        old.numeric_only = false;
        old.number_bbox = None;
        old.rect = BoxN {
            x: 5713. / 6124.,
            y: 1160. / 3398.,
            w: 9. / 6124.,
            h: 54. / 3398.,
        };
        old.choose(ReviewChoice::Remove);
        old.choose(choice);
        let mut mode = old.clone();
        mode.uid = new_region_id();
        mode.manual = false;
        mode.review_choice = None;
        mode.remove = true;
        mode.confidence = Some(0.99);
        mode.text = "M*".into();
        mode.rect = BoxN {
            x: 5697. / 6124.,
            y: 1162. / 3398.,
            w: 86. / 6124.,
            h: 50. / 3398.,
        };
        (old, mode)
    }

    #[test]
    fn recovered_mode_expands_the_same_identity_and_migrates_legacy_choices_to_automatic() {
        for choice in [
            ReviewChoice::Keep,
            ReviewChoice::Pending,
            ReviewChoice::Remove,
        ] {
            let (old, mode) = recovered_mode_fixture(choice);
            assert!(!old.rect.contains_center(mode.rect));
            let mut neighbor = mode.clone();
            neighbor.uid = new_region_id();
            neighbor.rect.x += 100. / 6124.;
            let mut page = Page::new(0, "modes".into(), Source::Image("unused.png".into()));
            page.regions = vec![old.clone()];
            for _ in 0..2 {
                page.replace_ocr_regions(vec![mode.clone(), neighbor.clone()]);
                assert_eq!(page.regions.len(), 2);
                let migrated = page.regions.iter().find(|r| r.uid == old.uid).unwrap();
                assert_eq!(migrated.text, "M*");
                assert_eq!(migrated.rect, mode.rect);
                assert_eq!(migrated.review_choice, Some(ReviewChoice::Remove));
                assert!(migrated.remove && migrated.removal_requested);
                let untouched = page.regions.iter().find(|r| r.uid == neighbor.uid).unwrap();
                assert!(untouched.remove && !untouched.manual);
            }
        }
    }

    #[test]
    fn ambiguous_mode_identity_never_leaves_a_widened_automatic_removal() {
        let (old, mode) = recovered_mode_fixture(ReviewChoice::Remove);
        let mut duplicate = mode.clone();
        duplicate.uid = new_region_id();
        duplicate.rect.x += 1. / 6124.;
        let mut page = Page::new(0, "modes".into(), Source::Image("unused.png".into()));
        page.regions = vec![old.clone()];
        page.replace_ocr_regions(vec![mode, duplicate]);
        assert!(page.regions.iter().all(|r| !r.remove));
        let conserved = page.regions.iter().find(|r| r.uid == old.uid).unwrap();
        assert_eq!(conserved.rect, old.rect);
        assert_eq!(conserved.review_choice, Some(ReviewChoice::Pending));
        page.apply_operational_policy();
        assert!(page.regions.iter().all(|r| !r.remove));
        assert!(crate::review::first_requested_issue(&page, &Settings::default()).is_some());
    }

    fn recovered_override_fixture(choice: ReviewChoice) -> (Region, Region) {
        let mut old = audit_reading();
        old.kind = Kind::Label;
        old.text = "MSU".into();
        old.numeric_only = false;
        old.number_bbox = None;
        old.rect = BoxN {
            x: 851. / 6124.,
            y: 1389. / 3398.,
            w: 113. / 6124.,
            h: 44. / 3398.,
        };
        old.choose(ReviewChoice::Remove);
        old.choose(choice);
        let mut complete = old.clone();
        complete.uid = new_region_id();
        complete.kind = Kind::Status;
        complete.text = "MSUO".into();
        complete.rect = BoxN {
            x: 860. / 6124.,
            y: 1382. / 3398.,
            w: 132. / 6124.,
            h: 56. / 3398.,
        };
        complete.manual = false;
        complete.remove = true;
        complete.review_choice = None;
        complete.confidence = Some(0.99);
        (old, complete)
    }

    #[test]
    fn recovered_canvas_override_keeps_its_identity_and_full_frame_under_automatic_policy() {
        for choice in [
            ReviewChoice::Keep,
            ReviewChoice::Pending,
            ReviewChoice::Remove,
        ] {
            let (old, complete) = recovered_override_fixture(choice);
            let mut neighbor = complete.clone();
            neighbor.uid = new_region_id();
            neighbor.rect.x += 180. / 6124.;
            let mut page = Page::new(0, "override".into(), Source::Image("unused".into()));
            page.regions = vec![old.clone()];
            for _ in 0..2 {
                page.replace_ocr_regions(vec![complete.clone(), neighbor.clone()]);
                assert_eq!(page.regions.len(), 2);
                let migrated = page.regions.iter().find(|r| r.uid == old.uid).unwrap();
                assert_eq!(migrated.kind, Kind::Status);
                assert_eq!(migrated.text, "MSUO");
                assert_eq!(migrated.rect, complete.rect);
                assert_eq!(migrated.review_choice, Some(ReviewChoice::Keep));
                assert!(!migrated.remove && !migrated.removal_requested);
                let untouched = page.regions.iter().find(|r| r.uid == neighbor.uid).unwrap();
                assert!(!untouched.remove && !untouched.manual);
                assert_eq!(untouched.review_choice, Some(ReviewChoice::Keep));
            }
        }
    }

    #[test]
    fn ambiguous_or_unproved_canvas_override_keeps_the_old_label_conservative() {
        for duplicate in [false, true] {
            let (old, mut complete) = recovered_override_fixture(ReviewChoice::Remove);
            let mut detected = Vec::new();
            if duplicate {
                let mut other = complete.clone();
                other.uid = new_region_id();
                other.rect.x += 1. / 6124.;
                detected.push(other);
            } else {
                complete.independently_confirmed = false;
            }
            detected.push(complete);
            let mut page = Page::new(0, "override".into(), Source::Image("unused".into()));
            page.regions = vec![old.clone()];
            page.replace_ocr_regions(detected);
            assert!(page.regions.iter().all(|r| !r.remove));
            let conserved = page.regions.iter().find(|r| r.uid == old.uid).unwrap();
            assert_eq!(conserved.kind, Kind::Label);
            assert_eq!(conserved.rect, old.rect);
            assert_eq!(conserved.review_choice, Some(ReviewChoice::Pending));
            page.apply_operational_policy();
            assert!(page.regions.iter().all(|r| !r.remove));
            assert!(crate::review::first_requested_issue(&page, &Settings::default()).is_some());
        }
    }

    #[test]
    fn recovery_does_not_expand_generic_protect_tags_or_prose_labels() {
        for (kind, text) in [
            (Kind::Protect, ") m3/hr"),
            (Kind::Tag, ") m3/hr"),
            (Kind::Label, "TOTAL m3/hr"),
        ] {
            let (mut old, value, unit) = recovered_unit_fixture(ReviewChoice::Keep);
            old.kind = kind;
            old.text = text.into();
            let mut page = Page::new(0, "protected".into(), Source::Image("unused.png".into()));
            page.regions = vec![old.clone()];
            page.replace_ocr_regions(vec![value, unit]);
            let conserved = page.regions.iter().find(|r| r.uid == old.uid).unwrap();
            assert_eq!(conserved.kind, kind);
            assert_eq!(conserved.text, text);
            assert_eq!(conserved.rect, old.rect);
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
    fn zero_parent_geometry_stays_finite_and_zero_detail_has_no_unsharp_pass() {
        let rect = BoxN {
            x: 0.1,
            y: 0.1,
            w: 0.1,
            h: 0.1,
        };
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
        assert_eq!(restored.quality, 100);
        assert_eq!(restored.detail, 0);
        assert_eq!(restored.output_format, OutputFormat::Both);
        let legacy: Settings = serde_json::from_str(
            r#"{"resolution":3,"output_format":"Both","txt":true,"xlsx":true}"#,
        )
        .unwrap();
        assert_eq!(legacy.resolution, OutputResolution::PiVision3072x1806);
        assert_eq!(legacy.output_format, OutputFormat::Both);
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

        // Legacy area decisions remain recoverable, but the current UI edits
        // only an already recognized occurrence.
        ocr_num.remove = false;
        page.regions = vec![ocr_num];
        page.regions[0].choose(ReviewChoice::Remove);
        assert_eq!(page.regions.len(), 1);
        assert!(page.regions[0].remove);
    }
}

//! Region semantics independent of OCR confidence sources and rendering.
use super::{Kind, Region, ReviewChoice, Settings};
use crate::domain_profile::{controller_suffix, ASUO, ESD, HIPPS, LCP, MOS, MSUO, PSD, UCP};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum SealPolicy {
    #[default]
    Preserve,
    Neutralize,
}

pub fn semantic_kind(text: &str) -> Option<Kind> {
    match text
        .trim()
        .trim_matches(['[', ']', '(', ')'])
        .to_ascii_uppercase()
        .as_str()
    {
        PSD | HIPPS | ESD => Some(Kind::Interlock),
        "L" | "LL" | "H" | "HH" => Some(Kind::Alarm),
        _ => None,
    }
}

/// Source evidence is independent of a later keep/remove decision. Choosing an
/// action marks the region manual; it must not discard unchanged slot evidence.
pub(crate) fn proven_active_alarm(region: &Region) -> bool {
    region.kind == Kind::ActiveAlarm
        && region.independently_confirmed
        && region.rect.valid()
        && matches!(region.text.as_str(), "L" | "LL" | "H" | "HH")
}

pub fn is_safety(region: &Region) -> bool {
    matches!(region.kind, Kind::Interlock | Kind::Alarm)
        || preserved_badge(region)
        || (region.kind != Kind::Unit && semantic_kind(&region.text).is_some())
}

pub fn confirmed(region: &Region) -> bool {
    region.manual || region.independently_confirmed || region.confidence.unwrap_or(0.) >= 0.85
}

/// The slot classification records the source condition. Both active and
/// printed letters stay visible. A litre follows the separate unit policy.
pub fn preserved_alarm_limit(region: &Region) -> bool {
    region.kind != Kind::Unit && semantic_kind(&region.text) == Some(Kind::Alarm)
}

/// Override and controller identifiers retain dark lettering on a light plate.
pub fn preserved_badge(region: &Region) -> bool {
    !matches!(region.kind, Kind::Unit | Kind::Protect) && {
        let text = region.text.trim().to_ascii_uppercase();
        matches!(text.as_str(), MOS | UCP | LCP)
            || (matches!(text.as_str(), MSUO | ASUO)
                && region.review_choice != Some(ReviewChoice::Pending))
            || controller_suffix(&text).is_some_and(|tail| {
                !tail.is_empty()
                    && tail.len() <= 32
                    && tail.chars().all(|c| c.is_ascii_alphanumeric())
                    && tail.chars().any(|c| c.is_ascii_digit())
            })
    }
}

pub fn removable(region: &Region, settings: &Settings) -> bool {
    // A seal identifier is never erased, including under explicit color neutralization.
    if region.kind == Kind::Interlock
        || semantic_kind(&region.text) == Some(Kind::Interlock)
        || preserved_alarm_limit(region)
        || preserved_badge(region)
    {
        return false;
    }
    !settings.preserve_static_labels
        && (settings.remove_dynamic_status || region.review_choice == Some(ReviewChoice::Remove))
        && region.remove
        && confirmed(region)
}

pub fn optional_indicator(region: &Region) -> bool {
    region.kind == Kind::Status
        && matches!(region.text.trim().to_ascii_uppercase().as_str(), "M" | "M*")
}

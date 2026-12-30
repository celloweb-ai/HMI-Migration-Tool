//! Shared vocabulary for the source HMI. Exact matches stay case sensitive.
//! Each caller retains its own OCR normalization, confidence and geometry gates.

pub(crate) const MOS: &str = "MOS";
pub(crate) const ASUO: &str = "ASUO";
pub(crate) const MSUO: &str = "MSUO";
pub(crate) const UCP: &str = "UCP";
pub(crate) const LCP: &str = "LCP";
pub(crate) const PSD: &str = "PSD";
pub(crate) const ESD: &str = "ESD";
pub(crate) const HIPPS: &str = "HIPPS";

/// OCR checks suffixes in this order when a reading and a badge share one box.
pub(crate) const OVERRIDE_SUFFIXES: [&str; 3] = [ASUO, MSUO, MOS];

pub(crate) fn override_badge(text: &str) -> bool {
    let name = text.trim();
    OVERRIDE_SUFFIXES
        .iter()
        .any(|token| name.eq_ignore_ascii_case(token))
}

pub(crate) fn controller_suffix(text: &str) -> Option<&str> {
    match text.split_once('-')? {
        (UCP | LCP, suffix) => Some(suffix),
        _ => None,
    }
}

pub(crate) fn is_suo(text: &str) -> bool {
    matches!(text, ASUO | MSUO)
}

/// Keep the hyphen requirement of starts_with("prefix-"), even for an empty suffix.
fn prefix(tag: &str) -> Option<&str> {
    tag.split_once('-').map(|(prefix, _)| prefix)
}

pub(crate) const PBE: &str = "PBE";
pub(crate) const CBA: &str = "CBA";
pub(crate) const HAP: &str = "HAP";
const PBA: &str = "PBA";
const CBE: &str = "CBE";

/// Each detector historically had a different evidence set. A permissive
/// match in a command grid must not license a pump inference in ordinary OCR.
#[derive(Clone, Copy)]
pub(crate) enum PumpContext {
    Override,
    ModePair,
    IsolatedMode,
    VerticalPair,
    Ruto,
    OtherCells,
    AmberBorder,
}

impl PumpContext {
    pub(crate) fn accepts_prefix(self, name: &str) -> bool {
        let core = matches!(name, PBE | PBA | "PBT" | "PBC" | "PBP");
        let pair = core || name == "PAT";
        let ruto = pair || name == "BA";
        match self {
            Self::Override => core,
            Self::ModePair => pair,
            Self::IsolatedMode => matches!(name, PBE | PBA | CBE),
            Self::VerticalPair => pair || name == CBE,
            Self::Ruto => ruto,
            Self::OtherCells => ruto || matches!(name, HAP | CBA),
            Self::AmberBorder => matches!(name, PBE | CBE),
        }
    }

    pub(crate) fn matches(self, tag: &str) -> bool {
        prefix(tag).is_some_and(|name| self.accepts_prefix(name))
    }
}

pub(crate) fn pump_fill_prefix(tag: &str) -> Option<&str> {
    let name = tag.split('-').next()?;
    (!is_valve_tag(tag)
        && name.starts_with('P')
        && !matches!(
            name,
            "PV" | "PI" | "PIC" | "PDI" | "PDIC" | "PDIT" | "PS" | "PSI" | "PT" | "PIT"
        ))
    .then_some(name)
}

pub(crate) fn is_blower_tag(tag: &str) -> bool {
    prefix(tag) == Some(CBE)
}

pub(crate) fn is_cm_tag(tag: &str) -> bool {
    prefix(tag) == Some("CM")
}

pub(crate) fn fan_tag(tag: &str) -> bool {
    tag.split_once('-').is_some_and(|(name, code)| {
        matches!(name, "ZAL" | "HEH" | "FM")
            && code.starts_with(|c: char| c.is_ascii_digit())
            && code.chars().all(|c| c.is_ascii_alphanumeric())
    })
}

const SDV: &str = "SDV";
const BDV: &str = "BDV";
const XV: &str = "XV";

pub(crate) fn is_sdv_tag(tag: &str) -> bool {
    prefix(tag) == Some(SDV)
}

pub(crate) fn is_trip_valve_prefix(name: &str) -> bool {
    matches!(name, SDV | BDV | "ESDV")
}

pub(crate) fn is_trip_valve_tag(tag: &str) -> bool {
    prefix(tag).is_some_and(is_trip_valve_prefix)
}

pub(crate) fn trip_annunciator_tag(tag: &str) -> bool {
    prefix(tag).is_some_and(|name| matches!(name, "XY" | "AI" | "AL") || is_trip_valve_prefix(name))
}

pub(crate) fn shutdown_prefix(name: &str) -> bool {
    name == XV || is_trip_valve_prefix(name)
}

pub(crate) fn shutdown_tag(tag: &str) -> bool {
    prefix(tag).is_some_and(shutdown_prefix)
}

pub(crate) fn is_control_valve_tag(tag: &str) -> bool {
    matches!(
        prefix(tag),
        Some("FV" | "PV" | "PDV" | "TV" | "LV" | "PCV" | "FCV" | "LCV" | "TCV" | "MOV" | "HCV")
    )
}

pub(crate) fn is_valve_tag(tag: &str) -> bool {
    is_control_valve_tag(tag) || matches!(prefix(tag), Some(XV | SDV | BDV))
}

pub(crate) fn is_pdcv_tag(tag: &str) -> bool {
    prefix(tag) == Some("PDCV")
}

pub(crate) fn side_reading_tag(tag: &str) -> bool {
    matches!(
        prefix(tag),
        Some("PI" | "PDI" | "TI" | "FI" | "LI" | "PIC" | "TIC" | "FIC" | "LIC")
    )
}

pub(crate) fn quality_field_tag(tag: &str) -> bool {
    side_reading_tag(tag) || matches!(prefix(tag), Some("PDIC" | "FQI" | "AI" | "AIC" | "PY"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pump_contexts_retain_distinct_prefixes_and_require_the_separator() {
        for (context, accepted) in [
            (PumpContext::Override, "PBE PBA PBT PBC PBP"),
            (PumpContext::ModePair, "PBE PBA PBT PBC PBP PAT"),
            (PumpContext::IsolatedMode, "PBE PBA CBE"),
            (PumpContext::VerticalPair, "PBE PBA PBT PBC PBP PAT CBE"),
            (PumpContext::Ruto, "PBA PBE PAT PBT PBP PBC BA"),
            (
                PumpContext::OtherCells,
                "PBA PBE PAT PBT PBP PBC HAP CBA BA",
            ),
            (PumpContext::AmberBorder, "PBE CBE"),
        ] {
            for name in "PBE PBA PBT PBC PBP PAT BA CBE CBA HAP PV PI SDV FM PBE2 pbe"
                .split_ascii_whitespace()
            {
                let expected = accepted.split_ascii_whitespace().any(|p| p == name);
                assert_eq!(
                    context.accepts_prefix(name),
                    expected,
                    "{accepted} / {name}"
                );
                assert!(!context.matches(name));
                for suffix in ["", "123", "ABC-12"] {
                    assert_eq!(
                        context.matches(&format!("{name}-{suffix}")),
                        expected,
                        "{accepted} / {name}-{suffix}"
                    );
                }
            }
        }
    }

    #[test]
    fn fill_and_fan_candidates_keep_independent_evidence_rules() {
        for p in "PV PI PIC PDI PDIC PDIT PS PSI PT PIT PDV PCV CBE".split_ascii_whitespace() {
            assert_eq!(pump_fill_prefix(&format!("{p}-01")), None, "{p}");
        }
        // Only fill detection also accepts otherwise unknown P-prefixed tags.
        assert_eq!(pump_fill_prefix("PXX-17"), Some("PXX"));
        assert_eq!(pump_fill_prefix("PBE"), Some("PBE"));
        assert!(is_blower_tag("CBE-03"));
        assert!(is_cm_tag("CM-04") && !fan_tag("CM-04"));
        for p in ["ZAL-01A", "HEH-01A", "FM-1"] {
            assert!(fan_tag(p));
        }
        for p in ["ZAL-A2", "HEH-", "FM-1A-X", "CBE-2", "HEH-1.0"] {
            assert!(!fan_tag(p));
        }
    }

    #[test]
    fn valve_shutdown_and_annunciator_contexts_do_not_expand_each_other() {
        for name in "FV PV PDV TV LV PCV FCV LCV TCV MOV HCV XV SDV BDV ESDV PDCV XY AI AL Q"
            .split_ascii_whitespace()
        {
            let tag = format!("{name}-17");
            let control = "FV PV PDV TV LV PCV FCV LCV TCV MOV HCV"
                .split_ascii_whitespace()
                .any(|p| p == name);
            let trip = matches!(name, "SDV" | "BDV" | "ESDV");
            assert_eq!(is_control_valve_tag(&tag), control, "{tag}");
            assert_eq!(
                is_valve_tag(&tag),
                control || matches!(name, "XV" | "SDV" | "BDV"),
                "{tag}"
            );
            assert_eq!(is_pdcv_tag(&tag), name == "PDCV");
            assert_eq!(is_sdv_tag(&tag), name == "SDV");
            assert_eq!(is_trip_valve_tag(&tag), trip);
            assert_eq!(
                trip_annunciator_tag(&tag),
                trip || matches!(name, "XY" | "AI" | "AL")
            );
            assert_eq!(shutdown_tag(&tag), trip || name == "XV");
            assert!(!is_valve_tag(name));
            assert!(!shutdown_tag(name));
        }
    }

    #[test]
    fn side_readings_stay_narrower_than_quality_candidates() {
        for name in
            "PI PDI TI FI LI PIC TIC FIC LIC PDIC FQI AI AIC PY PT XY".split_ascii_whitespace()
        {
            let tag = format!("{name}-01");
            let side = "PI PDI TI FI LI PIC TIC FIC LIC"
                .split_ascii_whitespace()
                .any(|p| p == name);
            assert_eq!(side_reading_tag(&tag), side, "{tag}");
            assert_eq!(
                quality_field_tag(&tag),
                side || matches!(name, "PDIC" | "FQI" | "AI" | "AIC" | "PY"),
                "{tag}"
            );
        }
    }

    #[test]
    fn tokens_only_fold_case_in_the_override_badge_classifier() {
        assert_eq!(OVERRIDE_SUFFIXES, ["ASUO", "MSUO", "MOS"]);
        assert_eq!(
            [UCP, LCP, PSD, ESD, HIPPS],
            ["UCP", "LCP", "PSD", "ESD", "HIPPS"]
        );
        for s in [" ASUO ", "msuo", "MoS", "MOS"] {
            assert!(override_badge(s));
            assert!(!is_suo(s));
        }
        assert!(is_suo("ASUO") && is_suo("MSUO"));
        assert!(!override_badge("MSUO-1") && !override_badge("PSD"));
        assert_eq!(controller_suffix("UCP-"), Some(""));
        assert_eq!(controller_suffix("LCP-01-A"), Some("01-A"));
        for s in ["lcp-01", " UCP-01", "LCP", "PSD-01"] {
            assert_eq!(controller_suffix(s), None);
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ParsedNumeric {
    pub numeric_text: String,
    pub canonical_value: f64,
    pub unit_suffix: Option<String>,
    pub has_unit_suffix: bool,
    pub is_nan: bool,
}

/// A printed SET @ is a readout prefix. Parse only its following number;
/// arbitrary prose, equipment identifiers and unknown unit suffixes stay text.
pub(crate) fn setpoint_reading(raw: &str) -> Option<(&str, ParsedNumeric)> {
    let (prefix, rest) = raw.trim().split_once('@')?;
    if !prefix.trim().eq_ignore_ascii_case("SET") {
        return None;
    }
    let rest = rest.trim();
    let parsed = parse_numeric_reading(rest)?;
    (!parsed.is_nan).then_some((rest, parsed))
}

/// Two decimal settings separated by a printed slash can arrive as one
/// label with the engineering unit on the next line. OCR and QA must agree
/// on the syntax, even when the visual split cannot be confirmed.
pub(crate) fn setpoint_pair(text: &str) -> Option<(&str, &str, &str)> {
    let text = text.trim();
    let (label, numbers) = text.split_once('@')?;
    if !label.trim().eq_ignore_ascii_case("SET") {
        return None;
    }
    let (a, b) = numbers.trim().split_once('/')?;
    let (a, b) = (a.trim(), b.trim());
    let decimal = |s: &str| {
        s.contains('.')
            && s.len() <= 12
            && s.bytes()
                .all(|c| c.is_ascii_digit() || matches!(c, b'.' | b'-' | b'+'))
            && is_standalone_numeric(s)
    };
    (decimal(a) && decimal(b)).then_some((&text[..=label.len()], a, b))
}

pub(crate) fn is_level_table_heading(text: &str) -> bool {
    let key: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    matches!(
        key.to_ascii_uppercase().as_str(),
        "LEVELSETTING"
            | "LEVELSETTINGS"
            | "LIQUIDLEVEL"
            | "LIQUIDLEVELS"
            | "LIQUIDLEVEL(MM)"
            | "LIQUIDLEVELS(MM)"
    )
}

pub(crate) fn is_level_table_caption(text: &str) -> bool {
    let key: String = text
        .trim()
        .trim_end_matches(['=', ':'])
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();
    matches!(
        key.to_ascii_uppercase().as_str(),
        "LAHH" | "LAH" | "NLL" | "NLL1" | "NLL2" | "NLL3" | "LAL" | "LALL" | "BOTTOMOFTANK"
    )
}

/// The index in NLL1/NLL2/NLL3 is part of the static row name. It is never
/// the level value. Require an explicit boundary before a following reading.
pub(crate) fn level_table_reading(text: &str) -> Option<(String, ParsedNumeric)> {
    let text = text.trim();
    let mut count = text
        .char_indices()
        .take_while(|(_, c)| c.is_ascii_alphabetic() || c.is_ascii_whitespace())
        .map(|(i, c)| i + c.len_utf8())
        .last()
        .unwrap_or(0);
    let name = text[..count].trim();
    if name.eq_ignore_ascii_case("NLL") {
        let rest = &text[count..];
        let separated = text[..count].ends_with(char::is_whitespace);
        if rest.chars().next().is_some_and(|c| c.is_ascii_digit()) {
            if rest.starts_with(['1', '2', '3'])
                && rest[1..]
                    .chars()
                    .next()
                    .is_some_and(|c| c.is_ascii_whitespace() || matches!(c, '=' | ':'))
            {
                count += 1;
            } else if !separated || rest.len() == 1 {
                return None;
            }
        }
    }
    let (name, tail) = text.split_at(count);
    if !is_level_table_caption(name) {
        return None;
    }
    let tail = tail.trim_start();
    let (caption, tail) =
        if let Some(separator) = tail.chars().next().filter(|c| matches!(c, '=' | ':')) {
            (
                format!("{} {separator}", name.trim()),
                tail[separator.len_utf8()..].trim(),
            )
        } else {
            (name.trim().to_owned(), tail)
        };
    let parsed = parse_numeric_reading(tail)?;
    (!parsed.is_nan
        && parsed
            .unit_suffix
            .as_deref()
            .is_none_or(|u| u.eq_ignore_ascii_case("mm")))
    .then_some((caption, parsed))
}

/// Unicode compatibility forms denote the same unit; this never changes numeric text.
pub fn normalize_ocr_text(text: &str) -> String {
    text.replace('℃', "°C")
        .replace('℉', "°F")
        .replace("°°", "°")
}

#[cfg(test)]
#[test]
fn unicode_units_preserve_numeric_characters_and_portuguese_labels() {
    for (input, expected) in [
        ("28.5 °℃", "28.5 °C"),
        ("-0,25 ℉", "-0,25 °F"),
        (
            "PRESSÃO · VÁLVULA · SEPARAÇÃO",
            "PRESSÃO · VÁLVULA · SEPARAÇÃO",
        ),
    ] {
        assert_eq!(normalize_ocr_text(input), expected);
    }
}

const KNOWN_UNITS: &[&str] = &[
    "%",
    "pct",
    "bar",
    "barg",
    "bar g",
    "ksm3/h",
    "ksm³/h",
    "am3/h",
    "am³/h",
    "mvar",
    "mton",
    "μm",
    "μm pk",
    "μm pp",
    "µm pp",
    "um pp",
    "μm pk-pk",
    "µm pk-pk",
    "um pk-pk",
    "bara",
    "barg(g)",
    "bar(g)",
    "bar(a)",
    "mbar",
    "mbarg",
    "kpa",
    "kpag",
    "kpaa",
    "mpa",
    "pa",
    "hpa",
    "psi",
    "psig",
    "psia",
    "mmhg",
    "inh2o",
    "mmh2o",
    "mmh20",
    "mmwc",
    "kg/cm2",
    "kg/cm²",
    "kgf/cm2",
    "kgf/cm²",
    "atm",
    "degc",
    "degf",
    "deg.c",
    "deg.f",
    "deg c",
    "deg f",
    "°c",
    "°f",
    "celsius",
    "fahrenheit",
    "rpm",
    "hz",
    "khz",
    "mhz",
    "kw",
    "mw",
    "gw",
    "kwh",
    "mwh",
    "kva",
    "mva",
    "kv",
    "mv",
    "ma",
    "sm3/hr",
    "nm3/hr",
    "sm3/h",
    "nm3/h",
    "sm³/hr",
    "nm³/hr",
    "sm³/h",
    "nm³/h",
    "m3/hr",
    "m³/hr",
    "m3/h",
    "m³/h",
    "m3/d",
    "m³/d",
    "m3/s",
    "m³/s",
    "m3",
    "m³",
    "kg/hr",
    "kg/h",
    "kg/min",
    "kg/s",
    "t/hr",
    "t/h",
    "t/d",
    "ton/hr",
    "ton/h",
    "l/hr",
    "l/h",
    "lph",
    "l/min",
    "l/s",
    "gpm",
    "bpd",
    "bbl/d",
    "mmscfd",
    "mms cfd",
    "mmscfh",
    "mmscf",
    "mscfd",
    "mscf",
    "scfd",
    "scfh",
    "scf",
    "scfm",
    "acfm",
    "sm3",
    "nm3",
    "sm³",
    "nm³",
    "bbl",
    "mbbl",
    "mmbbl",
    "ton",
    "tons",
    "mt",
    "kl",
    "gal",
    "usgal",
    "amp",
    "amps",
    "a",
    "v",
    "vdc",
    "vac",
    "deg",
    "degs",
    "mm/s",
    "m/s",
    "m/s2",
    "m/s²",
    "g",
    "um pk",
    "µm pk",
    "um",
    "µm",
    "mils",
    "mm",
    "cm",
    "km",
    "sec",
    "min",
    "hr",
    "hrs",
    "ph",
    "ms/cm",
    "ppm",
    "ppb",
    "ntu",
    "mg/l",
    "kg/m3",
    "kg/m³",
    "kg/sm3",
    "kg/sm³",
    "kg/nm3",
    "kg/nm³",
    "g/cm3",
    "g/cm³",
    "sg",
    "cp",
    "cst",
    "mol%",
    "mol %",
    "mole%",
    "mole %",
    "vol%",
    "wt%",
    // Single-letter unit (only allowed when separated by whitespace from number)
    "c",
];

const OPERATIONAL_STATES: &[&str] = &[
    "OPEN",
    "OPENED",
    "CLOSED",
    "CLOSE",
    "RUN",
    "RUNNING",
    "STOP",
    "STOPPED",
    "ALM",
    "ALARM",
    "BAD",
    "FAIL",
    "FAILED",
    "FAULT",
    "ON",
    "OFF",
    "AUTO",
    "MAN",
    "MANUAL",
    "CASC",
    "CASCADE",
    "NORM",
    "NORMAL",
    "TRIP",
    "TRIPPED",
    "READY",
    "IDLE",
    "STANDBY",
    "LOCAL",
    "REMOTE",
    "BYPASS",
    "INHIBIT",
    "OVR",
    "OVERRIDE",
    "START",
    "STARTED",
    "HOLD",
    "ACTIVE",
    "INACTIVE",
    "ENABLE",
    "ENABLED",
    "DISABLE",
    "DISABLED",
    "HIGH",
    "LOW",
    "HI",
    "LO",
    "HH",
    "LL",
    "OK",
    "ERR",
    "ERROR",
    "ACTVTD",
    "DEACTVTD",
    "N_AVAILABLE",
    "N AVAILABLE",
    "NAVAILABLE",
    "AVAILABLE",
    "---",
    "----",
    "###",
    "####",
    "????",
    "N/A",
    "INF",
];

/// A finite readout vocabulary, not permission to remove the same word in
/// prose or a command caption. Callers must also prove the physical field,
/// its instrument anchor and independent recognition. Only spacing and an
/// underscore separator are interchangeable; letters are never inferred.
pub(crate) fn discrete_state_key(raw: &str) -> Option<String> {
    let raw = raw.trim().strip_prefix('!').unwrap_or(raw.trim()).trim();
    let word = raw
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '_')
        .collect::<String>()
        .to_ascii_uppercase();
    matches!(
        word.as_str(),
        "NORMAL"
            | "TRIP"
            | "TRIPPED"
            | "ALARM"
            | "STOP"
            | "STOPPED"
            | "DISABLE"
            | "DISABLED"
            | "ENABLE"
            | "ENABLED"
            | "ACTVTD"
            | "DEACTVTD"
            | "ACTIVE"
            | "INACTIVE"
            | "AVAILABLE"
            | "NAVAILABLE"
            | "NOTAVAILABLE"
            | "START"
            | "STARTED"
            | "READY"
            | "FAULT"
            | "FAILED"
            | "RUN"
            | "RUNNING"
            | "OPEN"
            | "OPENED"
            | "CLOSE"
            | "CLOSED"
            | "ON"
            | "OFF"
            | "NRUN"
            | "UNAVAIL"
            | "ESTOP"
            | "STBY"
            | "SBY"
            | "DTY"
            | "MAN"
            | "MANUAL"
            | "AUTO"
            | "LOCAL"
            | "REMOTE"
            | "SELA"
            | "SELB"
            | "SELC"
            | "NACK"
            | "RESET"
            | "NSEL"
            | "PERM"
            | "PERMI"
            | "PERMIT"
            | "GAS"
            | "LIQUID"
    )
    .then_some(word)
}

/// Scheduling only: OCR can read the adjacent alert glyph as 0/O/I/1.
/// This never authorizes a state or replaces a letter in the recognized word.
pub(crate) fn discrete_marker_hint(raw: &str) -> Option<&str> {
    let text = raw.trim();
    let known = |s: &str| discrete_state_key(s).is_some() || s.eq_ignore_ascii_case("TRIF");
    if known(text) {
        return Some(text);
    }
    let first = text.chars().next()?;
    if !matches!(first, '0' | 'O' | 'I' | '1' | '!') {
        return None;
    }
    let suffix = text[first.len_utf8()..].trim();
    known(suffix).then_some(suffix)
}

fn normalize_unit_token(raw: &str) -> String {
    let normalized = raw
        .trim()
        .trim_matches(|c: char| matches!(c, ':' | ';' | ',' | '[' | ']' | '{' | '}'))
        .trim()
        .replace('º', "°")
        .to_lowercase();
    // A unit's internal typography is not a word boundary. The source can
    // print the same vibration suffix as `μm pp` or `μmpp`; OCR may join it.
    // Keep the original suffix for display/inventory and normalize only the
    // vocabulary lookup, rather than teaching arbitrary prose as a unit.
    let normalized = normalized.split_whitespace().collect::<String>();
    // The source's lower-case l is commonly recognized as upper-case I.
    // Limit the correction to this complete engineering suffix.
    if normalized == "iph" {
        "lph".into()
    } else {
        normalized
    }
}

pub fn is_known_unit(raw: &str) -> bool {
    let norm = normalize_unit_token(raw);
    if norm.is_empty() {
        return false;
    }
    static KEYS: std::sync::OnceLock<std::collections::HashSet<String>> =
        std::sync::OnceLock::new();
    KEYS.get_or_init(|| {
        KNOWN_UNITS
            .iter()
            .map(|unit| normalize_unit_token(unit))
            .collect()
    })
    .contains(&norm)
}

pub fn is_operational_state(raw: &str) -> bool {
    let clean = raw
        .trim()
        .trim_matches(|c: char| matches!(c, ':' | ';' | ',' | '(' | ')' | '[' | ']'));
    if clean.is_empty() {
        return false;
    }
    let upper = clean.to_uppercase();
    OPERATIONAL_STATES.contains(&upper.as_str())
}

pub fn normalize_minus(raw: &str) -> String {
    raw.chars()
        .map(|c| match c {
            '−' | '–' | '—' | '﹣' | '－' => '-',
            other => other,
        })
        .collect()
}

fn valid_thousands_grouping(unsigned: &str, sep: char) -> Option<String> {
    let parts: Vec<&str> = unsigned.split(sep).collect();
    if parts[0].is_empty() || parts[0].len() > 3 || !parts[1..].iter().all(|p| p.len() == 3) {
        return None;
    }
    Some(parts.concat())
}

fn parse_mantissa(mantissa: &str) -> Option<f64> {
    if mantissa.is_empty() || !mantissa.chars().any(|c| c.is_ascii_digit()) {
        return None;
    }
    let unsigned = mantissa.strip_prefix(['+', '-']).unwrap_or(mantissa);
    if unsigned.is_empty()
        || !unsigned
            .chars()
            .all(|c| c.is_ascii_digit() || c == '.' || c == ',')
    {
        return None;
    }
    if unsigned.ends_with(['.', ',']) {
        return None;
    }
    if unsigned.contains("..")
        || unsigned.contains(",,")
        || unsigned.contains(".,")
        || unsigned.contains(",.")
    {
        return None;
    }

    let dots = unsigned.matches('.').count();
    let commas = unsigned.matches(',').count();

    let canonical_unsigned: String = match (dots, commas) {
        (0, 0) => unsigned.to_owned(),
        (1, 0) => unsigned.to_owned(),
        (0, 1) => unsigned.replace(',', "."),
        // Multiple identical separators are only valid as 3-digit thousands grouping (rejects e.g. "1.2.3").
        (d, 0) if d >= 2 => valid_thousands_grouping(unsigned, '.')?,
        (0, c) if c >= 2 => valid_thousands_grouping(unsigned, ',')?,
        (_, _) => {
            // Mixed '.' and ',': last separator must be decimal, preceding separator(s) must be valid 3-digit grouping.
            let last_dot = unsigned.rfind('.');
            let last_comma = unsigned.rfind(',');
            let (dec_idx, group_sep) = match (last_dot, last_comma) {
                (Some(d), Some(c)) if d > c => (d, ','),
                (Some(_), Some(c)) => (c, '.'),
                _ => return None,
            };
            let (int_part, dec_part_with_sep) = unsigned.split_at(dec_idx);
            let dec_part = &dec_part_with_sep[1..];
            if dec_part.is_empty() || !dec_part.chars().all(|c| c.is_ascii_digit()) {
                return None;
            }
            let groups: Vec<&str> = int_part.split(group_sep).collect();
            if groups.len() < 2
                || groups[0].is_empty()
                || groups[0].len() > 3
                || !groups[1..]
                    .iter()
                    .all(|p| p.len() == 3 && p.chars().all(|c| c.is_ascii_digit()))
            {
                return None;
            }
            format!("{}.{dec_part}", groups.concat())
        }
    };

    let signed = if mantissa.starts_with('-') {
        format!("-{canonical_unsigned}")
    } else {
        canonical_unsigned
    };
    let value: f64 = signed.parse().ok()?;
    value.is_finite().then_some(value)
}

pub fn is_scada_mode_badge(tok: &str) -> bool {
    matches!(
        tok.to_ascii_uppercase().as_str(),
        "M" | "A"
            | "C"
            | "L"
            | "B"
            | "H"
            | "LL"
            | "HH"
            | "SI"
            | "M*"
            | "A*"
            | "MOS"
            | "ASUO"
            | "MSUO"
    )
}

fn parse_unit_with_optional_mode_badge(rest_trimmed: &str) -> Option<String> {
    if is_known_unit(rest_trimmed) {
        return Some(if rest_trimmed.eq_ignore_ascii_case("iph") {
            "lph".into()
        } else {
            rest_trimmed.to_owned()
        });
    }
    if let Some(after_pct) = rest_trimmed.strip_prefix('%') {
        let tail = after_pct.trim();
        if !tail.is_empty() && tail.split_whitespace().all(is_scada_mode_badge) {
            return Some("%".to_owned());
        }
    }
    let parts: Vec<&str> = rest_trimmed.split_whitespace().collect();
    if parts.len() >= 2 {
        for split_idx in (1..parts.len()).rev() {
            if parts[split_idx..].len() <= 2
                && parts[split_idx..].iter().all(|p| is_scada_mode_badge(p))
            {
                let unit_candidate = parts[..split_idx].join(" ");
                if is_known_unit(&unit_candidate) {
                    return Some(if unit_candidate.eq_ignore_ascii_case("iph") {
                        "lph".into()
                    } else {
                        unit_candidate
                    });
                }
            }
        }
    }
    None
}

/// Detects dynamic HMI timer / clock strings (`\b\d{1,2}:\d{2}(:\d{2})?\b`, e.g. `02:00:00`, `0:05`).
pub fn is_dynamic_timer_text(raw: &str) -> bool {
    let trimmed = raw
        .trim()
        .trim_matches(|c: char| matches!(c, '(' | ')' | '[' | ']' | ':' | ';'));
    let parts: Vec<&str> = trimmed.split(':').collect();
    if !(parts.len() == 2 || parts.len() == 3) {
        return false;
    }
    let h = parts[0];
    let m = parts[1];
    if !(1..=2).contains(&h.len())
        || !h.bytes().all(|b| b.is_ascii_digit())
        || m.len() != 2
        || !m.bytes().all(|b| b.is_ascii_digit())
        || m.parse::<u8>().map_or(true, |v| v > 59)
    {
        return false;
    }
    if parts.len() == 3 {
        let s = parts[2];
        if s.len() != 2
            || !s.bytes().all(|b| b.is_ascii_digit())
            || s.parse::<u8>().map_or(true, |v| v > 59)
        {
            return false;
        }
    }
    true
}

/// Strict parser distinguishing real process numeric readings (including `NaN`/`NnN`
/// sentinel readings and readings paired with a known engineering unit) from instrument tags,
/// equipment IDs, states, timestamps, ratios, and version numbers.
pub fn is_dynamic_status_text(raw: &str) -> bool {
    let trimmed = raw
        .trim()
        .trim_matches(|c: char| matches!(c, '(' | ')' | '[' | ']' | ':' | ';'));
    if trimmed.is_empty() {
        return false;
    }
    if is_dynamic_timer_text(trimmed) {
        return true;
    }
    let normalized_dash: String = trimmed
        .chars()
        .map(|c| match c {
            '–' | '—' | '−' => '-',
            other => other,
        })
        .collect();
    let collapsed = normalized_dash
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_uppercase()
        .replace("OFFLINE-START", "OFFLINE - START");
    matches!(
        collapsed.as_str(),
        "OFF"
            | "ON"
            | "NR"
            | "ALM"
            | "WRN"
            | "OFFLINE"
            | "OFFLINE FAILED"
            | "OFFLINE - START PROHIBITED"
            | "MAINTENANCE"
            | "ERROR"
            | "ERR"
            | "SIM"
            | "BAD"
            | "FAULT"
            | "FAILED"
            | "TRIP"
            | "ALARM"
            | "SBY"
            | "DTY"
    )
}

pub fn parse_numeric_reading(raw: &str) -> Option<ParsedNumeric> {
    let normalized = normalize_minus(raw);
    let trimmed = normalized.trim();
    if trimmed.is_empty() || is_operational_state(trimmed) {
        return None;
    }
    if let Some(parsed) = parse_numeric_reading_core(trimmed) {
        return Some(parsed);
    }
    // Strip a single leading SCADA alarm icon or badge noise token ONLY when the remainder
    // is a valid numeric reading WITH a known engineering unit suffix (never matches tags like `V101`).
    let leading_char_ok = |s: &str| {
        matches!(
            s,
            "▼" | "▲" | "△" | "▽" | "⚠" | "!" | "♦" | "◆" | "■" | "●" | "A" | "V" | "D"
        )
    };
    if let Some((prefix, rest)) = trimmed.split_once(char::is_whitespace) {
        if leading_char_ok(prefix) {
            let tail = rest.trim();
            if let Some(parsed) = parse_numeric_reading_core(tail) {
                if parsed.has_unit_suffix {
                    return Some(parsed);
                }
            }
        }
    }
    if let Some(first_ch) = trimmed.chars().next() {
        let mut buf = [0u8; 4];
        let first_s = first_ch.encode_utf8(&mut buf);
        if leading_char_ok(first_s) {
            let tail = trimmed[first_ch.len_utf8()..].trim();
            if !tail.is_empty() {
                if let Some(parsed) = parse_numeric_reading_core(tail) {
                    if parsed.has_unit_suffix {
                        return Some(parsed);
                    }
                }
            }
        }
    }
    None
}

fn parse_numeric_reading_core(trimmed: &str) -> Option<ParsedNumeric> {
    if trimmed.is_empty() || is_operational_state(trimmed) {
        return None;
    }

    if let Some((tok, rest)) = trimmed
        .get(..3)
        .filter(|prefix| prefix.eq_ignore_ascii_case("nan") || prefix.eq_ignore_ascii_case("nnn"))
        .map(|prefix| (prefix, &trimmed[3..]))
    {
        if rest.is_empty() {
            return Some(ParsedNumeric {
                numeric_text: tok.to_owned(),
                canonical_value: f64::NAN,
                unit_suffix: None,
                has_unit_suffix: false,
                is_nan: true,
            });
        }
        let rest_trimmed = rest.trim();
        // OCR often joins NaN directly to a known engineering suffix (NaNppm).
        // The exact unit grammar still rejects arbitrary words such as NANO.
        if let Some(unit) = parse_unit_with_optional_mode_badge(rest_trimmed) {
            return Some(ParsedNumeric {
                numeric_text: tok.to_owned(),
                canonical_value: f64::NAN,
                unit_suffix: Some(unit),
                has_unit_suffix: true,
                is_nan: true,
            });
        }
        // Reject words like "NANO" or "NNN1".
        return None;
    }

    let bytes = trimmed.as_bytes();
    let mut idx = 0usize;
    if matches!(bytes.first(), Some(b'+' | b'-')) {
        idx = 1;
    }

    let mantissa_start = idx;
    while idx < bytes.len() {
        let b = bytes[idx];
        if b.is_ascii_digit() || b == b'.' || b == b',' {
            idx += 1;
        } else {
            break;
        }
    }
    if idx == mantissa_start
        || !trimmed[mantissa_start..idx]
            .chars()
            .any(|c| c.is_ascii_digit())
    {
        return None;
    }

    // Optional scientific notation exponent: [eE][+-]?\d+
    if idx < bytes.len() && matches!(bytes[idx], b'e' | b'E') {
        let mut exp_idx = idx + 1;
        if exp_idx < bytes.len() && matches!(bytes[exp_idx], b'+' | b'-') {
            exp_idx += 1;
        }
        let exp_digits_start = exp_idx;
        while exp_idx < bytes.len() && bytes[exp_idx].is_ascii_digit() {
            exp_idx += 1;
        }
        if exp_idx > exp_digits_start {
            // Do not allow malformed exponent continuation like `1.2e3.4` or `1.2e3-4`.
            if exp_idx < bytes.len()
                && matches!(bytes[exp_idx], b'.' | b',' | b'-' | b'+' | b':' | b'/')
            {
                return None;
            }
            idx = exp_idx;
        }
    }

    let (num_slice, rest_slice) = trimmed.split_at(idx);

    // Validate full numeric token (`mantissa` + optional exponent)
    let canonical_value = if let Some(e_pos) = num_slice.find(['e', 'E']) {
        let mantissa = &num_slice[..e_pos];
        let exp = &num_slice[e_pos + 1..];
        let base = parse_mantissa(mantissa)?;
        let exp_val: i32 = exp.parse().ok()?;
        let val = base * 10f64.powi(exp_val);
        if !val.is_finite() {
            return None;
        }
        val
    } else {
        parse_mantissa(num_slice)?
    };

    if rest_slice.is_empty() {
        return Some(ParsedNumeric {
            numeric_text: num_slice.to_owned(),
            canonical_value,
            unit_suffix: None,
            has_unit_suffix: false,
            is_nan: false,
        });
    }

    // Never accept identifiers, timestamps, ratios, or ranges glued directly to a number.
    let had_whitespace = rest_slice.starts_with(char::is_whitespace);
    let rest_trimmed = rest_slice.trim();

    if matches!(
        rest_trimmed.as_bytes().first(),
        Some(b'-' | b'+' | b'/' | b':' | b'.' | b',')
    ) {
        return None;
    }

    let unit_str = parse_unit_with_optional_mode_badge(rest_trimmed)?;

    // Reject single-letter ASCII suffixes when glued directly (e.g. `4P`, `20A`, `10m`)
    let norm_unit = normalize_unit_token(&unit_str);
    if !had_whitespace && norm_unit.len() == 1 && norm_unit.chars().all(|c| c.is_ascii_alphabetic())
    {
        return None;
    }

    Some(ParsedNumeric {
        numeric_text: num_slice.to_owned(),
        canonical_value,
        unit_suffix: Some(unit_str),
        has_unit_suffix: true,
        is_nan: false,
    })
}

pub fn is_standalone_numeric(raw: &str) -> bool {
    matches!(
        parse_numeric_reading(raw),
        Some(ParsedNumeric {
            has_unit_suffix: false,
            ..
        })
    )
}

/// Compare the printed decimal digits. A tolerance proportional to the reading
/// lets a one-digit difference disappear on a totalizer. Conversion to f64 alone
/// also drops significant digits above 2^53. The parser already validated the
/// grouping and made a single comma or dot a decimal separator.
fn decimal_key(text: &str) -> Option<(bool, String, i64)> {
    let (mantissa, exponent) = match text.split_once(['e', 'E']) {
        Some((m, e)) => (m, i64::from(e.parse::<i32>().ok()?)),
        None => (text, 0),
    };
    let commas = mantissa.matches(',').count();
    let dots = mantissa.matches('.').count();
    let decimals = if commas + dots == 1 || (commas > 0 && dots > 0) {
        mantissa.rsplit_once([',', '.'])?.1.len()
    } else {
        0
    };
    let digits: String = mantissa.chars().filter(char::is_ascii_digit).collect();
    if digits.is_empty() {
        return None;
    }
    let significant = digits.trim_start_matches('0');
    if significant.is_empty() {
        return Some((false, String::new(), 0));
    }
    let reduced = significant.trim_end_matches('0');
    Some((
        mantissa.starts_with('-'),
        reduced.to_owned(),
        exponent - decimals as i64 + (significant.len() - reduced.len()) as i64,
    ))
}

pub fn numbers_agree(a: &ParsedNumeric, b: &ParsedNumeric) -> bool {
    if a.is_nan || b.is_nan {
        return a.is_nan && b.is_nan;
    }
    if a.numeric_text == b.numeric_text {
        return a.canonical_value == b.canonical_value;
    }
    decimal_key(&a.numeric_text).is_some_and(|left| Some(left) == decimal_key(&b.numeric_text))
}

#[cfg(test)]
mod tests {
    #[test]
    fn litre_per_hour_suffix_and_its_ocr_alias_keep_the_original_number() {
        for (text, number) in [
            ("-2lph", "-2"),
            ("-4 Iph", "-4"),
            ("-9Iph", "-9"),
            ("0 LPH", "0"),
        ] {
            let p = super::parse_numeric_reading(text).unwrap();
            assert_eq!(p.numeric_text, number);
            assert!(p.unit_suffix.unwrap().eq_ignore_ascii_case("lph"));
        }
        for text in ["ALPHA", "IPH CONTROL", "-2lphXYZ"] {
            assert!(super::parse_numeric_reading(text).is_none());
        }
    }
    #[test]
    fn compact_water_column_and_leading_decimal_readings_are_numeric() {
        for (raw, value, unit) in [
            ("2774mmWc", 2774., "mmWc"),
            ("-12,5 mmWC", -12.5, "mmWC"),
            ("142.00mmH2O", 142., "mmH2O"),
            ("139.00mmH20", 139., "mmH20"),
            ("0.05mils", 0.05, "mils"),
            ("5.00 mils", 5., "mils"),
            ("-0.10mS/cm", -0.10, "mS/cm"),
            (".00 MMSCF", 0., "MMSCF"),
            (",25 Barg", 0.25, "Barg"),
        ] {
            let parsed = parse_numeric_reading(raw).unwrap();
            assert_eq!(parsed.canonical_value, value, "{raw}");
            assert_eq!(parsed.unit_suffix.as_deref(), Some(unit));
        }
        for invalid in [
            "..00 MMSCF",
            ".0.1 Barg",
            "2774-MMWC-01",
            ". MMSCF",
            "139.00mmH20Pump",
            "142-mmH20-01",
            "0.05milsPump",
            "5-mils-03",
            "-0.10mS/cmEC",
        ] {
            assert!(parse_numeric_reading(invalid).is_none(), "{invalid}");
        }
    }
    use super::*;

    #[test]
    fn accepts_valid_numeric_formats_and_known_unit_prefixes() {
        let p = parse_numeric_reading("0").unwrap();
        assert_eq!(p.canonical_value, 0.0);
        assert!(!p.has_unit_suffix);

        let p = parse_numeric_reading("-12.34").unwrap();
        assert!((p.canonical_value + 12.34).abs() < 1e-9);
        assert!(!p.has_unit_suffix);

        let p = parse_numeric_reading("+0,5").unwrap();
        assert!((p.canonical_value - 0.5).abs() < 1e-9);

        let p = parse_numeric_reading("1.2e-3").unwrap();
        assert!((p.canonical_value - 0.0012).abs() < 1e-12);

        // Unicode minus (U+2212) and en-dash
        let p = parse_numeric_reading("−0.00").unwrap();
        assert_eq!(p.numeric_text, "-0.00");
        assert_eq!(p.canonical_value, 0.0);

        // Thousands grouping + decimal
        let p = parse_numeric_reading("1,234.56").unwrap();
        assert!((p.canonical_value - 1234.56).abs() < 1e-9);
        let p = parse_numeric_reading("1.234,56").unwrap();
        assert!((p.canonical_value - 1234.56).abs() < 1e-9);
        let p = parse_numeric_reading("12,500").unwrap();
        assert!((p.canonical_value - 12.5).abs() < 1e-9);
        let p = parse_numeric_reading("1,234,567").unwrap();
        assert!((p.canonical_value - 1_234_567.0).abs() < 1e-6);

        // Numeric prefixes followed by known engineering units
        for (sample, exp_num, exp_unit) in [
            ("0.00 A", "0.00", "A"),
            ("54.0%", "54.0", "%"),
            ("28 DegC", "28", "DegC"),
            ("-0.00 Bar", "-0.00", "Bar"),
            ("14.85 Barg", "14.85", "Barg"),
            ("120 m3/hr", "120", "m3/hr"),
            ("68.2 C", "68.2", "C"),
        ] {
            let parsed = parse_numeric_reading(sample).unwrap_or_else(|| panic!("{sample}"));
            assert!(parsed.has_unit_suffix, "{sample}");
            assert_eq!(parsed.numeric_text, exp_num);
            assert_eq!(parsed.unit_suffix.as_deref(), Some(exp_unit));
            assert!(!is_standalone_numeric(sample));
        }

        for tok in ["NaN", "NAN", "nan", "NnN", "NNN"] {
            let parsed = parse_numeric_reading(tok).unwrap_or_else(|| panic!("{tok}"));
            assert!(parsed.is_nan, "{tok}");
            assert!(!parsed.has_unit_suffix, "{tok}");
            assert!(is_standalone_numeric(tok), "{tok}");
        }
        for (sample, exp_num, exp_unit) in [
            ("NaN DegC", "NaN", "DegC"),
            ("NnN %", "NnN", "%"),
            ("0 MMSCF", "0", "MMSCF"),
            ("-0 m3", "-0", "m3"),
            ("-1%M", "-1", "%"),
            ("0.28 Barg M", "0.28", "Barg"),
            ("28 DegC M", "28", "DegC"),
        ] {
            let parsed = parse_numeric_reading(sample).unwrap_or_else(|| panic!("{sample}"));
            assert_eq!(parsed.numeric_text, exp_num);
            assert_eq!(parsed.unit_suffix.as_deref(), Some(exp_unit));
            assert!(parsed.has_unit_suffix);
            assert!(!is_standalone_numeric(sample));
        }
    }

    #[test]
    fn rejects_identifiers_states_timestamps_and_non_numeric_formats() {
        for bad in [
            "LIC-1042-17",
            "1042-17",
            "8P-UCP-1010",
            "4P",
            "OPEN",
            "RUNNING",
            "CLOSED",
            "BAD",
            "STOP",
            "02:00:00",
            "50/100",
            "1.2.3",
            "---",
            "###",
            "PT-201A",
            "V-201",
            "2026-11-29",
            "DegC",
            "%",
            "NANO",
            "MODULE 4P",
            "",
        ] {
            assert!(
                parse_numeric_reading(bad).is_none(),
                "must reject non-numeric reading: {bad}"
            );
        }
    }

    #[test]
    fn grouped_and_decimal_readings_require_the_same_printed_value() {
        let p = |s| parse_numeric_reading(s).unwrap();
        for (left, right) in [
            ("1,000,000.00", "1.000.001,00"),
            ("0.000001", "0,000000"),
            ("10.000.000,001", "10000000.002"),
            ("9007199254740992", "9007199254740993"),
        ] {
            assert!(!numbers_agree(&p(left), &p(right)), "{left} versus {right}");
        }
        for (left, right) in [
            ("1,000,000.01", "1.000.000,010"),
            ("+0,001200", "1.20e-3"),
            ("-0.0", "+0,000"),
            ("12,500", "12.5"),
        ] {
            assert!(numbers_agree(&p(left), &p(right)), "{left} versus {right}");
        }
        for invalid in ["1.23,456.77", "1.23.456", "1,2.3", "1,000.00.0"] {
            assert!(parse_numeric_reading(invalid).is_none(), "{invalid}");
        }
    }

    #[test]
    fn agreement_handles_negative_zero_and_comma_decimal() {
        let a = parse_numeric_reading("−0.00").unwrap();
        let b = parse_numeric_reading("0,00").unwrap();
        assert!(numbers_agree(&a, &b));

        let c = parse_numeric_reading("14.85").unwrap();
        let d = parse_numeric_reading("14,85").unwrap();
        assert!(numbers_agree(&c, &d));

        let e = parse_numeric_reading("14.86").unwrap();
        assert!(!numbers_agree(&c, &e));

        let n1 = parse_numeric_reading("NaN").unwrap();
        let n2 = parse_numeric_reading("NnN").unwrap();
        let n3 = parse_numeric_reading("nan").unwrap();
        assert!(numbers_agree(&n1, &n2));
        assert!(numbers_agree(&n1, &n3));
        assert!(!numbers_agree(&n1, &a));
    }

    #[test]
    fn leading_icon_or_badge_strip_requires_unit_and_detects_dynamic_status() {
        for (sample, exp_num, exp_unit) in [
            ("V 1.17 Barg", "1.17", "Barg"),
            ("A 1.24 Barg", "1.24", "Barg"),
            ("D 0.0 m3/hr", "0.0", "m3/hr"),
            ("▼ 0.88 %", "0.88", "%"),
        ] {
            let parsed = parse_numeric_reading(sample).unwrap_or_else(|| panic!("{sample}"));
            assert_eq!(parsed.numeric_text, exp_num);
            assert_eq!(parsed.unit_suffix.as_deref(), Some(exp_unit));
            assert!(parsed.has_unit_suffix);
        }
        assert!(parse_numeric_reading("A 12").is_none());
        assert!(parse_numeric_reading("D 100").is_none());
        assert!(parse_numeric_reading("1.").is_none());

        for st in [
            "OFF",
            "ON",
            "OFFLINE – Start Prohibited",
            "Maintenance",
            "SIM",
            "ERROR",
            "NR",
            "ALM",
            "WRN",
            "SBY",
            "DTY",
            "02:00:00",
            "0:05",
            "12:34",
        ] {
            assert!(is_dynamic_status_text(st), "{st}");
        }
        assert!(is_dynamic_timer_text("02:00:00"));
        assert!(is_dynamic_timer_text("0:05"));
        assert!(is_dynamic_timer_text("12:34"));
        assert!(!is_dynamic_timer_text("12:99"));
        assert!(!is_dynamic_timer_text("12:34:56:78"));
        assert!(!is_dynamic_timer_text("PT-201A"));
        for keep in [
            "STATUS",
            "ABORT",
            "EPCON TUNING",
            "AUTO",
            "MANUAL",
            "NORMAL",
        ] {
            assert!(!is_dynamic_status_text(keep), "{keep}");
        }
    }

    #[test]
    fn starred_auto_and_manual_badges_do_not_break_the_engineering_unit() {
        for badge in ["M*", "A*"] {
            let reading = parse_numeric_reading(&format!("12.5 bar {badge}")).unwrap();
            assert_eq!(reading.unit_suffix.as_deref(), Some("bar"));
            assert_eq!(reading.numeric_text, "12.5");
        }
        assert!(parse_numeric_reading("12.5 bar X*").is_none());
    }
    #[test]
    fn multiword_unit_with_mode_badge_and_compact_arrow_prefix_parse_correctly() {
        let arrow = parse_numeric_reading("▼0.88 %").expect("compact triangle prefix");
        assert_eq!(arrow.numeric_text, "0.88");
        assert_eq!(arrow.unit_suffix.as_deref(), Some("%"));

        let multi = parse_numeric_reading("28.5 Deg C M").expect("multiword unit with badge");
        assert_eq!(multi.numeric_text, "28.5");
        assert_eq!(multi.unit_suffix.as_deref(), Some("Deg C"));
    }
}

#[test]
fn molar_percent_suffix_preserves_the_unit_and_rejects_descriptions() {
    for suffix in ["mole %", "MOLE%", "mol %", "mol%"] {
        let raw = format!("0.83 {suffix}");
        let value = parse_numeric_reading(&raw).expect("molar percentage");
        assert_eq!(value.numeric_text, "0.83");
        assert_eq!(value.unit_suffix.as_deref(), Some(suffix));
    }
    for label in [
        "0.83 mole",
        "0.83 mole % MAX",
        "LIMIT 0.83 mole %",
        "0.83 molar %",
    ] {
        assert!(parse_numeric_reading(label).is_none(), "{label}");
    }
}

#[test]
fn joined_vibration_speed_and_standard_density_units_keep_the_printed_suffix() {
    for unit in ["μmpp", "µm pp", "m/s", "m/s²", "g", "kg/Sm3", "kg/Nm³"] {
        let raw = format!("-0.01 {unit}");
        let parsed = parse_numeric_reading(&raw).unwrap_or_else(|| panic!("{raw}"));
        assert_eq!(parsed.numeric_text, "-0.01");
        assert_eq!(parsed.unit_suffix.as_deref(), Some(unit));
    }
    for label in [
        "LIMIT 1 kg/Sm3",
        "23 GAS",
        "34 SPEED",
        "0.58 μmpp MAX",
        "20PUMP",
    ] {
        assert!(parse_numeric_reading(label).is_none(), "{label}");
    }
}

#[test]
fn unit_spellings_preserve_printed_suffix_and_number_for_69_readings() {
    for unit in [
        "bar g",
        "MVAR",
        "kSm3/h",
        "kSm³/h",
        "Am3/h",
        "Am³/h",
        "mTon",
        "μm",
        "μm pk",
        "μm pp",
        "µm pp",
        "um pp",
        "μm pk-pk",
        "µm pk-pk",
        "um pk-pk",
        "bar(a)",
        "barg",
        "kPa",
        "mbar",
        "%",
        "ppm",
        "°C",
        "bar",
    ] {
        for number in ["0", "NaN", "-2.5"] {
            let text = format!("{number} {unit}");
            let parsed = parse_numeric_reading(&text).unwrap_or_else(|| panic!("{text}"));
            assert_eq!(parsed.numeric_text, number, "{text}");
            assert_eq!(parsed.unit_suffix.as_deref(), Some(unit), "{text}");
        }
    }
    assert_eq!(
        parse_numeric_reading("0.1MVAR")
            .unwrap()
            .unit_suffix
            .as_deref(),
        Some("MVAR")
    );
    for text in [
        "PT-123",
        "230 VAC nominal",
        "3 ZZUnknown",
        "SYSTEM 07",
        "NANO",
    ] {
        assert!(parse_numeric_reading(text).is_none(), "{text}");
    }
}

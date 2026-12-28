//! Resolve duplicate OCR masks only in the disposable render plan. The source
//! occurrence, including its original text and geometry, remains in the session.
use super::*;
use crate::experion_theme::{OccurrenceCheck, OccurrenceResult};
use crate::model::Region;
use crate::review::Spatial;
use std::borrow::Cow;
use std::collections::HashMap;

#[cfg(test)]
mod tests;
pub(super) mod timer;

fn coverage(a: BoxN, b: BoxN) -> f32 {
    let dx = (a.x + a.w).min(b.x + b.w) - a.x.max(b.x);
    let dy = (a.y + a.h).min(b.y + b.h) - a.y.max(b.y);
    dx.max(0.) * dy.max(0.) / (a.w * a.h)
}

fn label_can_yield(label: &Region) -> bool {
    label.kind == Kind::Label
        && !label.manual
        && !label.remove
        && label.review_choice.is_none()
        && !crate::safety::is_safety(label)
        && !crate::safety::preserved_badge(label)
        && !crate::numeric::is_known_unit(label.text.trim())
}

// A second OCR pass can include the entire blank gap preceding a mode
// tile. Only retire the automatic shadow if a unique, confirmed mode
// accounts for all ink. The authoritative occurrence keeps its own UID.
pub(super) fn retire_mode_shadows(img: &RgbImage, page: &mut Page) {
    use crate::model::ReviewChoice;
    let (w, h) = img.dimensions();
    let mut duplicates = std::collections::HashSet::new();
    for label in page.regions.iter().filter(|r| {
        r.kind == Kind::Label
            && !r.manual
            && !r.remove
            && !r.removal_requested
            && r.review_choice == Some(ReviewChoice::Pending)
            && r.text.trim() == "M"
    }) {
        let mut matches = page.regions.iter().filter(|s| {
            s.kind == Kind::Status
                && s.text.trim() == "M"
                && !s.manual
                && s.remove
                && s.independently_confirmed
                && s.confidence.unwrap_or(0.) >= 0.97
                && coverage(s.rect, label.rect) > 0.90
                && s.rect.w * 1.3 < label.rect.w
                && s.rect.w * 3. > label.rect.w
        });
        let Some(cell) = matches.next() else { continue };
        if matches.next().is_some()
            || page.regions.iter().any(|p| {
                p.uid != cell.uid
                    && p.uid != label.uid
                    && (p.manual || p.kind == Kind::Protect || p.rect.iou(cell.rect) > 0.)
                    && p.rect.iou(label.rect) > 0.
            })
        {
            continue;
        }
        let (l, t, r, b) = cell.rect.to_pixel_rect(w, h);
        let (a, _, end, _) = label.rect.to_pixel_rect(w, h);
        if !(14..=100).contains(&(b - t))
            || (r - l).abs_diff(b - t) > (b - t) / 4
            || a + (r - l) / 3 > l
            || end.abs_diff(r) > (b - t) / 3
        {
            continue;
        }
        let gap = (b - t) / 7;
        if !(t + gap..b - gap).all(|y| (a..l - gap).all(|x| img.get_pixel(x, y).0 == [221; 3])) {
            continue;
        }
        let mut dark = 0;
        let mut glyph = 0;
        for y in t..b {
            for x in l..r {
                let p = img.get_pixel(x, y).0;
                dark += u32::from(p == [128; 3]);
                glyph += u32::from(p[0] == p[1] && p[1] == p[2] && (175..=215).contains(&p[0]));
            }
        }
        let area = (r - l) * (b - t);
        if dark * 3 > area && glyph * 24 >= area {
            duplicates.insert(label.uid);
        }
    }
    if !duplicates.is_empty() {
        page.regions.retain(|r| !duplicates.contains(&r.uid));
        page.touch_review();
    }
}

// Require both spelling and ink separation. Never interpret a tag separator,
// a longer numeral or the start of an equipment ID as a removable prefix.
fn suffix_box(img: &RgbImage, crop: BoxN, value: &Region, label: &Region) -> Option<BoxN> {
    if !value.independently_confirmed || !value.authorized_for_removal() {
        return None;
    }
    let a = value.effective_numeric_rect();
    let b = label.rect;
    let height = a.h.max(b.h);
    if coverage(a, b) < 0.8
        || (a.y + a.h - b.y - b.h).abs() > 0.24 * height
        || (a.x - b.x).abs() > a.w * 0.22
        || b.w < a.w * 1.25
    {
        return None;
    }
    let prefix = value.text.trim();
    let tail = label.text.trim().strip_prefix(prefix)?;
    let suffix = tail.trim_start();
    if suffix.is_empty()
        || !(tail.starts_with(char::is_whitespace) || crate::numeric::is_known_unit(suffix))
        || !(suffix.starts_with(char::is_alphabetic) || crate::numeric::is_known_unit(suffix))
        || suffix.contains(['-', '@'])
    {
        return None;
    }
    let (w, h) = img.dimensions();
    let (x, y, r, d) = a.clipped_local(crop)?.to_pixel_rect(w, h);
    let (_, _, end, _) = b.clipped_local(crop)?.to_pixel_rect(w, h);
    let dy = (d - y) / 6;
    if dy == 0 || r <= x + 3 || r + 2 >= end || u64::from(end - x) * u64::from(d - y) > 131072 {
        return None;
    }
    let ink = |i| (y + dy..d - dy).any(|j| luma(img.get_pixel(i, j).0) < 155);
    if !(x..r).any(ink) || ink(r - 1) || ink(r) {
        return None;
    }
    // Keep a conservative boundary at the start of the quiet gap.
    let new_left = crop.x + crop.w * (r + 1) as f32 / w as f32;
    let rect = BoxN {
        x: new_left,
        w: b.x + b.w - new_left,
        ..b
    };
    rect.valid().then_some(rect)
}

// A clipped zero can look like a leading ")" on a duplicate unit label.
// Keep the exact box of the independently recognized unit and require
// daylight between it and the end of the confirmed numeric reading.
fn clipped_unit(img: &RgbImage, page: &Page, value: &Region, label: &Region) -> Option<BoxN> {
    let suffix = label
        .text
        .trim()
        .strip_prefix(')')?
        .split_whitespace()
        .collect::<String>();
    if !value.text.trim().ends_with('0')
        || !value.independently_confirmed
        || label.independently_confirmed
        || label.confidence.unwrap_or(1.) >= 0.95
        || !crate::numeric::is_known_unit(&suffix)
    {
        return None;
    }
    let a = value.effective_numeric_rect();
    let b = label.rect;
    let unit = page.regions.iter().find(|u| {
        u.kind == Kind::Unit
            && u.independently_confirmed
            && !u.remove
            && !u.manual
            && u.text.trim().eq_ignore_ascii_case(&suffix)
            && coverage(u.rect, b) > 0.98
            && coverage(b, u.rect) > 0.70
            && (a.x + a.w - u.rect.x).abs() <= a.w * 0.03
    })?;
    let (w, h) = img.dimensions();
    let (l, t, r, d) = a.clipped_local(page.crop)?.to_pixel_rect(w, h);
    if r - l < 10
        || d - t < 6
        || r + 1 >= w
        || b.x < a.x + a.w * 0.5
        || b.x >= a.x + a.w
        || !(t..d).all(|y| (r - 1..=r + 1).all(|x| img.get_pixel(x, y).0.iter().all(|&c| c >= 206)))
    {
        return None;
    }
    Some(unit.rect)
}

fn duplicate_status(target: &Region, label: &Region) -> bool {
    let a = target.rect;
    let b = label.rect;
    let text = target.text.trim().to_ascii_uppercase();
    if !matches!(
        text.as_str(),
        "BAD"
            | "OFF"
            | "NORMAL"
            | "TRIP"
            | "ALARM"
            | "STOP"
            | "RUN"
            | "ON"
            | "AUTO"
            | "DTY"
            | "SBY"
    ) || coverage(b, a) < 0.89
        || !a.contains_center(b)
        || b.h < a.h * 0.50
        || (a.y + a.h * 0.5 - b.y - b.h * 0.5).abs() > a.h * 0.22
    {
        return false;
    }
    let raw = label.text.trim();
    let alt = raw.replace('.', "").to_ascii_uppercase();
    let confidence = label.confidence.unwrap_or(1.);
    if matches!(text.as_str(), "DTY" | "SBY") {
        // The terminal Y can become a second low-confidence label over
        // a pump duty badge. It cannot own any part outside the badge.
        return alt == "Y"
            && confidence < 0.65
            && !label.independently_confirmed
            && target.confidence.unwrap_or(0.) >= 0.99
            && b.x >= a.x + 0.48 * a.w
            && b.w <= 0.5 * a.w
            && coverage(b, a) > 0.995;
    }
    if text == "NORMAL"
        && alt == "NORMAI"
        && target.independently_confirmed
        && !label.independently_confirmed
        && coverage(a, b) >= 0.50
    {
        return true;
    }
    if confidence >= target.confidence.unwrap_or(0.) {
        return false;
    }
    if alt == text {
        return true;
    }
    // A second engine occasionally reads the right stroke of D/F as I.
    // Require identical position, an authorized status and a weaker reading.
    if matches!(
        (text.as_str(), alt.as_str()),
        ("BAD", "BAI") | ("OFF", "OFI")
    ) {
        return (a.x - b.x).abs() <= 0.14 * a.w
            && coverage(a, b) >= 0.5
            && (target.independently_confirmed || confidence < 0.9);
    }
    text == "BAD"
        && ((alt == "AD" && confidence < 0.55 && b.x > a.x + a.w * 0.2)
            || (confidence < 0.35
                && !raw.is_ascii()
                && raw.chars().count() == 1
                && raw.starts_with(char::is_alphabetic)
                && b.x > a.x + a.w * 0.55))
}

// A word in a caption, a button or a legend is not necessarily a live
// state. Require an actual readout with its own tag or selector caption.
fn state_fields(img: &RgbImage, page: &mut Cow<'_, Page>) -> Vec<u64> {
    let mut matches = Vec::new();
    let (w, h) = img.dimensions();
    let index = Spatial::new(page.regions.iter().enumerate().map(|(i, r)| (i, r.rect)));
    for (idx, r) in page.regions.iter().enumerate() {
        if !matches!(r.kind, Kind::Label | Kind::Status)
            || r.remove
            || r.manual
            || r.review_choice.is_some()
            || r.confidence.unwrap_or_default() < 0.92
            || crate::safety::is_safety(r)
            || crate::safety::preserved_badge(r)
        {
            continue;
        }
        let word = r.text.trim().to_ascii_uppercase();
        if crate::numeric::discrete_state_key(&word).is_none()
            && !matches!(word.as_str(), "ALL" | "NONE" | "BAD")
        {
            continue;
        }
        let Some(rect) = r.rect.clipped_local(page.crop) else {
            continue;
        };
        let Some(field) = crate::ocr::discrete_fields::bright_frame(img, rect) else {
            continue;
        };
        let (l, t, rr, bb) = field.to_pixel_rect(w, h);
        // A bright component on a dark valve or title bar must never win.
        if rr - l < 2 * (bb - t)
            || rr - l > 12 * (bb - t)
            || coverage(rect, field) < 0.85
            || (field.x + field.w - rect.x - rect.w).abs() > 0.23 * field.w
        {
            continue;
        }
        let mut anchor = false;
        let mut veto = false;
        // Include the caption above and a small overhang on each side.
        // An exhausted spatial query never authorizes an automatic change.
        let x = (field.x - 0.1 * field.w).max(0.);
        let y = (field.y - 1.5 * field.h).max(0.);
        let neighborhood = BoxN {
            x,
            y,
            w: (field.x + 1.1 * field.w).min(1.) - x,
            h: field.y + field.h - y,
        };
        let Some(nearby) = index.query(neighborhood.global(page.crop)) else {
            continue;
        };
        for neighbor in nearby {
            if neighbor == idx {
                continue;
            }
            let other = &page.regions[neighbor];
            let Some(b) = other.rect.clipped_local(page.crop) else {
                continue;
            };
            if field.contains_center(b)
                || ((matches!(
                    other.kind,
                    Kind::Unit | Kind::Protect | Kind::Interlock | Kind::Alarm | Kind::Tag
                ) || other.manual
                    || other.review_choice.is_some())
                    && field.iou(b) > 0.)
            {
                veto = true;
                break;
            }
            if other.confidence.unwrap_or_default() < 0.85 {
                continue;
            }
            let above = field.y - b.y - b.h;
            if above < -0.16 * field.h
                || above > 1.40 * field.h
                || (field.x + field.w * 0.5 - b.x - b.w * 0.5).abs() > field.w * 0.58
            {
                continue;
            }
            let caption = other.text.trim().to_ascii_uppercase().replace(' ', "_");
            let widget = matches!(
                caption.as_str(),
                "MUL_GRP_SEL"
                    | "MUL_ENABLE"
                    | "RESET"
                    | "OPERATING_MODE"
                    | "RUNNING_STATUS"
                    | "SEQ_STATUS"
            );
            let tag = other.kind == Kind::Tag
                && (crate::ocr::is_digital_state_tag(&other.text)
                    || (r.independently_confirmed
                        && crate::ocr::normalize_tag(&other.text).is_some()));
            anchor |= widget || tag;
        }
        if anchor
            && !veto
            && (r.independently_confirmed || r.confidence.unwrap_or_default() >= 0.98)
        {
            matches.push((idx, r.uid))
        }
    }
    if matches.is_empty() {
        return Vec::new();
    }
    let render = page.to_mut();
    for &(idx, _) in &matches {
        let r = &mut render.regions[idx];
        r.kind = Kind::Status;
        r.remove = true;
        r.removal_requested = true;
    }
    render.touch_review();
    matches.into_iter().map(|(_, uid)| uid).collect()
}

pub(super) fn resolve(img: &RgbImage, page: &mut Cow<'_, Page>, settings: &Settings) -> Vec<u64> {
    let states = if settings.remove_dynamic_status {
        state_fields(img, page)
    } else {
        Vec::new()
    };
    let labels = Spatial::new(
        page.regions
            .iter()
            .enumerate()
            .filter(|(_, r)| label_can_yield(r))
            .map(|(i, r)| (i, r.rect)),
    );
    let mut changes = HashMap::new();
    for value in page.regions.iter().filter(|r| {
        matches!(r.kind, Kind::Value | Kind::Status)
            && !r.manual
            && (r.confidence.unwrap_or_default() >= 0.98
                || (r.kind == Kind::Status
                    && r.independently_confirmed
                    && r.confidence.unwrap_or_default() >= 0.90))
            && region_is_removable(r, page, settings)
    }) {
        let Some(neighbors) = labels.query(value.effective_numeric_rect()) else {
            continue;
        };
        for idx in neighbors {
            let other = &page.regions[idx];
            let replacement = if value.kind == Kind::Value {
                let Some(suffix) = suffix_box(img, page.crop, value, other)
                    .or_else(|| clipped_unit(img, page, value, other))
                else {
                    continue;
                };
                Some(suffix)
            } else if duplicate_status(value, other) {
                None
            } else {
                continue;
            };
            changes.insert(idx, replacement);
        }
    }
    if changes.is_empty() {
        return states;
    }
    let mut index = 0;
    let render = page.to_mut();
    render.regions.retain_mut(|region| {
        let change = changes.get(&index);
        index += 1;
        match change {
            Some(Some(rect)) => {
                region.rect = *rect;
                true
            }
            Some(None) => false,
            None => true,
        }
    });
    render.touch_review();
    states
}

#[derive(Default)]
struct Ink {
    source: usize,
    retained: usize,
    dark_after: usize,
    light_after: usize,
    similar: usize,
    pixels: usize,
}

// Sample the aligned source and actual final pixels. Skip the outside band
// where antialiasing, rules and the neighbouring unit can share a pixel.
fn sample(before: &RgbImage, after: &RgbImage, b: BoxN) -> Ink {
    let (w, h) = before.dimensions();
    let [l, t, r, d] = [
        b.x * w as f32,
        b.y * h as f32,
        (b.x + b.w) * w as f32,
        (b.y + b.h) * h as f32,
    ]
    .map(|v| v.round() as u32);
    let (r, d) = (r.min(w), d.min(h));
    if r <= l + 2 || d <= t + 2 {
        return Ink::default();
    }
    let dx = (r - l) / 10;
    let dy = (d - t) / 8;
    let mut stats = Ink::default();
    let stride = (((r - l) as u64 * (d - t) as u64 / 8192) as f64)
        .sqrt()
        .ceil()
        .max(1.) as usize;
    for y in (t + dy..d - dy).step_by(stride) {
        for x in (l + dx..r - dx).step_by(stride) {
            let a = luma(before.get_pixel(x, y).0);
            let b = after.get_pixel(x, y)[0];
            stats.pixels += 1;
            stats.light_after += usize::from(b >= 170);
            stats.dark_after += usize::from(b < 145);
            if a < 128 {
                stats.source += 1;
                stats.retained += usize::from(b < 145);
                stats.similar += usize::from(a.abs_diff(b) <= 16);
            }
        }
    }
    stats
}

fn classify(kind: Kind, ink: &Ink, protected: bool) -> OccurrenceResult {
    use OccurrenceResult::*;
    if protected {
        return Protected;
    }
    if ink.source < 8 || ink.source * 100 > ink.pixels * 65 {
        return Inconclusive;
    }
    if kind == Kind::Unit {
        if ink.dark_after == 0 && ink.light_after * 100 >= ink.pixels * 98 && ink.source >= 14 {
            return LostUnit;
        }
        return if ink.retained * 2 >= ink.source {
            Preserved
        } else {
            Inconclusive
        };
    }
    if ink.retained * 5 >= ink.source * 4
        && ink.similar * 10 >= ink.source * 7
        && ink.light_after * 5 >= ink.pixels
    {
        return Residual;
    }
    if ink.retained * 5 <= ink.source {
        Cleared
    } else {
        Inconclusive
    }
}

pub(super) fn verify(
    page: &Page,
    settings: &Settings,
    original: &RgbImage,
    frame: &mut FinalFrame,
    suffixes: &HashMap<u64, BoxN>,
) {
    let qa = &mut frame.qa;
    let guards = Spatial::new(
        page.regions
            .iter()
            .enumerate()
            .filter(|(_, r)| {
                matches!(
                    r.kind,
                    Kind::Tag
                        | Kind::Protect
                        | Kind::Label
                        | Kind::Interlock
                        | Kind::Alarm
                        | Kind::Unit
                ) || (r.manual && !r.remove)
            })
            .map(|(i, r)| (i, r.rect)),
    );
    let inferred = qa
        .inferred_state_fields
        .iter()
        .copied()
        .collect::<std::collections::HashSet<_>>();
    for (idx, region) in page.regions.iter().enumerate() {
        let unit = region.kind == Kind::Unit
            && !region.remove
            && crate::numeric::is_known_unit(&region.text);
        let suffix = suffixes.get(&region.uid);
        let field = inferred.contains(&region.uid) || suffix.is_some();
        if !(unit
            || field
            || (matches!(region.kind, Kind::Value | Kind::Status | Kind::ActiveAlarm)
                && region_is_removable(region, page, settings)))
        {
            continue;
        }
        let rect = if let Some(area) = suffix {
            *area
        } else if region.kind == Kind::Value {
            region.effective_numeric_rect()
        } else {
            region.rect
        };
        let Some(b) = frame.geometry.map_rect(rect) else {
            continue;
        };
        let mut labels = Vec::new();
        let mut protected = false;
        if let Some(ids) = guards.query(rect) {
            for id in ids {
                if id == idx {
                    continue;
                }
                let other = &page.regions[id];
                if other.kind == Kind::Label {
                    labels.push(other.uid);
                }
                if (other.kind != Kind::Label || other.manual || other.review_choice.is_some())
                    && coverage(rect, other.rect) >= 0.5
                {
                    protected = true;
                }
            }
        } else {
            // Search exhaustion is not evidence of a collision-free area.
            qa.cleanup_audit_limited = true;
            if !qa
                .reasons
                .iter()
                .any(|s| s == "Limite de busca de sobreposições atingido")
            {
                qa.reasons
                    .push("Limite de busca de sobreposições atingido".into());
                qa.passed = false;
            }
            continue;
        }
        let ink = sample(original, &frame.image, b);
        let kind = if field { Kind::Status } else { region.kind };
        // A terminal status has already passed the overlap checks in
        // sequence_status. Its co-located tag is the duplicate OCR reading.
        let result = classify(kind, &ink, protected && suffix.is_none());
        let new_issue = !qa.findings.iter().any(|f| f.region_uid == Some(region.uid));
        qa.occurrences.push(OccurrenceCheck {
            region_uid: region.uid,
            kind,
            result,
            source_ink: ink.source,
            retained_ink: ink.retained,
            overlapping_labels: labels,
        });
        if !new_issue {
            continue;
        }
        let reason = match result {
            OccurrenceResult::Residual if region.kind == Kind::Value => {
                qa.remaining_numeric_regions += 1;
                "A leitura numérica permaneceu na imagem final"
            }
            OccurrenceResult::Residual => {
                qa.remaining_dynamic_regions += 1;
                "O estado permaneceu na imagem final"
            }
            OccurrenceResult::LostUnit => "A unidade desapareceu da imagem final",
            _ => continue,
        };
        qa.passed = false;
        if !qa.reasons.iter().any(|r| r == reason) {
            qa.reasons.push(reason.into());
        }
        qa.findings.push(crate::experion_theme::QualityFinding {
            region_uid: Some(region.uid),
            reason: reason.into(),
        });
    }
}

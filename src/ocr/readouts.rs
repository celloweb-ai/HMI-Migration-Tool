//! Retry unresolved number/unit rows inside an anchored bright field. The
//! malformed token only schedules OCR; two agreeing readings and ink separation
//! are required before its exact shadow label can be discarded.
use super::*;

const MAX_WINDOWS: usize = 16;

fn field_reading(text: &str, unit: Option<&str>) -> Option<ParsedNumeric> {
    // Lowercase m is source metre evidence. Uppercase M remains a mode badge.
    if matches!(unit, Some("m" | "lp")) && !unit.is_some_and(|u| text.trim().ends_with(u)) {
        return None;
    }
    numeric::parse_numeric_reading(text).or_else(|| {
        let text = text.trim();
        // Only the proved field contract may disambiguate attached A or m;
        // the general parser continues rejecting equipment/mode spellings.
        let (numeric, suffix) = match unit {
            Some("m") => (text.strip_suffix('m')?.trim(), "m"),
            Some("lp") => (text.strip_suffix("lp")?.trim(), "lp"),
            Some(u) if u.eq_ignore_ascii_case("A") => (
                text.strip_suffix('A')
                    .or_else(|| text.strip_suffix('a'))?
                    .trim(),
                "A",
            ),
            Some(u) if u.eq_ignore_ascii_case("V") => (
                text.strip_suffix('V')
                    .or_else(|| text.strip_suffix('v'))?
                    .trim(),
                "V",
            ),
            _ => return None,
        };
        let mut parsed = numeric::parse_numeric_reading(numeric)?;
        if parsed.has_unit_suffix {
            return None;
        }
        parsed.has_unit_suffix = true;
        parsed.unit_suffix = Some(suffix.into());
        Some(parsed)
    })
}

struct Window {
    rect: BoxN,
    unit: Option<String>,
    shadow: Detection,
}

// A wide decimal space can divide one source token into two component words.
// Rejoin only words covered by that same instrument's numeric/unit hint, on
// the same bounded field row. Recognition still has to confirm the full text.
fn joined_field_words(mut rows: Vec<BoxN>, hint: BoxN, glyph: u32, size: (u32, u32)) -> Vec<BoxN> {
    rows.sort_by(|a, b| a.x.total_cmp(&b.x));
    let mut output: Vec<BoxN> = Vec::new();
    for row in rows {
        if let Some(previous) = output.last_mut().filter(|previous| {
            hint.contains_center(**previous)
                && hint.contains_center(row)
                && (row.y + row.h * 0.5 - previous.y - previous.h * 0.5).abs()
                    <= row.h.min(previous.h) * 0.35
                && (row.x - previous.x - previous.w).max(0.) * size.0 as f32 <= glyph as f32
        }) {
            *previous = union_boxes(&[*previous, row]).expect("valid component words");
        } else {
            output.push(row);
        }
    }
    output
}

#[derive(Default)]
pub(super) struct Recovered {
    proofs: Vec<Detection>,
    shadows: Vec<Detection>,
}

impl Recovered {
    fn retire_field_hints(&mut self, window: &Window, detections: &[Detection]) {
        self.shadows.extend(
            detections
                .iter()
                .filter(|det| {
                    window.unit.as_deref().is_some_and(|unit| {
                        field_reading(&det.text, Some(unit)).is_some_and(|p| {
                            p.unit_suffix
                                .as_deref()
                                .is_some_and(|u| u.eq_ignore_ascii_case(unit))
                        })
                    }) && window.rect.contains_center(det.rect)
                        && (det.rect.y + det.rect.h * 0.5 - window.rect.y - window.rect.h * 0.5)
                            .abs()
                            <= window.rect.h.max(det.rect.h) * 0.4
                        && det.rect.w <= window.rect.w * 1.2
                        && det.rect.h <= window.rect.h * 2.
                })
                .cloned(),
        );
    }

    pub fn apply(self, detections: &mut Vec<Detection>) {
        detections.retain(|d| {
            !self.shadows.iter().any(|shadow| {
                d.engine == shadow.engine && d.rect == shadow.rect && d.text == shadow.text
            })
        });
        detections.extend(self.proofs);
    }
}

pub(super) fn unresolved_unit(text: &str) -> Option<String> {
    let text = text.trim();
    if numeric::parse_numeric_reading(text).is_some() {
        return None;
    }
    for (index, ch) in text.char_indices() {
        if index == 0
            || (!ch.is_whitespace() && !ch.is_ascii_alphabetic() && !matches!(ch, '%' | '°' | 'º'))
        {
            continue;
        }
        let (prefix, suffix) = text.split_at(index);
        let suffix = suffix.trim();
        // Punctuation and O/0 can be a clipped digit. Prose, a mode letter,
        // safety identifier or an arbitrary engineering label cannot qualify.
        if !prefix.is_empty()
            && prefix.chars().count() <= 8
            && prefix
                .chars()
                .all(|c| c.is_ascii_digit() || "OoIlSsBbZz.,+-−()[]'`".contains(c))
            && (numeric::is_known_unit(suffix) || suffix == "m")
        {
            return Some(suffix.to_owned());
        }
    }
    None
}

fn bare_candidate(text: &str) -> bool {
    numeric::is_standalone_numeric(text)
        || text.trim().strip_suffix(['.', ',']).is_some_and(|prefix| {
            // A clipped decimal is an OCR agenda, not a numeric value. Only
            // fresh agreeing recognizers may supply the complete reading.
            !prefix.is_empty()
                && prefix.chars().any(|c| c.is_ascii_digit())
                && prefix
                    .chars()
                    .all(|c| c.is_ascii_digit() || "+-−".contains(c))
        })
}

fn field_bounds(
    rgb: &RgbImage,
    rect: BoxN,
    pills: &[(usize, usize, usize, usize)],
    canvas: [u8; 3],
) -> Option<(usize, usize, usize, usize)> {
    let (w, h) = rgb.dimensions();
    if w == 0 || h == 0 || !rect.valid() {
        return None;
    }
    let (a, b, c, d) = rect.to_pixel_rect(w, h);
    let center = ((a + c) as usize / 2, (b + d) as usize / 2);
    if let Some(&field) = pills
        .iter()
        .find(|&&(l, t, r, bot)| center.0 > l && center.0 < r && center.1 > t && center.1 < bot)
    {
        return Some(field);
    }
    if !(8..=128).contains(&(d - b)) {
        return None;
    }
    // Global pill discovery intentionally skips the image margins. A strong
    // instrument/readout anchor may still prove a local, complete bright field
    // there; it must not turn an unbounded canvas label into a value chamber.
    let local_field = super::discrete_fields::bright_frame(rgb, rect);
    let field = local_field
        .map(|field| {
            let (a, b, c, d) = field.to_pixel_rect(w, h);
            (a as usize, b as usize, c as usize, d as usize)
        })
        .or_else(|| {
            crate::experion_theme::control_frame(
                rgb,
                (a as usize, b as usize, c as usize, d as usize),
                canvas,
            )
        });
    #[cfg(test)]
    if std::env::var_os("HMI_DEBUG_FIELD_READOUTS").is_some() {
        eprintln!("READOUT FIELD GEOMETRY {rect:?} canvas {canvas:?} local {local_field:?} frame {field:?}");
    }
    let field = field?;
    let (l, t, r, bot) = field;
    let glyph = (d - b).max(4) as usize;
    let (fw, fh) = (r.checked_sub(l)?, bot.checked_sub(t)?);
    if fh > glyph * 3
        || fw > glyph * 24
        || fw * 10 < fh * 14
        || !(l < center.0 && center.0 < r && t < center.1 && center.1 < bot)
    {
        return None;
    }
    let inset = (fh / 5).clamp(2, 10);
    if fh <= inset * 2 || fw <= inset * 2 {
        return None;
    }
    let samples: Vec<_> = (t + inset..bot - inset)
        .flat_map(|y| [l + inset, r - inset - 1].map(move |x| rgb.get_pixel(x as u32, y as u32).0))
        .filter(|p| crate::pixel_ops::px_sat(*p) <= 18)
        .collect();
    let surface = crate::pixel_ops::median_rgb_of(&samples, canvas);
    #[cfg(test)]
    if std::env::var_os("HMI_DEBUG_FIELD_READOUTS").is_some() {
        eprintln!("READOUT FIELD SURFACE {rect:?} {surface:?}");
    }
    (crate::pixel_ops::luma(surface) >= 206
        && (local_field.is_some()
            || crate::pixel_ops::luma(surface)
                >= crate::pixel_ops::luma(canvas).saturating_add(14)))
    .then_some(field)
}

fn literal_totalizer_unit(text: &str) -> Option<&str> {
    let prefix = text.trim().strip_suffix("lp")?.trim();
    numeric::is_standalone_numeric(prefix).then_some("lp")
}

fn candidate_unit(text: &str) -> Option<String> {
    unresolved_unit(text)
        .or_else(|| numeric::parse_numeric_reading(text).and_then(|p| p.unit_suffix))
        .or_else(|| literal_totalizer_unit(text).map(str::to_owned))
}

fn totalizer_row(shadow: &Detection, field: BoxN, detections: &[Detection]) -> bool {
    let glyph = shadow.rect.h;
    let caption = |text: &str| {
        detections.iter().any(|d| {
            d.confidence >= 0.9
                && d.text.trim() == text
                && field.contains_center(d.rect)
                && d.rect.x + d.rect.w <= shadow.rect.x
                && if text == "DAY" {
                    (d.rect.y + d.rect.h * 0.5 - shadow.rect.y - glyph * 0.5).abs() <= glyph * 0.5
                } else {
                    d.rect.y > shadow.rect.y + glyph * 0.5 && d.rect.y - shadow.rect.y <= glyph * 2.
                }
        })
    };
    caption("DAY")
        && caption("CUM")
        && detections.iter().any(|tag| {
            tag.confidence >= 0.9
                && normalize_tag(&tag.text).is_some_and(|t| t.starts_with("FQI-"))
                && tag.rect.y < field.y
                && field.y - tag.rect.y <= glyph * 4.
                && (tag.rect.x + tag.rect.w * 0.5 - field.x - field.w * 0.5).abs() <= field.w
        })
}

fn secondary_unit_hint(rgb: &RgbImage, hint: &Detection, detections: &[Detection]) -> bool {
    if hint.engine != Engine::LineRecognition || hint.confidence < 0.9 {
        return false;
    }
    let Some(reading) =
        numeric::parse_numeric_reading(&hint.text).filter(|reading| !reading.is_nan)
    else {
        return false;
    };
    let Some(literal) = reading
        .unit_suffix
        .as_deref()
        .filter(|unit| numeric::is_known_unit(unit))
    else {
        return false;
    };
    let prefix = proven_compound_readout_prefix(rgb, hint, detections);
    let located = prefix.as_ref().unwrap_or(hint);
    let Some((_, unit)) = split_number_and_unit_geometry(located, rgb, &reading) else {
        return false;
    };
    // A primary detector can find only a literal engineering unit while a
    // line crop also sees the reading. That secondary reading schedules a
    // fresh OCR pair; it never serves as the detector proof for removal.
    detections.iter().any(|primary| {
        primary.engine != Engine::LineRecognition
            && primary.confidence >= 0.9
            && primary.text.trim().eq_ignore_ascii_case(literal)
            && primary.rect.iou(unit) >= 0.35
            && (primary.rect.y + primary.rect.h * 0.5 - unit.y - unit.h * 0.5).abs()
                <= primary.rect.h.max(unit.h) * 0.35
    })
}

fn proven_compound_readout_prefix(
    rgb: &RgbImage,
    hint: &Detection,
    detections: &[Detection],
) -> Option<Detection> {
    macro_rules! trace {
        ($($arg:tt)*) => {
            #[cfg(test)]
            if std::env::var_os("HMI_DEBUG_FIELD_READOUTS").is_some() {
                eprintln!($($arg)*);
            }
        };
    }
    if hint.engine != Engine::LineRecognition || hint.confidence < 0.9 {
        return None;
    }
    let reading = numeric::parse_numeric_reading(&hint.text).filter(|p| !p.is_nan)?;
    let literal = reading
        .unit_suffix
        .as_deref()
        .filter(|u| numeric::is_known_unit(u))?;
    let normalized = numeric::normalize_minus(hint.text.trim());
    let compact: String = normalized.chars().filter(|c| !c.is_whitespace()).collect();
    let (start, number_end) = find_non_ws_char_range(&normalized, &reading.numeric_text, 0)?;
    let (unit_start, unit_end) = find_non_ws_char_range(&normalized, literal, number_end)?;
    trace!(
        "READOUT PREFIX {:?} engine {:?} rect {:?} chars {} compact {} numeric {:?} literal {:?} unit-range {}..{}",
        hint.text, hint.engine, hint.rect, hint.char_boxes.len(), compact.chars().count(),
        reading.numeric_text, literal, unit_start, unit_end
    );
    if start != 0 || hint.char_boxes.len() != compact.chars().count() {
        return None;
    }
    let suffix: String = compact.chars().skip(unit_end).collect();
    // Only independently located A/M command badges may be excluded from a
    // compound search anchor. Arbitrary trailing text and safety labels stay.
    if !matches!(
        suffix.to_ascii_uppercase().as_str(),
        "A" | "M" | "A*" | "M*"
    ) {
        return None;
    }
    let badge = union_boxes(&hint.char_boxes[unit_end..])?;
    let badge_confirmed = detections.iter().any(|p| {
        p.engine != Engine::LineRecognition
            && p.confidence >= 0.9
            && p.text.trim().eq_ignore_ascii_case(&suffix)
            && overlaps(p.rect, badge)
    });
    trace!("READOUT PREFIX BADGE {suffix:?} {badge:?} confirmed {badge_confirmed}");
    if !badge_confirmed {
        return None;
    }
    let unit_characters = union_boxes(&hint.char_boxes[unit_start..unit_end])?;
    let primary_unit = detections.iter().find(|p| {
        p.engine != Engine::LineRecognition
            && p.confidence >= 0.9
            && p.text.trim().eq_ignore_ascii_case(literal)
            && overlaps(p.rect, unit_characters)
    })?;
    trace!(
        "READOUT PREFIX UNIT chars {unit_characters:?} primary {:?}",
        primary_unit.rect
    );
    // Character boxes supply the original signed prefix, while the actual
    // ink split supplies the complete engineering unit (a CTC box may be
    // narrower). Neither the badge detection nor its pixels are discarded.
    let characters = union_boxes(&hint.char_boxes[..unit_end])?;
    let mut prefix = Detection {
        text: format!("{} {}", reading.numeric_text, literal),
        rect: union_boxes(&[characters, primary_unit.rect])?,
        char_boxes: hint.char_boxes[..unit_end].to_vec(),
        ..hint.clone()
    };
    trace!("READOUT PREFIX PROBE {:?} {:?}", prefix.text, prefix.rect);
    let (number, unit) = split_number_and_unit_geometry(&prefix, rgb, &reading)?;
    trace!(
        "READOUT PREFIX SPLIT number {number:?} unit {unit:?} primary-iou {}",
        primary_unit.rect.iou(unit)
    );
    if primary_unit.rect.iou(unit) < 0.35 {
        return None;
    }
    let span = union_boxes(&[characters, number, unit, primary_unit.rect])?;
    trace!(
        "READOUT PREFIX SPAN {span:?} badge {badge:?} contained {}",
        hint.rect.contains_center(span)
    );
    if span.x + span.w > badge.x || !hint.rect.contains_center(span) {
        return None;
    }
    prefix.rect = span;
    Some(prefix)
}

fn windows(
    rgb: &RgbImage,
    detections: &[Detection],
    pills: &[(usize, usize, usize, usize)],
) -> Vec<Window> {
    let (w, h) = rgb.dimensions();
    let mut output: Vec<Window> = Vec::new();
    let canvas = crate::pixel_ops::dominant(rgb);
    let mut candidates: Vec<_> = detections
        .iter()
        .filter(|d| {
            d.confidence >= 0.85
                && (d.engine != Engine::LineRecognition || secondary_unit_hint(rgb, d, detections))
                && matches!(classify(&d.text), Kind::Label | Kind::Value)
                && candidate_unit(&d.text).is_some()
        })
        .cloned()
        .collect();
    // A detector may recognize `0` and `%` separately. Their literal unit and
    // common source field can schedule a joint retry without fabricating a
    // compound reading or treating an alarm/mode letter as a unit.
    for number in detections.iter().filter(|d| {
        d.confidence
            >= if d.engine == Engine::LineRecognition {
                0.9
            } else {
                0.85
            }
            && numeric::is_standalone_numeric(&d.text)
    }) {
        for unit in detections.iter().filter(|u| {
            u.engine != Engine::LineRecognition
                && u.confidence >= 0.85
                && numeric::is_known_unit(&u.text)
                && u.rect.x >= number.rect.x + number.rect.w * 0.9
                && u.rect.x - number.rect.x - number.rect.w <= number.rect.h * 2.
                && (u.rect.y + u.rect.h * 0.5 - number.rect.y - number.rect.h * 0.5).abs()
                    <= number.rect.h.max(u.rect.h) * 0.4
        }) {
            if let Some(rect) = union_boxes(&[number.rect, unit.rect]) {
                if candidates.iter().any(|d| d.rect.iou(rect) > 0.5) {
                    continue;
                }
                candidates.push(Detection {
                    text: format!("{} {}", number.text.trim(), unit.text.trim()),
                    rect,
                    char_boxes: vec![],
                    confidence: number.confidence.min(unit.confidence),
                    engine: number.engine,
                });
            }
        }
    }
    for shadow in &candidates {
        let Some(unit) = candidate_unit(&shadow.text) else {
            continue;
        };
        if unit.eq_ignore_ascii_case("m") && unit != "m" {
            continue;
        }
        let reading_rect = proven_compound_readout_prefix(rgb, shadow, detections)
            .map(|prefix| prefix.rect)
            .unwrap_or(shadow.rect);
        let (_a, b, c, d) = reading_rect.to_pixel_rect(w, h);
        let glyph = (d - b).max(4);
        let anchored = detections.iter().any(|tag| {
            tag.confidence >= 0.9
                && normalize_tag(&tag.text).is_some()
                && (!unit.eq_ignore_ascii_case("A")
                    || matches!(
                        tag.text.trim().split('-').next(),
                        Some("II" | "IIC" | "IC" | "IT" | "IIT")
                    ))
                && (!unit.eq_ignore_ascii_case("V")
                    || matches!(
                        tag.text.trim().split('-').next(),
                        Some("EI" | "EIC" | "ET" | "EIT")
                    ))
                && (unit != "m"
                    || matches!(
                        tag.text.trim().split('-').next(),
                        Some("LI" | "LIT" | "LIC" | "LT")
                    ))
                && tag.rect.y < reading_rect.y
                && reading_rect.y - tag.rect.y <= reading_rect.h.max(tag.rect.h) * 5.
                && (tag.rect.x + tag.rect.w * 0.5 - reading_rect.x - reading_rect.w * 0.5).abs()
                    * w as f32
                    <= glyph as f32 * 5.
        });
        if !anchored {
            #[cfg(test)]
            if std::env::var_os("HMI_DEBUG_FIELD_READOUTS").is_some() {
                eprintln!("READOUT NO ANCHOR {} {:?}", shadow.text, shadow.rect);
            }
            continue;
        }
        let Some((left, top, right, bottom)) = field_bounds(rgb, reading_rect, pills, canvas)
        else {
            #[cfg(test)]
            if std::env::var_os("HMI_DEBUG_FIELD_READOUTS").is_some() {
                eprintln!("READOUT NO FIELD {} {:?}", shadow.text, shadow.rect);
            }
            continue;
        };
        if unit == "lp"
            && !totalizer_row(
                shadow,
                BoxN {
                    x: left as f32 / w as f32,
                    y: top as f32 / h as f32,
                    w: (right - left) as f32 / w as f32,
                    h: (bottom - top) as f32 / h as f32,
                },
                detections,
            )
        {
            continue;
        }
        let rect = BoxN {
            // A partial numeric detection ("99" beside ") Barg") must not
            // truncate the left part of the real reading ("0.99 Barg"). The
            // proven field bounds and component localizer delimit this row.
            x: (left as u32 + 2) as f32 / w as f32,
            y: b.saturating_sub(glyph / 2).max(top as u32 + 2) as f32 / h as f32,
            w: 0.,
            h: 0.,
        };
        let rect = BoxN {
            w: ((c + glyph / 3).min(right.saturating_sub(2) as u32) as f32 / w as f32) - rect.x,
            h: ((d + glyph / 2).min(bottom.saturating_sub(2) as u32) as f32 / h as f32) - rect.y,
            ..rect
        };
        if !rect.valid() {
            continue;
        }
        // A nearby process line is classified as static by the component
        // localizer. Its presence must not become an apostrophe before zero.
        let readout = crate::cv::readout::Readout::new(rgb, rect, [221; 3], Some(glyph));
        let rows = joined_field_words(
            readout.field_word_boxes((w, h)),
            reading_rect,
            glyph,
            (w, h),
        );
        #[cfg(test)]
        if std::env::var_os("HMI_DEBUG_FIELD_READOUTS").is_some() {
            eprintln!("READOUT INK ROWS {} {rows:?}", shadow.text);
        }
        for mut row in rows {
            // A partial label may start at '1' after a separately recognized
            // minus. Keep that source sign in both verification crops.
            let mut leftmost = detections
                .iter()
                .filter(|number| {
                    number.engine != Engine::LineRecognition
                        && numeric::is_standalone_numeric(&number.text)
                        && number.rect.x < row.x
                        && number.rect.x + number.rect.w > row.x
                        && (number.rect.y + number.rect.h * 0.5 - row.y - row.h * 0.5).abs()
                            <= row.h * 0.5
                        && number.rect.x * w as f32 > left as f32
                })
                .map(|number| number.rect.x)
                .fold(row.x, f32::min);
            // A short sign can be below the component-height threshold even
            // though a strong compound hint read it. Keep its bounded source
            // neighborhood in the OCR crop; only the fresh pair may authorize
            // a number. The same field, row and one-glyph limit exclude a
            // distant pipe or a neighboring reading from this search window.
            let signed_hint = shadow.confidence >= 0.9
                && field_reading(&shadow.text, Some(&unit))
                    .is_some_and(|p| p.numeric_text.starts_with(['-', '+', '−']))
                && row.contains_center(reading_rect)
                && reading_rect.x < row.x
                && (row.x - reading_rect.x) * w as f32 <= glyph as f32
                && reading_rect.x * w as f32 > left as f32 + 2.;
            if signed_hint {
                let padded = (reading_rect.x - glyph as f32 * 0.15 / w as f32)
                    .max((left + 2) as f32 / w as f32)
                    .max(row.x - glyph as f32 / w as f32);
                leftmost = leftmost.min(padded);
            }
            row.w += row.x - leftmost;
            row.x = leftmost;
            if !row.contains_center(reading_rect)
                || output.iter().any(|previous| previous.rect.iou(row) > 0.5)
            {
                continue;
            }
            let already_confirmed = detections.iter().any(|number| {
                number.engine != Engine::LineRecognition
                    && row.contains_center(number.rect)
                    // Agreement on a clipped suffix ("1 Barg") does not
                    // account for the preceding source ink ("0.01 Barg").
                    // Reuse is valid only for a complete localized row.
                    && (number.rect.x - row.x) * w as f32 <= glyph as f32 * 0.25
                    && (row.x + row.w - number.rect.x - number.rect.w) * w as f32
                        <= glyph as f32 * 0.25
                    && numeric::parse_numeric_reading(&number.text).is_some_and(|parsed| {
                        parsed
                            .unit_suffix
                            .as_deref()
                            .is_some_and(|suffix| suffix.eq_ignore_ascii_case(&unit))
                            && detections.iter().any(|proof| {
                                proof.engine == Engine::LineRecognition
                                    && proof.confidence >= 0.9
                                    && overlaps(number.rect, proof.rect)
                                    && numeric::parse_numeric_reading(&proof.text).is_some_and(
                                        |other| numeric::numbers_agree(&parsed, &other),
                                    )
                            })
                    })
            });
            if already_confirmed {
                continue;
            }
            output.push(Window {
                rect: row,
                unit: Some(unit.clone()),
                shadow: shadow.clone(),
            });
            if output.len() >= MAX_WINDOWS {
                return output;
            }
        }
    }
    for shadow in detections.iter().filter(|d| {
        d.confidence
            >= if d.engine == Engine::LineRecognition {
                0.9
            } else {
                0.85
            }
            && bare_candidate(&d.text)
    }) {
        let Some((a, b, c, d)) = field_bounds(rgb, shadow.rect, pills, canvas) else {
            continue;
        };
        let field = BoxN {
            x: (a + 2) as f32 / w as f32,
            y: (b + 2) as f32 / h as f32,
            w: c.saturating_sub(a + 4) as f32 / w as f32,
            h: d.saturating_sub(b + 4) as f32 / h as f32,
        };
        if !field.valid()
            || detections.iter().any(|r| {
                field.contains_center(r.rect)
                    && (numeric::is_known_unit(&r.text)
                        || numeric::parse_numeric_reading(&r.text)
                            .is_some_and(|p| p.has_unit_suffix)
                        || unresolved_unit(&r.text).is_some())
            })
        {
            continue;
        }
        let anchor = detections.iter().any(|r| {
            r.confidence >= 0.9
                && (normalize_tag(&r.text).is_some()
                    || matches!(
                        r.text.trim().to_ascii_uppercase().as_str(),
                        "OP LIMIT" | "OPLIMIT"
                    ))
                && r.rect.y < field.y
                && (field.y - r.rect.y) < shadow.rect.h * 5.
                && (r.rect.x + r.rect.w * 0.5 - field.x - field.w * 0.5).abs() * w as f32
                    <= shadow.rect.h * h as f32 * 6.
        });
        if !anchor {
            continue;
        }
        if output.iter().all(|p| p.rect.iou(field) <= 0.5) {
            output.push(Window {
                // The leading 1 can touch the bevel and be omitted by the
                // component localizer. Both OCR engines see the whole proved
                // unit-free field; their detected word supplies tight bounds.
                rect: field,
                unit: None,
                shadow: shadow.clone(),
            });
            if output.len() >= MAX_WINDOWS {
                return output;
            }
        }
    }
    output
}

fn agrees(line: &Detection, proof: &Detection, expected_unit: Option<&str>) -> bool {
    let (Some(a), Some(b)) = (
        field_reading(&line.text, expected_unit),
        field_reading(&proof.text, expected_unit),
    ) else {
        return false;
    };
    line.engine == Engine::LineRecognition
        && proof.engine == Engine::Paddle
        && line.confidence >= 0.9
        && proof.confidence >= 0.9
        && match expected_unit {
            Some(expected) => {
                a.unit_suffix
                    .as_deref()
                    .is_some_and(|u| u.eq_ignore_ascii_case(expected))
                    && b.unit_suffix
                        .as_deref()
                        .is_some_and(|u| u.eq_ignore_ascii_case(expected))
            }
            None => !a.has_unit_suffix && !b.has_unit_suffix,
        }
        && numeric::numbers_agree(&a, &b)
}

fn complete_primary_pair(
    rgb: &RgbImage,
    window: &Window,
    line: &Detection,
    detections: &[Detection],
) -> Option<[Detection; 2]> {
    let unit = window.unit.as_deref()?;
    let original = &window.shadow;
    if !detections
        .iter()
        .any(|d| d.engine == original.engine && d.rect == original.rect && d.text == original.text)
        || !agrees(line, original, Some(unit))
    {
        return None;
    }
    // Reuse a complete native detector reading, not a synthesized number/unit
    // pair or a clipped suffix. Every component localized in the field must
    // fit that original source box; a missing leading digit/sign requires a
    // new detector reading instead.
    let (a, b, c, d) = window.rect.to_pixel_rect(rgb.width(), rgb.height());
    let (l, t, r, bot) = original.rect.to_pixel_rect(rgb.width(), rgb.height());
    if a.saturating_add(3) < l
        || b.saturating_add(3) < t
        || c > r.saturating_add(3)
        || d > bot.saturating_add(3)
    {
        return None;
    }
    let parsed = field_reading(&original.text, Some(unit))?;
    if field_reading(&line.text, Some(unit))?.numeric_text != parsed.numeric_text {
        return None;
    }
    split_number_and_unit_geometry(original, rgb, &parsed)?;
    let text = format!("{} {}", parsed.numeric_text, parsed.unit_suffix.as_deref()?);
    let primary = Detection {
        text,
        rect: original.rect,
        char_boxes: vec![],
        ..original.clone()
    };
    let secondary = Detection {
        engine: Engine::LineRecognition,
        confidence: line.confidence,
        ..primary.clone()
    };
    Some([primary, secondary])
}

fn joined_patch_readings(
    detections: Vec<Detection>,
    unit: Option<&str>,
    (w, h): (u32, u32),
) -> Vec<Detection> {
    let Some(unit) = unit else {
        return detections;
    };
    let mut output = detections.clone();
    for number in detections
        .iter()
        .filter(|d| d.confidence >= 0.9 && numeric::is_standalone_numeric(&d.text))
    {
        for suffix in detections.iter().filter(|d| {
            d.confidence >= 0.9
                && d.text.trim() == unit
                && d.rect.x >= number.rect.x + number.rect.w * 0.9
                && (d.rect.x - number.rect.x - number.rect.w) * w as f32
                    <= number.rect.h.max(d.rect.h) * h as f32 * 1.5
                && (d.rect.y + d.rect.h * 0.5 - number.rect.y - number.rect.h * 0.5).abs()
                    <= number.rect.h.max(d.rect.h) * 0.35
        }) {
            let Some(rect) = union_boxes(&[number.rect, suffix.rect]) else {
                continue;
            };
            output.push(Detection {
                text: format!("{} {unit}", number.text.trim()),
                rect,
                char_boxes: vec![],
                confidence: number.confidence.min(suffix.confidence),
                engine: Engine::Paddle,
            });
            if output.len() >= detections.len() + MAX_WINDOWS {
                return output;
            }
        }
    }
    output
}

fn ambiguous_prefix<'a>(text: &'a str, unit: &str) -> Option<&'a str> {
    let text = text.trim();
    let start = text.len().checked_sub(unit.len())?;
    if !text.get(start..)?.eq_ignore_ascii_case(unit) {
        return None;
    }
    let prefix = text.get(..start)?.trim();
    (!prefix.is_empty()
        && prefix.chars().count() <= 8
        && prefix
            .chars()
            .all(|c| c.is_ascii_digit() || "OoIlSsBbZz.,+-−()[]'`".contains(c)))
    .then_some(prefix)
}

/// `OBar` is not rewritten to `0 Bar`. The literal unit must agree in the
/// existing detector and independent word recognizer, then two fresh OCRs
/// must actually recognize numeric ink in the isolated prefix before fusion.
fn recover_ambiguous_prefix(
    models: &Path,
    rgb: &RgbImage,
    window: &Window,
    word: &Detection,
    cancel: &AtomicBool,
) -> Result<Option<[Detection; 2]>> {
    let Some(unit) = window.unit.as_deref().filter(|u| numeric::is_known_unit(u)) else {
        return Ok(None);
    };
    let (Some(original), Some(recognized)) = (
        ambiguous_prefix(&window.shadow.text, unit),
        ambiguous_prefix(&word.text, unit),
    ) else {
        return Ok(None);
    };
    let glyph_count = recognized.chars().filter(|c| !c.is_whitespace()).count();
    if word.confidence < 0.9
        || original.chars().filter(|c| !c.is_whitespace()).count() != glyph_count
    {
        return Ok(None);
    }
    let Some((numeric_ink, unit_ink)) = crate::cv::ink::split_number_unit_by_ink_projection(
        rgb,
        window.rect,
        glyph_count,
        unit.chars().filter(|c| !c.is_whitespace()).count(),
    ) else {
        return Ok(None);
    };
    let (w, h) = rgb.dimensions();
    // If page OCR was weak, require the detector to re-read the literal
    // suffix in isolation. Neither the tag nor an O authorizes a zero.
    if window.shadow.confidence < 0.9 {
        if !matches!(original, "O" | "o")
            || window.shadow.confidence < 0.85
            || !matches!(recognized, "0" | "O" | "o")
        {
            return Ok(None);
        }
        let (l, t, r, b) = unit_ink.to_pixel_rect(w, h);
        let (patch, _) = prepare_clean_ocr_patch(
            rgb,
            (l as usize, t as usize, r - l, b - t),
            3,
            40,
            (540, 240),
        );
        if !paddle::page(models, &patch, &[], cancel)?
            .iter()
            .any(|p| p.confidence >= 0.9 && p.text.trim().eq_ignore_ascii_case(unit))
        {
            return Ok(None);
        }
    }
    let (a, b, c, d) = numeric_ink.to_pixel_rect(w, h);
    let pad = ((d - b) / 6).clamp(2, 12);
    let (left, top) = (a.saturating_sub(pad), b.saturating_sub(pad));
    let right = (c + pad).min((unit_ink.x * w as f32).floor() as u32);
    let bottom = (d + pad).min(h);
    if right <= left || bottom <= top {
        return Ok(None);
    }
    let (patch, transform) = prepare_clean_ocr_patch(
        rgb,
        (left as usize, top as usize, right - left, bottom - top),
        3,
        64,
        (480, 240),
    );
    let lines = paddle::lines_cancellable(models, &patch, &[BoxN::default()], cancel)?;
    let primary = paddle::page(models, &patch, &[], cancel)?;
    #[cfg(test)]
    if std::env::var_os("HMI_DEBUG_FIELD_READOUTS").is_some() {
        eprintln!(
            "AMBIGUOUS PREFIX {:?} lines {lines:?} primary {primary:?}",
            window.shadow.text
        );
    }
    for line in &lines {
        for proof in &primary {
            if !agrees(line, proof, None) {
                continue;
            }
            let parsed =
                numeric::parse_numeric_reading(&proof.text).expect("agreed numeric prefix");
            if parsed.is_nan
                || parsed
                    .numeric_text
                    .chars()
                    .filter(|c| !c.is_whitespace())
                    .count()
                    != glyph_count
            {
                continue;
            }
            let Some(mapped) = transform.map(proof.rect) else {
                continue;
            };
            if !overlaps(mapped, numeric_ink) {
                continue;
            }
            let Some(rect) = union_boxes(&[numeric_ink, unit_ink]) else {
                continue;
            };
            let text = format!("{} {unit}", parsed.numeric_text);
            let primary = Detection {
                text,
                rect,
                char_boxes: vec![],
                confidence: proof.confidence.min(window.shadow.confidence),
                engine: Engine::Paddle,
            };
            let secondary = Detection {
                confidence: line.confidence.min(word.confidence),
                engine: Engine::LineRecognition,
                ..primary.clone()
            };
            return Ok(Some([primary, secondary]));
        }
    }
    Ok(None)
}

/// Contextual units enter fusion only after a real field, two recognizers and
/// source ink prove them. Neither the generic unit vocabulary nor the parser
/// learns to turn a mode M or equipment suffix into an engineering reading.
pub(super) fn verified_context_readings(
    rgb: &RgbImage,
    detections: &[Detection],
    pills: &[(usize, usize, usize, usize)],
) -> Vec<(usize, ParsedNumeric)> {
    let mut output = Vec::new();
    if !detections.iter().any(|d| {
        d.confidence >= 0.85
            && ["m", "lp"]
                .iter()
                .any(|unit| field_reading(&d.text, Some(unit)).is_some())
    }) {
        return output;
    }
    for window in windows(rgb, detections, pills)
        .into_iter()
        .filter(|w| matches!(w.unit.as_deref(), Some("m" | "lp")))
    {
        let unit = window.unit.as_deref().expect("contextual unit window");
        let reading = detections
            .iter()
            .filter(|line| {
                line.engine == Engine::LineRecognition && window.rect.contains_center(line.rect)
            })
            .find_map(|line| {
                detections
                    .iter()
                    .filter(|proof| window.rect.contains_center(proof.rect))
                    .find_map(|proof| {
                        if !agrees(line, proof, Some(unit)) {
                            return None;
                        }
                        let parsed = field_reading(&proof.text, Some(unit))?;
                        split_number_and_unit_geometry(proof, rgb, &parsed)?;
                        Some(parsed)
                    })
            });
        let Some(reading) = reading else {
            continue;
        };
        for (index, det) in detections
            .iter()
            .enumerate()
            .filter(|(_, d)| d.confidence >= 0.85 && window.rect.contains_center(d.rect))
        {
            let Some(parsed) = field_reading(&det.text, Some(unit)) else {
                continue;
            };
            if numeric::numbers_agree(&reading, &parsed)
                && split_number_and_unit_geometry(det, rgb, &parsed).is_some()
                && !output.iter().any(|(previous, _)| *previous == index)
            {
                output.push((index, parsed));
            }
        }
    }
    output
}

pub(super) fn recover(
    models: &Path,
    rgb: &RgbImage,
    detections: &[Detection],
    pills: &[(usize, usize, usize, usize)],
    cancel: &AtomicBool,
) -> Result<Recovered> {
    check_cancel(cancel)?;
    let windows = windows(rgb, detections, pills);
    #[cfg(test)]
    if let Some(folder) = std::env::var_os("HMI_TEST_READOUT_CAPTURE") {
        let folder = PathBuf::from(folder);
        std::fs::create_dir_all(&folder)?;
        let inputs: Vec<_> = detections
            .iter()
            .map(|d| {
                serde_json::json!({
                    "text": d.text,
                    "rect": d.rect,
                    "char_boxes": d.char_boxes,
                    "confidence": d.confidence,
                    "engine": format!("{:?}", d.engine),
                })
            })
            .collect();
        std::fs::write(
            folder.join("raw-detections-local.json"),
            serde_json::to_vec_pretty(&inputs)?,
        )?;
        let agenda: Vec<_> = windows
            .iter()
            .map(|w| {
                serde_json::json!({
                    "rect": w.rect,
                    "unit": w.unit,
                    "shadow": w.shadow.text,
                    "engine": format!("{:?}", w.shadow.engine),
                })
            })
            .collect();
        std::fs::write(
            folder.join("readout-agenda.json"),
            serde_json::to_vec_pretty(&agenda)?,
        )?;
    }
    #[cfg(test)]
    if std::env::var_os("HMI_DEBUG_FIELD_READOUTS").is_some() {
        for window in &windows {
            eprintln!(
                "READOUT WINDOW {:?} {:?} shadow {}",
                window.rect, window.unit, window.shadow.text
            );
        }
    }
    if windows.is_empty() {
        return Ok(Recovered::default());
    }
    let rectangles: Vec<_> = windows.iter().map(|window| window.rect).collect();
    let lines = paddle::lines_cancellable(models, rgb, &rectangles, cancel)?;
    #[cfg(test)]
    if std::env::var_os("HMI_DEBUG_FIELD_READOUTS").is_some() {
        for line in &lines {
            eprintln!(
                "READOUT LINE {} {} {:?}",
                line.text, line.confidence, line.rect
            );
        }
    }
    let mut output = Recovered::default();
    for window in windows {
        check_cancel(cancel)?;
        let Some(line) = lines.iter().find(|line| {
            line.confidence >= 0.9
                && window.rect.contains_center(line.rect)
                && (field_reading(&line.text, window.unit.as_deref()).is_some_and(|p| match window
                    .unit
                    .as_deref()
                {
                    Some(expected) => p
                        .unit_suffix
                        .as_deref()
                        .is_some_and(|u| u.eq_ignore_ascii_case(expected)),
                    None => !p.has_unit_suffix,
                }) || window.unit.as_deref().is_some_and(|unit| {
                    numeric::is_known_unit(unit) && ambiguous_prefix(&line.text, unit).is_some()
                }))
        }) else {
            continue;
        };
        if field_reading(&line.text, window.unit.as_deref()).is_none() {
            if let Some(proofs) = recover_ambiguous_prefix(models, rgb, &window, line, cancel)? {
                output.shadows.extend(
                    detections
                        .iter()
                        .filter(|d| {
                            d.text.trim() == window.shadow.text.trim()
                                && window.rect.contains_center(d.rect)
                                && overlaps(d.rect, window.rect)
                        })
                        .cloned(),
                );
                output.shadows.push(window.shadow);
                output.proofs.extend(proofs);
            }
            continue;
        }
        if let Some(pair) = complete_primary_pair(rgb, &window, line, detections) {
            output.retire_field_hints(&window, detections);
            output.shadows.push(window.shadow);
            output.proofs.extend(pair);
            continue;
        }
        // A stage call counts an actual local detector retry, not each full
        // page or each already-confirmed value. Windows are deduplicated above.
        let _timing = timing::stage("field_readout_recovery");
        let (a, b, c, d) = window.rect.to_pixel_rect(rgb.width(), rgb.height());
        let scales: &[u32] = if d - b < 64 { &[3, 1] } else { &[1] };
        let mut complete = false;
        for &scale in scales {
            check_cancel(cancel)?;
            let (patch, transform) = prepare_clean_ocr_patch(
                rgb,
                (a as usize, b as usize, c - a, d - b),
                scale,
                // Detection expands its polygon beyond the glyphs. Keep quiet
                // padding for that expansion before mapping back to source ink.
                64,
                (896, 360),
            );
            let primary = paddle::page(models, &patch, &[], cancel)?;
            for mut proof in
                joined_patch_readings(primary, window.unit.as_deref(), patch.dimensions())
            {
                #[cfg(test)]
                if std::env::var_os("HMI_DEBUG_FIELD_READOUTS").is_some() {
                    eprintln!(
                        "READOUT PAGE {} {} {:?}",
                        proof.text, proof.confidence, proof.rect
                    );
                }
                if !agrees(line, &proof, window.unit.as_deref()) {
                    continue;
                }
                let Some(mapped) = transform.map(proof.rect) else {
                    continue;
                };
                if !window.rect.contains_center(mapped) || !overlaps(line.rect, mapped) {
                    continue;
                }
                proof.rect = if window.unit.is_none() {
                    mapped
                } else {
                    window.rect
                };
                proof.char_boxes.clear();
                let parsed =
                    field_reading(&proof.text, window.unit.as_deref()).expect("agreed reading");
                let number = if parsed.has_unit_suffix {
                    let Some((number, _)) = split_number_and_unit_geometry(&proof, rgb, &parsed)
                    else {
                        continue;
                    };
                    number
                } else {
                    proof.rect
                };
                let mut line = line.clone();
                line.rect = proof.rect;
                line.char_boxes.clear();
                if matches!(parsed.unit_suffix.as_deref(), Some("A" | "V" | "m" | "lp")) {
                    proof.text = format!(
                        "{} {}",
                        parsed.numeric_text,
                        parsed.unit_suffix.as_deref().unwrap()
                    );
                    line.text = proof.text.clone();
                }
                output.shadows.push(window.shadow.clone());
                output.shadows.extend(
                    detections
                        .iter()
                        .filter(|det| {
                            det.text == window.shadow.text
                                && window.rect.contains_center(det.rect)
                                && overlaps(det.rect, window.rect)
                        })
                        .cloned(),
                );
                // The complete, freshly re-read field can correct a prior
                // clipped sign or suffix. Retire only compound numeric hints
                // on this same physical row, never the adjacent unit or tag.
                output.retire_field_hints(&window, detections);
                // Retire only automatic numeric fragments enclosed by the newly
                // agreed numeric ink; adjacent readings and engineering units stay.
                output.shadows.extend(
                    detections
                        .iter()
                        .filter(|det| {
                            numeric::is_standalone_numeric(&det.text)
                                && number.contains_center(det.rect)
                                && det.rect.x >= number.x - number.h * 0.15
                                && det.rect.x + det.rect.w <= number.x + number.w + number.h * 0.15
                                && det.rect.y >= number.y - number.h * 0.25
                                && det.rect.y + det.rect.h <= number.y + number.h * 1.25
                        })
                        .cloned(),
                );
                output.proofs.extend([proof, line]);
                complete = true;
                break;
            }
            if complete {
                break;
            }
        }
    }
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "Requires an explicitly supplied local session and expected OCR readings"]
    fn local_numeric_field_recovery() {
        let root = PathBuf::from(std::env::var_os("HMI_TEST_READOUT_REVIEW").unwrap());
        let session: crate::session::Session =
            serde_json::from_slice(&std::fs::read(root.join("review-session.pivision")).unwrap())
                .unwrap();
        let expected: Vec<String> =
            serde_json::from_slice(&std::fs::read(root.join("expected-readings.json")).unwrap())
                .unwrap();
        let page = &session.pages[0];
        let native = crate::ingest::load_native(&page.source).unwrap();
        let image = crate::image_geometry::crop(&native, page.crop).to_rgb8();
        let mut detections: Vec<_> = page
            .regions
            .iter()
            .map(|r| Detection {
                text: r.text.clone(),
                rect: r.rect.local(page.crop),
                char_boxes: vec![],
                confidence: r.confidence.unwrap_or(0.),
                engine: Engine::Paddle,
            })
            .collect();
        let raw = root.join("raw-detections-local.json");
        if raw.is_file() {
            let inputs: Vec<serde_json::Value> =
                serde_json::from_slice(&std::fs::read(raw).unwrap()).unwrap();
            detections = inputs
                .into_iter()
                .map(|d| Detection {
                    text: d["text"].as_str().unwrap().to_owned(),
                    rect: serde_json::from_value(d["rect"].clone()).unwrap(),
                    char_boxes: serde_json::from_value(d["char_boxes"].clone()).unwrap(),
                    confidence: d["confidence"].as_f64().unwrap() as f32,
                    engine: match d["engine"].as_str().unwrap() {
                        "Paddle" => Engine::Paddle,
                        "LineRecognition" => Engine::LineRecognition,
                        "PdfNative" => Engine::PdfNative,
                        engine => panic!("Unexpected source OCR engine {engine}"),
                    },
                })
                .collect();
        }
        if std::env::var_os("HMI_TEST_READOUT_AGENDA_ONLY").is_some() {
            let expected: Vec<String> =
                serde_json::from_slice(&std::fs::read(root.join("expected-agenda.json")).unwrap())
                    .unwrap();
            let agenda = windows(&image, &detections, &detect_indicator_pill_boxes(&image));
            for window in &agenda {
                eprintln!(
                    "RAW AGENDA {:?} {:?} {:?} engine {:?} chars {}",
                    window.shadow.text,
                    window.unit,
                    window.rect,
                    window.shadow.engine,
                    window.shadow.char_boxes.len()
                );
            }
            for text in expected {
                assert!(
                    agenda.iter().any(|w| w.shadow.text == text),
                    "Missing raw agenda {text}"
                );
            }
            return;
        }
        let results = recover(
            &models_dir().unwrap(),
            &image,
            &detections,
            &detect_indicator_pill_boxes(&image),
            &AtomicBool::new(false),
        )
        .unwrap();
        let texts: Vec<_> = results.proofs.iter().map(|p| p.text.clone()).collect();
        eprintln!("Recovered readings: {texts:?}");
        let proof_regions: Vec<_> = results
            .proofs
            .iter()
            .filter(|d| d.engine == Engine::Paddle)
            .cloned()
            .collect();
        results.apply(&mut detections);
        let fused =
            fuse_detections_with_verifier(detections, &image, &detect_indicator_pill_boxes(&image));
        for proof in proof_regions {
            let unit = candidate_unit(&proof.text);
            let parsed = field_reading(&proof.text, unit.as_deref()).unwrap();
            assert!(
                fused.iter().any(|r| {
                    r.kind == Kind::Value
                        && r.text == parsed.numeric_text
                        && r.numeric_only
                        && r.independently_confirmed
                        && r.remove
                        && proof.rect.contains_center(r.rect)
                }),
                "Recovered reading must survive complete fusion as a confirmed removable value: {} {:?}",
                proof.text,
                proof.rect
            );
            if let Some(unit) = parsed.unit_suffix {
                assert!(fused.iter().any(|r| {
                    r.kind == Kind::Unit
                        && r.text == unit
                        && !r.remove
                        && proof.rect.contains_center(r.rect)
                }));
            }
        }
        for text in expected {
            assert!(texts.contains(&text), "Missing verified field {text}");
        }
    }

    fn detection(text: &str, engine: Engine) -> Detection {
        Detection {
            text: text.into(),
            rect: BoxN {
                x: 0.2,
                y: 0.3,
                w: 0.2,
                h: 0.1,
            },
            char_boxes: vec![],
            confidence: 0.99,
            engine,
        }
    }

    #[test]
    fn complete_bare_field_is_retried_when_a_numeric_detection_loses_its_first_digit() {
        let mut rgb = RgbImage::from_pixel(300, 220, image::Rgb([192; 3]));
        for y in 100..150 {
            for x in 60..210 {
                rgb.put_pixel(x, y, image::Rgb([221; 3]));
            }
        }
        let font = ab_glyph::FontRef::try_from_slice(include_bytes!(
            "../../runtime/models/NotoSans-Regular.ttf"
        ))
        .unwrap();
        imageproc::drawing::draw_text_mut(
            &mut rgb,
            image::Rgb([0; 3]),
            82,
            108,
            28.,
            &font,
            "10.0",
        );
        let mut reading = detection("0.0", Engine::Paddle);
        reading.rect = BoxN {
            x: 98. / 300.,
            y: 108. / 220.,
            w: 38. / 300.,
            h: 28. / 220.,
        };
        let mut anchor = detection("OP LIMIT", Engine::Paddle);
        anchor.rect = BoxN {
            x: 80. / 300.,
            y: 70. / 220.,
            w: 80. / 300.,
            h: 20. / 220.,
        };
        let mut ds = vec![reading, anchor];
        let agenda = windows(&rgb, &ds, &[(60, 100, 210, 150)]);
        assert_eq!(agenda.len(), 1);
        assert!(agenda[0].unit.is_none());
        let mut unit = detection("bar", Engine::Paddle);
        unit.rect = BoxN {
            x: 165. / 300.,
            y: 108. / 220.,
            w: 30. / 300.,
            h: 28. / 220.,
        };
        ds.push(unit);
        assert!(windows(&rgb, &ds, &[(60, 100, 210, 150)]).is_empty());
    }

    #[test]
    fn unresolved_readout_schedules_ambiguity_without_changing_the_strict_parser() {
        for text in [
            ") m3/hr", "'0 m3/hr", "O Barg", "OMMSCF", "OMMSCFH", "I m3/hr", "Sbar", "O%",
        ] {
            assert!(numeric::parse_numeric_reading(text).is_none());
            assert!(unresolved_unit(text).is_some(), "{text}");
        }
        for text in [
            "0 m3/hr",
            "TOTAL m3/hr",
            "M m3/hr",
            "L h",
            "PSD Barg",
            "() prose",
        ] {
            assert!(unresolved_unit(text).is_none(), "{text}");
        }
    }

    #[test]
    fn secondary_percent_with_only_a_primary_unit_requires_two_fresh_ocr_proofs() {
        for (text, number_text) in [("0%", "0"), ("-0%", "-0")] {
            let mut rgb = RgbImage::from_pixel(800, 1400, image::Rgb([192; 3]));
            for y in 110..172 {
                for x in 100..350 {
                    let rim = x == 100 || x == 349 || y == 110 || y == 171;
                    rgb.put_pixel(x, y, image::Rgb([if rim { 128 } else { 221 }; 3]));
                }
            }
            for y in 80..220 {
                rgb.put_pixel(140, y, image::Rgb([64; 3]));
            }
            let font = ab_glyph::FontRef::try_from_slice(include_bytes!(
                "../../runtime/models/NotoSans-Regular.ttf"
            ))
            .unwrap();
            imageproc::drawing::draw_text_mut(
                &mut rgb,
                image::Rgb([20; 3]),
                180,
                121,
                38.,
                &font,
                text,
            );
            // The two rendered words have different widths. A detector box
            // padded to the width of -0% would put the center of plain 0%
            // beyond its actual ink, which the localizer correctly rejects.
            let ink: Vec<_> = (121..163)
                .flat_map(|y| (180..320).map(move |x| (x, y)))
                .filter(|&(x, y)| crate::pixel_ops::luma(rgb.get_pixel(x, y).0) < 128)
                .collect();
            let left = ink.iter().map(|&(x, _)| x).min().unwrap();
            let right = ink.iter().map(|&(x, _)| x).max().unwrap() + 1;
            let mut hint = detection(text, Engine::LineRecognition);
            hint.rect = BoxN {
                x: left.saturating_sub(2) as f32 / 800.,
                y: 121. / 1400.,
                w: (right - left + 4) as f32 / 800.,
                h: 42. / 1400.,
            };
            hint.confidence = 0.99638;
            let (number_bounds, engineering) = split_number_and_unit_geometry(
                &hint,
                &rgb,
                &numeric::parse_numeric_reading(&hint.text).unwrap(),
            )
            .unwrap();
            let mut unit = detection("%", Engine::Paddle);
            unit.rect = engineering;
            unit.confidence = 0.99926;
            let mut tag = detection("LI-4714-17", Engine::Paddle);
            tag.rect = BoxN {
                x: 175. / 800.,
                y: 72. / 1400.,
                w: 155. / 800.,
                h: 27. / 1400.,
            };
            let original = vec![tag.clone(), unit.clone(), hint.clone()];
            let pills = vec![(100, 110, 350, 172)];
            let before = fuse_detections_with_verifier(original.clone(), &rgb, &pills);
            assert!(before.iter().any(|r| {
                r.kind == Kind::Value
                    && r.text == number_text
                    && !r.independently_confirmed
                    && !r.remove
            }));
            let agenda = windows(&rgb, &original, &pills);
            assert_eq!(agenda.len(), 1);
            assert_eq!(agenda[0].shadow.engine, Engine::LineRecognition);
            let (a, b, c, d) = agenda[0].rect.to_pixel_rect(800, 1400);
            assert!(
                ink.iter().all(|&(x, y)| a <= x && x < c && b <= y && y < d),
                "All real {text} glyphs, including its sign, must reach both OCR paths"
            );
            let mut bare_hint = hint.clone();
            bare_hint.text = number_text.into();
            bare_hint.rect = number_bounds;
            let separate = vec![tag.clone(), unit.clone(), bare_hint.clone()];
            let separate_agenda = windows(&rgb, &separate, &pills);
            assert_eq!(separate_agenda.len(), 1);
            assert!(
                complete_primary_pair(&rgb, &separate_agenda[0], &bare_hint, &separate).is_none()
            );
            assert!(
                complete_primary_pair(&rgb, &agenda[0], &hint, &original).is_none(),
                "A secondary hint cannot be reused as the independent detector"
            );
            assert!(windows(&rgb, &[tag.clone(), hint.clone()], &pills).is_empty());
            assert!(windows(&rgb, &[unit.clone(), hint.clone()], &pills).is_empty());
            let mut wrong_unit = unit.clone();
            wrong_unit.text = "Bar".into();
            assert!(windows(&rgb, &[tag.clone(), wrong_unit, hint.clone()], &pills).is_empty());
            let mut distant_unit = unit.clone();
            distant_unit.rect.x += 0.3;
            assert!(windows(&rgb, &[tag.clone(), distant_unit, hint.clone()], &pills).is_empty());
            let mut weak = hint.clone();
            weak.confidence = 0.89;
            assert!(windows(&rgb, &[tag.clone(), unit.clone(), weak], &pills).is_empty());
            let mut letter = hint.clone();
            letter.text = "O%".into();
            assert!(windows(&rgb, &[tag.clone(), unit.clone(), letter], &pills).is_empty());
            assert!(windows(
                &RgbImage::from_pixel(800, 1400, image::Rgb([192; 3])),
                &original,
                &[],
            )
            .is_empty());
            let mut primary = detection(&format!("{number_text} %"), Engine::Paddle);
            primary.rect = agenda[0].rect;
            primary.confidence = 0.9351;
            let secondary = Detection {
                engine: Engine::LineRecognition,
                confidence: 0.93791,
                ..primary.clone()
            };
            assert!(agrees(&secondary, &primary, Some("%")));
            let mut detections = original;
            Recovered {
                proofs: vec![primary, secondary],
                shadows: vec![hint],
            }
            .apply(&mut detections);
            let regions = fuse_detections_with_verifier(detections, &rgb, &pills);
            let value = regions
                .iter()
                .find(|r| r.kind == Kind::Value && r.text == number_text)
                .unwrap();
            assert!(value.independently_confirmed && value.remove && value.numeric_only);
            assert!(regions.iter().any(|r| {
                r.kind == Kind::Unit && r.text == "%" && !r.remove && r.independently_confirmed
            }));
            let mut page = Page::new(
                0,
                "Secondary percentage".into(),
                crate::model::Source::Image("unused.png".into()),
            );
            page.regions = regions;
            page.apply_operational_policy();
            let cleaned = processing::clean(
                &DynamicImage::ImageRgb8(rgb.clone()),
                &page,
                &crate::model::Settings {
                    deskew: false,
                    trim_system_chrome: false,
                    ..Default::default()
                },
            );
            let (a, b, c, d) = engineering.to_pixel_rect(800, 1400);
            for y in b..d {
                for x in a..c {
                    assert_eq!(cleaned.get_pixel(x, y), rgb.get_pixel(x, y), "Literal %");
                }
            }
            for x in 100..350 {
                for y in [110, 171] {
                    assert_eq!(cleaned.get_pixel(x, y), rgb.get_pixel(x, y), "Field frame");
                }
            }
            for y in 80..220 {
                assert_eq!(
                    cleaned.get_pixel(140, y),
                    rgb.get_pixel(140, y),
                    "Crossing signal"
                );
            }
            let value = page.regions.iter().find(|r| r.kind == Kind::Value).unwrap();
            let (a, b, c, d) = value.effective_numeric_rect().to_pixel_rect(800, 1400);
            let source_ink = (b..d)
                .flat_map(|y| (a..c).map(move |x| (x, y)))
                .filter(|&(x, y)| crate::pixel_ops::luma(rgb.get_pixel(x, y).0) < 128)
                .count();
            let remaining = (b..d)
                .flat_map(|y| (a..c).map(move |x| (x, y)))
                .filter(|&(x, y)| crate::pixel_ops::luma(cleaned.get_pixel(x, y).0) < 128)
                .count();
            assert!(source_ink > 50 && remaining * 20 < source_ink);
        }
    }

    #[test]
    fn signed_percent_with_a_separate_mode_uses_real_character_boxes_as_its_search_anchor() {
        // These engines, confidence values and four CTC boxes come from the
        // pre-fusion native174 capture, not from fused Regions reconstructed
        // as Paddle. Translate its6124x3398 analysis canvas into this bounded
        // synthetic raster without changing any distances or glyph heights.
        let local = |x: f32, y: f32, w: f32, h: f32| BoxN {
            x: (x * 6124. - 1600.) / 800.,
            y: (y * 3398. - 2600.) / 1400.,
            w: w * 6124. / 800.,
            h: h * 3398. / 1400.,
        };
        let mut source = RgbImage::from_pixel(800, 1400, image::Rgb([192; 3]));
        for y in 690..765 {
            for x in 50..445 {
                let rim = x == 50 || x == 444 || y == 690 || y == 764;
                source.put_pixel(x, y, image::Rgb([if rim { 128 } else { 221 }; 3]));
            }
        }
        for y in 670..800 {
            source.put_pixel(90, y, image::Rgb([64; 3]));
        }
        let font = ab_glyph::FontRef::try_from_slice(include_bytes!(
            "../../runtime/models/NotoSans-Regular.ttf"
        ))
        .unwrap();
        // These black-ink bounds were measured independently in the native
        // PDFium source: '-'[2165,4073,2178,4076], '0'[2181,4049,2204,4086],
        // '%'[2218,4056,2248,4086], 'A'[2394,4053,2417,4082]. Rendering the whole
        // word at an arbitrary font size had moved % away from its real
        // primary box. Use synthetic glyph shapes at those measured bounds;
        // no private source bitmap is embedded in the test.
        let stamp = |source: &mut RgbImage, text: &str, target: (u32, u32, u32, u32)| {
            let mut glyph = RgbImage::from_pixel(160, 160, image::Rgb([221; 3]));
            imageproc::drawing::draw_text_mut(
                &mut glyph,
                image::Rgb([20; 3]),
                20,
                20,
                96.,
                &font,
                text,
            );
            let ink: Vec<_> = glyph
                .enumerate_pixels()
                .filter(|(_, _, p)| crate::pixel_ops::luma(p.0) < 128)
                .map(|(x, y, _)| (x, y))
                .collect();
            let a = ink.iter().map(|&(x, _)| x).min().unwrap();
            let b = ink.iter().map(|&(_, y)| y).min().unwrap();
            let c = ink.iter().map(|&(x, _)| x).max().unwrap() + 1;
            let d = ink.iter().map(|&(_, y)| y).max().unwrap() + 1;
            let glyph = image::imageops::crop_imm(&glyph, a, b, c - a, d - b).to_image();
            let glyph = image::imageops::resize(
                &glyph,
                target.2 - target.0,
                target.3 - target.1,
                image::imageops::FilterType::Lanczos3,
            );
            for (x, y, p) in glyph.enumerate_pixels() {
                source.put_pixel(target.0 + x, target.1 + y, *p);
            }
        };
        stamp(&mut source, "-", (106, 732, 119, 735));
        stamp(&mut source, "0", (122, 708, 145, 745));
        stamp(&mut source, "%", (159, 715, 189, 745));
        stamp(&mut source, "A", (335, 712, 358, 741));
        let mut tag = detection("LIC-2132-07", Engine::Paddle);
        tag.confidence = 0.99997115;
        tag.rect = local(0.294_742, 0.9526192, 0.036903985, 0.01147734);
        let mut unit = detection("%", Engine::Paddle);
        unit.confidence = 0.9993685;
        unit.rect = local(0.28625083, 0.97410244, 0.0062050945, 0.010888758);
        unit.char_boxes = vec![unit.rect];
        let mut command = detection("A", Engine::Paddle);
        command.confidence = 0.9942934;
        command.rect = local(0.31450033, 0.97292525, 0.006694971, 0.012065921);
        command.char_boxes = vec![command.rect];
        let mut command_line = detection("A", Engine::LineRecognition);
        command_line.confidence = 0.9983847;
        command_line.rect = local(0.3153168, 0.9743967, 0.0052253427, 0.009123014);
        let mut hint = detection("-0%A", Engine::LineRecognition);
        hint.confidence = 0.9949696;
        hint.rect = local(0.2796009, 0.9711595, 0.039674312, 0.016480267);
        hint.char_boxes = [0.2796009, 0.28265277, 0.2887565, 0.31774926]
            .into_iter()
            .map(|x| local(x, 0.9711595, 0.0015259353, 0.016480282))
            .collect();
        let original = vec![
            tag,
            unit.clone(),
            command.clone(),
            command_line,
            hint.clone(),
        ];
        let prefix = proven_compound_readout_prefix(&source, &hint, &original).unwrap();
        assert_eq!(prefix.text, "-0 %");
        assert_eq!(prefix.engine, Engine::LineRecognition);
        assert_eq!(prefix.char_boxes.len(), 3);
        assert_eq!(hint.char_boxes.len(), 4);
        assert!(prefix.rect.x + prefix.rect.w < command.rect.x);
        assert!(
            hint.rect.x + hint.rect.w * 0.5 > prefix.rect.x + prefix.rect.w,
            "The original compound center is in the gap, reproducing the real missing agenda"
        );
        let pills = [(50, 690, 445, 765)];
        let agenda = windows(&source, &original, &pills);
        assert_eq!(agenda.len(), 1);
        assert_eq!(agenda[0].shadow.text, "-0%A");
        assert_eq!(agenda[0].shadow.rect, hint.rect);
        assert_eq!(agenda[0].shadow.char_boxes.len(), 4);
        assert!(agenda[0].rect.x + agenda[0].rect.w < command.rect.x);
        assert!(complete_primary_pair(&source, &agenda[0], &hint, &original).is_none());
        for remove in ["primary command", "primary unit", "character boxes"] {
            let mut guarded = original.clone();
            match remove {
                "primary command" => {
                    guarded.retain(|d| d.text != "A" || d.engine == Engine::LineRecognition)
                }
                "primary unit" => guarded.retain(|d| d.text != "%"),
                _ => guarded.last_mut().unwrap().char_boxes.clear(),
            }
            let candidate = guarded.iter().find(|d| d.text == "-0%A").unwrap();
            assert!(
                proven_compound_readout_prefix(&source, candidate, &guarded).is_none(),
                "Missing {remove} must not invent a prefix boundary"
            );
        }
        let mut arbitrary = original.clone();
        arbitrary.last_mut().unwrap().text = "-0%Z".into();
        assert!(
            proven_compound_readout_prefix(&source, arbitrary.last().unwrap(), &arbitrary)
                .is_none()
        );
        let mut fresh_primary = detection("-0 %", Engine::Paddle);
        fresh_primary.rect = agenda[0].rect;
        fresh_primary.confidence = 0.99;
        let fresh_line = Detection {
            engine: Engine::LineRecognition,
            confidence: 0.98,
            ..fresh_primary.clone()
        };
        assert!(agrees(&fresh_line, &fresh_primary, Some("%")));
        let mut detections = original;
        Recovered {
            proofs: vec![fresh_primary, fresh_line],
            shadows: vec![hint],
        }
        .apply(&mut detections);
        assert_eq!(detections.iter().filter(|d| d.text == "A").count(), 2);
        assert!(detections.iter().any(|d| {
            d.text == command.text && d.engine == command.engine && d.rect == command.rect
        }));
        assert!(detections.iter().all(|d| d.text != "-0%A"));
        let regions = fuse_detections_with_verifier(detections, &source, &pills);
        assert!(regions.iter().any(|r| {
            r.kind == Kind::Value && r.text == "-0" && r.independently_confirmed && r.remove
        }));
        assert!(regions
            .iter()
            .any(|r| r.kind == Kind::Unit && r.text == "%" && !r.remove));
        assert!(regions.iter().any(|r| r.text == "A"));
        let mut page = Page::new(
            0,
            "Signed compound and independent command".into(),
            crate::model::Source::Image("unused.png".into()),
        );
        page.regions = regions;
        // The command has its own policy. An explicit Keep must remain exact
        // while this test exercises only the newly confirmed numeric removal.
        for region in page.regions.iter_mut().filter(|r| r.text == "A") {
            region.review_choice = Some(crate::model::ReviewChoice::Keep);
            region.remove = false;
            region.removal_requested = false;
        }
        page.apply_operational_policy();
        let cleaned = processing::clean(
            &DynamicImage::ImageRgb8(source.clone()),
            &page,
            &crate::model::Settings {
                deskew: false,
                trim_system_chrome: false,
                ..Default::default()
            },
        );
        for rect in [unit.rect, command.rect] {
            let (a, b, c, d) = rect.to_pixel_rect(800, 1400);
            for y in b..d {
                for x in a..c {
                    assert_eq!(cleaned.get_pixel(x, y), source.get_pixel(x, y), "Kept %/A");
                }
            }
        }
        for y in 670..800 {
            assert_eq!(cleaned.get_pixel(90, y), source.get_pixel(90, y), "Signal");
        }
        let value = page.regions.iter().find(|r| r.kind == Kind::Value).unwrap();
        let (a, b, c, d) = value.effective_numeric_rect().to_pixel_rect(800, 1400);
        let remaining = (b..d)
            .flat_map(|y| (a..c).map(move |x| (x, y)))
            .filter(|&(x, y)| crate::pixel_ops::luma(cleaned.get_pixel(x, y).0) < 128)
            .count();
        assert_eq!(
            remaining, 0,
            "The complete signed numeric prefix is removed"
        );
    }

    #[test]
    fn a_secondary_only_decimal_in_a_real_unitless_field_schedules_fresh_verification() {
        let mut rgb = RgbImage::from_pixel(800, 1400, image::Rgb([192; 3]));
        for y in 600..666 {
            for x in 100..350 {
                let rim = x == 100 || x == 349 || y == 600 || y == 665;
                rgb.put_pixel(x, y, image::Rgb([if rim { 128 } else { 221 }; 3]));
            }
        }
        let font = ab_glyph::FontRef::try_from_slice(include_bytes!(
            "../../runtime/models/NotoSans-Regular.ttf"
        ))
        .unwrap();
        imageproc::drawing::draw_text_mut(
            &mut rgb,
            image::Rgb([20; 3]),
            260,
            610,
            38.,
            &font,
            "0.0",
        );
        let mut hint = detection("0.0", Engine::LineRecognition);
        hint.rect = BoxN {
            x: 260. / 800.,
            y: 610. / 1400.,
            w: 65. / 800.,
            h: 42. / 1400.,
        };
        hint.confidence = 0.99939;
        let mut tag = detection("PI-5256-21", Engine::Paddle);
        tag.rect = BoxN {
            x: 170. / 800.,
            y: 550. / 1400.,
            w: 155. / 800.,
            h: 27. / 1400.,
        };
        let original = vec![tag.clone(), hint.clone()];
        let pills = vec![(100, 600, 350, 666)];
        let agenda = windows(&rgb, &original, &pills);
        assert_eq!(agenda.len(), 1);
        assert!(agenda[0].unit.is_none());
        assert!(complete_primary_pair(&rgb, &agenda[0], &hint, &original).is_none());
        assert!(windows(&rgb, std::slice::from_ref(&hint), &pills).is_empty());
        let mut weak = hint.clone();
        weak.confidence = 0.89;
        assert!(windows(&rgb, &[tag.clone(), weak], &pills).is_empty());
        let mut prose = hint.clone();
        prose.text = "REV 0.0".into();
        assert!(windows(&rgb, &[tag.clone(), prose], &pills).is_empty());
        assert!(windows(
            &RgbImage::from_pixel(800, 1400, image::Rgb([192; 3])),
            &original,
            &[],
        )
        .is_empty());
        let mut literal_unit = detection("Bar", Engine::Paddle);
        literal_unit.rect = BoxN {
            x: 120. / 800.,
            y: 610. / 1400.,
            w: 50. / 800.,
            h: 30. / 1400.,
        };
        assert!(windows(&rgb, &[tag.clone(), hint.clone(), literal_unit], &pills).is_empty());
        let mut primary = hint.clone();
        primary.engine = Engine::Paddle;
        primary.confidence = 0.99;
        let secondary = Detection {
            engine: Engine::LineRecognition,
            confidence: 0.98,
            ..primary.clone()
        };
        assert!(agrees(&secondary, &primary, None));
        let mut detections = original;
        Recovered {
            proofs: vec![primary, secondary],
            shadows: vec![hint],
        }
        .apply(&mut detections);
        let regions = fuse_detections_with_verifier(detections, &rgb, &pills);
        let value = regions.iter().find(|r| r.kind == Kind::Value).unwrap();
        assert_eq!(value.text, "0.0");
        assert!(value.numeric_only && value.independently_confirmed && value.remove);
        assert!(
            regions.iter().all(|r| r.kind != Kind::Unit),
            "No invented unit"
        );
    }

    #[test]
    fn secondary_flow_compound_requires_the_primary_literal_unit_and_fresh_agreement() {
        let mut rgb = RgbImage::from_pixel(800, 1400, image::Rgb([192; 3]));
        for y in 600..666 {
            for x in 100..500 {
                let rim = x == 100 || x == 499 || y == 600 || y == 665;
                rgb.put_pixel(x, y, image::Rgb([if rim { 128 } else { 221 }; 3]));
            }
        }
        let font = ab_glyph::FontRef::try_from_slice(include_bytes!(
            "../../runtime/models/NotoSans-Regular.ttf"
        ))
        .unwrap();
        imageproc::drawing::draw_text_mut(
            &mut rgb,
            image::Rgb([20; 3]),
            220,
            610,
            38.,
            &font,
            "1.22 m3/hr",
        );
        let mut hint = detection("1.22 m3/hr", Engine::LineRecognition);
        hint.rect = BoxN {
            x: 220. / 800.,
            y: 610. / 1400.,
            w: 210. / 800.,
            h: 42. / 1400.,
        };
        hint.confidence = 0.94045;
        let parsed = numeric::parse_numeric_reading(&hint.text).unwrap();
        let (_, engineering) = split_number_and_unit_geometry(&hint, &rgb, &parsed).unwrap();
        let mut unit = detection("m3/hr", Engine::Paddle);
        unit.rect = engineering;
        unit.confidence = 0.97327;
        let mut tag = detection("FI-2213-11B", Engine::Paddle);
        tag.rect = BoxN {
            x: 230. / 800.,
            y: 550. / 1400.,
            w: 180. / 800.,
            h: 27. / 1400.,
        };
        let inputs = vec![tag.clone(), unit.clone(), hint.clone()];
        let pills = vec![(100, 600, 500, 666)];
        assert!(secondary_unit_hint(&rgb, &hint, &inputs));
        let agenda = windows(&rgb, &inputs, &pills);
        assert_eq!(agenda.len(), 1);
        assert_eq!(agenda[0].unit.as_deref(), Some("m3/hr"));
        assert!(complete_primary_pair(&rgb, &agenda[0], &hint, &inputs).is_none());
        for wrong in ["Bar", "M", "%"] {
            let mut other = unit.clone();
            other.text = wrong.into();
            assert!(windows(&rgb, &[tag.clone(), other, hint.clone()], &pills).is_empty());
        }
        let mut secondary_unit = unit.clone();
        secondary_unit.engine = Engine::LineRecognition;
        assert!(windows(&rgb, &[tag.clone(), secondary_unit, hint.clone()], &pills).is_empty());
        for wrong in ["RATE 1.22 m3/hr", "1.22 M", "NaN m3/hr"] {
            let mut other = hint.clone();
            other.text = wrong.into();
            assert!(windows(&rgb, &[tag.clone(), unit.clone(), other], &pills).is_empty());
        }
        let mut primary = detection("1.22 m3/hr", Engine::Paddle);
        primary.rect = agenda[0].rect;
        primary.confidence = 0.97;
        let secondary = Detection {
            engine: Engine::LineRecognition,
            confidence: 0.96,
            ..primary.clone()
        };
        assert!(agrees(&secondary, &primary, Some("m3/hr")));
        let mut wrong_number = primary.clone();
        wrong_number.text = "1.23 m3/hr".into();
        assert!(!agrees(&secondary, &wrong_number, Some("m3/hr")));
        let mut detections = inputs;
        Recovered {
            proofs: vec![primary, secondary],
            shadows: vec![hint],
        }
        .apply(&mut detections);
        let regions = fuse_detections_with_verifier(detections, &rgb, &pills);
        assert!(regions.iter().any(|r| {
            r.kind == Kind::Value && r.text == "1.22" && r.independently_confirmed && r.remove
        }));
        assert!(regions.iter().any(|r| {
            r.kind == Kind::Unit && r.text == "m3/hr" && r.independently_confirmed && !r.remove
        }));
        let mut page = Page::new(
            0,
            "Secondary flow".into(),
            crate::model::Source::Image("unused.png".into()),
        );
        page.regions = regions;
        page.apply_operational_policy();
        let cleaned = processing::clean(
            &DynamicImage::ImageRgb8(rgb.clone()),
            &page,
            &crate::model::Settings {
                deskew: false,
                trim_system_chrome: false,
                ..Default::default()
            },
        );
        let (a, b, c, d) = engineering.to_pixel_rect(800, 1400);
        for y in b..d {
            for x in a..c {
                assert_eq!(
                    cleaned.get_pixel(x, y),
                    rgb.get_pixel(x, y),
                    "Literal m3/hr, including its digit 3"
                );
            }
        }
    }

    #[test]
    fn margin_level_and_separately_detected_percent_use_real_local_fields() {
        let mut rgb = RgbImage::from_pixel(800, 300, image::Rgb([192; 3]));
        for (a, c) in [(5, 205), (300, 540)] {
            for y in 100..146 {
                for x in a..c {
                    rgb.put_pixel(x, y, image::Rgb([221; 3]));
                }
            }
        }
        let font = ab_glyph::FontRef::try_from_slice(include_bytes!(
            "../../runtime/models/NotoSans-Regular.ttf"
        ))
        .unwrap();
        imageproc::drawing::draw_text_mut(
            &mut rgb,
            image::Rgb([20; 3]),
            70,
            108,
            28.,
            &font,
            "0.15m",
        );
        imageproc::drawing::draw_text_mut(
            &mut rgb,
            image::Rgb([20; 3]),
            400,
            108,
            28.,
            &font,
            "0%",
        );
        let make = |text: &str, x: f32, y: f32, w: f32, h: f32| Detection {
            text: text.into(),
            rect: BoxN {
                x: x / 800.,
                y: y / 300.,
                w: w / 800.,
                h: h / 300.,
            },
            char_boxes: vec![],
            confidence: 0.99,
            engine: Engine::Paddle,
        };
        let ds = vec![
            make("LI-1001", 45., 60., 110., 24.),
            make("0.15m", 70., 108., 85., 32.),
            make("LI-1002", 370., 60., 100., 24.),
            make("0", 400., 108., 16., 32.),
            make("%", 418., 108., 25., 32.),
        ];
        // No global pills are supplied: the left field is inside the usual
        // exclusion margin. The actual connected surface proves its bounds.
        let agenda = windows(&rgb, &ds, &[]);
        assert_eq!(agenda.len(), 2);
        assert!(agenda.iter().any(|w| w.unit.as_deref() == Some("m")));
        assert!(agenda.iter().any(|w| w.unit.as_deref() == Some("%")));
        let mut canvas = rgb.clone();
        for p in canvas.pixels_mut() {
            if p.0 == [221; 3] {
                p.0 = [192; 3];
            }
        }
        assert!(windows(&canvas, &ds, &[]).is_empty());
        let mut no_anchor = ds.clone();
        no_anchor.retain(|d| normalize_tag(&d.text).is_none());
        assert!(windows(&rgb, &no_anchor, &[]).is_empty());
    }

    #[test]
    fn clipped_decimal_is_only_a_retry_hint_for_a_tagged_unit_free_field() {
        let mut rgb = RgbImage::from_pixel(600, 300, image::Rgb([192; 3]));
        for y in 120..170 {
            for x in 180..400 {
                rgb.put_pixel(x, y, image::Rgb([221; 3]));
            }
        }
        let mut hint = detection("0.", Engine::Paddle);
        hint.rect = BoxN {
            x: 322. / 600.,
            y: 130. / 300.,
            w: 27. / 600.,
            h: 32. / 300.,
        };
        let mut tag = detection("PI-1001", Engine::Paddle);
        tag.rect = BoxN {
            x: 240. / 600.,
            y: 85. / 300.,
            w: 140. / 600.,
            h: 24. / 300.,
        };
        let ds = vec![tag.clone(), hint.clone()];
        let agenda = windows(&rgb, &ds, &[(180, 120, 400, 170)]);
        assert_eq!(agenda.len(), 1);
        assert!(agenda[0].unit.is_none());
        assert!(
            field_reading(&hint.text, None).is_none(),
            "No completion by substitution"
        );
        for text in ["REV 0.", "PI-100.", "NORMAL.", "0.."] {
            let mut other = hint.clone();
            other.text = text.into();
            assert!(
                windows(&rgb, &[tag.clone(), other], &[(180, 120, 400, 170)]).is_empty(),
                "{text}"
            );
        }
        assert!(windows(&rgb, &[hint], &[(180, 120, 400, 170)]).is_empty());
        let line = detection("0.0", Engine::LineRecognition);
        assert!(agrees(&line, &detection("0.0", Engine::Paddle), None));
        assert!(!agrees(&line, &detection("1.0", Engine::Paddle), None));
    }

    #[test]
    fn ambiguous_prefix_requires_actual_digits_from_two_ocr_paths() {
        assert!(field_reading("OBar", Some("Bar")).is_none());
        assert_eq!(ambiguous_prefix("OBar", "Bar"), Some("O"));
        for text in ["TOTAL Bar", "PDI-1001Bar", "OPEN Bar"] {
            assert!(ambiguous_prefix(text, "Bar").is_none(), "{text}");
        }
        let line = detection("O", Engine::LineRecognition);
        let proof = detection("O", Engine::Paddle);
        assert!(
            !agrees(&line, &proof, None),
            "Two letter O readings are still not a numeric zero"
        );
        assert!(!agrees(&line, &detection("0", Engine::Paddle), None));
        assert!(agrees(
            &detection("0", Engine::LineRecognition),
            &detection("0", Engine::Paddle),
            None
        ));
    }

    #[test]
    fn literal_totalizer_suffix_is_kept_without_changing_the_global_unit_vocabulary() {
        assert!(!numeric::is_known_unit("lp"));
        assert!(numeric::parse_numeric_reading("1lp").is_none());
        assert!(agrees(
            &detection("1lp", Engine::LineRecognition),
            &detection("1 lp", Engine::Paddle),
            Some("lp")
        ));
        assert!(!agrees(
            &detection("1lp", Engine::LineRecognition),
            &detection("1 lph", Engine::Paddle),
            Some("lp")
        ));
        let mut rgb = RgbImage::from_pixel(600, 300, image::Rgb([192; 3]));
        for y in 100..196 {
            for x in 70..470 {
                rgb.put_pixel(x, y, image::Rgb([221; 3]));
            }
        }
        let font = ab_glyph::FontRef::try_from_slice(include_bytes!(
            "../../runtime/models/NotoSans-Regular.ttf"
        ))
        .unwrap();
        imageproc::drawing::draw_text_mut(
            &mut rgb,
            image::Rgb([20; 3]),
            280,
            110,
            26.,
            &font,
            "1lp",
        );
        let make = |text: &str, x: f32, y: f32, w: f32, h: f32| Detection {
            text: text.into(),
            rect: BoxN {
                x: x / 600.,
                y: y / 300.,
                w: w / 600.,
                h: h / 300.,
            },
            char_boxes: vec![],
            confidence: 0.99,
            engine: Engine::Paddle,
        };
        let ds = vec![
            make("FQI-1001", 240., 55., 150., 24.),
            make("DAY", 90., 112., 60., 26.),
            make("CUM", 90., 155., 60., 26.),
            make("1lp", 280., 110., 50., 34.),
        ];
        assert_eq!(windows(&rgb, &ds, &[(70, 100, 470, 196)]).len(), 1);
        for missing in ["DAY", "CUM", "FQI-1001"] {
            let subset: Vec<_> = ds.iter().filter(|d| d.text != missing).cloned().collect();
            assert!(
                windows(&rgb, &subset, &[(70, 100, 470, 196)]).is_empty(),
                "{missing}"
            );
        }
        let mut unit = detection("lp", Engine::Paddle);
        unit.rect = BoxN {
            x: 0.45,
            y: 0.3,
            w: 0.08,
            h: 0.1,
        };
        let mut number = detection("1", Engine::Paddle);
        number.rect = BoxN {
            x: 0.38,
            y: 0.3,
            w: 0.04,
            h: 0.1,
        };
        let merged =
            joined_patch_readings(vec![number.clone(), unit.clone()], Some("lp"), (600, 300));
        assert!(merged.iter().any(|d| d.text == "1 lp"));
        unit.rect.y = 0.6;
        assert!(
            !joined_patch_readings(vec![number, unit], Some("lp"), (600, 300))
                .iter()
                .any(|d| d.text == "1 lp")
        );
    }

    #[test]
    fn independent_readings_must_agree_on_value_and_unit() {
        let line = detection("0 m3/hr", Engine::LineRecognition);
        let mut proof = detection("0 m3/hr", Engine::Paddle);
        assert!(agrees(&line, &proof, Some("m3/hr")));
        proof.text = "8 m3/hr".into();
        assert!(!agrees(&line, &proof, Some("m3/hr")));
        proof.text = "0 Barg".into();
        assert!(!agrees(&line, &proof, Some("m3/hr")));
        proof.text = "0 m3/hr".into();
        proof.engine = Engine::LineRecognition;
        assert!(!agrees(&line, &proof, Some("m3/hr")));
    }
    #[test]
    fn attached_current_unit_is_disambiguated_only_inside_its_proven_field_contract() {
        assert!(numeric::parse_numeric_reading("0.00A").is_none());
        assert!(numeric::parse_numeric_reading("20A").is_none());
        let line = detection("0.00A", Engine::LineRecognition);
        let proof = detection("0.00 A", Engine::Paddle);
        assert!(agrees(&line, &proof, Some("A")));
        assert!(!agrees(&line, &proof, Some("bar")));
        assert!(!agrees(&line, &proof, None));
    }

    #[test]
    fn attached_metres_require_the_lowercase_unit_and_two_agreeing_readings() {
        assert!(
            numeric::parse_numeric_reading("0.15 m").is_none(),
            "The generic unit vocabulary is unchanged"
        );
        for text in ["0.00m", "0.15m", "8.17m", "7.93m"] {
            assert!(numeric::parse_numeric_reading(text).is_none());
            let line = detection(text, Engine::LineRecognition);
            let proof = detection(&text.replace('m', " m"), Engine::Paddle);
            assert!(agrees(&line, &proof, Some("m")), "{text}");
            assert!(!agrees(&line, &proof, None));
            assert!(!agrees(&line, &proof, Some("A")));
        }
        for text in ["20M", "0.15 M", "MODE M", "LI-1001m", "0.15m3/hr"] {
            assert!(
                field_reading(text, Some("m"))
                    .is_none_or(|p| p.unit_suffix.as_deref() != Some("m")),
                "{text}"
            );
        }
        let line = detection("0.15m", Engine::LineRecognition);
        for text in ["0.16m", "0.15M", "0.15 Barg"] {
            assert!(!agrees(&line, &detection(text, Engine::Paddle), Some("m")));
        }
        let mut weak = detection("0.15m", Engine::Paddle);
        weak.confidence = 0.7;
        assert!(!agrees(&line, &weak, Some("m")));
        assert!(!agrees(&line, &line, Some("m")));
    }

    #[test]
    fn metre_field_recovery_preserves_the_unit_frame_and_crossing_signal() {
        let mut rgb = RgbImage::from_pixel(600, 240, image::Rgb([192; 3]));
        for y in 100..180 {
            for x in 50..450 {
                let rim = x == 50 || x == 449 || y == 100 || y == 179;
                rgb.put_pixel(x, y, image::Rgb([if rim { 128 } else { 221 }; 3]));
            }
        }
        for y in 55..215 {
            rgb.put_pixel(90, y, image::Rgb([64; 3]));
        }
        let font = ab_glyph::FontRef::try_from_slice(include_bytes!(
            "../../runtime/models/NotoSans-Regular.ttf"
        ))
        .unwrap();
        imageproc::drawing::draw_text_mut(
            &mut rgb,
            image::Rgb([20; 3]),
            110,
            115,
            40.,
            &font,
            "0.15m",
        );
        let mut shadow = detection("0.15m", Engine::Paddle);
        shadow.rect = BoxN {
            x: 110. / 600.,
            y: 115. / 240.,
            w: 160. / 600.,
            h: 45. / 240.,
        };
        let mut tag = detection("LI-1001", Engine::Paddle);
        tag.rect = BoxN {
            x: 130. / 600.,
            y: 55. / 240.,
            w: 150. / 600.,
            h: 25. / 240.,
        };
        let pills = [(50, 100, 450, 180)];
        let agenda = windows(&rgb, &[tag.clone(), shadow.clone()], &pills);
        assert_eq!(agenda.len(), 1);
        assert_eq!(agenda[0].unit.as_deref(), Some("m"));
        let native_line = Detection {
            engine: Engine::LineRecognition,
            ..shadow.clone()
        };
        assert!(
            complete_primary_pair(
                &rgb,
                &agenda[0],
                &native_line,
                &[tag.clone(), shadow.clone()]
            )
            .is_some(),
            "The genuine native detector and agreeing line are already two readings"
        );
        assert!(
            complete_primary_pair(&rgb, &agenda[0], &native_line, std::slice::from_ref(&tag))
                .is_none(),
            "A synthesized agenda entry is not a native detector proof"
        );
        let clipped = Window {
            rect: BoxN {
                x: agenda[0].rect.x - 30. / 600.,
                w: agenda[0].rect.w + 30. / 600.,
                ..agenda[0].rect
            },
            unit: Some("m".into()),
            shadow: shadow.clone(),
        };
        assert!(
            complete_primary_pair(&rgb, &clipped, &native_line, &[tag.clone(), shadow.clone()])
                .is_none(),
            "A leading glyph outside the native box requires a new detector reading"
        );
        let disagreed = Detection {
            text: "0.16m".into(),
            ..native_line
        };
        assert!(complete_primary_pair(
            &rgb,
            &agenda[0],
            &disagreed,
            &[tag.clone(), shadow.clone()]
        )
        .is_none());
        let different_precision = Detection {
            text: "0.150m".into(),
            ..disagreed
        };
        assert!(
            complete_primary_pair(
                &rgb,
                &agenda[0],
                &different_precision,
                &[tag.clone(), shadow.clone()]
            )
            .is_none(),
            "Canonical equality cannot hide a different printed numeric token during reuse"
        );
        assert!(windows(&rgb, &[shadow.clone()], &pills).is_empty());
        let mut unbounded = rgb.clone();
        for p in unbounded.pixels_mut() {
            if p.0 == [221; 3] {
                p.0 = [192; 3];
            }
        }
        assert!(windows(&unbounded, &[tag.clone(), shadow.clone()], &[]).is_empty());
        for text in ["PBE-1001", "PI-1001", "MODE M"] {
            let mut other = tag.clone();
            other.text = text.into();
            assert!(
                windows(&rgb, &[other, shadow.clone()], &pills).is_empty(),
                "{text}"
            );
        }
        for text in ["0.15M", "LEVEL 0.15m", "TAG-20m"] {
            let mut other = shadow.clone();
            other.text = text.into();
            assert!(
                windows(&rgb, &[tag.clone(), other], &pills).is_empty(),
                "{text}"
            );
        }
        let mut proof = detection("0.15 m", Engine::Paddle);
        proof.rect = agenda[0].rect;
        let mut line = proof.clone();
        line.engine = Engine::LineRecognition;
        assert!(agrees(&line, &proof, Some("m")));
        assert!(
            verified_context_readings(&rgb, &[tag.clone(), proof.clone()], &pills).is_empty(),
            "A single recognizer cannot authorize contextual metres"
        );
        assert_eq!(
            verified_context_readings(&rgb, &[tag.clone(), proof.clone(), line.clone()], &pills)
                .len(),
            2
        );
        let mut detections = vec![tag, shadow.clone()];
        Recovered {
            proofs: vec![proof, line],
            shadows: vec![shadow],
        }
        .apply(&mut detections);
        let regions = fuse_detections_with_verifier(detections, &rgb, &pills);
        let number = regions
            .iter()
            .find(|r| r.kind == Kind::Value && r.text == "0.15")
            .unwrap();
        let unit = regions
            .iter()
            .find(|r| r.kind == Kind::Unit && r.text == "m")
            .unwrap();
        assert!(number.independently_confirmed && number.remove && number.number_bbox.is_some());
        let unit_rect = unit.rect;
        let mut page = Page::new(
            0,
            "metres".into(),
            crate::model::Source::Image("unused.png".into()),
        );
        page.regions = regions;
        let result = processing::clean(
            &DynamicImage::ImageRgb8(rgb.clone()),
            &page,
            &crate::model::Settings {
                trim_system_chrome: false,
                deskew: false,
                ..Default::default()
            },
        );
        let (a, b, c, d) = unit_rect.to_pixel_rect(600, 240);
        for y in b..d {
            for x in a..c {
                assert_eq!(result.get_pixel(x, y), rgb.get_pixel(x, y), "m unit");
            }
        }
        for y in 55..215 {
            assert_eq!(
                result.get_pixel(90, y),
                rgb.get_pixel(90, y),
                "Static signal"
            );
        }
        for x in 50..450 {
            for y in [100, 179] {
                assert_eq!(result.get_pixel(x, y), rgb.get_pixel(x, y), "Field rim");
            }
        }
        let number = page
            .regions
            .iter()
            .find(|r| r.kind == Kind::Value)
            .unwrap()
            .effective_numeric_rect();
        let (a, b, c, d) = number.to_pixel_rect(600, 240);
        assert_eq!(
            (b..d)
                .flat_map(|y| (a..c).map(move |x| (x, y)))
                .filter(|&(x, y)| result.get_pixel(x, y)[0] < 145)
                .count(),
            0
        );
    }

    #[test]
    fn recovered_reading_discards_only_its_exact_shadow_detection() {
        let shadow = detection(") m3/hr", Engine::Paddle);
        let mut other = shadow.clone();
        other.rect.x += 0.3;
        let label = detection("CALIBRATION", Engine::Paddle);
        let mut detections = vec![shadow.clone(), other.clone(), label];
        Recovered {
            proofs: vec![],
            shadows: vec![shadow],
        }
        .apply(&mut detections);
        assert_eq!(detections.len(), 2);
        assert_eq!(detections[0].rect, other.rect);
        assert_eq!(detections[1].text, "CALIBRATION");
    }

    #[test]
    fn recovery_agenda_requires_a_field_tag_and_unit_and_excludes_a_crossing_line() {
        let mut rgb = RgbImage::from_pixel(600, 240, image::Rgb([192; 3]));
        for y in 100..180 {
            for x in 50..450 {
                rgb.put_pixel(x, y, image::Rgb([221; 3]));
            }
        }
        let font = ab_glyph::FontRef::try_from_slice(include_bytes!(
            "../../runtime/models/NotoSans-Regular.ttf"
        ))
        .unwrap();
        imageproc::drawing::draw_text_mut(
            &mut rgb,
            image::Rgb([20; 3]),
            110,
            115,
            40.,
            &font,
            "0 m3/hr",
        );
        for y in 60..145 {
            rgb.put_pixel(100, y, image::Rgb([20; 3]));
        }
        let mut shadow = detection(") m3/hr", Engine::Paddle);
        shadow.rect = BoxN {
            x: 125. / 600.,
            y: 115. / 240.,
            w: 130. / 600.,
            h: 45. / 240.,
        };
        let mut tag = detection("FIC-1001", Engine::Paddle);
        tag.rect = BoxN {
            x: 130. / 600.,
            y: 55. / 240.,
            w: 150. / 600.,
            h: 25. / 240.,
        };
        let pills = [(50, 100, 450, 180)];
        let detections = vec![tag.clone(), shadow.clone(), shadow.clone()];
        let agenda = windows(&rgb, &detections, &pills);
        assert_eq!(agenda.len(), 1, "Duplicate OCR tiles must share one retry");
        assert!(
            agenda[0].rect.x * 600. > 100.,
            "The process line is outside the word"
        );
        assert!(windows(&rgb, &[shadow.clone()], &pills).is_empty());
        let mut unbounded = rgb.clone();
        for p in unbounded.pixels_mut() {
            if p.0 == [221; 3] {
                p.0 = [192; 3];
            }
        }
        assert!(windows(&unbounded, &detections, &[]).is_empty());
        shadow.text = "TOTAL m3/hr".into();
        assert!(windows(&rgb, &[tag.clone(), shadow.clone()], &pills).is_empty());
        shadow.text = ") arbitrary".into();
        assert!(windows(&rgb, &[tag, shadow], &pills).is_empty());
    }

    #[test]
    fn confirmed_numeric_fragment_cannot_suppress_recovery_of_the_complete_decimal_field() {
        let mut rgb = RgbImage::from_pixel(600, 240, image::Rgb([192; 3]));
        for y in 100..180 {
            for x in 50..450 {
                rgb.put_pixel(x, y, image::Rgb([221; 3]));
            }
        }
        let font = ab_glyph::FontRef::try_from_slice(include_bytes!(
            "../../runtime/models/NotoSans-Regular.ttf"
        ))
        .unwrap();
        imageproc::drawing::draw_text_mut(
            &mut rgb,
            image::Rgb([20; 3]),
            110,
            115,
            40.,
            &font,
            "0.99 Barg",
        );
        let mut tag = detection("PI-1001", Engine::Paddle);
        tag.rect = BoxN {
            x: 130. / 600.,
            y: 55. / 240.,
            w: 150. / 600.,
            h: 25. / 240.,
        };
        let mut shadow = detection(") Barg", Engine::Paddle);
        shadow.rect = BoxN {
            x: 170. / 600.,
            y: 115. / 240.,
            w: 115. / 600.,
            h: 45. / 240.,
        };
        let mut fragment = detection("99", Engine::Paddle);
        fragment.rect = BoxN {
            x: 140. / 600.,
            y: 115. / 240.,
            w: 45. / 600.,
            h: 45. / 240.,
        };
        let mut agreement = fragment.clone();
        agreement.engine = Engine::LineRecognition;
        let agenda = windows(
            &rgb,
            &[tag, shadow, fragment, agreement],
            &[(50, 100, 450, 180)],
        );
        assert_eq!(
            agenda.len(),
            1,
            "A confirmed partial 99 does not prove the entire 0.99 Barg row"
        );
        assert!(
            agenda[0].rect.x * 600. <= 111.,
            "The leading zero must be in the recovery window"
        );
    }
    #[test]
    fn agreeing_compound_suffix_does_not_prove_omitted_leading_digits() {
        let mut rgb = RgbImage::from_pixel(600, 240, image::Rgb([192; 3]));
        for y in 100..180 {
            for x in 50..450 {
                rgb.put_pixel(x, y, image::Rgb([221; 3]));
            }
        }
        let font = ab_glyph::FontRef::try_from_slice(include_bytes!(
            "../../runtime/models/NotoSans-Regular.ttf"
        ))
        .unwrap();
        imageproc::drawing::draw_text_mut(
            &mut rgb,
            image::Rgb([20; 3]),
            110,
            115,
            40.,
            &font,
            "0.99 Barg",
        );
        let mut tag = detection("PI-1001", Engine::Paddle);
        tag.rect = BoxN {
            x: 130. / 600.,
            y: 55. / 240.,
            w: 150. / 600.,
            h: 25. / 240.,
        };
        let mut suffix = detection("99 Barg", Engine::Paddle);
        suffix.rect = BoxN {
            x: 140. / 600.,
            y: 115. / 240.,
            w: 145. / 600.,
            h: 45. / 240.,
        };
        let agreement = Detection {
            engine: Engine::LineRecognition,
            ..suffix.clone()
        };
        let agenda = windows(&rgb, &[tag, suffix, agreement], &[(50, 100, 450, 180)]);
        assert_eq!(
            agenda.len(),
            1,
            "Two matching suffixes still omit the leading source digit"
        );
        assert!(agenda[0].rect.x * 600. <= 111.);
    }

    #[test]
    fn wide_decimal_gap_is_one_field_reading_including_its_electrical_unit() {
        let mut rgb = RgbImage::from_pixel(600, 240, image::Rgb([192; 3]));
        for y in 100..180 {
            for x in 50..450 {
                rgb.put_pixel(x, y, image::Rgb([221; 3]));
            }
        }
        let font = ab_glyph::FontRef::try_from_slice(include_bytes!(
            "../../runtime/models/NotoSans-Regular.ttf"
        ))
        .unwrap();
        imageproc::drawing::draw_text_mut(
            &mut rgb,
            image::Rgb([20; 3]),
            110,
            115,
            40.,
            &font,
            "6521",
        );
        imageproc::drawing::draw_text_mut(
            &mut rgb,
            image::Rgb([20; 3]),
            200,
            115,
            40.,
            &font,
            ".10 V",
        );
        let mut hint = detection("6521.10V", Engine::Paddle);
        hint.rect = BoxN {
            x: 108. / 600.,
            y: 115. / 240.,
            w: 175. / 600.,
            h: 45. / 240.,
        };
        let mut tag = detection("EI-1001-01", Engine::Paddle);
        tag.rect = BoxN {
            x: 130. / 600.,
            y: 55. / 240.,
            w: 150. / 600.,
            h: 25. / 240.,
        };
        let source_words = crate::cv::readout::Readout::new(&rgb, hint.rect, [221; 3], Some(45))
            .field_word_boxes((600, 240));
        assert!(
            source_words.len() >= 2,
            "The decimal gap reproduces the split token"
        );
        let agenda = windows(&rgb, &[tag, hint.clone()], &[(50, 100, 450, 180)]);
        assert_eq!(agenda.len(), 1);
        assert!(agenda[0].rect.x * 600. <= 115.);
        assert!((agenda[0].rect.x + agenda[0].rect.w) * 600. >= 260.);
        assert_eq!(agenda[0].unit.as_deref(), Some("V"));
        assert!(windows(&rgb, &[hint], &[(50, 100, 450, 180)]).is_empty());
    }

    #[test]
    fn failed_or_cancelled_recovery_keeps_the_original_shadow() {
        let shadow = detection(") m3/hr", Engine::Paddle);
        let mut detections = vec![shadow];
        Recovered::default().apply(&mut detections);
        assert_eq!(detections.len(), 1);
        assert!(recover(
            Path::new("missing-models"),
            &RgbImage::new(1, 1),
            &detections,
            &[],
            &AtomicBool::new(true)
        )
        .is_err());
    }

    #[test]
    fn prior_label_keep_survives_reclassification_as_a_numeric_reading() {
        let shadow = detection(") m3/hr", Engine::Paddle);
        let mut kept = Region {
            text: shadow.text,
            rect: shadow.rect,
            kind: Kind::Label,
            manual: false,
            remove: false,
            numeric_only: false,
            number_bbox: None,
            confidence: Some(0.99),
            independently_confirmed: false,
            uid: crate::model::new_region_id(),
            removal_requested: false,
            review_choice: None,
        };
        kept.choose(crate::model::ReviewChoice::Keep);
        let mut recovered = kept.clone();
        recovered.uid = crate::model::new_region_id();
        recovered.kind = Kind::Value;
        recovered.text = "0".into();
        recovered.rect.w *= 0.2;
        recovered.manual = false;
        recovered.remove = true;
        recovered.numeric_only = true;
        recovered.independently_confirmed = true;
        recovered.review_choice = None;
        let mut page = Page::new(
            0,
            "review".into(),
            crate::model::Source::Image("unused.png".into()),
        );
        page.regions.push(kept.clone());
        page.replace_ocr_regions(vec![recovered]);
        assert_eq!(page.regions.len(), 1);
        assert_eq!(page.regions[0].uid, kept.uid);
        assert_eq!(
            page.regions[0].review_choice,
            Some(crate::model::ReviewChoice::Keep)
        );
    }
}

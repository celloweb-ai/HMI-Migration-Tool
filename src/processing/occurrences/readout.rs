//! Caption checks for values inside an already verified light readout.
use super::{BoxN, Kind, Page, Spatial};

/// Match the descriptive column to the left of a release or permissive
/// readout. The short OCR token alone is not a sufficient indication.
pub(super) fn row_caption(field: BoxN, index: &Spatial, page: &Page, caption: &str) -> bool {
    let x = (field.x - field.w * 1.35).max(0.);
    let area = BoxN {
        x,
        w: field.x - x,
        ..field
    };
    area.valid()
        && index.query(area.global(page.crop)).is_some_and(|ids| {
            ids.into_iter().any(|i| {
                let r = &page.regions[i];
                r.kind == Kind::Label
                    && !r.remove
                    && !r.manual
                    && r.confidence.unwrap_or_default() >= 0.90
                    && r.text.trim().eq_ignore_ascii_case(caption)
                    && r.rect
                        .clipped_local(page.crop)
                        .is_some_and(|b| area.contains_center(b) && b.x + b.w < field.x)
            })
        })
}

/// Alarm explanations can span several lines, with a tagless readout below.
/// Match the last sentence, allowing the OCR to join "alarm" and "will".
pub(super) fn alarm_note(field: BoxN, index: &Spatial, page: &Page) -> bool {
    let y = (field.y - 2.6 * field.h).max(0.);
    let x = (field.x - field.w).max(0.);
    let area = BoxN {
        x,
        y,
        w: (field.x + 1.3 * field.w).min(1.) - x,
        h: field.y - y,
    };
    if !area.valid() {
        return false;
    }
    let Some(ids) = index.query(area.global(page.crop)) else {
        return false;
    };
    let mut lines = Vec::new();
    for i in ids {
        let r = &page.regions[i];
        if r.kind != Kind::Label || r.remove || r.manual || r.confidence.unwrap_or_default() < 0.9 {
            continue;
        }
        if let Some(b) = r.rect.clipped_local(page.crop) {
            if b.y + b.h < field.y && area.contains_center(b) && b.h >= 0.4 * field.h {
                lines.push((b.y, r.text.as_str()));
            }
        }
    }
    lines.sort_by(|a, b| a.0.total_cmp(&b.0));
    let note: String = lines
        .into_iter()
        .flat_map(|(_, line)| line.chars())
        .filter(char::is_ascii_alphabetic)
        .collect();
    note.to_ascii_uppercase().ends_with("ALARMWILLBEGENERATED")
}

/// The control mode is headed by CONTROL MODE, then the switch tag, then
/// the value in the light readout. Reject ICSS used as a standalone caption.
pub(super) fn control_mode(field: BoxN, tag: BoxN, index: &Spatial, page: &Page) -> bool {
    let y = (tag.y - field.h * 2.).max(0.);
    let above = BoxN {
        y,
        h: tag.y - y,
        ..field
    };
    if !above.valid() {
        return false;
    }
    let Some(ids) = index.query(above.global(page.crop)) else {
        return false;
    };
    ids.into_iter().any(|i| {
        let row = &page.regions[i];
        row.kind == Kind::Label
            && !row.remove
            && row.confidence.unwrap_or_default() >= 0.9
            && row
                .text
                .trim()
                .replace(' ', "_")
                .eq_ignore_ascii_case("CONTROL_MODE")
            && row.rect.clipped_local(page.crop).is_some_and(|r| {
                above.contains_center(r)
                    && r.y + r.h <= tag.y
                    && (r.x + 0.5 * r.w - field.x - 0.5 * field.w).abs() <= 0.25 * field.w
            })
    })
}

/// Equipment names vary with installation and train. The caption must still
/// describe the exact value in the chamber immediately below it.
pub(super) fn equipment_caption(
    word: &str,
    caption: &str,
    field: BoxN,
    index: &Spatial,
    page: &Page,
) -> bool {
    let Some(name) = (match word {
        "ENABLE" => caption.strip_prefix("ENABLE_"),
        "NORMAL" => caption.strip_suffix("_COMM_LOSS"),
        _ => None,
    }) else {
        return false;
    };
    if !(3..=16).contains(&name.len())
        || !name.bytes().all(|b| b.is_ascii_alphanumeric())
        || !name.bytes().any(|b| b.is_ascii_alphabetic())
    {
        return false;
    }
    if word == "NORMAL" {
        return true;
    }
    // A standalone ENABLE button may be a fixed command. Require the same
    // equipment's communication-loss caption in the row immediately below.
    let y = field.y + field.h;
    let next = BoxN {
        y,
        h: (1.5 * field.h).min(1. - y),
        ..field
    };
    if !next.valid() {
        return false;
    }
    let Some(ids) = index.query(next.global(page.crop)) else {
        return false;
    };
    let expected = format!("{name}_COMM_LOSS");
    ids.into_iter().any(|i| {
        let row = &page.regions[i];
        row.kind == Kind::Label
            && !row.remove
            && row.confidence.unwrap_or_default() >= 0.85
            && row
                .text
                .trim()
                .replace(' ', "_")
                .eq_ignore_ascii_case(&expected)
            && row
                .rect
                .clipped_local(page.crop)
                .is_some_and(|r| next.contains_center(r))
    })
}

/// A four-compressor lineup is a permutation, not arbitrary uppercase text.
pub(super) fn compressor_order(word: &str) -> bool {
    let Ok(mut letters) = <[u8; 4]>::try_from(word.as_bytes()) else {
        return false;
    };
    letters.sort_unstable();
    &letters == b"ABCD"
}

#[derive(Default)]
pub(super) struct SequenceHeading {
    single: bool,
    compressor: Option<BoxN>,
    sequence: Option<BoxN>,
}

impl SequenceHeading {
    pub(super) fn observe(&mut self, caption: &str, rect: BoxN, field: BoxN) {
        if (rect.x + rect.w * 0.5 - field.x - field.w * 0.5).abs() > field.w * 0.25
            || rect.y + rect.h > field.y
        {
            return;
        }
        match caption {
            "COMPRESSOR_SEQUENCE" => self.single = true,
            "COMPRESSOR" => self.compressor = Some(rect),
            "SEQUENCE" => self.sequence = Some(rect),
            _ => (),
        }
    }

    pub(super) fn complete(&self) -> bool {
        self.single
            || self.compressor.zip(self.sequence).is_some_and(|(a, b)| {
                let height = a.h.max(b.h);
                let gap = b.y - a.y - a.h;
                gap >= -0.2 * height && gap <= height
            })
    }
}

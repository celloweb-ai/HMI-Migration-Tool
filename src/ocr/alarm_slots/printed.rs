//! Distinguish screen captions from values before a numeric or state mask is built.
//! OCR often reads both lower-case 'o' letters in a voting expression as zero.
use crate::model::{BoxN, Kind, Region, ReviewChoice};
use image::RgbImage;

type Rect = (u32, u32, u32, u32);

pub(crate) struct Caption {
    text: &'static str,
    pub(crate) ink: Rect,
}

impl Caption {
    pub(crate) fn assign(&self, region: &mut Region) {
        region.text = self.text.into();
        region.kind = Kind::Label;
        region.remove = false;
        region.removal_requested = false;
        region.number_bbox = None;
        region.numeric_only = false;
        region.review_choice = Some(ReviewChoice::Keep);
        region.independently_confirmed = true;
    }
}

fn gray(p: [u8; 3], lo: u8, hi: u8) -> bool {
    p == [p[0]; 3] && (lo..=hi).contains(&p[0])
}

pub(crate) fn label_ink(p: [u8; 3]) -> bool {
    gray(p, 116, 179)
}

// An OCR box can also touch a bevel or the row of text immediately above.
// Take the contiguous band at its centre, on the neutral annotation plane.
fn band(source: &RgbImage, (l, t, r, b): Rect) -> Option<Rect> {
    let h = b.saturating_sub(t);
    let w = r.saturating_sub(l);
    if !(6..=180).contains(&h) || w < h || w > 8 * h {
        return None;
    }
    let ink = |x, y| label_ink(source.get_pixel(x, y).0);
    let has_ink = |y| (l..r).any(|x| ink(x, y));
    let mid = t + h / 2;
    if !has_ink(mid) {
        return None;
    }
    let top = (t..mid)
        .rev()
        .take_while(|&y| has_ink(y))
        .last()
        .unwrap_or(mid);
    let end = (mid..b).take_while(|&y| has_ink(y)).last()? + 1;
    if end - top < 6 || 3 * (end - top) < h {
        return None;
    }
    let mut columns = (l..r).filter(|&x| (top..end).any(|y| ink(x, y)));
    let a = columns.next()?;
    let z = columns.next_back()? + 1;
    // Live readings use dark ink inside a lighter recessed field. Both
    // the ink and the background must agree with printed annotations.
    let mut canvas = 0;
    let mut strokes = 0;
    for y in top..end {
        for x in a..z {
            let p = source.get_pixel(x, y).0;
            if gray(p, 187, 197) {
                canvas += 1;
            } else if gray(p, 116, 139) {
                strokes += 1;
            } else if !gray(p, 140, 186) {
                return None;
            }
        }
    }
    let area = (end - top) * (z - a);
    (canvas * 4 >= area && strokes * 16 >= area).then_some((a, top, z, end))
}

fn vote(source: &RgbImage, (l, t, r, b): Rect) -> bool {
    let (w, h) = (r - l, b - t);
    if w * 10 < 23 * h || w > 4 * h {
        return false;
    }
    let ink = |x, y| label_ink(source.get_pixel(x, y).0);
    let cap = (h / 6).max(1);
    // Both digits reach the cap line. Both inner bowls start lower and
    // extend to the baseline. Four full-height digits fail the first test.
    for x in [l + w / 4, l + w / 2] {
        let width = w / 4;
        let middle = x + width / 2;
        if (t..t + cap).any(|y| (x + width / 5..x + width * 4 / 5).any(|i| ink(i, y)))
            || !(t + cap..t + h / 2).any(|y| (middle - 1..=middle + 1).any(|i| ink(i, y)))
            || !(b - h / 3..b).any(|y| (middle - 1..=middle + 1).any(|i| ink(i, y)))
        {
            return false;
        }
    }
    (t..t + cap).any(|y| (l..l + w / 4).any(|x| ink(x, y)))
        && (t..t + cap).any(|y| (r - w / 4..r).any(|x| ink(x, y)))
}

fn alarm_column(source: &RgbImage, (l, t, r, b): Rect) -> bool {
    let h = b - t;
    if !(3 * h..=7 * h).contains(&(r - l)) {
        return false;
    }
    let rule = |x| (t..b).all(|y| gray(source.get_pixel(x, y).0, 0, 70));
    (l.saturating_sub(2 * h)..l).any(rule) && (r..(r + 12 * h).min(source.width())).any(rule)
}

pub(crate) fn identify(source: &RgbImage, region: &Region, crop: BoxN) -> Option<Caption> {
    if region.manual
        || !matches!(region.kind, Kind::Label | Kind::Status | Kind::Value)
        || region.review_choice == Some(ReviewChoice::Pending)
    {
        return None;
    }
    let text = match region.text.trim() {
        "1oo2" | "1OO2" | "1002" | "10o2" | "1o02" | "10O2" | "1O02" => "1oo2",
        "2oo2" | "2OO2" | "2002" | "20o2" | "2o02" | "20O2" | "2O02" => "2oo2",
        "ALARM" => "ALARM",
        _ => return None,
    };
    let area = region
        .rect
        .clipped_local(crop)?
        .to_pixel_rect(source.width(), source.height());
    let ink = band(source, area)?;
    let valid = if text == "ALARM" {
        alarm_column(source, ink)
    } else {
        vote(source, ink)
    };
    valid.then_some(Caption { text, ink })
}

pub(crate) fn classify(source: &RgbImage, rows: &mut [Region]) {
    for region in rows {
        if let Some(caption) = identify(source, region, BoxN::default()) {
            caption.assign(region);
        }
    }
}

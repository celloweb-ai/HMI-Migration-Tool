//! Separate editable readings from adjacent static ink on the native source.
//! Coordinates come from the page's own glyphs, never from a page template.
use super::*;
use crate::model::{Region, ReviewChoice};
type Bounds = (u32, u32, u32, u32);

fn automatic(r: &Region) -> bool {
    !r.manual && r.review_choice.is_none() && r.confidence.unwrap_or(0.) >= 0.85
}

fn bounds(src: &RgbImage, page: &Page, r: &Region) -> Option<Bounds> {
    let a = r
        .rect
        .clipped_local(page.crop)?
        .to_pixel_rect(src.width(), src.height());
    ((9..=160).contains(&(a.3 - a.1)) && a.2 - a.0 <= 2200).then_some(a)
}

fn spans(src: &RgbImage, (l, t, r, b): Bounds, threshold: u8) -> Vec<(u32, u32)> {
    let mut cols = Vec::new();
    let mut start = None;
    for x in l..=r {
        if x < r && (t..b).any(|y| luma(src.get_pixel(x, y).0) < threshold) {
            start.get_or_insert(x);
        } else if let Some(left) = start.take() {
            cols.push((left, x))
        }
    }
    cols
}

fn unambiguous(src: &RgbImage, (l, t, r, b): Bounds) -> Option<Rgb<u8>> {
    if r <= l || b <= t || r > src.width() || b > src.height() {
        return None;
    }
    let bg = *src.get_pixel(l, t);
    if !(175..=230).contains(&bg[0]) || bg.0 != [bg[0]; 3] {
        return None;
    }
    let off = (l..r)
        .filter(|&x| src.get_pixel(x, t) != &bg || src.get_pixel(x, b - 1) != &bg)
        .count();
    (off * 8 <= (r - l) as usize).then_some(bg)
}

fn level_digits(s: &str) -> Option<usize> {
    let (key, v) = s.trim().rsplit_once(' ')?;
    if !matches!(
        key.trim(),
        "HHLL"
            | "HLL"
            | "NLL"
            | "LLL"
            | "LLLL"
            | "LAHH"
            | "LAH"
            | "LAL"
            | "LALL"
            | "LV OPEN"
            | "LV CLOSE"
    ) {
        return None;
    }
    let digits = v.strip_suffix("mm")?.trim();
    ((1..=6).contains(&digits.len()) && digits.bytes().all(|c| c.is_ascii_digit()))
        .then_some(digits.len())
}

pub(super) fn level_bounds(src: &RgbImage, page: &Page, r: &Region) -> Option<Bounds> {
    let n = level_digits(&r.text)?;
    let (l, t, x, b) = bounds(src, page, r)?;
    let h = b - t;
    if !automatic(r)
        || !page.regions.iter().any(|head| {
            head.text.to_ascii_uppercase().starts_with("LIQUID LEVELS")
                && bounds(src, page, head).is_some_and(|(a, u, c, _)| {
                    u < t && t - u <= h * 14 && (l + x).abs_diff(a + c) < h * 3
                })
        })
    {
        return None;
    }
    for cut in [146, 151, 143, 155] {
        let z = spans(src, (l, t, x, b), cut);
        if z.len() < n + 3 {
            continue;
        }
        let j = z.len() - 2;
        let first = j - n;
        let last = z[j - 1].1;
        let start = z[first].0;
        let before = z[first - 1].1;
        if start - before < h / 5
            || z[j].0 <= last + 1
            || z[j..]
                .iter()
                .any(|&(a, c)| (c - a) * 100 < 48 * h || (c - a) * 10 > 11 * h)
            || z[first..j]
                .iter()
                .any(|&(a, c)| (c - a) * 4 < h || (c - a) * 10 > 6 * h)
        {
            continue;
        }
        return Some(((before + start) / 2, t, (last + z[j].0) / 2, b));
    }
    None
}

fn threshold_bounds(src: &RgbImage, page: &Page, r: &Region) -> Option<Bounds> {
    if r.text.trim().ends_with("VALVE OPEN") {
        // In a sequence chart require the comparison column in this same chart,
        // then locate its operator, decimal point and percent glyph independently.
        let (_, t, x, b) = bounds(src, page, r)?;
        let h = b - t;
        let col = page
            .regions
            .iter()
            .filter(|p| p.text.starts_with(['<', '>']) && p.text.ends_with('%'))
            .filter_map(|p| bounds(src, page, p))
            .find(|&(l, y, _, d)| {
                l > x && l - x <= h * 15 && (d - y).abs_diff(h) < h / 2 && y.abs_diff(t) > h
            })?;
        let z = spans(
            src,
            (
                col.0.saturating_sub(h / 3),
                t,
                (col.0 + 7 * h).min(src.width()),
                b,
            ),
            156,
        );
        // A process line attached just beyond the percent glyph can be
        // present at the far end of the search window.
        let trailing_pipe = z.len() == 7
            && z[6].1 - z[6].0 >= h
            && (t..b).any(|y| (z[6].0..z[6].1).all(|x| luma(src.get_pixel(x, y).0) < 156));
        if (z.len() != 6 && !trailing_pipe)
            || z[1].0 - z[0].1 < h / 4
            || z[5].0 - z[4].1 < h / 4
            || z[3].1 - z[3].0 > h / 4
            || z[5].1 - z[5].0 < h / 2
            || z[5].1 - z[5].0 > h * 3 / 2
            || [0usize, 1, 2, 4]
                .iter()
                .any(|&i| z[i].1 - z[i].0 < h / 4 || z[i].1 - z[i].0 > h * 3 / 4)
        {
            return None;
        }
        let left = (z[0].1 + z[1].0) / 2;
        let end = (z[4].1 + z[5].0) / 2;
        // The caption may start a pixel below the tops of the numerals.
        // Extend within the blank side margins only, never across a rule.
        let paper = *src.get_pixel(left, t);
        let blank = |y| (left..end).all(|x| *src.get_pixel(x, y) == paper);
        let top = (t.saturating_sub(h / 7)..=t).rev().find(|&y| blank(y))?;
        let base = (b - 1..(b + h / 7).min(src.height())).find(|&y| blank(y))?;
        if !(top..=base).all(|y| {
            [left, end - 1]
                .iter()
                .all(|&x| *src.get_pixel(x, y) == paper)
        }) {
            return None;
        }
        return Some((left, top, end, base + 1));
    }
    let line = r.text.trim().strip_prefix(['<', '>'])?.trim();
    let numeric = line.split_whitespace().next()?;
    if !numeric.contains(['.', ','])
        || numeric.replace(',', ".").parse::<f64>().is_err()
        || !numeric
            .bytes()
            .all(|v| v.is_ascii_digit() || b".,+-".contains(&v))
    {
        return None;
    }
    let full = bounds(src, page, r)?;
    let (_, t, right, b) = full;
    let height = b - t;
    let z = spans(src, full, 156);
    let end = numeric.len() + 1;
    let z = if z.len() > end && z[0].1 - z[0].0 < height / 4 {
        &z[1..]
    } else {
        &z[..]
    };
    if z.len() < end
        || z[1].0 - z[0].1 < height / 4
        || z[0].1 - z[0].0 > height
        || z[end - 1].1 - z[1].0 > height * 5
    {
        return None;
    }
    let cap = z.get(end).map_or(right, |v| v.0);
    if cap < z[end - 1].1 + 1 {
        return None;
    }
    Some(((z[0].1 + z[1].0) / 2, t, (z[end - 1].1 + cap) / 2, b))
}

// Some recognizers assigned the final digit to the unit (11.8 + barg).
// Count the dark cores, including the decimal point, and require a narrow
// valley before the first letter. Never clear a guessed fraction of the line.
fn set_bounds(src: &RgbImage, page: &Page, r: &Region) -> Option<(Bounds, Bounds)> {
    if !matches!(r.kind, Kind::Value | Kind::Label) {
        return None;
    }
    let digits = r
        .text
        .trim()
        .trim_start_matches(['+', '-'])
        .chars()
        .take_while(|c| c.is_ascii_digit() || ".,".contains(*c))
        .count();
    if !(2..=12).contains(&digits)
        || r.text.starts_with(['-', '+'])
        || !r.text.trim().get(..digits).is_some_and(|number| {
            number.contains(['.', ',']) && number.replace(',', ".").parse::<f64>().is_ok()
        })
    {
        return None;
    }
    let (a, t, c, b) = bounds(src, page, r)?;
    let h = b - t;
    let (_, u, edge, v) = page
        .regions
        .iter()
        .filter(|s| {
            s.text
                .split_whitespace()
                .collect::<String>()
                .eq_ignore_ascii_case("SET@")
        })
        .filter_map(|s| bounds(src, page, s))
        .find(|&(_, y, x, d)| x.abs_diff(a) < h / 3 && (t + b).abs_diff(y + d) < h / 2)?;
    let l = a.min(edge);
    let right = c.saturating_add(h * 2).min(src.width());
    let y0 = t.max(u.saturating_sub(h / 6));
    let y1 = b.min(v + h / 6);
    if y1 <= y0 || (y1 - y0) * 4 < h * 3 {
        return None;
    }
    let z = spans(src, (l, y0, right, y1), 115);
    let point = r.text.trim().find(['.', ','])?;
    if z.len() <= digits
        || point == 0
        || point + 1 >= digits
        || z[point].1 - z[point].0 > h / 5
        || z[..digits]
            .iter()
            .enumerate()
            .any(|(index, &(a, c))| index != point && c - a < h / 9)
        || (y0..y0 + (y1 - y0) / 2)
            .any(|y| (z[point].0..z[point].1).any(|x| luma(src.get_pixel(x, y).0) < 115))
        || z[0].0.abs_diff(a) > h / 4
        || z[digits - 1].1.abs_diff(c) > h * 3
        || z[digits].0 - z[digits - 1].1 < 2
        || z[..digits].iter().any(|&(x, y)| y - x > h * 3 / 4)
    {
        return None;
    }
    let start = z[0].0;
    let end = (z[digits - 1].1 + z[digits].0) / 2;
    if end <= start || end - start > h * 7 {
        return None;
    }
    let left = start.saturating_sub(h / 12).max(edge.min(start));
    let suffix = (end, y0, z[digits].1, y1);
    Some(((left, y0, end, y1), suffix))
}

pub(super) fn blocked(page: &Page, src: &RgbImage, bb: Bounds) -> bool {
    page.regions
        .iter()
        .filter(|r| {
            r.kind == Kind::Protect
                || r.manual && !r.remove
                || matches!(
                    r.review_choice,
                    Some(ReviewChoice::Keep | ReviewChoice::Pending)
                ) && (r.manual || r.kind != Kind::Unit)
        })
        .filter_map(|r| r.rect.clipped_local(page.crop))
        .map(|a| a.to_pixel_rect(src.width(), src.height()))
        .any(|(a, b, c, d)| a < bb.2 && c > bb.0 && b < bb.3 && d > bb.1)
}

fn message(src: &RgbImage, page: &Page, r: &Region) -> Option<Bounds> {
    let rest = r.text.trim().strip_prefix("SEQ STATUS:")?.trim();
    if !rest.starts_with("CHECK MESSAGE ")
        || page.regions.iter().any(|other| {
            other.text.starts_with(&r.text)
                && other.text.len() > r.text.len()
                && r.rect.iou(other.rect) > 0.4
        })
    {
        return None;
    }
    let rect = bounds(src, page, r)?;
    let (l, t, right, b) = rect;
    let h = b - t;
    let columns = spans(src, rect, 155);
    let gap = columns
        .windows(2)
        .find(|p| p[1].0 - p[0].1 > h / 3 && (6 * h..=9 * h).contains(&(p[0].1 - l)))?;
    let x = (gap[1].0 + gap[0].1) / 2;
    Some((x, t, right.saturating_add(h / 9).min(src.width()), b))
}

// Keep the number inside a printed STEP n ACTIVE caption. A second
// occurrence on its right is a reading only inside a separate bevel.
fn active_step(src: &RgbImage, page: &Page, value: &Region) -> Option<Bounds> {
    let number = value.text.trim();
    if value.kind != Kind::Value
        || !value.independently_confirmed
        || !(1..=3).contains(&number.len())
        || !number.bytes().all(|c| c.is_ascii_digit())
    {
        return None;
    }
    let (l, t, r, b) = bounds(src, page, value)?;
    let h = b - t;
    let label = format!("STEP {number} ACTIVE");
    if !page.regions.iter().any(|p| {
        p.kind == Kind::Label
            && !p.manual
            && p.text.trim() == label
            && bounds(src, page, p).is_some_and(|(_, y, x, d)| {
                x < l && l - x < h * 16 && (y + d).abs_diff(t + b) < h / 2
            })
    }) || !(l..r).all(|x| {
        (t..t + h / 5).any(|y| luma(src.get_pixel(x, y).0) > 200)
            && (b - h / 5..b).any(|y| luma(src.get_pixel(x, y).0) > 200)
    }) {
        return None;
    }
    let bb = (l, t + h / 5, r, b - h / 5);
    (spans(src, bb, 128).len() == number.len()).then_some(bb)
}

// A sequence summary has a key and two variable columns. Require both
// readings on the same row and daylight to the cell rules before touching
// either one. The flowchart's permanent titles and step numbers are separate.
fn sequence_summary(src: &RgbImage, page: &Page) -> Option<[(u64, Bounds); 2]> {
    let key = page
        .regions
        .iter()
        .find(|r| r.kind == Kind::Label && automatic(r) && r.text.starts_with("SEQ-STEP-"))?;
    let (_, t, x, b) = bounds(src, page, key)?;
    let h = b - t;
    let next = |r: &Region| {
        let (a, u, c, d) = bounds(src, page, r)?;
        (automatic(r) && (u + d).abs_diff(t + b) < h / 2 && a > x && a - x < h * 60)
            .then_some((a, u, c, d))
    };
    let (mode, mb) = page.regions.iter().find_map(|r| {
        next(r)
            .filter(|_| r.kind == Kind::Label && r.text.trim() == "PREPARE START")
            .map(|bb| (r, bb))
    })?;
    let (n, nb) = page.regions.iter().find_map(|r| {
        let bb = next(r)?;
        (r.kind == Kind::Value
            && r.independently_confirmed
            && (1..=3).contains(&r.text.len())
            && r.text.bytes().all(|c| c.is_ascii_digit())
            && bb.0 > mb.2 + h)
            .then_some((r, bb))
    })?;
    let mb = (mb.0, mb.1, (mb.2 + h / 5).min(src.width()), mb.3);
    for bb in [mb, nb] {
        let bg = unambiguous(src, bb)?;
        if bg[0] != 192
            || blocked(page, src, bb)
            || !(bb.1..bb.3).all(|y| [bb.0, bb.2 - 1].iter().all(|&x| *src.get_pixel(x, y) == bg))
        {
            return None;
        }
    }
    Some([(mode.uid, mb), (n.uid, nb)])
}

#[derive(Default)]
pub(super) struct Evidence {
    // Native ink coordinates are measured again after all protection/overrides.
    cleaned: Vec<(u64, Bounds, Rgb<u8>, bool)>,
}
pub(super) fn apply(src: &RgbImage, out: &mut RgbImage, page: &Page, s: &Settings) -> Evidence {
    let mut proof = Evidence::default();
    let sequence = page
        .regions
        .iter()
        .any(|r| r.text.to_ascii_uppercase().contains("SEQUENCE"));
    let summary = (sequence && s.remove_dynamic_status && s.remove_values)
        .then(|| sequence_summary(src, page))
        .flatten();
    for r in &page.regions {
        if !automatic(r) || !matches!(r.kind, Kind::Label | Kind::Value | Kind::Status) {
            continue;
        }
        let mut status = false;
        let mut suffix = None;
        let bb = if let Some((_, bb)) = summary
            .as_ref()
            .and_then(|items| items.iter().find(|(uid, _)| *uid == r.uid))
        {
            status = true;
            Some(*bb)
        } else if s.remove_dynamic_status && r.text.starts_with("SEQ STATUS:") {
            status = true;
            message(src, page, r)
        } else if !s.remove_values {
            None
        } else if sequence && r.kind == Kind::Value && r.text.len() <= 3 && s.remove_dynamic_status
        {
            active_step(src, page, r)
        } else if sequence
            && (r.text.trim().starts_with(['<', '>']) || r.text.trim().ends_with("VALVE OPEN"))
        {
            threshold_bounds(src, page, r)
        } else if r.text.ends_with("mm") {
            level_bounds(src, page, r)
        } else if let Some((v, u)) = set_bounds(src, page, r) {
            suffix = Some(u);
            Some(v)
        } else {
            None
        };
        let Some(bb) = bb else {
            continue;
        };
        let Some(bg) = unambiguous(src, bb) else {
            continue;
        };
        if blocked(page, src, bb) {
            continue;
        }
        for y in bb.1..bb.3 {
            for x in bb.0..bb.2 {
                out.put_pixel(x, y, bg);
            }
        }
        if let Some((l, t, right, b)) = suffix {
            // Keep the first stroke of a touching unit independently of the OCR split.
            if !s.remove_units && !blocked(page, src, (l, t, right, b)) {
                for y in t..b {
                    for x in l..right {
                        out.put_pixel(x, y, *src.get_pixel(x, y));
                    }
                }
            }
        }
        proof.cleaned.push((r.uid, bb, bg, status));
    }
    proof
}
impl Evidence {
    pub(super) fn check(&self, img: &RgbImage, report: &mut validation::Report) {
        for &(uid, (l, t, r, b), bg, status) in &self.cleaned {
            let residual =
                (t..b).any(|y| (l..r).any(|x| luma(img.get_pixel(x, y).0).abs_diff(bg[0]) > 12));
            if residual {
                if !report.residuals.contains(&(uid, status)) {
                    report.residuals.push((uid, status));
                    if status {
                        report.remaining_status += 1;
                    } else {
                        report.remaining_values += 1;
                    }
                }
            } else {
                // An unresolved compound also contains the printed unit. Its ink
                // alone cannot re-open an independently verified blank number slot.
                report.pending_regions.retain(|&(id, is_status, label)| {
                    if id != uid {
                        return true;
                    }
                    if is_status {
                        report.pending_status -= 1;
                    } else if label {
                        report.labels -= 1;
                    } else {
                        report.pending -= 1;
                    }
                    false
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn level_rows_are_distinct_from_equipment_tags() {
        assert_eq!(level_digits("HLL 700mm"), Some(3));
        assert_eq!(level_digits("LV OPEN 600mm"), Some(3));
        for t in ["HLL", "LV-201 700mm", "600 mm", "LL 700 psi", "HHLL TYPE"] {
            assert_eq!(level_digits(t), None);
        }
    }
    #[test]
    fn sequence_comparison_preserves_operator_percent_and_crossing_pipe() {
        let mut src = RgbImage::from_pixel(640, 128, Rgb([192; 3]));
        let mut page = Page::new(
            0,
            "sequence".into(),
            crate::model::Source::Image("unused".into()),
        );
        let make = |text: &str, x: u32, y: u32, w: u32| -> Region {
            serde_json::from_value(serde_json::json!({
                "kind":"Label","text":text,"confidence":0.99,"remove":false,
                "rect":{"x":x as f32/640.0,"y":y as f32/128.0,"w":w as f32/640.0,"h":0.25}
            }))
            .unwrap()
        };
        page.regions.push(make("< 6.0 %", 320, 8, 120));
        page.regions.push(make("SEQUENCE", 24, 8, 120));
        page.regions.push(make("RECYCLE VALVE OPEN", 16, 80, 240));
        for (l, r) in [
            (331, 345),
            (357, 369),
            (372, 385),
            (389, 393),
            (395, 408),
            (422, 446),
        ] {
            for x in l..r {
                for y in 85..108 {
                    src.put_pixel(x, y, Rgb([125; 3]));
                }
            }
        }
        for x in 451..640 {
            src.put_pixel(x, 97, Rgb([95; 3]));
        }
        let mut out = src.clone();
        let proof = apply(&src, &mut out, &page, &Settings::default());
        assert_eq!(proof.cleaned.len(), 1);
        for y in 0..128 {
            for x in 0..640 {
                let expected = if (357..408).contains(&x) {
                    Rgb([192; 3])
                } else {
                    *src.get_pixel(x, y)
                };
                assert_eq!(*out.get_pixel(x, y), expected);
            }
        }
    }
    #[test]
    fn unit_ink_is_outside_a_verified_number_but_one_residual_still_blocks() {
        let mut img = RgbImage::from_pixel(90, 30, Rgb([192; 3]));
        let proof = Evidence {
            cleaned: vec![(5, (15, 4, 40, 25), Rgb([192; 3]), false)],
        };
        let mut report = validation::Report {
            pending_regions: vec![(5, false, false), (6, false, false)],
            pending: 2,
            ..Default::default()
        };
        img.put_pixel(40, 13, Rgb([0; 3]));
        proof.check(&img, &mut report);
        assert_eq!(report.pending_regions, vec![(6, false, false)]);
        assert_eq!(report.pending, 1);
        assert_eq!(report.remaining_values, 0);
        img.put_pixel(39, 13, Rgb([0; 3]));
        proof.check(&img, &mut report);
        assert_eq!(report.remaining_values, 1);
    }
}

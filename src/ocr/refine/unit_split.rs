//! Repair an over-wide numeric box only when the original glyphs prove
//! the boundary. Neither recognition nor a removal decision is added here.
use super::*;

#[derive(Clone, Copy)]
struct Glyph {
    left: u32,
    top: u32,
    right: u32,
    bottom: u32,
}

impl Glyph {
    fn height(self) -> u32 {
        self.bottom - self.top
    }
    fn width(self) -> u32 {
        self.right - self.left
    }
}

// Separate vertical runs of core ink. A faint shared antialiasing pixel
// should not join two otherwise well-separated characters.
fn glyphs(img: &RgbImage, area: Glyph, limit: u8) -> Vec<Glyph> {
    let mut runs: Vec<Glyph> = Vec::new();
    for x in area.left..area.right {
        let mut ys = (area.top..area.bottom)
            .filter(|&y| crate::pixel_ops::luma(img.get_pixel(x, y).0) < limit);
        let Some(top) = ys.next() else { continue };
        let bottom = ys.next_back().unwrap_or(top) + 1;
        if let Some(g) = runs.last_mut().filter(|g| g.right == x) {
            g.right = x + 1;
            g.top = g.top.min(top);
            g.bottom = g.bottom.max(bottom);
        } else {
            runs.push(Glyph {
                left: x,
                top,
                right: x + 1,
                bottom,
            });
        }
    }
    runs
}

// In "Deg C" a space before C can win over the true word boundary.
// Require exactly the expected digits, two capitals on the same baseline,
// a lower-case e and a g with its descender below that baseline.
fn degrees(runs: &[Glyph], digits: usize, unit_left: u32) -> Option<u32> {
    let [d, e, g, c] = runs.get(digits..)? else {
        return None;
    };
    let h = d.height();
    let end = runs[digits - 1].right;
    let gap = d.left - end;
    let near = |a: u32, b: u32| a.abs_diff(b) <= h / 6;
    if h < 12
        || unit_left < g.right
        || unit_left > c.left + c.width() / 4
        || !near(c.top, d.top)
        || !near(c.bottom, d.bottom)
        || !near(e.top, g.top)
        || !near(e.bottom, d.bottom)
        || e.top < d.top + h / 6
        || g.bottom < d.bottom + h / 8
        || !(h / 7..=h).contains(&gap)
        || gap <= (e.left - d.right).max(g.left - e.right)
        || ![d, e, g, c]
            .iter()
            .all(|s| (h / 3..=h).contains(&s.width()))
        || !runs[..digits].iter().all(|s| {
            near(s.bottom, d.bottom)
                && (h * 3 / 4..=h * 3 / 2).contains(&s.height())
                && (h / 5..=h).contains(&s.width())
        })
    {
        return None;
    }
    Some(end + gap / 2)
}

fn percent(img: &RgbImage, runs: &[Glyph], unit_left: Option<u32>) -> Option<u32> {
    let [zero, sign] = runs else { return None };
    let h = sign.height();
    let gap = sign.left - zero.right;
    let mid = zero.left + zero.width() / 2;
    let dark = |x, y| crate::pixel_ops::luma(img.get_pixel(x, y).0) < 126;
    if h < 12
        || !(2..=h / 3).contains(&gap)
        || !(h * 2 / 5..=h * 4 / 5).contains(&zero.width())
        || zero.top.abs_diff(sign.top) > h / 8
        || zero.bottom.abs_diff(sign.bottom) > h / 8
        || unit_left.is_some_and(|x| x <= sign.left || x > sign.left + sign.width() / 3)
        || !dark(mid, zero.top)
        || !dark(mid, zero.bottom - 1)
        || !(zero.top + h / 3..zero.top + h * 2 / 3).all(|y| {
            !dark(mid, y)
                && (zero.left..mid).any(|x| dark(x, y))
                && (mid + 1..zero.right).any(|x| dark(x, y))
        })
    {
        return None;
    }
    crate::experion_theme::triangle_text::percent_shape(
        img,
        sign.left as usize,
        sign.top as usize,
        sign.width() as usize,
        h as usize,
    )?;
    Some(zero.right + gap / 2)
}

// Some confirmed readings still arrive as one Status. The operational
// render plan will split these later. Give it the proved numeric prefix
// without creating a Unit, changing the text or granting removal.
fn compound_zero(img: &RgbImage, rows: &[Region], index: usize) -> Option<BoxN> {
    let item = &rows[index];
    if !item.remove
        || !item.independently_confirmed
        || item.number_bbox.is_some()
        || !reliable(item)
        || item.review_choice == Some(ReviewChoice::Keep)
        || item.text.trim().strip_suffix('%')?.trim_end() != "0"
    {
        return None;
    }
    let (w, h) = img.dimensions();
    let (left, top, right, bottom) = item.rect.to_pixel_rect(w, h);
    let area = Glyph {
        left,
        top,
        right,
        bottom,
    };
    if !(12..=140).contains(&area.height())
        || !(area.height()..=3 * area.height()).contains(&area.width())
        || rows
            .iter()
            .enumerate()
            .any(|(i, other)| i != index && other.rect.iou(item.rect) > 0.)
    {
        return None;
    }
    let runs = glyphs(img, area, 126);
    let cut = percent(img, &runs, None)?;
    let pad = runs[1].height() / 3;
    if runs[0].left - left > pad || right - runs[1].right > pad {
        return None;
    }
    let number = BoxN {
        w: cut as f32 / w as f32 - item.rect.x,
        ..item.rect
    };
    number.valid().then_some(number)
}

pub(super) fn apply(img: &RgbImage, rows: &mut [Region]) {
    let (w, h) = img.dimensions();
    if w == 0 || h == 0 {
        return;
    }
    for i in 0..rows.len() {
        let u = &rows[i];
        if u.kind == Kind::Status {
            if let Some(number) = compound_zero(img, rows, i) {
                rows[i].number_bbox = Some(number);
            }
            continue;
        }
        if u.kind != Kind::Unit || !reliable(u) || !u.independently_confirmed || u.remove {
            continue;
        }
        let is_percent = u.text.trim() == "%";
        if !is_percent
            && !u
                .text
                .split_whitespace()
                .collect::<String>()
                .eq_ignore_ascii_case("DegC")
        {
            continue;
        }
        let (x, y, r, b) = u.rect.to_pixel_rect(w, h);
        let mut candidates = rows.iter().enumerate().filter(|(_, v)| {
            if v.kind != Kind::Value
                || !reliable(v)
                || !v.independently_confirmed
                || !v.authorized_for_removal()
                || v.review_choice == Some(ReviewChoice::Keep)
            {
                return false;
            }
            let (_, t, end, base) = v.effective_numeric_rect().to_pixel_rect(w, h);
            x.abs_diff(end) <= (b - y) / 3 && (y + b).abs_diff(t + base) <= (b - y) / 2
        });
        let Some((j, v)) = candidates.next() else {
            continue;
        };
        let text = v.text.trim();
        if candidates.next().is_some()
            || !(1..=6).contains(&text.len())
            || !text.bytes().all(|c| c.is_ascii_digit())
            || (is_percent && text != "0")
        {
            continue;
        }
        let (l, t, end, base) = v.effective_numeric_rect().to_pixel_rect(w, h);
        let area = Glyph {
            left: l,
            top: t.max(y),
            right: r,
            bottom: base.min(b),
        };
        if area.top >= area.bottom
            || l >= x
            || !(12..=140).contains(&area.height())
            || area.width() > area.height() * 12
            || (!is_percent && end - l < text.len() as u32 * (r - x) / 2)
        {
            continue;
        }
        let cut = if is_percent {
            percent(img, &glyphs(img, area, 126), Some(x))
        } else {
            degrees(&glyphs(img, area, 128), text.len(), x)
        };
        let Some(cut) = cut else { continue };
        if cut >= end
            || cut >= x
            || rows.iter().enumerate().any(|(k, row)| {
                if k == i || k == j {
                    return false;
                }
                let (a, t, d, b) = row.rect.to_pixel_rect(w, h);
                let mid = (area.top + area.bottom) / 2;
                a < r && d > l && t <= mid && mid < b
            })
        {
            continue;
        }
        // Keep the pixel boundary stable across floor/ceil conversions.
        let right = (cut as f32 - 0.25) / w as f32;
        let left = (cut as f32 + 0.25) / w as f32;
        let mut number = v.effective_numeric_rect();
        number.w = right - number.x;
        let mut unit = u.rect;
        unit.w += unit.x - left;
        unit.x = left;
        if number.valid() && unit.valid() && right > v.rect.x {
            rows[j].rect.w = right - rows[j].rect.x;
            rows[j].number_bbox = Some(number);
            rows[i].rect = unit;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgb;

    fn pair(value: &str, unit: &str, boundary: u32, end: u32) -> Vec<Region> {
        let rect = |x: u32, r: u32| BoxN {
            x: x as f32 / 256.,
            y: 0.25,
            w: (r - x) as f32 / 256.,
            h: 0.5,
        };
        let v = Region {
            uid: crate::model::new_region_id(),
            text: value.into(),
            kind: Kind::Value,
            confidence: Some(0.99),
            manual: false,
            remove: true,
            number_bbox: Some(rect(8, boundary)),
            rect: rect(8, boundary),
            removal_requested: true,
            numeric_only: true,
            review_choice: Some(ReviewChoice::Remove),
            independently_confirmed: true,
        };
        let mut u = v.clone();
        u.uid = crate::model::new_region_id();
        u.kind = Kind::Unit;
        u.text = unit.into();
        u.remove = false;
        u.removal_requested = false;
        u.numeric_only = false;
        u.number_bbox = None;
        u.rect = rect(boundary, end);
        u.review_choice = Some(ReviewChoice::Keep);
        vec![v, u]
    }

    fn paint(img: &mut RgbImage, x: u32, y: u32, width: u32, height: u32) {
        for j in y..y + height {
            for i in x..x + width {
                img.put_pixel(i, j, Rgb([65; 3]));
            }
        }
    }

    #[test]
    fn degrees_reclaims_three_letters_only_with_a_descender_and_unique_reading() {
        let mut image = RgbImage::from_pixel(256, 64, Rgb([221; 3]));
        for x in [9, 24, 44, 92] {
            paint(&mut image, x, 18, 12, 22);
        }
        for x in [59, 72] {
            paint(&mut image, x, 25, 10, 15);
        }
        let mut rows = pair("30", "Deg C", 89, 107);
        apply(&image, &mut rows);
        assert_eq!(rows[0].rect.to_pixel_rect(256, 64).2, 89);
        paint(&mut image, 79, 40, 3, 6);
        let mut duplicate = rows.clone();
        duplicate.push(rows[0].clone());
        apply(&image, &mut duplicate);
        assert_eq!(duplicate[1].rect.to_pixel_rect(256, 64).0, 89);
        apply(&image, &mut rows);
        assert_eq!(rows[0].rect.to_pixel_rect(256, 64).2, 40);
        assert_eq!(
            rows[0].effective_numeric_rect().to_pixel_rect(256, 64).2,
            40
        );
        assert_eq!(rows[1].rect.to_pixel_rect(256, 64).0, 40);
        assert_eq!(rows[1].rect.to_pixel_rect(256, 64).2, 107);
    }

    #[test]
    fn zero_percent_needs_a_separate_zero_both_rings_and_the_slash() {
        let mut image = RgbImage::from_pixel(256, 64, Rgb([192; 3]));
        for (x, y, w, h) in [(8, 18, 16, 27), (31, 18, 10, 12), (48, 33, 12, 12)] {
            paint(&mut image, x, y, w, 3);
            paint(&mut image, x, y + h - 3, w, 3);
            paint(&mut image, x, y, 3, h);
            paint(&mut image, x + w - 3, y, 3, h);
        }
        let mut rows = pair("0", "%", 35, 60);
        let mut state = pair("0%", "%", 60, 70).remove(0);
        state.kind = Kind::Status;
        state.numeric_only = false;
        state.number_bbox = None;
        state.review_choice = None;
        state.removal_requested = false;
        let mut compound = vec![state.clone()];
        apply(&image, &mut compound);
        assert_eq!(compound[0], state, "missing slash");
        apply(&image, &mut rows);
        assert_eq!(rows[1].rect.to_pixel_rect(256, 64).0, 35);
        for j in 0..27 {
            paint(&mut image, 48 - j * 9 / 26, 18 + j, 3, 1);
        }
        for change in 0..5 {
            let mut protected = compound.clone();
            match change {
                0 => protected[0].manual = true,
                1 => protected[0].review_choice = Some(ReviewChoice::Keep),
                2 => protected[0].remove = false,
                3 => protected[0].independently_confirmed = false,
                _ => protected.push(state.clone()),
            }
            let before = protected.clone();
            apply(&image, &mut protected);
            assert_eq!(protected, before);
        }
        apply(&image, &mut compound);
        let (number, unit) = processing::reading_geometry(None, &compound[0], "0", "%").unwrap();
        assert_eq!(number.to_pixel_rect(256, 64).2, 27);
        assert_eq!(unit.to_pixel_rect(256, 64).0, 27);
        state.number_bbox = Some(number);
        assert_eq!(compound, vec![state]);
        let mut manual = rows.clone();
        manual[1].manual = true;
        apply(&image, &mut manual);
        assert_eq!(manual[1].rect.to_pixel_rect(256, 64).0, 35);
        apply(&image, &mut rows);
        assert_eq!(
            rows[0].effective_numeric_rect().to_pixel_rect(256, 64).2,
            27
        );
        assert_eq!(rows[1].rect.to_pixel_rect(256, 64).0, 27);
    }
}

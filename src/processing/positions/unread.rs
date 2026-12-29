//! A valve opening may be absent from OCR, or its final zero may straddle
//! the OCR cut. Find the valve in the immutable crop and prove both glyphs
//! independently. No OCR record is created and no unit is redrawn.
use super::*;

mod crossed;

pub(in crate::processing) fn erase(
    src: &RgbImage,
    out: &mut RgbImage,
    page: &Page,
    canvas: [u8; 3],
    edges: &[(u32, u32)],
) {
    let tone = luma(canvas);
    if !(170..=215).contains(&tone) || px_sat(canvas) > 12 || src.dimensions() != out.dimensions() {
        return;
    }
    crossed::erase(src, out, page, canvas, edges);
    let Some(rails) = rails(src) else { return };
    for (i, &(vertical, a, x, n)) in rails.iter().enumerate() {
        for &(other, b, u, m) in &rails[i + 1..] {
            if other != vertical || (b - a) * 20 >= 33 * n {
                break;
            }
            if (b - a) * 10 <= 11 * n || u.abs_diff(x) > 3 || m.abs_diff(n) > 3 {
                continue;
            }
            // Each end of a valve has two diagonal strokes converging
            // towards the stem. A rectangular frame cannot qualify.
            let diagonal = |side| {
                let ink = |d| {
                    if vertical {
                        dark(src, side, x + d)
                    } else {
                        dark(src, x + d, side)
                    }
                };
                (n / 12..n / 3).any(ink)
                    && (2 * n / 3..11 * n / 12).any(ink)
                    && !(n / 3..2 * n / 3).any(ink)
            };
            if !diagonal(a + n / 4) || !diagonal(b - n / 4) {
                continue;
            }
            let mid = (a + b) / 2;
            let candidate = if vertical {
                field(
                    src,
                    mid.saturating_sub(n / 2),
                    mid + 4 * n / 5,
                    x + n + 1,
                    x + n + 1 + 2 * n / 3,
                    n,
                    (mid.saturating_sub(n / 2), mid + 4 * n / 5),
                )
            } else {
                let top = mid.saturating_sub(n / 3);
                let end = mid + n / 3;
                let left = field(
                    src,
                    x.saturating_sub(3 * n / 4),
                    x + n / 4,
                    top,
                    end,
                    n,
                    (x.saturating_sub(3 * n / 4), x.saturating_sub(n / 7)),
                );
                let right = field(
                    src,
                    x + n + n / 7,
                    x + n + 5 * n / 4,
                    top,
                    end,
                    n,
                    (x + n + n / 4, x + n + 3 * n / 4),
                );
                left.xor(right)
            };
            let Some(field) = candidate else { continue };
            field.clear(src, out, page, canvas, edges);
        }
    }
}

fn dark(src: &RgbImage, x: u32, y: u32) -> bool {
    luma(src.get_pixel(x, y).0) < 88
}

// Measure the two directions in one scan. Long straight strokes of
// multiple thickness count only once. Skip excessively dense drawings.
fn rails(src: &RgbImage) -> Option<Vec<(bool, u32, u32, u32)>> {
    let mut lines = Vec::new();
    let mut columns = vec![0u32; src.width() as usize];
    for (y, row) in src.rows().enumerate() {
        let y = y as u32;
        let mut row_length = 0;
        for (i, p) in row.enumerate() {
            let x = i as u32;
            if luma(p.0) < 78 {
                row_length += 1;
                columns[i] += 1;
                continue;
            }
            if (35..=150).contains(&row_length) {
                let start = x - row_length;
                if y > 0
                    && !(dark(src, start + row_length / 4, y - 1)
                        && dark(src, start + 3 * row_length / 4, y - 1))
                {
                    lines.push((false, y, start, row_length));
                }
            }
            let height = columns[i];
            if (35..=150).contains(&height) {
                let start = y - height;
                if x > 0
                    && !(dark(src, x - 1, start + height / 4)
                        && dark(src, x - 1, start + 3 * height / 4))
                {
                    lines.push((true, x, start, height));
                }
            }
            if lines.len() > 8192 {
                return None;
            }
            row_length = 0;
            columns[i] = 0;
        }
    }
    lines.sort_unstable();
    Some(lines)
}

struct Field {
    left: u32,
    right: u32,
    top: u32,
    bottom: u32,
    sign_center: u32,
    ten: bool,
    divider: Option<(u32, u32)>,
}

// Exception for a straight pipe dividing two different canvases. Its
// width must extend past both glyphs, its thickness must be uniform and
// the canvas on each side must be constant. Never interpolate this band.
fn divider(src: &RgbImage, l: u32, r: u32, top: u32, end: u32, n: u32) -> Option<(u32, u32)> {
    let pipe = |j| {
        let c = src.get_pixel(l, j);
        luma(c.0) < 32 && px_sat(c.0) <= 8 && (l..r).all(|i| src.get_pixel(i, j) == c)
    };
    let start = (top..end).find(|&j| pipe(j))?;
    let stop = (start..end).find(|&j| !pipe(j))?;
    if !(n * 3 / 20..=n / 4).contains(&(start - top)) || !(2..=n / 14).contains(&(stop - start)) {
        return None;
    }
    let a = src.get_pixel(l, top).0;
    let b = src.get_pixel(l, stop).0;
    if ![a, b]
        .into_iter()
        .all(|p| px_sat(p) <= 8 && (170..=215).contains(&luma(p)))
        || !(8..=32).contains(&luma(a).abs_diff(luma(b)))
    {
        return None;
    }
    Some((start, stop))
}

fn field(
    src: &RgbImage,
    l: u32,
    r: u32,
    start: u32,
    end: u32,
    n: u32,
    (p, q): (u32, u32),
) -> Option<Field> {
    if l < n / 3 || r >= src.width() || start == 0 || end >= src.height() || p >= q {
        return None;
    }
    // The baseline can touch a downward triangle (long rim) or the
    // tip of an upward triangle. Neither belongs to the digit.
    let hot = |j| (p..q).any(|i| dark(src, i, j));
    let top = (start..end).find(|&j| hot(j))?;
    let divider = divider(src, l, r, top, end, n);
    let pipe = |j| divider.is_some_and(|(a, b)| (a..b).contains(&j));
    let bottom = (top + 1..end).find(|&j| {
        if pipe(j) {
            return false;
        }
        if !hot(j) {
            return true;
        }
        let mut run = 0;
        let mut count = 0;
        let rim = (l - n / 3..r).any(|i| {
            if dark(src, i, j) {
                count += u32::from(i >= l);
                run += 1;
            } else {
                run = 0;
            }
            run > 3 * n / 8
        });
        rim || count < n / 12
    })?;
    let h = bottom - top;
    if !(n * 3 / 10..=n / 2).contains(&h) {
        return None;
    }
    if divider.is_some_and(|(a, b)| a < top + h / 3 || b > top + h * 2 / 3 || pipe(top + h / 2)) {
        return None;
    }
    let core = |i| (top..bottom).any(|j| !pipe(j) && dark(src, i, j));
    let mut spans = [(0, 0); 3];
    let mut count = 0;
    let mut i = l;
    while i < r {
        if !core(i) {
            i += 1;
            continue;
        }
        let start = i;
        while i < r && core(i) {
            i += 1;
        }
        *spans.get_mut(count)? = (start, i);
        count += 1;
    }
    if count < 2 {
        return None;
    }
    let (sign, end) = spans[count - 1];
    let (z, e) = spans[count - 2];
    let w = e - z;
    let mid = z + w / 2;
    // Require the entire visible part of the centre to be open. The
    // optional pipe must itself extend through both outer margins.
    if w * 20 < h * 9
        || w * 6 > h * 5
        || sign - e > h / 3
        || !dark(src, mid, top)
        || !dark(src, mid, bottom - 1)
        || !(top + h / 3..top + 2 * h / 3)
            .filter(|&j| !pipe(j))
            .all(|j| {
                luma(src.get_pixel(mid, j).0) >= 166
                    && (z..z + 2 * w / 5).any(|i| dark(src, i, j))
                    && (e - 2 * w / 5..e).any(|i| dark(src, i, j))
            })
    {
        return None;
    }
    crate::experion_theme::triangle_text::percent_shape(
        src,
        sign as usize,
        top as usize,
        (end - sign) as usize,
        h as usize,
    )?;
    let (first, stop) = spans[0];
    if let Some((a, b)) = divider {
        if count != 2
            || first < l + h / 4
            || end + h / 4 > r
            || !(top..bottom).filter(|&j| !pipe(j)).all(|j| {
                let expected = src.get_pixel(l, if j < a { top } else { b });
                (l..first - h / 6).all(|i| src.get_pixel(i, j) == expected)
            })
        {
            return None;
        }
    }
    if count == 3
        && (stop - first > h / 2
            || z - stop > h / 2
            || !(first..stop).any(|i| (top..bottom).all(|j| dark(src, i, j))))
    {
        return None;
    }
    if first < h / 2 || (first - h / 2..first).any(core) {
        return None;
    }
    Some(Field {
        left: first - h / 6 - 1,
        right: digit_stop(src, e, sign, top, bottom),
        top,
        bottom,
        sign_center: (sign + end) / 2,
        ten: count == 3,
        divider,
    })
}

impl Field {
    fn clear(
        &self,
        src: &RgbImage,
        out: &mut RgbImage,
        page: &Page,
        canvas: [u8; 3],
        edges: &[(u32, u32)],
    ) {
        let &Field {
            left,
            right,
            top,
            bottom,
            sign_center,
            ten,
            divider,
        } = self;
        let (w, h) = src.dimensions();
        if !(left..right).any(|i| (top..bottom).any(|j| dark(out, i, j))) {
            return;
        }
        let occupied = page.regions.iter().any(|r| {
            let Some(area) = r.rect.clipped_local(page.crop) else {
                return false;
            };
            let (x, y, end, base) = area.to_pixel_rect(w, h);
            if end <= left || x >= right || base <= top || y >= bottom {
                return false;
            }
            if r.manual {
                return true;
            }
            // A pipe may fragment OCR into two weak, conflicting half-
            // height reads, both ending at the divider. Require numeric
            // evidence, no decision, and no overlap with a full glyph.
            if let Some((a, b)) = divider {
                if r.review_choice.is_none()
                    && !r.remove
                    && !r.independently_confirmed
                    && matches!(r.kind, Kind::Value | Kind::Label)
                    && r.confidence.unwrap_or(1.0) < 0.75
                    && r.text.chars().count() <= 4
                    && r.text.bytes().any(|c| c.is_ascii_digit())
                    && base - y <= (bottom - top) * 3 / 4
                    && ((y < a && (a..=b).contains(&base)) || ((a..=b).contains(&y) && base > b))
                {
                    return false;
                }
            }
            match r.kind {
                Kind::Value => {
                    !r.independently_confirmed
                        || !r.authorized_for_removal()
                        || r.text.trim() != if ten { "10" } else { "0" }
                }
                // The OCR box can extend into the last zero. The measured
                // left fringe of the percent itself remains out of bounds.
                Kind::Unit => r.text.trim() != "%" || !(x..end).contains(&sign_center),
                Kind::Label => {
                    r.review_choice.is_some()
                        || r.confidence.unwrap_or(1.0) >= 0.2
                        || !matches!(r.text.trim(), "-" | "—" | "–")
                }
                _ => true,
            }
        });
        if occupied {
            return;
        }
        let fill = |y| match divider {
            None => canvas,
            Some((a, b)) => src.get_pixel(left, if y < a { top } else { b }).0,
        };
        let visible = |j| !divider.is_some_and(|(a, b)| (a..b).contains(&j));
        let background = |x, j| {
            let p = src.get_pixel(x, j).0;
            px_sat(p) <= 12 && luma(p).abs_diff(luma(fill(j))) <= 8
        };
        if !(top..bottom)
            .filter(|&j| visible(j))
            .all(|j| background(left, j))
            || !(left..right).all(|i| background(i, top - 1))
        {
            return;
        }
        let points = (top..bottom)
            .filter(|&j| visible(j))
            .flat_map(|j| (left..right).map(move |i| (i, j)))
            .filter(|&(i, j)| luma(src.get_pixel(i, j).0) < luma(fill(j)));
        if points.clone().any(|p| edges.binary_search(&p).is_ok()) {
            return;
        }
        for (i, j) in points {
            if luma(out.get_pixel(i, j).0) < luma(fill(j)) {
                out.put_pixel(i, j, Rgb(fill(j)));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const CANVAS: [u8; 3] = [192; 3];
    const BLACK: Rgb<u8> = Rgb([0; 3]);

    fn drawing(ten: bool) -> (RgbImage, RgbImage) {
        let mut expected = RgbImage::from_pixel(300, 250, Rgb(CANVAS));
        for y in [82, 182] {
            for x in 80..152 {
                expected.put_pixel(x, y, BLACK);
            }
            for d in 1..=50 {
                let yy = if y == 82 { y + d } else { y - d };
                for x in [80 + d * 7 / 10, 151 - d * 7 / 10] {
                    expected.put_pixel(x, yy, BLACK);
                }
            }
        }
        for (x, y) in [(203, 117), (221, 134)] {
            for i in 0..12 {
                for j in 0..13 {
                    if !(3..9).contains(&i) || !(3..10).contains(&j) {
                        expected.put_pixel(x + i, y + j, BLACK);
                    }
                }
            }
        }
        for j in 0..30 {
            for i in 0..3 {
                expected.put_pixel(227 + i - j * 3 / 5, 117 + j, BLACK);
            }
        }
        // Adjacent alarm rim. Even when it touches, no rim point belongs to the number.
        for x in 176..220 {
            expected.put_pixel(x, 147, BLACK);
        }
        let mut src = expected.clone();
        for j in 0..30 {
            for i in 0..18 {
                if !(4..14).contains(&i) || !(3..27).contains(&j) {
                    src.put_pixel(179 + i, 117 + j, BLACK);
                }
            }
            if ten {
                for i in 0..4 {
                    src.put_pixel(168 + i, 117 + j, BLACK);
                }
            }
        }
        (src, expected)
    }

    fn page() -> Page {
        Page::new(
            0,
            "valve".into(),
            crate::model::Source::Image("unused".into()),
        )
    }

    #[test]
    fn unread_opening_requires_an_intact_zero_unit_and_valve() {
        for ten in [false, true] {
            let (src, expected) = drawing(ten);
            let mut out = src.clone();
            erase(&src, &mut out, &page(), CANVAS, &[]);
            assert!(out == expected);
            for (x, y, color) in [
                (120, 82, Rgb(CANVAS)),
                (188, 117, Rgb(CANVAS)),
                (188, 132, BLACK),
                (207, 124, BLACK),
                (175, 132, BLACK),
            ] {
                let mut invalid = src.clone();
                invalid.put_pixel(x, y, color);
                let mut out = invalid.clone();
                erase(&invalid, &mut out, &page(), CANVAS, &[]);
                assert!(out == invalid, "ambiguous opening at {x} {y}");
            }
            let mut out = src.clone();
            erase(&src, &mut out, &page(), CANVAS, &[(179, 130)]);
            assert!(out == src);
        }
    }

    #[test]
    fn unread_zero_straddling_two_canvases_keeps_every_pipe_pixel() {
        let (mut src, mut expected) = drawing(false);
        for img in [&mut src, &mut expected] {
            for j in 0..133 {
                for i in 0..img.width() {
                    if img.get_pixel(i, j).0 == CANVAS {
                        img.put_pixel(i, j, Rgb([210; 3]));
                    }
                }
            }
            for j in 133..136 {
                for i in 150..270 {
                    img.put_pixel(i, j, BLACK);
                }
            }
        }
        let mut out = src.clone();
        erase(&src, &mut out, &page(), CANVAS, &[(181, 134)]);
        assert!(out == expected);
        // An interrupted line must not be classified as a divider.
        src.put_pixel(193, 134, Rgb(CANVAS));
        let mut out = src.clone();
        erase(&src, &mut out, &page(), CANVAS, &[]);
        assert!(out == src);
    }

    #[test]
    fn unread_opening_respects_review_and_intersecting_lines() {
        let (mut src, _) = drawing(false);
        let mut reviewed = page();
        reviewed.regions.push(crate::model::Region {
            uid: crate::model::new_region_id(),
            kind: Kind::Value,
            text: "0".into(),
            rect: BoxN {
                x: 0.6,
                y: 0.47,
                w: 0.06,
                h: 0.12,
            },
            manual: true,
            remove: false,
            numeric_only: true,
            number_bbox: None,
            confidence: None,
            independently_confirmed: false,
            removal_requested: false,
            review_choice: Some(crate::model::ReviewChoice::Keep),
        });
        let mut out = src.clone();
        erase(&src, &mut out, &reviewed, CANVAS, &[]);
        assert!(out == src);
        for x in 145..260 {
            src.put_pixel(x, 130, BLACK);
        }
        let mut out = src.clone();
        erase(&src, &mut out, &page(), CANVAS, &[]);
        assert!(out == src);
    }
}

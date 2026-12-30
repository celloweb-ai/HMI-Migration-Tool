//! Supplemental cleanup of recessed HMI readouts. A recognized word alone
//! is insufficient: the original must also prove the surface and boundaries.
//! All coordinates are local to the cropped, pre-resampling source.
use super::*;
use crate::model::{Region, ReviewChoice};
use image::GrayImage;

pub(crate) type Rect = (u32, u32, u32, u32);

fn compact(s: &str) -> String {
    s.chars()
        .filter(|c| !c.is_ascii_whitespace() && *c != '_')
        .map(|c| c.to_ascii_uppercase())
        .collect()
}

pub(super) fn state(s: &str) -> bool {
    matches!(
        compact(s).as_str(),
        "NLOCAL"
            | "NLOCAI" // OCR confusion between L and I
            | "MANHMI"
            | "NHMI"
            | "NICSS"
            | "NREACT"
            | "NPERM"
            | "NORMAL"
            | "SELECTED"
            | "ENABLE"
            | "DISABLE"
            | "HEALTHY"
            | "INACTIVE"
            | "ACTIVE"
            | "NRUN"
            | "NACK"
    )
}

struct Word<'a> {
    region: &'a Region,
    text: String,
    rect: Rect,
}

fn pinned(r: &Region) -> bool {
    r.kind == Kind::Protect
        || (r.manual && (!r.remove || r.review_choice == Some(ReviewChoice::Keep)))
        || r.review_choice == Some(ReviewChoice::Pending)
}

fn bright(p: Rgb<u8>) -> bool {
    (214..=232).contains(&p[0]) && px_sat(p.0) <= 5
}

// Find a continuous vertical strip of face color next to the text. The
// horizontal edges must span the complete original text. This excludes
// navigation arrows, table captions, ordinary gray labels and title bands.
pub(super) fn chamber(src: &RgbImage, (l, t, r, b): Rect) -> Option<Rect> {
    let (w, h) = src.dimensions();
    if l >= r || t >= b || r > w || b > h {
        return None;
    }
    let g = b - t;
    if !(6..=160).contains(&g) || r - l > g * 17 {
        return None;
    }
    let on = |x, y| bright(*src.get_pixel(x, y));
    let mid = (t + b) / 2;
    let x = (l.saturating_sub(2 * g)..l.saturating_sub(g / 5))
        .rev()
        .find(|&x| on(x, mid) && on(x, mid - g / 5) && on(x, mid + g / 5))?;
    let mut top = mid;
    let mut bottom = mid + 1;
    while top > mid.saturating_sub(2 * g) && on(x, top - 1) {
        top -= 1;
    }
    while bottom < h.min(mid + 2 * g) && on(x, bottom) {
        bottom += 1;
    }
    let height = bottom - top;
    if top == 0 || bottom >= h || height < 8 || height * 2 < g || height > g * 3 {
        return None;
    }
    let mut a = x;
    let mut c = x + 1;
    let stripe = |i| on(i, top + height / 12) || on(i, bottom - 1 - height / 12);
    while a > 0 && x - a < 12 * height && stripe(a - 1) {
        a -= 1;
    }
    while c < w && c - x < 12 * height && stripe(c) {
        c += 1;
    }
    if a == 0
        || c >= w
        || c - a < height * 3
        || c - a > height * 11
        || c + height / 3 < r
        || l + height / 3 < a
        || c - a > 1200
    {
        return None;
    }
    let rim = |y| {
        (a..c)
            .filter(|&i| luma(src.get_pixel(i, y).0) < 211)
            .count() as u32
    };
    if rim(top) * 4 > c - a || rim(top - 1) * 2 < c - a || rim(bottom) * 2 < c - a {
        return None;
    }
    Some((a, top, c, bottom))
}

fn erase(out: &mut RgbImage, guard: &GrayImage, (a, b, c, d): Rect, paper: Rgb<u8>) {
    for y in b..d {
        for x in a..c {
            if guard.get_pixel(x, y)[0] == 0 {
                out.put_pixel(x, y, paper);
            }
        }
    }
}

#[derive(Default)]
pub(super) struct Rails {
    pub(super) pixels: std::collections::HashSet<(u32, u32)>,
    pub(super) limited: bool,
}

fn clear_state(
    src: &RgbImage,
    out: &mut RgbImage,
    guard: &GrayImage,
    word: &Word<'_>,
    dash: bool,
    rails: &mut Rails,
) {
    let Some((a, t, c, b)) = chamber(src, word.rect) else {
        return;
    };
    let h = b - t;
    if c.abs_diff(word.rect.2) > h / 2 || word.rect.0 <= a {
        return;
    }
    let start = (word.rect.0.saturating_sub(h / 3)).max(a + 1);
    let mut ink = 0;
    let mut first = c;
    let mut last = start;
    for x in start..c {
        for y in t..b {
            let p = src.get_pixel(x, y).0;
            // The text renderer uses red/blue subpixel edges even on
            // achromatic letters. A saturated alarm icon is a veto.
            if px_sat(p) > 170 {
                return;
            }
            if luma(p) < 100 {
                ink += 1;
                first = first.min(x);
                last = last.max(x);
            }
        }
    }
    if ink == 0 || c - last > h / 3 + 1 {
        return;
    }
    if dash {
        if last - first >= h / 2 || ink * 6 > h * h {
            return;
        }
    } else if last - first < h || ink < h {
        return;
    }
    // Include underscores which often fall outside the OCR box.
    let paper = *src.get_pixel(start, t);
    if bright(paper) {
        erase(out, guard, (start, t, c, b), paper);
        if matches!(
            word.text.as_str(),
            "NLOCAL" | "NLOCAI" | "NICSS" | "NHMI" | "NPERM" | "NREACT"
        ) {
            restore_underscore(src, out, guard, (word.rect.0, t, c, b), rails);
        }
    }
}

// In a few fonts the underscore after N is printed entirely on the lower
// bevel. Require the shape of a thin isolated black bar, identical on each
// rail row, with untouched rail shoulders and a blank face and canvas.
fn restore_underscore(
    src: &RgbImage,
    out: &mut RgbImage,
    guard: &GrayImage,
    (l, t, c, b): Rect,
    rails: &mut Rails,
) {
    let h = b - t;
    if l + 2 * h > c || b + h / 8 >= src.height() {
        return;
    }
    let rail = Rgb([150; 3]);
    let row = |x| *src.get_pixel(x, b);
    let Some(start) = (l..l + h).find(|&x| row(x) != rail) else {
        return;
    };
    let Some(end) = (start..l + 2 * h).find(|&x| row(x) == rail) else {
        return;
    };
    if start - l < h / 3
        || !(h / 3..=h * 3 / 4).contains(&(end - start))
        || (start..end)
            .any(|x| px_sat(row(x).0) > 4 || row(x)[0] >= 150 || !bright(*src.get_pixel(x, b - 1)))
        || (start..end).filter(|&x| row(x)[0] < 40).count() * 3 < h as usize
    {
        return;
    }
    let pad = h / 6;
    let stop = (b..b + h / 8)
        .take_while(|&y| {
            (start - pad..end + pad).all(|x| {
                let expected = if (start..end).contains(&x) {
                    row(x)
                } else {
                    rail
                };
                *src.get_pixel(x, y) == expected
            })
        })
        .count() as u32
        + b;
    if stop > b && (start - pad..end + pad).all(|x| src.get_pixel(x, stop).0 == [192; 3]) {
        if (b..stop).any(|y| (start..end).any(|x| guard.get_pixel(x, y)[0] != 0)) {
            return;
        }
        // Measure the complete rail, including both shoulders, from the source.
        let cols = start - pad..end + pad;
        if rails.pixels.len() + cols.len() * (stop - b) as usize > 8192 {
            rails.limited = true;
            return;
        }
        for y in b..stop {
            rails.pixels.extend(cols.clone().map(|x| (x, y)));
        }
        erase(out, guard, (start, b, end, stop), rail);
    }
}

// An isolated quality word or service message sits on the gray canvas.
// Restrict the edit to the one line of ink enclosed by blank rows/columns.
fn clear_line(src: &RgbImage, out: &mut RgbImage, guard: &GrayImage, (l, t, r, b): Rect) {
    let (w, h) = src.dimensions();
    let g = b - t;
    if !(6..=140).contains(&g) || r - l > g * 28 {
        return;
    }
    let (a, u, c, d) = (
        l.saturating_sub(g / 4),
        t.saturating_sub(g / 4),
        (r + g / 4).min(w),
        (b + g / 4).min(h),
    );
    let paper = *src.get_pixel(a, u);
    if !(184..=201).contains(&paper[0]) || px_sat(paper.0) > 4 {
        return;
    }
    let blank = |x, y| color_dist(src.get_pixel(x, y).0, paper.0) < 6.;
    let Some(top) = (u..(t + b) / 2)
        .rev()
        .find(|&y| (l..r).all(|x| blank(x, y)))
    else {
        return;
    };
    let Some(bottom) = ((t + b) / 2..d).find(|&y| (l..r).all(|x| blank(x, y))) else {
        return;
    };
    let Some(left) = (a..=l).rev().find(|&x| (top..bottom).all(|y| blank(x, y))) else {
        return;
    };
    let Some(right) = (r.saturating_sub(1)..c).find(|&x| (top..bottom).all(|y| blank(x, y))) else {
        return;
    };
    if bottom - top < g / 3
        || (top..bottom).any(|y| (left..right).any(|x| px_sat(src.get_pixel(x, y).0) > 18))
    {
        return;
    }
    erase(out, guard, (left, top, right, bottom), paper);
}

// The black video-inverse plate can extend across the top rule, ending
// immediately before rpm. Infer the two colors independently from the
// untouched segments of that same row on either side of the plate.
pub(crate) fn inverse_bounds(src: &RgbImage, (l, t, r, b): Rect) -> Option<Rect> {
    let (w, h) = src.dimensions();
    let g = r.checked_sub(l)?;
    if !(9..=175).contains(&g)
        || l < 3 * g
        || r.saturating_add(g) >= w
        || t < 2
        || b <= t
        || b.saturating_add(2) >= h
    {
        return None;
    }
    let dark = |x, y| luma(src.get_pixel(x, y).0) < 42 && px_sat(src.get_pixel(x, y).0) < 15;
    let mid = (t + b) / 2;
    // The OCR sometimes merges the last digit into the unit. Choose
    // the solid leading strip instead of relying on the OCR split.
    let seed = (l.saturating_sub(4 * g)..l - g)
        .find(|&x| (mid.saturating_sub(g / 4)..(mid + g / 4).min(h)).all(|y| dark(x, y)))?;
    let mut top = mid;
    let mut bottom = mid + 1;
    while top > mid.saturating_sub(2 * g) && dark(seed, top - 1) {
        top -= 1;
    }
    while bottom < h.min(mid + 2 * g) && dark(seed, bottom) {
        bottom += 1;
    }
    let height = bottom - top;
    if height < 8 || height * 2 < g || height > 2 * g {
        return None;
    }
    let edge = |x| dark(x, top + 1) && dark(x, bottom - 2);
    let mut a = seed;
    let mut c = seed + 1;
    while a > l.saturating_sub(5 * g).max(1) && edge(a - 1) {
        a -= 1;
    }
    while c < r && edge(c) {
        c += 1;
    }
    if a == 0
        || c.abs_diff(l) > g / 3
        || c - a < height * 2
        || c - a > height * 6
        || !bright(*src.get_pixel(a - 1, mid))
        || !bright(*src.get_pixel(c, top + height / 7))
    {
        return None;
    }
    Some((a, top, c, bottom))
}

fn inverse(src: &RgbImage, out: &mut RgbImage, guard: &GrayImage, rect: Rect) {
    let Some((a, top, c, bottom)) = inverse_bounds(src, rect) else {
        return;
    };
    let height = bottom - top;
    let mid = (rect.1 + rect.3) / 2;
    let paper = *src.get_pixel(a - 1, mid);
    for y in top..bottom {
        let side = *src.get_pixel(a - 1, y);
        let fill = if bright(side) {
            paper
        } else if y < top + height / 5 && (100..=210).contains(&side[0]) {
            side
        } else {
            continue;
        };
        erase(out, guard, (a, y, c, y + 1), fill);
    }
}

// A short OCR number box may end one glyph early. Resolve the gap
// preceding the unit against the right edge of the printed suffix. The
// lower-case 'g' descender and the 'b' ascender constrain its width.
pub(crate) fn reading_bounds(
    src: &RgbImage,
    number: Rect,
    unit: Rect,
    pressure: bool,
) -> Option<Rect> {
    let (l, t, r, b) = number;
    let (a, u, c, d) = chamber(src, number)?;
    let h = d - u;
    let (p, _, q, _) = unit;
    if q >= c
        || p <= a
        || q <= p
        || r > p + h / 4
        || p > r + h / 2
        || q - p > h * 2
        || b - t < h / 2
    {
        return None;
    }
    let ink = |x| (u..d).any(|y| luma(src.get_pixel(x, y).0) < 110);
    let end = (p..(q + h / 4).min(c)).rev().find(|&x| ink(x))?;
    let target = if pressure {
        // The measured suffix is wider than the field height. Its
        // descender should cross the baseline of all preceding digits.
        if !(d - h / 5..d)
            .any(|y| (end.saturating_sub(h / 3)..=end).any(|x| luma(src.get_pixel(x, y).0) < 128))
        {
            return None;
        }
        end.saturating_sub(h * 5 / 4)
    } else {
        p
    };
    if p.abs_diff(target) > h * 2 / 3 {
        return None;
    }
    let stop = (target.saturating_sub(h / 6)..=(target + h / 6).min(c - 1))
        .filter(|&x| (u..d).all(|y| bright(*src.get_pixel(x, y))))
        .min_by_key(|&x| x.abs_diff(target))?;
    let start = l.saturating_sub(h / 4).max(a + 1);
    if stop <= start
        || stop >= end
        || (start..stop).any(|x| (u..d).any(|y| px_sat(src.get_pixel(x, y).0) > 20))
    {
        return None;
    }
    if pressure {
        let stem = (stop..end).find(|&x| ink(x))?;
        if stem - stop > h / 4
            || (u..d)
                .filter(|&y| {
                    (stem..=(stem + h / 9).min(end)).any(|x| luma(src.get_pixel(x, y).0) < 130)
                })
                .count()
                * 10
                < h as usize * 4
        {
            return None;
        }
    }
    (start..stop).any(ink).then_some((start, u, stop, d))
}

fn conductivity(s: &str) -> bool {
    s.strip_suffix("μS/CM")
        .or_else(|| s.strip_suffix("µS/CM"))
        .is_some_and(|n| !n.is_empty() && n.parse::<f64>().is_ok())
}

// Conductivity is sometimes returned as a single OCR label. The only
// descender belongs to the initial mu in the unit, even when the number
// is right against it. A completely empty column must still separate them.
fn clear_conductivity(src: &RgbImage, out: &mut RgbImage, guard: &GrayImage, rect: Rect) {
    let Some((a, u, c, d)) = chamber(src, rect) else {
        return;
    };
    let h = d - u;
    let start = rect.0.saturating_sub(h / 5).max(a + 1);
    let end = (rect.2 + h / 5).min(c);
    let dark = |x, y| luma(src.get_pixel(x, y).0) < 110;
    let Some(y) = (d - h / 4..d)
        .rev()
        .find(|&y| (start..end).any(|x| dark(x, y)))
    else {
        return;
    };
    let Some(mu) = (start..end).find(|&x| dark(x, y)) else {
        return;
    };
    if mu - start < h / 4 || !(h * 3 / 2..=h * 3).contains(&(end - mu)) {
        return;
    }
    let Some(gap) = (start..mu)
        .rev()
        .find(|&x| (u..d).all(|y| bright(*src.get_pixel(x, y))))
    else {
        return;
    };
    let Some(base) = (u..y).rev().find(|&y| (start..gap).any(|x| dark(x, y))) else {
        return;
    };
    if y - base < h / 14 || (start..gap).any(|x| (u..d).any(|y| px_sat(src.get_pixel(x, y).0) > 20))
    {
        return;
    }
    erase(out, guard, (start, u, gap, d), *src.get_pixel(gap, u));
}

// The last antialiased stroke of a percentage can fall just inside the
// protected unit box. Find the lightest column before the percent sign,
// and only finish a number whose dark ink was already neutralized.
fn percent_edge(src: &RgbImage, out: &mut RgbImage, guard: &GrayImage, (l, t, r, b): Rect) {
    let g = b - t;
    if r - l < g * 3 / 2 || r - l > g * 4 || l == 0 || r >= src.width() {
        return;
    }
    let paper = Rgb([192; 3]);
    if !(l..r).all(|x| *src.get_pixel(x, t) == paper && *src.get_pixel(x, b - 1) == paper) {
        return;
    }
    let shade = |x| {
        (t..b)
            .map(|y| luma(src.get_pixel(x, y).0))
            .min()
            .unwrap_or_default()
    };
    let Some(split) = (r - g * 6 / 5..r - g * 4 / 5)
        .find(|&x| shade(x) > 140 && shade(x - 1) < 130 && shade(x + 1) > 140)
    else {
        return;
    };
    if !(split..r).any(|x| shade(x) < 90) {
        return;
    }
    let mut source = 0;
    let mut residue = 0;
    for x in l..split {
        for y in t..b {
            let p = *src.get_pixel(x, y);
            if px_sat(p.0) > 8 {
                return;
            }
            if p[0] < 180 {
                source += 1;
                if *out.get_pixel(x, y) != paper {
                    if x + g / 4 < split || *out.get_pixel(x, y) != p {
                        return;
                    }
                    residue += 1;
                }
            }
        }
    }
    if residue > 0 && residue * 10 <= source {
        erase(out, guard, (split - g / 4, t, split, b), paper);
    }
}

// Valve opening without an OCR word: the top edge of the inverted cyan
// alarm triangle locates the two glyphs above it. Require a closed oval,
// a separate wide '%' and gray background on both sides of the oval.
fn valve_zero(src: &RgbImage, out: &mut RgbImage, guard: &GrayImage, (_, t, r, b): Rect) {
    let g = b - t;
    let (w, h) = src.dimensions();
    if !(7..=100).contains(&g) || b + 5 * g >= h || r + 8 * g >= w || r < g {
        return;
    }
    let cyan = |x, y| {
        let p = src.get_pixel(x, y);
        p[0] < 30 && p[1] > 145 && p[2] > 145
    };
    let dark = |x, y| luma(src.get_pixel(x, y).0) < 95;
    for y in b + g..b + 4 * g {
        for x in r..r + 4 * g {
            if !dark(x, y) || dark(x - 1, y) || !cyan(x + g / 2, y + g / 6) {
                continue;
            }
            let width = (x..x + 2 * g).take_while(|&i| dark(i, y)).count() as u32;
            if width < g * 4 / 5 || width > g * 3 / 2 {
                continue;
            }
            let top = (y - g * 3 / 2..y)
                .rev()
                .find(|&j| (x..x + width).all(|i| !dark(i, j)));
            let Some(top) = top else {
                continue;
            };
            let height = y - top - 1;
            if height < g / 2 || height > g {
                continue;
            }
            let ink = |i| (top + 1..y).any(|j| dark(i, j));
            let Some(l) = (x.saturating_sub(height / 2)..x + width / 3).find(|&i| ink(i)) else {
                continue;
            };
            let Some(stop) = (l + 1..x + width).find(|&i| !ink(i)) else {
                continue;
            };
            let Some(sign) = (stop..x + width).find(|&i| ink(i)) else {
                continue;
            };
            let mid = (l + stop) / 2;
            let cy = (top + y) / 2;
            if (stop - l) * 2 < height
                || (stop - l) * 10 > height * 9
                || !(sign + height * 3 / 4..x + width * 2).any(ink)
                || !dark(mid, top + 1)
                || !dark(mid, y - 1)
                || dark(mid, cy)
                || !(l..mid).any(|i| dark(i, cy))
                || !(mid..stop).any(|i| dark(i, cy))
            {
                continue;
            }
            let paper = *src.get_pixel(mid, cy);
            if paper.0 != [192; 3] {
                continue;
            }
            let Some(left) = (l.saturating_sub(height / 3)..l)
                .rev()
                .find(|&i| (top + 1..y).all(|j| *src.get_pixel(i, j) == paper))
            else {
                continue;
            };
            let Some(right) =
                (stop..sign).find(|&i| (top + 1..y).all(|j| *src.get_pixel(i, j) == paper))
            else {
                continue;
            };
            erase(out, guard, (left, top + 1, right, y), paper);
            return;
        }
    }
}

// OCR often omits a lone dash in a remote-command status slot. Require
// an otherwise empty recessed field and a short, flat right-aligned mark.
fn remote_dash(src: &RgbImage, out: &mut RgbImage, guard: &GrayImage, (_, t, r, b): Rect) {
    let g = b - t;
    let Some(x) =
        (r..(r + 16 * g).min(src.width())).find(|&x| bright(*src.get_pixel(x, (t + b) / 2)))
    else {
        return;
    };
    if x + 2 * g >= src.width() {
        return;
    }
    let Some((a, u, c, d)) = chamber(src, (x + g, t, x + 2 * g, b)) else {
        return;
    };
    let h = d - u;
    let (mut left, mut right, mut top, mut bottom) = (c, a, d, u);
    for y in u..d {
        for i in a..c {
            if !bright(*src.get_pixel(i, y)) {
                left = left.min(i);
                right = right.max(i + 1);
                top = top.min(y);
                bottom = bottom.max(y + 1);
            }
        }
    }
    if right > left
        && right - left < h / 2
        && c - left < h / 2
        && bottom - top < h / 5
        && right - left > 2 * (bottom - top)
        && top >= u + h / 3
        && bottom < d
    {
        erase(out, guard, (left, top, right, bottom), *src.get_pixel(a, u));
    }
}

pub(super) fn apply(
    src: &RgbImage,
    out: &mut RgbImage,
    guard: &GrayImage,
    page: &Page,
    settings: &Settings,
) -> Rails {
    let mut rails = Rails::default();
    if src.dimensions() != out.dimensions()
        || src.dimensions() != guard.dimensions()
        || (!settings.remove_values && !settings.remove_dynamic_status)
    {
        return rails;
    }
    let (w, h) = src.dimensions();
    let words: Vec<_> = page
        .regions
        .iter()
        .filter_map(|region| {
            let rect = region.rect.clipped_local(page.crop)?.to_pixel_rect(w, h);
            (rect.2 > rect.0 && rect.3 > rect.1).then(|| Word {
                region,
                rect,
                text: compact(&region.text),
            })
        })
        .collect();
    // On the first pass only the safety mask exists. A kept manual
    // annotation may overlap part of another word. Protect every such
    // pixel, including on the first pass, without copying ordinary pages.
    let mut manual = None;
    for word in words.iter().filter(|v| pinned(v.region)) {
        let mask = manual.get_or_insert_with(|| guard.clone());
        let (l, t, r, b) = word.rect;
        for y in t..b {
            for x in l..r {
                mask.put_pixel(x, y, image::Luma([255]));
            }
        }
    }
    let guard = manual.as_ref().unwrap_or(guard);
    for word in &words {
        let (l, t, r, b) = word.rect;
        let g = b - t;
        if word.region.manual
            || pinned(word.region)
            || word.region.confidence.unwrap_or_default() < 0.82
            || !(5..=180).contains(&g)
            || r - l > g * 32
        {
            continue;
        }
        if settings.remove_dynamic_status && word.region.kind != Kind::Unit {
            let above = |s: &str| {
                words.iter().any(|p| {
                    let (a, _, c, d) = p.rect;
                    p.text.ends_with(s)
                        && d <= t
                        && t - d < g * 5
                        && (l + r).abs_diff(a + c) < c - a
                })
            };
            if word.text.ends_with("REM") {
                remote_dash(src, out, guard, word.rect);
            }
            let dash = word.text == "-";
            if state(&word.text)
                || dash
                || (word.region.kind == Kind::Tag && above("STANDBYSELECTOR"))
            {
                clear_state(src, out, guard, word, dash, &mut rails);
            } else if (word.text == "NOSERVICEMESSAGES" && above("SERVICEMESSAGES"))
                || (word.text == "BAD"
                    && words.iter().any(|v| {
                        (matches!(v.region.kind, Kind::Value | Kind::Unit)
                            || conductivity(&v.text)
                            || (v.text.ends_with("PM")
                                && v.text.starts_with(|ch: char| ch.is_ascii_digit())))
                            && v.rect.2 <= l
                            && l - v.rect.2 < g * 6
                            && (v.rect.1 + v.rect.3).abs_diff(t + b) < g
                    }))
            {
                clear_line(src, out, guard, word.rect);
            } else if word.text == "NONE"
                && words.iter().any(|v| {
                    v.text.starts_with("SEQSTATUS")
                        && v.rect.0 > r
                        && v.rect.0 - r < g * 15
                        && (v.rect.1 + v.rect.3).abs_diff(t + b) < g
                })
            {
                // Combo-box edge is close to the first letter.
                let paper = *src.get_pixel(r, (t + b) / 2);
                let top = t + g / 10;
                if paper.0 == [192; 3] && (top..b).all(|y| *src.get_pixel(r, y) == paper) {
                    erase(out, guard, (l, top, r, b), paper);
                }
            }
        }
        if !settings.remove_values {
            continue;
        }
        // A vertical process line at the left of a low limit can be
        // recognized as I. The next two aligned meters must corroborate
        // the exact decimal text. Keep the line before its first clear gap.
        if word.region.kind == Kind::Label
            && word.text.starts_with('I')
            && word.text.contains('.')
            && word.text[1..].parse::<f64>().is_ok()
            && words
                .iter()
                .filter(|v| {
                    v.region.kind == Kind::Value
                        && v.text == word.text[1..]
                        && v.rect.0.abs_diff(l) < g / 2
                        && v.rect.2.abs_diff(r) < g / 2
                        && v.rect.3 < t
                        && t - v.rect.3 < 18 * g
                })
                .count()
                >= 2
        {
            let run = (l..(l + g / 2).min(r)).find(|&x| {
                (t..b).filter(|&y| src.get_pixel(x, y).0 == [95; 3]).count() * 2 > g as usize
            });
            if let Some(gap) = run.and_then(|x| {
                (x..(l + g / 2).min(r)).find(|&x| (t..b).all(|y| src.get_pixel(x, y).0 == [192; 3]))
            }) {
                clear_line(src, out, guard, (gap, t, r, b));
            }
        }
        if word.region.kind == Kind::Status
            && word.region.remove
            && word
                .text
                .strip_suffix('%')
                .is_some_and(|v| v.parse::<i32>().is_ok())
        {
            percent_edge(src, out, guard, word.rect);
        } else if conductivity(&word.text) {
            clear_conductivity(src, out, guard, word.rect);
        } else if word.text == "RPM" {
            inverse(src, out, guard, word.rect);
        } else if word.text.ends_with("PM") && word.text.starts_with(|ch: char| ch.is_ascii_digit())
        {
            inverse(src, out, guard, (r - (r - l) * 2 / 7, t, r, b));
        } else if word.region.kind == Kind::Tag && crate::model::is_control_valve_tag(&word.text) {
            valve_zero(src, out, guard, word.rect);
        } else if word.region.kind == Kind::Value && word.text.chars().any(|ch| ch.is_ascii_digit())
        {
            if let Some(unit) = words.iter().find(|v| {
                v.region.kind == Kind::Unit
                    && matches!(v.text.as_str(), "BARG" | "%")
                    && v.rect.0.abs_diff(r) < g / 2
                    && (v.rect.1 + v.rect.3).abs_diff(t + b) < g / 2
            }) {
                if let Some(rect) = reading_bounds(src, word.rect, unit.rect, unit.text == "BARG") {
                    erase(
                        out,
                        guard,
                        rect,
                        *src.get_pixel(rect.2, (rect.1 + rect.3) / 2),
                    );
                } else if unit.text == "%"
                    && !unit.region.manual
                    && !pinned(unit.region)
                    && settings.remove_dynamic_status
                    && word.region.independently_confirmed
                    && word.region.number_bbox.is_some()
                    && word.text.parse::<i32>().is_ok()
                    && region_is_removable(word.region, page, settings)
                    && unit.rect.2 > r
                {
                    // assign_opening_numbers changes an opening Status into a
                    // Value before this pass. Recover its full horizontal span
                    // for edge detection, leaving the unit record untouched.
                    percent_edge(src, out, guard, (l, t, unit.rect.2, b));
                }
            }
        }
    }
    rails
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Luma;

    fn field() -> RgbImage {
        RgbImage::from_fn(180, 80, |x, y| {
            Rgb([if (21..139).contains(&x) && (21..39).contains(&y) {
                221
            } else if (20..140).contains(&x) && (20..40).contains(&y) {
                150
            } else {
                192
            }; 3])
        })
    }

    #[test]
    fn status_needs_a_face_and_keeps_the_bottom_bevel() {
        let mut src = field();
        for x in 76..138 {
            src.put_pixel(x, 27, Rgb([0; 3]));
            src.put_pixel(x, 32, Rgb([0; 3]));
        }
        src.put_pixel(86, 38, Rgb([0; 3]));
        let mut out = src.clone();
        let region: Region = serde_json::from_value(serde_json::json!({
            "kind":"Label","text":"N_LOCAL","confidence":0.99,
            "rect":{"x":0.4,"y":0.25,"w":0.3,"h":0.2}
        }))
        .unwrap();
        let word = Word {
            region: &region,
            rect: (75, 23, 139, 37),
            text: compact(&region.text),
        };
        assert!(state(&word.text));
        assert!(!state(&compact("NORMAL STOP")));
        let mut mask = GrayImage::new(180, 80);
        mask.put_pixel(84, 27, Luma([255]));
        clear_state(&src, &mut out, &mask, &word, false, &mut Rails::default());
        let mut expected = field();
        expected.put_pixel(84, 27, Rgb([0; 3]));
        assert_eq!(out, expected);
        let bare = RgbImage::from_pixel(180, 80, Rgb([192; 3]));
        assert_eq!(chamber(&bare, word.rect), None);
    }

    #[test]
    fn percent_edge_only_finishes_a_partially_erased_value() {
        let mut src = RgbImage::from_pixel(80, 30, Rgb([192; 3]));
        for y in 5..21 {
            for x in 12..34 {
                src.put_pixel(x, y, Rgb([0; 3]));
            }
            src.put_pixel(39, y, Rgb([0; 3]));
            src.put_pixel(36, y, Rgb([166; 3]));
        }
        src.put_pixel(35, 6, Rgb([103; 3]));
        let mut out = src.clone();
        let mask = GrayImage::new(80, 30);
        percent_edge(&src, &mut out, &mask, (10, 3, 57, 23));
        assert_eq!(out, src);
        erase(&mut out, &mask, (10, 3, 35, 23), Rgb([192; 3]));
        percent_edge(&src, &mut out, &mask, (10, 3, 57, 23));
        assert_eq!(*out.get_pixel(35, 6), Rgb([192; 3]));
        assert_eq!(*out.get_pixel(36, 6), Rgb([166; 3]));
        assert_eq!(*out.get_pixel(39, 6), Rgb([0; 3]));
    }

    #[test]
    fn split_opening_value_clears_the_last_stroke_before_protecting_percent() {
        let mut src = RgbImage::from_pixel(128, 64, Rgb([192; 3]));
        for y in 6..22 {
            for x in 12..34 {
                src.put_pixel(x, y, Rgb([0; 3]));
            }
            src.put_pixel(36, y, Rgb([166; 3]));
            src.put_pixel(39, y, Rgb([0; 3]));
        }
        src.put_pixel(35, 7, Rgb([103; 3]));
        let rect = |x: u32, r: u32| BoxN {
            x: x as f32 / 128.,
            y: 4. / 64.,
            w: (r - x) as f32 / 128.,
            h: 20. / 64.,
        };
        let status: Region = serde_json::from_value(serde_json::json!({
            "kind":"Status","text":"97%","confidence":0.99,"remove":true,
            "independently_confirmed":true,"rect":rect(10,57),"number_bbox":rect(10,34)
        }))
        .unwrap();
        let mut unit = status.clone();
        unit.uid = crate::model::new_region_id();
        unit.kind = Kind::Unit;
        unit.text = "%".into();
        unit.rect = rect(35, 57);
        unit.number_bbox = None;
        unit.remove = false;
        unit.review_choice = Some(ReviewChoice::Keep);
        let mut original = Page::new(
            0,
            "test".into(),
            crate::model::Source::Image("unused".into()),
        );
        original.regions = vec![status, unit];
        let settings = Settings {
            remove_values: true,
            remove_dynamic_status: true,
            ..Settings::default()
        };
        let mut page = std::borrow::Cow::Borrowed(&original);
        crate::processing::positions::assign_opening_numbers(&mut page, &settings);
        assert_eq!(page.regions[0].kind, Kind::Value);
        assert_eq!(page.regions[0].text, "97");
        let mut out = src.clone();
        let mask = GrayImage::new(128, 64);
        erase(&mut out, &mask, (10, 4, 34, 24), Rgb([192; 3]));
        apply(&src, &mut out, &mask, &page, &settings);
        assert_eq!(*out.get_pixel(35, 7), Rgb([192; 3]));
        assert_eq!(*out.get_pixel(36, 7), Rgb([166; 3]));
        assert_eq!(*out.get_pixel(39, 7), Rgb([0; 3]));
    }

    #[test]
    fn underscore_cannot_erase_a_rail_or_a_crossing() {
        let mut src = field();
        let mask = GrayImage::new(180, 80);
        for x in 80..90 {
            src.put_pixel(x, 39, Rgb([0; 3]));
        }
        let mut out = src.clone();
        let mut rails = Rails::default();
        restore_underscore(&src, &mut out, &mask, (70, 21, 139, 39), &mut rails);
        assert!(rails.pixels.contains(&(81, 39)));
        assert!(rails.pixels.contains(&(90, 39)));
        assert_eq!(out, field());
        for (x, y) in [(82, 40), (84, 38), (90, 39)] {
            let mut crossing = src.clone();
            crossing.put_pixel(x, y, Rgb([95; 3]));
            if y == 39 {
                crossing.put_pixel(x + 1, y, Rgb([95; 3]));
                crossing.put_pixel(x + 2, y, Rgb([95; 3]));
                crossing.put_pixel(x + 3, y, Rgb([95; 3]));
            }
            let mut kept = crossing.clone();
            let mut rails = Rails::default();
            restore_underscore(&crossing, &mut kept, &mask, (70, 21, 139, 39), &mut rails);
            assert!(rails.pixels.is_empty());
            assert_eq!(kept, crossing);
        }
    }

    #[test]
    fn merged_conductivity_keeps_the_descending_mu() {
        assert!(conductivity(&compact("3 μS/cm")));
        assert!(conductivity(&compact("84µS/cm")));
        assert!(!conductivity(&compact("MAX µS/cm")));
        let mut src = field();
        for y in 25..35 {
            src.put_pixel(96, y, Rgb([0; 3]));
            src.put_pixel(128, y, Rgb([0; 3]));
        }
        for y in 29..37 {
            src.put_pixel(101, y, Rgb([0; 3]));
        }
        let mut out = src.clone();
        let mask = GrayImage::new(180, 80);
        clear_conductivity(&src, &mut out, &mask, (94, 24, 130, 38));
        assert_eq!(*out.get_pixel(96, 28), Rgb([221; 3]));
        assert_eq!(*out.get_pixel(101, 36), Rgb([0; 3]));
        assert_eq!(*out.get_pixel(128, 30), Rgb([0; 3]));
    }

    #[test]
    fn numeric_gap_keeps_percent_and_explicit_pins() {
        let mut src = field();
        for x in [80, 81, 82, 88, 100, 101, 106] {
            for y in 25..36 {
                src.put_pixel(x, y, Rgb([0; 3]));
            }
        }
        let number: Region = serde_json::from_value(serde_json::json!({
            "kind":"Value","text":"-1","confidence":0.99,"remove":true,
            "rect":{"x":0.44,"y":0.24,"w":0.08,"h":0.24}
        }))
        .unwrap();
        let mut unit = number.clone();
        unit.kind = Kind::Unit;
        unit.text = "%".into();
        unit.remove = false;
        unit.review_choice = Some(ReviewChoice::Keep);
        unit.rect.x = 0.54;
        let mut keep = unit.clone();
        keep.kind = Kind::Protect;
        keep.manual = true;
        keep.rect.x = 0.48;
        keep.rect.w = 0.02;
        let mut page = Page::new(
            0,
            "test".into(),
            crate::model::Source::Image("unused".into()),
        );
        page.regions = vec![number, unit, keep];
        let mut out = src.clone();
        let mask = GrayImage::new(180, 80);
        let settings = Settings {
            remove_values: true,
            ..Settings::default()
        };
        apply(&src, &mut out, &mask, &page, &settings);
        assert_eq!(*out.get_pixel(81, 28), Rgb([221; 3]));
        for x in [88, 100, 106, 139] {
            assert_eq!(out.get_pixel(x, 28), src.get_pixel(x, 28));
        }
    }

    #[test]
    fn inverted_value_restores_rule_without_crossing_the_unit() {
        let mut src = field();
        for y in 20..38 {
            for x in 25..96 {
                src.put_pixel(x, y, Rgb([0; 3]));
            }
        }
        for y in 24..35 {
            src.put_pixel(64, y, Rgb([192; 3]));
        }
        for x in 97..118 {
            src.put_pixel(x, 32, Rgb([0; 3]));
        }
        let mut expected = field();
        for x in 97..118 {
            expected.put_pixel(x, 32, Rgb([0; 3]));
        }
        let mut out = src.clone();
        let mask = GrayImage::new(180, 80);
        inverse(&src, &mut out, &mask, (96, 20, 119, 39));
        assert_eq!(out, expected);
        inverse(&src, &mut out, &mask, (96, 20, 119, 39));
        assert_eq!(out, expected);
    }
}

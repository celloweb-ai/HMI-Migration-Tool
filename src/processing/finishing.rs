//! Restore neutral tones only where the source proves the geometry. Run
//! before the independent residual audit. Never use a QA finding as a mask.
use super::*;
use image::GrayImage;
mod interlock;
pub(super) mod notes;

const AMBER: [u8; 3] = [255, 198, 39];
const RIMS: [[u8; 3]; 4] = [AMBER, [238, 49, 36], [0, 191, 191], [255, 0, 255]];

pub(super) fn apply(
    src: &RgbImage,
    out: &mut RgbImage,
    guard: &GrayImage,
    page: &Page,
    settings: &Settings,
) {
    if !settings.remove_dynamic_status || src.dimensions() != out.dimensions() {
        return;
    }
    let (w, h) = src.dimensions();
    for r in page
        .regions
        .iter()
        .filter(|r| !r.manual && r.confidence.unwrap_or_default() >= 0.9)
    {
        let Some(rect) = r.rect.clipped_local(page.crop) else {
            continue;
        };
        let t = r.text.trim();
        if t == "M" && settings.remove_colored_borders && region_is_removable(r, page, settings) {
            if let Some((_, paper)) = r.flow_mode_unit(src, &page.regions, page.crop) {
                mode_fringes(src, out, guard, rect.to_pixel_rect(w, h), paper);
            }
        }
        if r.kind == Kind::Status
            && matches!(t, "SBY" | "DTY")
            && region_is_removable(r, page, settings)
        {
            standby(src, out, guard, rect);
        }
        if settings.remove_colored_borders
            && r.kind == Kind::Label
            && !r.remove
            && !r.removal_requested
            && (2..=3).contains(&t.len())
            && t.bytes().all(|v| v.is_ascii_uppercase())
        {
            if t == "IL" {
                if r.review_choice.is_none() && r.confidence.is_some_and(|v| v >= 0.95) {
                    interlock::neutralize(src, out, guard, page, rect);
                }
            } else {
                lettering(src, out, guard, rect.to_pixel_rect(w, h));
            }
        }
    }
    if settings.remove_colored_borders {
        squares(src, out, guard);
        outlines(src, out, guard, page);
        suo_slots(src, out, guard, page, settings);
    }
    for p in page
        .regions
        .iter()
        .filter(|p| crate::safety::active_alarm(p))
    {
        let Some(a) = p.rect.clipped_local(page.crop) else {
            continue;
        };
        let (x, y, r, b) = a.to_pixel_rect(w, h);
        if r - x > 144 || b - y > 80 || x < 2 || y < 2 || r + 2 >= w || b + 2 >= h {
            continue;
        }
        let bg = *src.get_pixel(x - 2, y - 2);
        if bg.0 != [bg.0[0]; 3]
            || !(180..=235).contains(&bg.0[0])
            || !(x - 2..=r + 1)
                .all(|i| *src.get_pixel(i, y - 2) == bg && *src.get_pixel(i, b + 1) == bg)
            || !(y - 2..=b + 1)
                .all(|j| *src.get_pixel(x - 2, j) == bg && *src.get_pixel(r + 1, j) == bg)
        {
            continue;
        }
        for j in y - 1..=b {
            for i in x - 1..=r {
                if guard.get_pixel(i, j)[0] == 0 {
                    out.put_pixel(i, j, bg);
                }
            }
        }
    }
}

// Black SBY/DTY letters on a recessed field. The ordinary neutralizer can
// leave ascenders and descenders along the top and bottom of the bevel.
fn standby(src: &RgbImage, out: &mut RgbImage, guard: &GrayImage, rect: BoxN) {
    let Some((l, t, r, b)) = crate::ocr::enclosure(src, rect, 128, true) else {
        return;
    };
    let h = b - t;
    if !(32..=90).contains(&h) || !(h * 3 / 2..=h * 3).contains(&(r - l)) || l < 10 || t < 10 {
        return;
    }
    let at = |x, y, v| src.get_pixel_checked(x, y).is_some_and(|p| p.0 == [v; 3]);
    let (cx, cy) = ((l + r) / 2, (t + b) / 2);
    if !(1..=10).any(|i| at(cx, t - i, 255) && at(l - i, cy, 255))
        || !at(r, cy, 63)
        || !at(cx, b, 63)
    {
        return;
    }
    let (x, y, u, v) = rect.to_pixel_rect(src.width(), src.height());
    let mut strokes = vec![];
    for j in t..b {
        for i in l..r {
            let p = src.get_pixel(i, j).0;
            let q = out.get_pixel(i, j).0;
            if px_sat(p) > 0
                || p[0] > 128
                || (q != [210; 3] && q != p)
                || guard.get_pixel(i, j)[0] > 0
            {
                return;
            }
            if p[0] < 128 {
                if i < x || i >= u || j < y || j >= v {
                    return;
                }
                strokes.push((i, j));
            } else if q != [210; 3] {
                return;
            }
        }
    }
    if strokes.len() * 4 > ((r - l) * h) as usize || strokes.len() < h as usize {
        return;
    }
    for (i, j) in strokes {
        out.put_pixel(i, j, Rgb([210; 3]));
    }
}

// Border restoration can repaint gray specks on a cleared mode. Require
// an almost fully erased glyph and restore only its original RGB fringes.
fn mode_fringes(
    src: &RgbImage,
    out: &mut RgbImage,
    guard: &GrayImage,
    (l, t, r, b): (u32, u32, u32, u32),
    paper: u8,
) {
    let mut ink = 0;
    let mut fringe = Vec::new();
    for y in t..b {
        for x in l..r {
            let p = src.get_pixel(x, y).0;
            let q = out.get_pixel(x, y).0;
            if p == [paper; 3] {
                continue;
            }
            if guard.get_pixel(x, y)[0] != 0 || p.iter().any(|&c| c > paper) {
                return;
            }
            ink += 1;
            if q != [paper; 3] {
                if px_sat(p) < 10 || px_sat(q) != 0 || q[0] >= paper {
                    return;
                }
                fringe.push((x, y));
            }
        }
    }
    if fringe.len() * 10 <= ink {
        for (x, y) in fringe {
            out.put_pixel(x, y, Rgb([paper; 3]));
        }
    }
}

#[test]
fn mode_fringes_require_a_cleared_glyph_and_respect_guards() {
    let background = RgbImage::from_pixel(24, 24, Rgb([221; 3]));
    let mut src = background.clone();
    for y in 3..21 {
        src.put_pixel(8, y, Rgb([0; 3]));
        src.put_pixel(9, y, Rgb([45, 0, 86]));
    }
    let mut partial = background.clone();
    partial.put_pixel(9, 7, Rgb([86; 3]));
    let mut mask = GrayImage::new(24, 24);
    let rect = (0, 0, 24, 24);
    let mut untouched = src.clone();
    mode_fringes(&src, &mut untouched, &mask, rect, 221);
    assert_eq!(untouched, src);
    let mut out = partial.clone();
    mask.put_pixel(9, 7, image::Luma([255]));
    mode_fringes(&src, &mut out, &mask, rect, 221);
    assert_eq!(out, partial);
    mask.put_pixel(9, 7, image::Luma([0]));
    mode_fringes(&src, &mut out, &mask, rect, 221);
    assert_eq!(out, background);
}

// RGB subpixel fringes in small uppercase legends. Keep luminance and
// every black stroke. A solid signal, icon or isolated color never qualifies.
fn lettering(
    src: &RgbImage,
    out: &mut RgbImage,
    guard: &GrayImage,
    (l, t, r, b): (u32, u32, u32, u32),
) {
    let h = b - t;
    if !(18..=76).contains(&h) || !(h..=4 * h).contains(&(r - l)) {
        return;
    }
    let gap = (h / 8).clamp(2, 7);
    let ink = |i, j| src.get_pixel(i, j).0.into_iter().all(|ch| ch <= 48);
    let mut edges = vec![];
    for j in t..b {
        for i in l..r {
            let p = src.get_pixel(i, j).0;
            if px_sat(p) < 30
                || p != out.get_pixel(i, j).0
                || RIMS.contains(&p)
                || guard.get_pixel(i, j)[0] != 0
            {
                continue;
            }
            if (i.saturating_sub(gap).max(l)..(i + gap + 1).min(r)).any(|x| ink(x, j)) {
                edges.push((i, j, luma(p)));
            }
        }
    }
    if edges.len() * 5 > ((r - l) * h) as usize {
        return;
    }
    for (x, y, v) in edges {
        out.put_pixel(x, y, Rgb([v; 3]));
    }
}

// In tabular indicators a grid line can coincide with one of the four
// colored sides. Find the independent, closed inner square first. Require
// three long matching outer strokes. Never repaint grid or signal pixels.
fn squares(src: &RgbImage, out: &mut RgbImage, guard: &GrayImage) {
    let (w, h) = src.dimensions();
    for (l, t, ink) in src.enumerate_pixels() {
        if !matches!(ink.0, [150, 150, 150] | [105, 105, 105])
            || l < 36
            || t < 36
            || src.get_pixel(l - 1, t) == ink
            || src.get_pixel(l, t - 1) == ink
        {
            continue;
        }
        let mut r = l;
        while r < w && r - l <= 100 && src.get_pixel(r, t) == ink {
            r += 1;
        }
        if !(44..=100).contains(&(r - l)) || r + 36 >= w {
            continue;
        }
        let mut b = t;
        while b < h && b - t <= 100 && src.get_pixel(l, b) == ink && src.get_pixel(r - 1, b) == ink
        {
            b += 1;
        }
        if b + 36 >= h
            || (r - l).abs_diff(b - t) > 10
            || (l..r).any(|i| src.get_pixel(i, b - 1) != ink)
        {
            continue;
        }
        let fill = src.get_pixel((l + r) / 2, (t + b) / 2).0;
        if !matches!(fill, [192, 192, 192] | [128, 128, 128])
            || !(t + 6..b - 6).all(|j| (l + 6..r - 6).all(|i| src.get_pixel(i, j).0 == fill))
        {
            continue;
        }
        let pad = (r - l) / 3;
        for tint in &RIMS[..3] {
            let color = |i, j| src.get_pixel(i, j).0 == *tint;
            let line = |j| (l..r).filter(|&i| color(i, j)).count() * 5 >= (r - l) as usize * 4;
            let col = |i| (t..b).filter(|&j| color(i, j)).count() * 5 >= (b - t) as usize * 4;
            let a = (l - pad..l).find(|&i| col(i));
            let u = (r..r + pad).rev().find(|&i| col(i));
            let y = (t - pad..t).find(|&j| line(j));
            let v = (b..b + pad).rev().find(|&j| line(j));
            if [a, y, u, v].into_iter().flatten().count() < 3 {
                continue;
            }
            for j in y.unwrap_or(t - pad)..=v.unwrap_or(b + pad - 1) {
                for i in a.unwrap_or(l - pad)..=u.unwrap_or(r + pad - 1) {
                    if (i < l || i >= r || j < t || j >= b)
                        && color(i, j)
                        && out.get_pixel(i, j).0 == *tint
                        && guard.get_pixel(i, j)[0] == 0
                    {
                        out.put_pixel(i, j, Rgb([128; 3]));
                    }
                }
            }
        }
    }
}

// A narrow amber inner corner can survive when a thicker magenta outline
// has already been cleared. Confirm both perpendicular rails and the exact
// surface that replaced them. Never extend into the rest of the box.
fn corner(src: &RgbImage, out: &RgbImage, x: u32, y: u32) -> bool {
    let cleared = |i, j| {
        src.get_pixel_checked(i, j)
            .is_some_and(|p| p.0 == [255, 0, 255] && out.get_pixel(i, j).0 == [192; 3])
    };
    let side = |i: u32, j: u32| {
        (1..=16).any(|off| {
            let a = i.wrapping_sub(off);
            (0..3).all(|s| cleared(a.wrapping_sub(s), j)) || (0..3).all(|s| cleared(i + off + s, j))
        })
    };
    side(x, y)
        && (1..=16).any(|off| {
            let a = y.wrapping_sub(off);
            (0..3).all(|s| cleared(x, a.wrapping_sub(s))) || (0..3).all(|s| cleared(x, y + off + s))
        })
}

fn outlines(src: &RgbImage, out: &mut RgbImage, guard: &GrayImage, page: &Page) {
    let (w, h) = src.dimensions();
    let size = (w as usize, h as usize);
    let mut seen = vec![false; size.0 * size.1];
    let mut flood = crate::cv::components::FloodFill::default();
    let text: Vec<_> = page
        .regions
        .iter()
        .filter(|r| {
            !r.manual
                && r.confidence.unwrap_or_default() >= 0.9
                && matches!(r.kind, Kind::Label | Kind::Tag | Kind::Unit | Kind::Value)
                && r.text.len() >= 2
        })
        .filter_map(|r| r.rect.clipped_local(page.crop))
        .map(|b| b.to_pixel_rect(w, h))
        .collect();
    for (x, y, p) in src.enumerate_pixels() {
        if !RIMS.contains(&p.0)
            || out.get_pixel(x, y) != p
            || seen[y as usize * size.0 + x as usize]
            || guard.get_pixel(x, y)[0] != 0
        {
            continue;
        }
        let matches = |i, j| src.get_pixel(i, j) == p && guard.get_pixel(i, j)[0] == 0;
        let (l, t, r, b) = flood.bounds(
            size,
            (x as usize, y as usize),
            &mut seen,
            1,
            |i, j, _, _| matches(i as u32, j as u32) && out.get_pixel(i as u32, j as u32) == p,
        );
        let (l, t, r, b) = (l as u32, t as u32, r as u32, b as u32);
        let (sw, sh) = (r - l + 1, b - t + 1);
        if sw <= 16 && sh <= 16 && p.0 == AMBER {
            for j in t..=b {
                for i in l..=r {
                    if matches(i, j) && out.get_pixel(i, j) == p && corner(src, out, i, j) {
                        out.put_pixel(i, j, Rgb([192; 3]));
                    }
                }
            }
            continue;
        }
        if !(46..=156).contains(&sh) || !(sh * 2..=sh * 8).contains(&sw) || sw > 650 {
            continue;
        }
        if !text.iter().any(|&(a, c, d, e)| {
            a > l && d < r && c > t && e < b && ((c + e) / 2).abs_diff((t + b) / 2) < sh / 3
        }) {
            continue;
        }
        let pad = (sh / 8).min(10);
        let line = |j| (l..=r).filter(|&i| matches(i, j)).count() * 5 >= sw as usize * 4;
        let col = |i| (t..=b).filter(|&j| matches(i, j)).count() * 5 >= sh as usize * 4;
        if !(l..l + pad).any(col)
            || !(r - pad + 1..=r).any(col)
            || (!(t..t + pad).any(line) && !(b - pad + 1..=b).any(line))
            || (t + pad..=b - pad).any(|j| (l + pad..=r - pad).any(|i| matches(i, j)))
        {
            continue;
        }
        for j in t..=b {
            for i in l..=r {
                if matches(i, j) && out.get_pixel(i, j) == p {
                    out.put_pixel(i, j, Rgb([128; 3]));
                }
            }
        }
    }
}

// The D8 indication is classified in ocr::alarm_slots for every alarm
// type. The override row identifies the D6 field, never the alarm text.
fn suo_slots(
    src: &RgbImage,
    out: &mut RgbImage,
    guard: &GrayImage,
    page: &Page,
    settings: &Settings,
) {
    let (w, h) = src.dimensions();
    for mode in page.regions.iter().filter(|r| {
        !r.manual
            && r.kind == Kind::Status
            && r.independently_confirmed
            && matches!(r.text.as_str(), "ASUO" | "MSUO")
            && crate::safety::preserved_badge(r)
    }) {
        let Some(local) = mode.rect.clipped_local(page.crop) else {
            continue;
        };
        let (x, y, r, b) = local.to_pixel_rect(w, h);
        let g = b - y;
        if !(24..=76).contains(&g)
            || r - x < 2 * g
            || r - x > 4 * g
            || x < 4 * g
            || y < 4 * g
            || r + 9 * g >= w
        {
            continue;
        }
        let near = |p: &crate::model::Region| {
            p.rect
                .clipped_local(page.crop)
                .map(|a| a.to_pixel_rect(w, h))
        };
        if !page.regions.iter().any(|p| {
            p.kind == Kind::Tag
                && crate::ocr::measuring_point(&p.text)
                && near(p).is_some_and(|(a, t, c, _)| {
                    a > x && a < r && c < r + 6 * g && t < y - 2 * g && t > y - 4 * g
                })
        }) || !page.regions.iter().any(|p| {
            p.kind == Kind::Unit
                && crate::numeric::is_known_unit(&p.text)
                && near(p)
                    .is_some_and(|(a, t, _, d)| a >= r && a < r + 2 * g && t >= y - g * 2 && d < y)
        }) {
            continue;
        }
        let Some(top) = (y - 2 * g..y - g).find(|&j| {
            let rim = src.get_pixel(x, j).0;
            RIMS.contains(&rim) && (x..r).all(|i| src.get_pixel(i, j).0 == rim)
        }) else {
            continue;
        };
        let rim = *src.get_pixel(x, top);
        let on_rim = |i, j| *src.get_pixel(i, j) == rim;
        let Some(right) = (r + g..r + 6 * g)
            .rev()
            .find(|&i| (top + g / 3..y - g / 3).all(|j| on_rim(i, j)))
        else {
            continue;
        };
        let Some(left) = (x - 3 * g..x).find(|&i| (top + g / 3..y - g / 3).all(|j| on_rim(i, j)))
        else {
            continue;
        };
        if right - left < 7 * g
            || right - left > 12 * g
            || !(left + g / 3..right - g / 3).all(|i| on_rim(i, top))
        {
            continue;
        }
        // The live PV (D6) can leave subpixel fringes. Require a closed
        // unbroken field of the same neutral tone around the confirmed
        // value. Never paint through protected pixels or the adjacent S3.
        for p in &page.regions {
            let Some((a, u, c, v)) = near(p) else {
                continue;
            };
            if p.manual
                || !p.independently_confirmed
                || !p.numeric_only
                || p.kind != Kind::Value
                || !region_is_removable(p, page, settings)
                || a <= x
                || c >= right
                || u <= top
                || v >= y
                || c - a > 4 * g
                || v - u > g
            {
                continue;
            }
            let bg = Rgb([221; 3]);
            if !(a - 1..=c).all(|i| *src.get_pixel(i, u - 1) == bg && *src.get_pixel(i, v) == bg)
                || !(u..v).all(|j| *src.get_pixel(a - 1, j) == bg && *src.get_pixel(c, j) == bg)
            {
                continue;
            }
            for j in u..v {
                for i in a..c {
                    if guard.get_pixel(i, j)[0] == 0 {
                        out.put_pixel(i, j, bg);
                    }
                }
            }
        }
        for p in &page.regions {
            if p.manual
                || p.kind != Kind::Unit
                || !crate::numeric::is_known_unit(&p.text)
                || p.remove
                || p.removal_requested
            {
                continue;
            }
            let Some((a, u, c, v)) = near(p) else {
                continue;
            };
            if a >= r && c < right && u > top && v < y {
                for j in u..v {
                    for i in a..c {
                        if guard.get_pixel(i, j)[0] == 0 {
                            out.put_pixel(i, j, *src.get_pixel(i, j));
                        }
                    }
                }
            }
        }
        // Retain all neutral crossings, title ink and MOS bevels. Limit the
        // ring repair to the thin outer band with the same active colour.
        let rail = (g / 6).clamp(3, 9);
        for j in top..(y + rail).min(h) {
            for i in left..=right {
                if (j < top + rail || j + rail >= y || i < left + rail || i + rail > right)
                    && on_rim(i, j)
                    && guard.get_pixel(i, j)[0] == 0
                    && out.get_pixel(i, j) == src.get_pixel(i, j)
                {
                    out.put_pixel(i, j, Rgb([192; 3]));
                }
            }
        }
        // Safety restoration owns the override plate including all four edges.
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn proved_alarm_finishing_uses_its_closed_source_plane_and_preserves_a_litre_and_pipe() {
        use crate::model::{Region, ReviewChoice, Source};
        for plane in [192, 210] {
            let mut source = RgbImage::from_pixel(256, 128, Rgb([plane; 3]));
            for y in 40..62 {
                for x in 100..116 {
                    if x < 103 || y >= 59 {
                        source.put_pixel(x, y, Rgb([0; 3]));
                    }
                }
            }
            for x in 0..256 {
                source.put_pixel(x, 90, Rgb([70; 3]));
            }
            for y in 40..62 {
                source.put_pixel(200, y, Rgb([0; 3]));
            }
            for x in 200..216 {
                source.put_pixel(x, 61, Rgb([0; 3]));
            }
            let mut p = Page::new(0, "source plane".into(), Source::Image("unused.png".into()));
            p.regions.push(Region {
                uid: crate::model::new_region_id(),
                kind: Kind::ActiveAlarm,
                text: "L".into(),
                rect: BoxN {
                    x: 100. / 256.,
                    y: 40. / 128.,
                    w: 16. / 256.,
                    h: 22. / 128.,
                },
                independently_confirmed: true,
                confidence: None,
                manual: false,
                remove: true,
                removal_requested: true,
                review_choice: None,
                numeric_only: false,
                number_bbox: None,
            });
            p.regions.push(Region {
                kind: Kind::Unit,
                rect: BoxN {
                    x: 200. / 256.,
                    ..p.regions[0].rect
                },
                uid: crate::model::new_region_id(),
                ..p.regions[0].clone()
            });
            let guard = GrayImage::new(256, 128);
            let settings = Settings {
                remove_dynamic_status: true,
                remove_colored_borders: false,
                ..Settings::default()
            };
            let mut result = source.clone();
            apply(&source, &mut result, &guard, &p, &settings);
            for (x, y, pixel) in source.enumerate_pixels() {
                if (99..=116).contains(&x) && (39..=62).contains(&y) {
                    assert_eq!(result.get_pixel(x, y).0, [plane; 3]);
                } else {
                    assert_eq!(result.get_pixel(x, y), pixel);
                }
            }
            p.regions[0].choose(ReviewChoice::Keep);
            let mut kept = source.clone();
            apply(&source, &mut kept, &guard, &p, &settings);
            assert_eq!(kept, source);
            p.regions[0].choose(ReviewChoice::Remove);
            let mut broken = source.clone();
            broken.put_pixel(100, 38, Rgb([95; 3]));
            let mut untouched = broken.clone();
            apply(&broken, &mut untouched, &guard, &p, &settings);
            assert_eq!(
                untouched, broken,
                "A crossing that breaks the proof must veto cleanup"
            );
        }
    }

    #[test]
    fn clean_only_confirmed_alarm_slots_and_keep_protected_pixels() {
        use crate::model::{Region, ReviewChoice, Source};
        let mut src = RgbImage::from_pixel(256, 128, Rgb([192; 3]));
        let mut guard = GrayImage::new(256, 128);
        let mut page = Page::new(0, "alarm types".into(), Source::Image("unused".into()));
        for (n, text) in ["L", "LL", "H", "HH"].iter().enumerate() {
            let x = n as u32 * 64 + 8;
            let width = text.len() as u32 * 20;
            for i in x..x + width {
                for j in 32..62 {
                    let col = (i - x) % 20;
                    if col < 3
                        || (*text == "L" || *text == "LL") && j >= 59
                        || text.starts_with('H')
                            && ((13..16).contains(&col) || (45..49).contains(&j))
                    {
                        src.put_pixel(i, j, Rgb([0; 3]));
                    }
                }
            }
            page.regions.push(Region {
                uid: crate::model::new_region_id(),
                manual: false,
                remove: true,
                removal_requested: true,
                kind: Kind::ActiveAlarm,
                review_choice: None,
                confidence: None,
                numeric_only: false,
                number_bbox: None,
                independently_confirmed: true,
                text: text.to_string(),
                rect: BoxN {
                    x: x as f32 / 256.,
                    y: 0.25,
                    w: width as f32 / 256.,
                    h: 30. / 128.,
                },
            });
            src.put_pixel(x, 70, Rgb([0; 3]));
            guard.put_pixel(x, 32, image::Luma([255]));
        }
        let settings = Settings {
            remove_dynamic_status: true,
            remove_colored_borders: false,
            ..Settings::default()
        };
        let mut end = src.clone();
        apply(&src, &mut end, &guard, &page, &settings);
        for (x, y, p) in end.enumerate_pixels() {
            if (33..62).contains(&y) || y == 32 && guard.get_pixel(x, y)[0] == 0 {
                assert_eq!(p.0, [192; 3]);
            } else {
                assert_eq!(p, src.get_pixel(x, y));
            }
        }
        for r in &mut page.regions {
            r.review_choice = Some(ReviewChoice::Keep);
        }
        end = src.clone();
        apply(&src, &mut end, &guard, &page, &settings);
        assert_eq!(end, src);
    }

    #[test]
    fn clipped_rims_need_a_second_closed_square_and_respect_grid_and_mask() {
        let mut src = RgbImage::from_pixel(192, 192, Rgb([192; 3]));
        let mut guard = GrayImage::new(192, 192);
        for i in 50..142 {
            src.put_pixel(i, 50, Rgb([0; 3]));
            for x in [50, 141] {
                src.put_pixel(x, i + 1, Rgb(AMBER));
            }
            src.put_pixel(i, 142, Rgb(AMBER));
        }
        let mut out = src.clone();
        squares(&src, &mut out, &guard);
        assert_eq!(src, out);
        for i in 62..130 {
            for j in [62, 129] {
                src.put_pixel(i, j, Rgb([150; 3]));
                src.put_pixel(j, i, Rgb([150; 3]));
            }
        }
        guard.put_pixel(50, 100, image::Luma([255]));
        out = src.clone();
        squares(&src, &mut out, &guard);
        assert_eq!(out.get_pixel(50, 99).0, [128; 3]);
        assert_eq!(out.get_pixel(50, 100).0, AMBER);
        assert_eq!(out.get_pixel(96, 50).0, [0; 3]);
        assert_eq!(out.get_pixel(62, 100).0, [150; 3]);
    }

    #[test]
    fn inner_amber_corner_requires_two_cleared_magenta_rails() {
        let mut src = RgbImage::from_pixel(80, 80, Rgb([192; 3]));
        src.put_pixel(30, 30, Rgb(AMBER));
        let dst = src.clone();
        for i in 25..28 {
            src.put_pixel(i, 30, Rgb([255, 0, 255]));
        }
        assert!(!corner(&src, &dst, 30, 30));
        for i in 25..28 {
            src.put_pixel(30, i, Rgb([255, 0, 255]));
        }
        assert!(!corner(&src, &src, 30, 30));
        assert!(corner(&src, &dst, 30, 30));
        assert!(!corner(&src, &dst, 0, 0));
    }

    #[test]
    fn neutralizing_fringes_preserves_luminance_and_separate_signals() {
        let mut src = RgbImage::from_pixel(120, 60, Rgb([192; 3]));
        for (x, p) in [(23, [43, 0, 0]), (25, [43, 108, 165]), (74, [0, 124, 210])] {
            src.put_pixel(x, 30, Rgb(p));
        }
        let mut dst = src.clone();
        lettering(&src, &mut dst, &GrayImage::new(120, 60), (20, 10, 100, 50));
        assert_eq!(dst.get_pixel(25, 30).0, [luma([43, 108, 165]); 3]);
        assert_eq!(dst.get_pixel(74, 30), src.get_pixel(74, 30));
    }
}

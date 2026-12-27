//! Printed symbol references have a ruled component catalogue. Identify
//! each column by its own library declaration and Static caption. Only
//! original example inks can receive the monochrome display palette here.
use super::*;
use crate::model::Region;

#[cfg(test)]
#[test]
#[ignore = "requires original private stage trace"]
fn replay_engineering_legend() {
    let path = std::path::PathBuf::from(std::env::var("HMI_LEGEND_CASE").unwrap());
    let q: serde_json::Value =
        serde_json::from_slice(&std::fs::read(path.join("quality.json")).unwrap()).unwrap();
    let mut page = serde_json::from_slice::<crate::session::Session>(
        &std::fs::read(path.join("review-session.pivision")).unwrap(),
    )
    .unwrap()
    .pages
    .remove(0);
    page.regions = serde_json::from_value(q["regions"].clone()).unwrap();
    let ratio = |i: usize| {
        q["geometry"]["crop"][i].as_f64().unwrap() as f32
            / q["geometry"]["source_size"][i % 2].as_f64().unwrap() as f32
    };
    page.crop = BoxN {
        x: ratio(0),
        y: ratio(1),
        w: ratio(2),
        h: ratio(3),
    };
    let read = |name: &str| image::open(path.join(name)).unwrap().into_rgb8();
    let source = read("stage-captured-audit.png");
    let mut out = read("stage-neutral-fill-v12.png");
    let (w, h) = source.dimensions();
    let cells = columns(&source, &page);
    eprintln!("columns {}", cells.len());
    for r in &page.regions {
        if nan_percent(&page, r) {
            eprintln!(
                "valve nan {} {:?}",
                r.uid,
                nan_parts(&source, r.rect.local(page.crop))
            );
        }
        if valve(&page, r) {
            eprintln!(
                "valve {} {:?}",
                r.uid,
                position(&source, r.rect.local(page.crop)).map(|p| p.to_pixel_rect(w, h))
            );
        }
        if r.text == "NaN" {
            eprintln!(
                "nan {} edges={} glyphs={}",
                r.uid,
                numeric_geometry::canvas_contours(&source, &page, r).len(),
                numeric_geometry::side_glyphs(&source, &page, r).len()
            );
        }
    }
    let guard = image::GrayImage::new(w, h);
    normalize(&source, &mut out, &guard, &page);
    neutralize_inks(&source, &mut out, printed_inks(&source, &guard, &page));
    for r in page.regions.iter().filter(|r| nan_percent(&page, r)) {
        if let Some(parts) = nan_parts(&source, r.rect.local(page.crop)) {
            for (l, t, right, b) in [parts.valve, parts.percent] {
                let mut checked = 0;
                for j in t..b {
                    for i in l..right {
                        let p = source.get_pixel(i, j);
                        if px_sat(p.0) < 24 && luma(p.0) < 140 {
                            assert_eq!(out.get_pixel(i, j), p);
                            checked += 1;
                        }
                    }
                }
                assert!(checked > 0);
                eprintln!("restored valve or unit ink {}", checked);
            }
        }
    }
    let residual = out
        .pixels()
        .filter(|p| {
            let [r, g, b] = p.0;
            crate::cv::is_red(p.0)
                || r > 135 && b > 135 && g.saturating_add(55) < r.min(b)
                || r > 160 && g > 130 && b < 95
                || g > 100 && b > 100 && r < 90 && g > r.saturating_add(25)
        })
        .count();
    eprintln!("raw chroma {}", residual);
    assert!(
        !cells.is_empty()
            || page.regions.iter().any(|r| r.text == "NaN"
                && !numeric_geometry::canvas_contours(&source, &page, r).is_empty())
    );
}

#[cfg(test)]
#[test]
fn legend_ink_requires_each_caption_and_closed_grid() {
    use crate::model::Source;
    let mut src = RgbImage::from_pixel(1024, 512, Rgb([192; 3]));
    let mut page = Page::new(0, "grid".into(), Source::Image("unused.png".into()));
    for y in [16, 116, 480] {
        for x in 30..=930 {
            for j in y..y + 3 {
                src.put_pixel(x, j, Rgb([30; 3]));
            }
        }
    }
    for x in [30, 330, 630, 930] {
        for y in 16..=482 {
            for i in x..x + 3 {
                src.put_pixel(i, y, Rgb([30; 3]));
            }
        }
    }
    for x in [30, 330, 630] {
        for (s, y) in [
            ("INPUT", 24),
            ("ESD_DataAcq_lib_h_pai_01", 70),
            ("Static", 141),
        ] {
            page.regions.push(Region {
                uid: crate::model::new_region_id(),
                kind: Kind::Label,
                text: s.into(),
                rect: BoxN {
                    x: (x + 15) as f32 / 1024.,
                    y: y as f32 / 512.,
                    w: 0.1,
                    h: 0.05,
                },
                manual: false,
                remove: false,
                numeric_only: false,
                number_bbox: None,
                confidence: Some(0.99),
                independently_confirmed: false,
                removal_requested: false,
                review_choice: None,
            });
        }
        for y in 200..225 {
            for i in x + 180..x + 230 {
                src.put_pixel(i, y, Rgb([230, 170, 0]));
            }
        }
    }
    let mut guard = image::GrayImage::new(1024, 512);
    guard.put_pixel(225, 212, image::Luma([255]));
    src.put_pixel(227, 212, Rgb([83, 112, 104]));
    src.put_pixel(228, 212, Rgb([30; 3]));
    let mut out = src.clone();
    out.put_pixel(226, 212, Rgb([220, 0, 0]));
    let inks = printed_inks(&src, &guard, &page);
    assert_eq!(out.get_pixel(224, 212), src.get_pixel(224, 212));
    neutralize_inks(&src, &mut out, inks);
    let prepared = out.clone();
    normalize(&src, &mut out, &guard, &page);
    assert!(prepared == out);
    assert_eq!(px_sat(out.get_pixel(224, 212).0), 0);
    assert_eq!(out.get_pixel(225, 212), src.get_pixel(225, 212));
    assert_eq!(out.get_pixel(226, 212).0, [220, 0, 0]);
    assert_eq!(out.get_pixel(227, 212).0, [luma([83, 112, 104]); 3]);
    assert_eq!(out.get_pixel(228, 212), src.get_pixel(228, 212));
    // A confirmed status can be cleaned only inside the print cell and
    // outside of any protected unit, explicit keep or physical divider.
    let mut status = page.regions[0].clone();
    status.uid = crate::model::new_region_id();
    status.kind = Kind::Status;
    status.text = "OPH".into();
    status.rect = BoxN {
        x: 280. / 1024.,
        y: 153. / 512.,
        w: 46. / 1024.,
        h: 20. / 512.,
    };
    status.independently_confirmed = true;
    status.remove = true;
    status.review_choice = Some(crate::model::ReviewChoice::Keep);
    page.regions.push(status);
    for i in 300..=301 {
        src.put_pixel(i, 160, Rgb([30; 3]));
    }
    guard.put_pixel(301, 160, image::Luma([255]));
    let mut kept = src.clone();
    normalize(&src, &mut kept, &guard, &page);
    assert!(kept == src);
    page.regions.last_mut().unwrap().review_choice = Some(crate::model::ReviewChoice::Remove);
    normalize(&src, &mut kept, &guard, &page);
    assert_eq!(kept.get_pixel(300, 160).0, [192; 3]);
    assert_eq!(kept.get_pixel(301, 160).0, [30; 3]);
    assert_eq!(kept.get_pixel(331, 160).0, [30; 3]);
    let mut invalid = src.clone();
    for x in 330..333 {
        invalid.put_pixel(x, 240, Rgb([192; 3]));
    }
    let mut test = invalid.clone();
    neutralize_inks(&invalid, &mut test, printed_inks(&invalid, &guard, &page));
    normalize(&invalid, &mut test, &guard, &page);
    assert_eq!(test.get_pixel(224, 212), src.get_pixel(224, 212));
    page.regions.retain(|r| !static_caption(r));
    assert!(columns(&src, &page).is_empty());
}

#[derive(Clone, Copy)]
struct Cell {
    x: u32,
    y: u32,
    end: u32,
    bottom: u32,
}

fn library(r: &Region) -> bool {
    let text = r.text.trim().to_ascii_lowercase();
    r.kind == Kind::Label
        && !r.manual
        && r.confidence.unwrap_or_default() >= 0.95
        && (text.contains("_lib_") || text.contains("_isa_"))
        && text.matches('_').count() >= 5
}
fn static_caption(r: &Region) -> bool {
    r.kind == Kind::Label
        && !r.manual
        && r.confidence.unwrap_or_default() >= 0.95
        && r.text.trim().eq_ignore_ascii_case("static")
}

fn rails(n: u32, span: u32, dark: impl Fn(u32, u32) -> bool) -> Vec<u32> {
    let mut result = Vec::new();
    let mut start = None;
    for i in 0..=n {
        let line = i < n
            && (0..span).step_by(12).filter(|&j| dark(i, j)).count() as u32 * 12 * 10 > span * 6;
        if line {
            start.get_or_insert(i);
        } else if let Some(first) = start.take() {
            if (2..=12).contains(&(i - first)) {
                result.push((first + i - 1) / 2);
            }
        }
    }
    result
}

fn columns(source: &impl image::GenericImageView<Pixel = Rgb<u8>>, page: &Page) -> Vec<Cell> {
    if page.regions.iter().filter(|r| library(r)).take(3).count() < 3
        || page
            .regions
            .iter()
            .filter(|r| static_caption(r))
            .take(3)
            .count()
            < 3
    {
        return Vec::new();
    }
    let (w, h) = source.dimensions();
    let dark = |x, y| source.get_pixel(x, y).0.into_iter().all(|c| c < 100);
    let horizontal = rails(h, w, |y, x| dark(x, y));
    let [header, top, bottom] = horizontal.as_slice() else {
        return Vec::new();
    };
    let height = top - header;
    if !(75..=450).contains(&height) || bottom - top < height * 3 {
        return Vec::new();
    }
    let borders = rails(w, h, dark);
    if !(4..=24).contains(&borders.len()) {
        return Vec::new();
    }
    let mut result = Vec::new();
    let bbox = |r: &Region| {
        r.rect
            .clipped_local(page.crop)
            .map(|p| p.to_pixel_rect(w, h))
    };
    for pair in borders.windows(2) {
        let (left, right) = (pair[0], pair[1]);
        if right - left < height * 2
            || right - left > height * 12
            || ![*header, *top, *bottom]
                .iter()
                .all(|&y| (left..=right).all(|x| dark(x, y)))
            || !(*header..=*bottom).all(|y| {
                [left, right].into_iter().all(|x| {
                    dark(x, y)
                        || (bottom - y <= 6
                            && source.get_pixel(x, y).0.into_iter().all(|v| v < 165))
                })
            })
        {
            continue;
        }
        let inside = |a: u32, b: u32| left < (a + b) / 2 && (a + b) / 2 < right;
        let declared = page
            .regions
            .iter()
            .filter(|r| library(r))
            .filter_map(bbox)
            .any(|(a, t, b, d)| inside(a, b) && t > *header && d <= *top);
        let printed = page
            .regions
            .iter()
            .filter(|r| static_caption(r))
            .filter_map(bbox)
            .any(|(a, t, b, d)| {
                inside(a, b) && a >= left && a - left < height / 2 && t > *top && d - *top < height
            });
        let title = page
            .regions
            .iter()
            .filter(|r| {
                r.kind == Kind::Label
                    && !r.manual
                    && r.text.len() >= 3
                    && r.text
                        .chars()
                        .all(|c| c.is_ascii_uppercase() || c == ' ' || c == '&')
            })
            .filter_map(bbox)
            .any(|(a, t, b, d)| inside(a, b) && t > *header && d <= *header + height / 2);
        if declared && printed && title {
            result.push(Cell {
                x: left + 1,
                y: top + 1,
                end: right,
                bottom: *bottom,
            });
        }
    }
    result
}

// The magenta example frame surrounds both the valve and its readout.
// Locate the two closed zeroes and the separate leading stem. Do not
// attribute the warning badge, valve body or percent sign to the digits.
fn position(source: &RgbImage, outer: BoxN) -> Option<BoxN> {
    let (w, h) = source.dimensions();
    let (l, t, r, b) = outer.to_pixel_rect(w, h);
    let g = b - t;
    if !(66..=125).contains(&g) || !(g * 5 / 4..=g * 7 / 4).contains(&(r - l)) {
        return None;
    }
    let magenta = |x, y| {
        let [r, g, b] = source.get_pixel(x, y).0;
        r.min(b) > g.saturating_add(50)
    };
    if !(b - g / 5..b)
        .any(|j| (l..r).filter(|&i| magenta(i, j)).count() * 4 >= 3 * (r - l) as usize)
    {
        return None;
    }
    let (a, u) = (l + (r - l) * 2 / 5, t + g * 3 / 8);
    let dim = ((r - a) as usize, (b - g / 10 - u) as usize);
    let ink = |i: usize, j: usize| source.get_pixel(a + i as u32, u + j as u32)[0] < 139;
    let mut used = vec![false; dim.0 * dim.1];
    let mut fill = crate::cv::components::FloodFill::default();
    let mut zeros = Vec::new();
    for j in 0..dim.1 {
        for i in 0..dim.0 {
            if used[j * dim.0 + i] || !ink(i, j) {
                continue;
            }
            let cc = fill.take(dim, (i, j), &mut used, 1, |x, y, _, _| ink(x, y));
            let (x, y, c, d) = cc.bounds;
            let (dx, dy) = (c + 1 - x, d + 1 - y);
            if y == 0
                || dy * 4 < g as usize
                || dy * 5 > g as usize * 2
                || dx * 3 < dy
                || dx * 3 > 2 * dy
                || cc.points.len() * 4 < dx * dy
                || cc.points.len() * 4 > 3 * dx * dy
            {
                continue;
            }
            let (mx, my) = ((x + c) / 2, (y + d) / 2);
            let red = |i: usize| source.get_pixel(a + i as u32, u + my as u32)[0];
            // The centre of each 0 is paper, and both sides must show
            // clear contrast even if one is antialiased by the renderer.
            if red(mx) > 190
                && (x..mx).any(|i| red(i) < 155)
                && (mx..=c).any(|i| red(i) < 155)
                && (y..my).any(|j| ink(mx, j))
                && (my..=d).any(|j| ink(mx, j))
            {
                zeros.push(cc.bounds);
            }
        }
    }
    zeros.sort_unstable();
    let [first, last] = zeros.as_slice() else {
        return None;
    };
    let spacing = last.0 - first.0;
    if first.2 >= last.0
        || spacing > first.0
        || first.1.abs_diff(last.1) > 2
        || first.3.abs_diff(last.3) > 2
    {
        return None;
    }
    let (top, base) = (first.1.min(last.1), first.3.max(last.3));
    let stem = first.0 - spacing;
    if !(stem..first.0).any(|i| (top..=base).filter(|&j| ink(i, j)).count() * 2 >= base + 1 - top) {
        return None;
    }
    let left = a + stem as u32 + spacing as u32 / 5;
    let end = a + last.2 as u32 + 1;
    Some(BoxN {
        x: (left as f32 + 0.2) / w as f32,
        y: ((u + top as u32) as f32 + 0.2) / h as f32,
        w: ((end - left) as f32 - 0.4) / w as f32,
        h: ((base + 1 - top) as f32 - 0.4) / h as f32,
    })
}

fn nan_percent(page: &Page, r: &Region) -> bool {
    !r.manual
        && r.text.eq_ignore_ascii_case("NaN")
        && r.independently_confirmed
        && r.authorized_for_removal()
        && r.confidence.unwrap_or_default() >= 0.95
        && page.regions.iter().any(|u| {
            u.kind == Kind::Unit
                && u.text.trim() == "%"
                && (u.rect.y + u.rect.h / 2. - r.rect.y - r.rect.h / 2.).abs() < r.rect.h / 3.
                && (u.rect.x - r.rect.x - r.rect.w).abs() < r.rect.w / 5.
        })
}

#[derive(Debug)]
struct Parts {
    number: BoxN,
    valve: (u32, u32, u32, u32),
    percent: (u32, u32, u32, u32),
}

// A short % box at the right of a valve can miss the actual ink entirely.
// Require a warning triangle to the left, an isolated valve above the
// baseline, and four distinct components for N, a, N and the percent sign.
fn nan_parts(src: &RgbImage, rect: BoxN) -> Option<Parts> {
    let (w, h) = src.dimensions();
    let (x, y, r, b) = rect.to_pixel_rect(w, h);
    let g = b - y;
    if !(50..=115).contains(&g)
        || !(g * 7 / 4..=g * 5 / 2).contains(&(r - x))
        || y < g * 2
        || r + 8 >= w
    {
        return None;
    }
    let t = y - g * 7 / 5;
    let dim = ((r + 5 - x) as usize, (b - t) as usize);
    let mut visited = vec![false; dim.0 * dim.1];
    let mut flood = crate::cv::components::FloodFill::default();
    let dark = |i: usize, j: usize| {
        src.get_pixel(x + i as u32, t + j as u32)
            .0
            .into_iter()
            .all(|v| v < 140)
    };
    let mut valve = None;
    let mut glyphs = Vec::new();
    for j in 0..dim.1 {
        for i in 0..dim.0 {
            if visited[j * dim.0 + i] || !dark(i, j) {
                continue;
            }
            let cc = flood.take(dim, (i, j), &mut visited, 1, |a, c, _, _| dark(a, c));
            let (a, c, u, v) = cc.bounds;
            let (l, top, right, end) = (
                x + a as u32,
                t + c as u32,
                x + u as u32 + 1,
                t + v as u32 + 1,
            );
            if l < x + g * 2 / 3 {
                continue;
            }
            if top < y
                && end > y
                && right - l >= g
                && end - top >= g
                && end - top < 2 * g
                && cc.points.len() > (g * g / 4) as usize
            {
                if valve.is_some() {
                    return None;
                }
                valve = Some((l, top, right, end));
            } else if top > y
                && end < b
                && end - top >= g / 4
                && end - top <= g / 2
                && right - l >= g / 6
                && right - l <= g / 2
                && cc.points.len() > ((right - l) * (end - top) / 4) as usize
            {
                glyphs.push((l, top, right, end));
            }
        }
    }
    glyphs.sort_unstable();
    let [n, a, last, p] = glyphs.as_slice() else {
        return None;
    };
    let valve = valve?;
    if valve.0.abs_diff(n.0) > g / 8
        || valve.2.abs_diff(p.2) > g / 8
        || valve.3 + 3 >= n.1
        || n.1.abs_diff(last.1) > 3
        || p.1.abs_diff(last.1) > 3
        || a.1 <= n.1 + g / 20
        || glyphs
            .windows(2)
            .any(|s| s[0].2 >= s[1].0 || s[0].3.abs_diff(s[1].3) > 3 || s[1].0 - s[0].2 > g / 7)
        || (y..b)
            .flat_map(|j| (x..n.0).map(move |i| (i, j)))
            .filter(|&(i, j)| {
                let [r, g, b] = src.get_pixel(i, j).0;
                r > 160 && g > 130 && b < 100
            })
            .count()
            < (g * g / 60) as usize
    {
        return None;
    }
    let number = BoxN {
        x: (n.0 as f32 - 0.8) / w as f32,
        y: (n.1 as f32 - 0.8) / h as f32,
        w: ((last.2 - n.0) as f32 + 0.6) / w as f32,
        h: ((n.3 - n.1) as f32 + 1.6) / h as f32,
    };
    Some(Parts {
        number,
        valve,
        percent: *p,
    })
}

fn valve(page: &Page, r: &Region) -> bool {
    !r.manual
        && r.authorized_for_removal()
        && r.independently_confirmed
        && r.confidence.unwrap_or_default() >= 0.98
        && r.text.trim() == "100"
        && page.regions.iter().any(|other| {
            other.kind == Kind::Unit
                && other.text.trim() == "%"
                && (other.rect.x - r.rect.x - r.rect.w).abs() < r.rect.w / 10.
                && (other.rect.y - r.rect.y).abs() < r.rect.h / 5.
        })
        && page.regions.iter().any(|other| {
            static_caption(other)
                && other.rect.x < r.rect.x
                && r.rect.x - other.rect.x < r.rect.w * 5.
                && other.rect.y < r.rect.y
                && r.rect.y - other.rect.y < r.rect.h
        })
        && page.regions.iter().any(|other| {
            library(other)
                && other.text.to_ascii_lowercase().contains("valve")
                && other.rect.x <= r.rect.x
                && other.rect.x + other.rect.w >= r.rect.x + r.rect.w
                && other.rect.y < r.rect.y
                && r.rect.y - other.rect.y < r.rect.h * 4.
        })
}

pub(super) fn refine(source: &RgbImage, page: &mut Page) {
    if !page
        .regions
        .iter()
        .any(|r| valve(page, r) || nan_percent(page, r))
    {
        return;
    }
    let (l, t, right, b) = page.crop.to_pixel_rect(source.width(), source.height());
    let crop = imageops::crop_imm(source, l, t, right - l, b - t);
    let cells = columns(&*crop, page);
    for i in 0..page.regions.len() {
        let r = &page.regions[i];
        if valve(page, r) || nan_percent(page, r) {
            let Some(local) = r.rect.clipped_local(page.crop) else {
                continue;
            };
            let (x, y, end, bottom) = local.to_pixel_rect(right - l, b - t);
            if !cells
                .iter()
                .any(|c| c.x < x && c.y < y && end < c.end && bottom < c.bottom)
            {
                continue;
            }
            if nan_percent(page, r) {
                if let Some(parts) = nan_parts(source, r.rect) {
                    page.regions[i].number_bbox = Some(parts.number);
                }
            } else if let Some(inner) = position(source, r.rect) {
                page.regions[i].number_bbox = Some(inner);
            }
        }
    }
}

// Capture printed ink before the general label mask. Explicit selections,
// safety plates and units have already been protected. The fill detector
// must see the original chroma to distinguish ink from dark equipment.
pub(super) fn printed_inks(
    source: &RgbImage,
    guard: &image::GrayImage,
    page: &Page,
) -> Vec<(u32, u32)> {
    let mut inks = Vec::new();
    for cell in columns(source, page) {
        for y in cell.y..cell.bottom {
            for x in cell.x..cell.end {
                let p = source.get_pixel(x, y).0;
                if px_sat(p) < 24 || guard.get_pixel(x, y)[0] != 0 {
                    continue;
                }
                let [r, g, b] = p;
                let alarm_pigment = r > g.saturating_add(28)
                    && (r > b.saturating_add(24) || b > g.saturating_add(28))
                    || g > r.saturating_add(24) && b > r.saturating_add(10)
                    || r > b.saturating_add(30) && g > b.saturating_add(30);
                if alarm_pigment {
                    inks.push((x, y));
                }
            }
        }
    }
    inks
}

pub(super) fn neutralize_inks(source: &RgbImage, image: &mut RgbImage, inks: Vec<(u32, u32)>) {
    for (x, y) in inks {
        let p = source.get_pixel(x, y);
        if image.get_pixel(x, y) == p {
            image.put_pixel(x, y, Rgb([luma(p.0); 3]));
        }
    }
}

// Refine confirmed example readings after model inference. A newly painted
// color must remain visible to the residual audit, including near a valve.
pub(super) fn normalize(
    source: &RgbImage,
    image: &mut RgbImage,
    guard: &image::GrayImage,
    page: &Page,
) {
    let cells = columns(source, page);
    for cell in cells {
        for r in page.regions.iter().filter(|r| {
            !r.manual
                && r.independently_confirmed
                && r.remove
                && r.review_choice != Some(crate::model::ReviewChoice::Keep)
        }) {
            let Some(rect) = r.rect.clipped_local(page.crop) else {
                continue;
            };
            let (a, t, b, d) = rect.to_pixel_rect(image.width(), image.height());
            if a < cell.x || t < cell.y || b > cell.end || d > cell.bottom {
                continue;
            }
            if r.kind == Kind::Status
                && r.text.trim() == "OPH"
                && b + 10 >= cell.end
                && t <= cell.y + (d - t) * 3
            {
                // Compression at the top of a previously proved OPH slot can
                // link two glyphs to a false horizontal stroke. The physical
                // column divider lies to the right of the complete text box.
                for j in t..d {
                    for i in a..b {
                        let ink = source.get_pixel(i, j).0;
                        if guard.get_pixel(i, j)[0] == 0 && px_sat(ink) <= 28 && luma(ink) < 175 {
                            image.put_pixel(i, j, Rgb([192; 3]));
                        }
                    }
                }
            } else if nan_percent(page, r) {
                let Some(parts) = nan_parts(source, rect) else {
                    continue;
                };
                let (nx, ny, nr, nb) = parts.number.to_pixel_rect(image.width(), image.height());
                for j in ny..nb {
                    for i in nx..nr {
                        if guard.get_pixel(i, j)[0] == 0 {
                            image.put_pixel(i, j, Rgb([192; 3]));
                        }
                    }
                }
                for (l, u, right, end) in [parts.valve, parts.percent] {
                    for j in u - 1..end + 1 {
                        for i in l..right + 1 {
                            let original = *source.get_pixel(i, j);
                            if guard.get_pixel(i, j)[0] == 0
                                && px_sat(original.0) < 38
                                && luma(original.0) < 179
                            {
                                image.put_pixel(i, j, original);
                            }
                        }
                    }
                }
            } else if valve(page, r) {
                if let Some(inner) = position(source, rect) {
                    let (left, top, right, bottom) =
                        inner.to_pixel_rect(image.width(), image.height());
                    if bottom.saturating_add(4) >= source.height() {
                        continue;
                    }
                    let sample = luma(source.get_pixel(left, bottom + 4).0);
                    if !(172..=225).contains(&sample) {
                        continue;
                    }
                    let paper = [sample; 3];
                    for j in top..bottom {
                        for i in left..right {
                            if guard.get_pixel(i, j)[0] != 0 {
                                continue;
                            }
                            image.put_pixel(i, j, Rgb(paper));
                        }
                        // The former wide numeric mask can spread the frame
                        // color onto the leading stroke of the percent sign.
                        // Restore only neutral source ink beside the digits.
                        for i in right..b {
                            let ink = *source.get_pixel(i, j);
                            if guard.get_pixel(i, j)[0] == 0
                                && px_sat(ink.0) < 24
                                && px_sat(image.get_pixel(i, j).0) > 30
                                && luma(ink.0) < 179
                            {
                                image.put_pixel(i, j, ink);
                            }
                        }
                    }
                }
            }
        }
    }
}

//! Repeated analog input limits beside pressure indicators. Require an
//! independent decimal in the same column, the same isolated silhouettes
//! on the native canvas and no conflicting labels, units, lines or guards.
use super::*;
use crate::domain_profile::{is_suo, MSUO};
use crate::model::{Region, ReviewChoice};

type Rect = (u32, u32, u32, u32);

fn decimal(s: &str) -> bool {
    s.split_once(['.', ',']).is_some_and(|(a, b)| {
        (1..=5).contains(&a.len())
            && b.len() == 1
            && a.bytes().chain(b.bytes()).all(|c| c.is_ascii_digit())
    })
}

struct Sample {
    area: Rect,
    ink: Vec<(u32, u32)>,
}

fn sample(src: &RgbImage, (x, t, r, b): Rect) -> Option<Sample> {
    let (w, h) = src.dimensions();
    if b <= t
        || r <= x
        || b >= h
        || r >= w
        || x < 3
        || t < 3
        || !(24..=75).contains(&(b - t))
        || !(20..=160).contains(&(r - x))
    {
        return None;
    }
    let dark = |i, j| luma(src.get_pixel(i, j).0) < 130;
    let active = |j| (x..r).any(|i| dark(i, j));
    let m = (t + b) / 2;
    if !active(m) {
        return None;
    }
    let top = (t..m).rev().find(|&j| !active(j))? + 1;
    let end = (m..b).find(|&j| !active(j))?;
    let height = end - top;
    if !(16..=36).contains(&height) {
        return None;
    }
    let column = |i| (top..end).any(|j| dark(i, j));
    let left = (x..r).find(|&i| column(i))?;
    let right = (x..r).rev().find(|&i| column(i))? + 1;
    if left < x + 2 || right + 2 > r || right - left < height || right - left > 5 * height {
        return None;
    }
    let width = right - left;
    let mut ink = Vec::new();
    for j in top..end {
        for i in left..right {
            let p = src.get_pixel(i, j).0;
            if px_sat(p) > 65 || luma(p) > 221 {
                return None;
            }
            if dark(i, j) {
                ink.push((i - left, j - top));
            }
        }
    }
    if ink.len() * 6 < (width * height) as usize || ink.len() * 4 > (width * height * 3) as usize {
        return None;
    }
    Some(Sample {
        area: (left, top, right, end),
        ink,
    })
}

fn matches(a: &Sample, b: &Sample) -> bool {
    let (l, t, r, d) = a.area;
    let (x, y, e, f) = b.area;
    if l.abs_diff(x) > d - t
        || (r - l).abs_diff(e - x) > 4
        || (d - t).abs_diff(f - y) > 3
        || t.abs_diff(y) < d - t
    {
        return false;
    }
    let covered = |a: &Sample, b: &Sample| {
        a.ink
            .iter()
            .filter(|&&(i, j)| {
                b.ink
                    .iter()
                    .any(|&(u, v)| u.abs_diff(i) <= 1 && v.abs_diff(j) <= 1)
            })
            .count()
            * 100
            >= a.ink.len() * 90
    };
    covered(a, b) && covered(b, a)
}

pub(super) fn erase(
    src: &RgbImage,
    dst: &mut RgbImage,
    page: &Page,
    canvas: [u8; 3],
    edges: &[(u32, u32)],
) {
    if !(175..=205).contains(&luma(canvas)) || px_sat(canvas) > 12 {
        return;
    }
    let (w, h) = src.dimensions();
    let local = |r: &Region| {
        r.rect
            .clipped_local(page.crop)
            .map(|a| a.to_pixel_rect(w, h))
    };
    let units: Vec<_> = page
        .regions
        .iter()
        .filter(|u| {
            u.kind == Kind::Unit
                && !u.manual
                && (u.independently_confirmed || u.confidence.is_some_and(|v| v >= 0.95))
                && !u.remove
                && u.text.trim().replace(' ', "").eq_ignore_ascii_case("barg")
        })
        .filter_map(local)
        .collect();
    if units.len() < 3 {
        return;
    }
    let aligned = |x: u32, t: u32| {
        units
            .iter()
            .filter(|&&(a, b, _, d)| {
                let g = d - b;
                a > x && (g..=6 * g).contains(&(a - x)) && b.abs_diff(t) < 24 * g
            })
            .count()
            >= 3
    };
    let mut confirmed = Vec::new();
    let mut candidates = Vec::new();
    for r in &page.regions {
        if r.manual
            || r.confidence.unwrap_or_default() < 0.9
            || matches!(
                r.review_choice,
                Some(ReviewChoice::Pending | ReviewChoice::Keep)
            )
        {
            continue;
        }
        let Some((x, y, e, b)) = local(r) else {
            continue;
        };
        if !aligned(x, y) {
            continue;
        }
        let text = r.text.trim();
        let value = if r.kind == Kind::Label {
            let Some((n, s)) = text.split_once(' ') else {
                continue;
            };
            if !matches!(s, "MSU" | MSUO) || !decimal(n) {
                continue;
            }
            n
        } else if r.kind == Kind::Value
            && (decimal(text) || text.len() == 2 && text.bytes().all(|c| c.is_ascii_digit()))
        {
            text
        } else {
            continue;
        };
        let g = b - y;
        let end = if r.kind == Kind::Label {
            e.min(x + g * 5 / 4)
        } else {
            e
        };
        let rect = (x.saturating_sub(g / 5), y, (end + g / 6).min(w), b);
        if r.authorized_for_removal() && r.independently_confirmed && decimal(value) {
            if let Some(s) = sample(src, rect) {
                confirmed.push((r, s));
            }
        } else if !r.remove && !r.removal_requested {
            candidates.push((Some(r), value, rect));
        }
    }
    // A missing upper limit is accepted only in the mirror position of
    // a verified lower limit, beside a separate confirmed HH/LL reading.
    for &(ux, uy, _, ub) in &units {
        let mid = (uy + ub) / 2;
        let g = ub - uy;
        if !(36..=80).contains(&g)
            || !page.regions.iter().any(|s| {
                s.kind == Kind::Alarm
                    && !s.manual
                    && matches!(s.text.trim(), "HH" | "LL")
                    && local(s).is_some_and(|(x, y, _, d)| {
                        x > ux && x - ux < 4 * g && (y + d).abs_diff(2 * mid) < g / 2
                    })
            })
        {
            continue;
        }
        for (_, lower) in &confirmed {
            let (x, t, e, d) = lower.area;
            let cy = (d + t) / 2;
            if !(mid + g * 3 / 4..=mid + g * 5 / 4).contains(&cy)
                || x >= ux
                || !(2 * g..=4 * g).contains(&(ux - x))
                || e - x > g
                || cy + g / 2 >= 2 * mid
            {
                continue;
            }
            let center = 2 * mid - cy;
            candidates.push((
                None,
                "",
                (
                    x.saturating_sub(g / 5),
                    center - g / 2,
                    (e + g / 5).min(w),
                    center + g / 2,
                ),
            ));
        }
    }
    for (owner, text, rect) in candidates {
        let Some(s) = sample(src, rect) else {
            continue;
        };
        let (l, t, r, b) = s.area;
        let height = b - t;
        let references = confirmed
            .iter()
            .filter(|(q, other)| {
                let same = if decimal(text) {
                    q.text == text
                } else {
                    q.text.replace(['.', ','], "") == text
                };
                (text.is_empty() && q.text.len() == 3 || same) && matches(&s, other)
            })
            .count();
        if references == 0 || text.is_empty() && references < 2 {
            continue;
        }
        let close = units.iter().any(|&(x, y, _, d)| {
            x > r && (x - r) < 5 * (d - y) && (t + b).abs_diff(y + d) < 4 * (d - y)
        });
        let beside_badge = page.regions.iter().any(|q| {
            q.kind == Kind::Status
                && !q.manual
                && q.independently_confirmed
                && is_suo(q.text.trim())
                && local(q).is_some_and(|(x, y, _, d)| {
                    x.abs_diff(r) < height / 2 && (y + d).abs_diff(t + b) < height
                })
        });
        if !close && !beside_badge {
            continue;
        }
        if page.regions.iter().any(|q| {
            if owner.is_some_and(|o| std::ptr::eq(o, q)) {
                return false;
            }
            local(q).is_some_and(|(x, y, e, d)| {
                x < r + 2
                    && e > l - 2
                    && y < b + 2
                    && d > t - 2
                    && !(!q.manual
                        && q.kind == Kind::Status
                        && is_suo(q.text.trim())
                        && q.independently_confirmed
                        && x + height / 5 >= r
                        && (r..r + 3).all(|i| (t..b).all(|j| luma(src.get_pixel(i, j).0) >= 130)))
            })
        }) {
            continue;
        }
        if r + 3 >= w
            || b + 2 >= h
            || (t - 2..b + 2).any(|y| (l - 2..r + 2).any(|x| edges.binary_search(&(x, y)).is_ok()))
        {
            continue;
        }
        for y in t - 2..b + 2 {
            for x in l - 2..r + 2 {
                let p = src.get_pixel(x, y).0;
                if px_sat(p) < 65 && luma(p) < luma(canvas) {
                    dst.put_pixel(x, y, Rgb(canvas));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repeated_limit_requires_matching_ink_and_no_competing_claim() {
        let mut page = Page::new(
            0,
            "column".into(),
            crate::model::Source::Image("unused".into()),
        );
        let make = |kind: Kind, text: &str, x: u32, y: u32| Region {
            uid: crate::model::new_region_id(),
            kind,
            text: text.into(),
            rect: BoxN {
                x: x as f32 / 512.,
                y: y as f32 / 512.,
                w: 48. / 512.,
                h: 40. / 512.,
            },
            remove: false,
            manual: false,
            numeric_only: kind == Kind::Value,
            review_choice: None,
            number_bbox: None,
            confidence: Some(0.99),
            independently_confirmed: kind == Kind::Unit,
            removal_requested: false,
        };
        page.regions = vec![
            make(Kind::Value, "1.8", 100, 80),
            make(Kind::Value, "18", 100, 180),
        ];
        page.regions[0].independently_confirmed = true;
        page.regions[0].remove = true;
        for y in [80, 180, 280] {
            page.regions.push(make(Kind::Unit, "bar g", 240, y));
        }
        let mut src = RgbImage::from_pixel(512, 512, Rgb([192; 3]));
        for y in 90..110 {
            for x in (108..116).chain(130..141) {
                src.put_pixel(x, y, Rgb([84; 3]));
                src.put_pixel(x, y + 100, Rgb([84; 3]));
            }
        }
        for case in 0..8 {
            let mut source = src.clone();
            let mut test = page.clone();
            let mut edges = vec![];
            match case {
                1 => test.regions[1].manual = true,
                2 => test.regions[1].review_choice = Some(ReviewChoice::Keep),
                3 => test.regions.push(make(Kind::Protect, "", 108, 175)),
                4 => test.regions[0].text = "1.5".into(),
                5 => test.regions[2].text = "kW".into(),
                6 => edges.push((111, 195)),
                7 => {
                    for x in 116..130 {
                        for y in 190..204 {
                            source.put_pixel(x, y, Rgb([80; 3]));
                        }
                    }
                }
                _ => {}
            }
            let mut after = source.clone();
            erase(&source, &mut after, &test, [192; 3], &edges);
            if case == 0 {
                assert_eq!(after.get_pixel(109, 195).0, [192; 3]);
                assert_eq!(after.get_pixel(109, 95).0, [84; 3]);
            } else {
                assert_eq!(after, source, "case {case}");
            }
        }
    }
}

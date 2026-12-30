//! A diagram border crossing the Station selector joins the two frames
//! into one component. Follow the physical rules on both sides of the
//! crossing, and reconstruct only lines proved outside the selector.
use super::*;
use crate::experion_theme::navigation_name;
type Rect = (u32, u32, u32, u32);
fn word(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_uppercase())
        .collect()
}
fn range(start: u32, end: u32, mut has: impl FnMut(u32) -> bool) -> Option<(u32, u32)> {
    let a = (start..end).find(|&i| has(i))?;
    let b = (a..end).find(|&i| !has(i)).unwrap_or(end);
    ((b - a) <= (end - start) / 8 && (b..end).all(|i| !has(i))).then_some((a, b))
}

fn first_button(s: &str) -> bool {
    s.len() == 4 && s != "CTRL" && navigation_name(s)
}

fn protected(page: &Page, src: &RgbImage, area: Rect) -> bool {
    limits::blocked(page, src, area)
        || page.regions.iter().any(|r| {
            (matches!(r.kind, Kind::Tag | Kind::Unit)
                || crate::safety::is_safety(r)
                || r.text.trim().eq_ignore_ascii_case("SIS"))
                && r.rect.clipped_local(page.crop).is_some_and(|rect| {
                    let (l, t, right, b) = rect.to_pixel_rect(src.width(), src.height());
                    l < area.2 && t < area.3 && right > area.0 && b > area.1
                })
        })
}

pub(super) fn apply(src: &RgbImage, out: &mut RgbImage, page: &Page) {
    let (w, h) = src.dimensions();
    let controls: Vec<_> = page
        .regions
        .iter()
        .filter(|r| r.kind == Kind::Label && !r.manual && r.review_choice.is_none())
        .filter_map(|r| {
            Some((
                word(&r.text),
                r.rect.clipped_local(page.crop)?.to_pixel_rect(w, h),
            ))
        })
        .collect();
    for (name, bb) in &controls {
        if name.len() != 3 || !navigation_name(name) {
            continue;
        }
        let (x, t, r, b) = *bb;
        let n = r - x;
        let g = b - t;
        if !(15..=170).contains(&g)
            || n < g
            || n > g * 3
            || x < n * 6
            || b + g >= h
            || r + n >= w
            || t < g
        {
            continue;
        }
        let same = |q: Rect| (q.1 + q.3).abs_diff(t + b) < g;
        let Some((ctrl, caption)) = controls.iter().find(|(s, q)| {
            (s == "CTRL" || s.strip_prefix("CTRL").is_some_and(first_button))
                && same(*q)
                && (3 * n..6 * n).contains(&x.saturating_sub(q.0))
        }) else {
            continue;
        };
        if ctrl == "CTRL"
            && !controls
                .iter()
                .any(|(s, q)| first_button(s) && same(*q) && q.0 > caption.0 && q.2 < x)
        {
            continue;
        }
        let l = caption.0.saturating_sub(g / 4);
        let dark = |i, j| luma(src.get_pixel(i, j).0) < 184;
        // Both filled faces have the same continuous height. Exclude the
        // thin external rule and require the straight bottom bevel.
        let face = |j| (x - n * 2..r).filter(|&i| dark(i, j)).count() * 100 > (n * 3) as usize * 60;
        let Some(mid) = (t..b).find(|&j| face(j)) else {
            continue;
        };
        let Some(top) = (t - g..mid).rev().find(|&j| !face(j)).map(|j| j + 1) else {
            continue;
        };
        let Some(bottom) = (mid..b + g).find(|&j| !face(j)) else {
            continue;
        };
        if bottom - top < g * 3 / 4 || bottom - top > g * 2 {
            continue;
        }
        if bottom + g / 3 > h {
            continue;
        }
        let Some(end) = (r.saturating_sub(g / 4)..r + n).find(|&i| !dark(i, bottom - 2)) else {
            continue;
        };
        if end < r || end - r > g * 3 / 2 || end + 3 >= w || top == 0 || l < n / 2 {
            continue;
        }
        let area = (l, top, end, bottom);
        if protected(page, src, area) {
            continue;
        }
        let canvas = *src.get_pixel(end + 2, bottom);
        if !(170..=210).contains(&canvas[0]) || canvas.0 != [canvas[0]; 3] {
            continue;
        }
        let stroke = |i, j| luma(src.get_pixel(i, j).0) < 135;
        let horiz = range(top, bottom, |j| (l - n / 2..l).all(|i| stroke(i, j)));
        let vert = range(x, end, |i| (bottom..bottom + g / 3).all(|j| stroke(i, j)));
        let corner = match (horiz, vert) {
            (Some((a, d)), Some((p, c))) => Some((a, d, p, c)),
            (None, None) => None,
            _ => continue,
        };
        // Earlier chrome erasure can extend left of the detected prefix.
        // Continue the same native stroke up to the first real interruption.
        if let Some((a, d, _, _)) = corner {
            let start = (l.saturating_sub(n * 2)..l)
                .rev()
                .take_while(|&i| (a..d).all(|j| stroke(i, j)))
                .last()
                .unwrap_or(l);
            if !protected(page, src, (start, a, l, d)) {
                for j in a..d {
                    for i in start..l {
                        out.put_pixel(i, j, *src.get_pixel(i, j));
                    }
                }
            }
        }
        // Do not disturb unrelated controls, modules or an already blank row.
        if corner.is_none()
            && !(top..bottom).any(|j| (l..end).any(|i| luma(out.get_pixel(i, j).0) < 165))
        {
            continue;
        }
        for j in top..bottom {
            for i in l..end {
                let color = match corner {
                    Some((a, d, _, c)) if j >= a && j < d && i < c => *src.get_pixel(l - 1, j),
                    Some((a, _, p, c)) if j >= a && i >= p && i < c => {
                        *src.get_pixel(i, bottom + g / 4)
                    }
                    _ => canvas,
                };
                out.put_pixel(i, j, color);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Region, ReviewChoice, Source};

    #[test]
    fn paired_buttons_require_navigation_labels_and_respect_protected_ink() {
        let mut page = Page::new(0, "selector".into(), Source::Image("test".into()));
        let mut src = RgbImage::from_pixel(512, 128, Rgb([192; 3]));
        for y in 32..48 {
            for x in 256..352 {
                src.put_pixel(x, y, Rgb([120; 3]));
            }
        }
        for (text, x) in [("CTRL", 192), ("MAIN", 256), ("AUX", 320)] {
            page.regions.push(Region {
                uid: crate::model::new_region_id(),
                kind: Kind::Label,
                text: text.into(),
                rect: BoxN {
                    x: x as f32 / 512.,
                    y: 0.25,
                    w: 32. / 512.,
                    h: 0.125,
                },
                manual: false,
                remove: false,
                removal_requested: false,
                numeric_only: false,
                confidence: Some(0.99),
                review_choice: None,
                independently_confirmed: false,
                number_bbox: None,
            });
        }
        let render = |p: &Page| {
            let mut out = src.clone();
            apply(&src, &mut out, p);
            out
        };
        let empty = RgbImage::from_pixel(512, 128, Rgb([192; 3]));
        assert_eq!(render(&page), empty);
        for value in ["AUTO", "STOP", "CTRL"] {
            page.regions[1].text = value.into();
            assert_eq!(render(&page), src);
        }
        page.regions.remove(1);
        page.regions[0].text = "CTRL: MAIN".into();
        assert_eq!(render(&page), empty);
        let mut guard = page.regions[1].clone();
        guard.kind = Kind::Unit;
        guard.text = "bar".into();
        page.regions.push(guard);
        assert_eq!(render(&page), src);
        page.regions.pop();
        page.regions[1].review_choice = Some(ReviewChoice::Keep);
        assert_eq!(render(&page), src);
    }
}

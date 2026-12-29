//! An integer printed across the last two dashes of a signal leading to
//! an instrument. Mark just the source stroke, including its intersections.
use super::*;
pub(super) struct Split {
    pub wire: Vec<(u32, u32)>,
    pub ink: Vec<(u32, u32)>,
}

pub(super) fn split(src: &RgbImage, page: &Page, row: &crate::model::Region) -> Option<Split> {
    if row.kind != Kind::Value
        || !row.independently_confirmed
        || row.manual
        || !row.authorized_for_removal()
        || row.confidence? < 0.95
        || row.text.len() != 3
        || !row.text.bytes().all(|c| c.is_ascii_digit())
    {
        return None;
    }
    let (w, h) = src.dimensions();
    let (l, t, r, d) = row
        .effective_numeric_rect()
        .clipped_local(page.crop)?
        .to_pixel_rect(w, h);
    let g = d - t;
    if !(24..=88).contains(&g) || !(g..=3 * g).contains(&(r - l)) || t < 3 * g || d + g > h {
        return None;
    }
    let tag = page.regions.iter().any(|v| {
        v.kind == Kind::Tag
            && v.confidence.unwrap_or_default() >= 0.90
            && !v.manual
            && v.rect.clipped_local(page.crop).is_some_and(|b| {
                let (x, a, _, e) = b.to_pixel_rect(w, h);
                (r..r + 4 * g).contains(&x) && (t + d).abs_diff(a + e) < g / 2
            })
    });
    if !tag {
        return None;
    }
    let paper = src.get_pixel(l, t).0;
    if !(180..=205).contains(&paper[0]) || paper != [paper[0]; 3] {
        return None;
    }
    let line = |x: u32| {
        let p = src.get_pixel(x, t).0;
        p == [p[0]; 3] && (85..=125).contains(&p[0]) && src.get_pixel(x, d - 1).0 == p
    };
    let a = (l + 1..r - 1).find(|&x| line(x))?;
    let u = (a + 1..r).find(|&x| !line(x))?;
    let color = src.get_pixel(a, t).0;
    if u - a > g / 8 || a - l < g / 8 || r - u < g || (u..r).any(line) {
        return None;
    }
    let clear = |y| (a..u).all(|x| src.get_pixel(x, y).0 == paper);
    let solid = |y| (a..u).all(|x| src.get_pixel(x, y).0 == color);
    let start = (t - g..t).rev().find(|&y| !solid(y))? + 1;
    let end = (d..d + g).find(|&y| !solid(y))?;
    let joint = (t..d).find(|&y| clear(y))?;
    let next = (joint..d).find(|&y| !clear(y))?;
    let n = joint - start;
    let gap = next - joint;
    if !(g / 3..g).contains(&n)
        || !(2..=g / 3).contains(&gap)
        || (end - next).abs_diff(n) > 2
        || start + 1 >= t
        || end <= d + 1
    {
        return None;
    }
    // A complete preceding dash establishes both pitch and height even
    // where colour fringing darkens the intersection with the text.
    let prior_end = (start - gap - 2..start).rev().find(|&y| solid(y))? + 1;
    let prior = (prior_end - g..prior_end).rev().find(|&y| !solid(y))? + 1;
    if (prior_end - prior).abs_diff(n) > 2
        || (start - prior_end).abs_diff(gap) > 2
        || !(prior_end..start).all(clear)
    {
        return None;
    }
    let mut wire = vec![];
    let mut ink = vec![];
    for y in t..d {
        for x in l..r {
            let p = src.get_pixel(x, y).0;
            if (a..u).contains(&x) && !(joint..next).contains(&y) {
                if p != src.get_pixel(a, y).0 || p.iter().any(|&z| z > color[0]) {
                    return None;
                }
                wire.push((x, y));
            } else if p != paper {
                if x <= l + 1
                    || x + 2 >= r
                    || y <= t + 1
                    || y + 2 >= d
                    || p.iter().any(|&z| z > paper[0])
                {
                    return None;
                }
                ink.push((x, y));
            }
        }
    }
    if ink.len() < g as usize * 4 {
        return None;
    }
    Some(Split { wire, ink })
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Region, Source};
    #[test]
    fn integer_crossing_needs_complete_signal_and_unambiguous_ink() {
        let mut img = RgbImage::from_pixel(512, 512, Rgb([192; 3]));
        let mut page = Page::new(0, "Trip setting".into(), Source::Image("unused".into()));
        let rect = BoxN {
            x: 100. / 512.,
            y: 200. / 512.,
            w: 80. / 512.,
            h: 44. / 512.,
        };
        let mut r = Region {
            uid: 1,
            kind: Kind::Value,
            text: "315".into(),
            rect,
            manual: false,
            remove: true,
            removal_requested: true,
            numeric_only: true,
            number_bbox: Some(rect),
            independently_confirmed: true,
            confidence: Some(0.99),
            review_choice: None,
        };
        page.regions.push(Region {
            uid: 2,
            kind: Kind::Tag,
            text: "PI-4200-01".into(),
            remove: false,
            removal_requested: false,
            numeric_only: false,
            number_bbox: None,
            rect: BoxN {
                x: 260. / 512.,
                ..rect
            },
            ..r.clone()
        });
        for y in [163, 196, 229] {
            for j in y..y + 27 {
                for x in 115..118 {
                    img.put_pixel(x, j, Rgb([95; 3]));
                }
            }
        }
        for x in [110, 134, 153] {
            for i in x..x + 11 {
                for j in 209..219 {
                    img.put_pixel(i, j, Rgb([0; 3]));
                }
            }
        }
        let p = split(&img, &page, &r).unwrap();
        assert_eq!(p.wire.len(), 3 * (23 + 15));
        assert!(p.ink.iter().all(|&(x, _)| !(115..118).contains(&x)));
        for (x, y) in [(116, 170), (116, 220), (100, 210), (115, 226)] {
            let mut broken = img.clone();
            broken.put_pixel(x, y, Rgb([22, 10, 0]));
            assert!(split(&broken, &page, &r).is_none());
        }
        r.manual = true;
        assert!(split(&img, &page, &r).is_none());
        r.manual = false;
        page.regions.clear();
        assert!(split(&img, &page, &r).is_none());
    }
}

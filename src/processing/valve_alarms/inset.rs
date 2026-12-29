use super::*;

// JPEG colour bleed can connect a warning square to the outer pill. In
// that case the colour component spans both, but the luminance profile
// still shows a thin wall, a clear gap and a separate dark square.
pub(in crate::processing) fn erase_compressed_inset(
    img: &mut RgbImage,
    [left, top, right, bottom]: [usize; 4],
    protected: &[BoxN],
) -> bool {
    let h = bottom - top;
    if !(24..=80).contains(&h) || top < h / 4 || bottom + h / 4 >= img.height() as usize {
        return false;
    }
    let pixel = |x: usize, y: usize| img.get_pixel(x as u32, y as u32).0;
    let mid = (top + bottom) / 2;
    let d = h / 4;
    if right - left < h * 2 {
        // The icon can itself be read as a second value. Once its face is
        // blank the next search may contain only the outer rail. A stroke
        // continuing past both ends of that narrow slot is not an icon.
        return right - left < h
            && right + d < img.width() as usize
            && (mid - d..mid + d).all(|y| {
                let [r, g, b] = pixel(right + d, y);
                r >= 195 && r == g && g == b
            })
            && (left..right).any(|x| {
                (top - h / 8..bottom + h / 8).all(|y| {
                    let p = pixel(x, y);
                    p[0] > p[1].max(p[2]).saturating_add(30) && luma(p) < 155
                })
            });
    }
    let Some([l, t, r, b]) = compressed_inset(img, [left, top, right, bottom]) else {
        return false;
    };
    // The first light sample still contains the blurred rim. Never
    // fall back to the larger colour component if the square is protected.
    let (width, height) = img.dimensions();
    if protected.iter().any(|rect| {
        let (a, c, e, f) = rect.to_pixel_rect(width, height);
        a < (r + 2) as u32 && c < (b + 2) as u32 && e > (l - 2) as u32 && f > (t - 1) as u32
    }) {
        return true;
    }
    let paper: Vec<_> = (mid - d..mid + d).map(|y| pixel(r + 4, y)).collect();
    let bg = [luma(median_rgb_of(&paper, [221; 3])); 3];
    for y in t - 1..b + 2 {
        for x in l - 2..r + 2 {
            img.put_pixel(x as u32, y as u32, Rgb(bg));
        }
    }
    true
}

// Shared with OCR refinement. An apparent zero can only be retired when
// this same probe resolves both the separate wall and the central mark.
pub(in crate::processing) fn compressed_inset(
    img: &RgbImage,
    field: [usize; 4],
) -> Option<[usize; 4]> {
    inspect(img, field, false)
}

fn inspect(
    img: &RgbImage,
    [left, top, right, bottom]: [usize; 4],
    paired_limit: bool,
) -> Option<[usize; 4]> {
    let h = bottom.checked_sub(top)?;
    if !(24..=80).contains(&h)
        || top < h / 4
        || bottom + h / 4 >= img.height() as usize
        || right > img.width() as usize
        || right < left + h * 2
    {
        return None;
    }
    let pixel = |x: usize, y: usize| img.get_pixel(x as u32, y as u32).0;
    let mid = (top + bottom) / 2;
    let d = h / 4;
    let column = |x| {
        (mid - d..mid + d)
            .map(|y| usize::from(luma(pixel(x, y))))
            .sum::<usize>()
            / (2 * d)
    };
    let end = left + 2 * h;
    let wall = (left..left + h / 2).find(|&x| column(x) < 145)?;
    let tinted = paired_limit
        && (wall..wall + h / 4).any(|x| {
            (mid - d..mid + d).all(|y| {
                let [r, g, b] = pixel(x, y);
                r.min(b) > g.saturating_add(70)
            })
        });
    let gap = (wall + 1..wall + h / 3).find(|&x| column(x) > if tinted { 160 } else { 170 })?;
    let l = (gap + 1..gap + h / 3).find(|&x| column(x) < 130)?;
    let r = (l + 1..end).find(|&x| column(x) >= 130)?;
    if (r - l).abs_diff(h) > h / 5 || l < gap + 3 || r + 4 >= right || column(r + 4) < 192 {
        return None;
    }
    let center = (l + r) / 2;
    let row = |y| {
        (center - d..center + d)
            .map(|x| usize::from(luma(pixel(x, y))))
            .sum::<usize>()
            / (2 * d)
    };
    let t = (mid - d * 3..mid).rev().find(|&y| row(y) >= 130)?;
    let b = (mid..mid + d * 3).find(|&y| row(y) >= 130)?;
    // A compressed, vertically stretched symbol is admissible only when
    // the paired reading and the HH/LL badge prove the same physical row.
    let stretched =
        paired_limit && b - t > r - l && b - t <= 4 * (r - l) / 3 && t.abs_diff(top) <= h / 4;
    if t < 2
        || b + 2 >= img.height() as usize
        || (!stretched && ((b - t).abs_diff(r - l) > h / 6 || t.abs_diff(top) > h / 6))
        || b.abs_diff(bottom) > h / 6
        || row(t - 2) < 160
        || row(b + 2) < 160
    {
        return None;
    }
    let red = |x, y| {
        let [a, g, c] = pixel(x, y);
        a > g.max(c).saturating_add(90) && [a, g, c] != [255, 0, 0]
    };
    if (mid - d..mid + d)
        .filter(|&y| red(center - d, y) && red(center + d, y) && luma(pixel(center, y)) < 60)
        .count()
        < d
    {
        return None;
    }
    Some([l, t, r, b])
}

// Some readings sit inside a wider warning frame. Probe the native source
// before the border pass removes the red evidence, keeping each wall intact.
pub(super) fn paired_limit(img: &RgbImage, rows: &[crate::model::Region], crop: BoxN) -> Vec<Icon> {
    let (w, h) = img.dimensions();
    let local =
        |r: &crate::model::Region| r.rect.clipped_local(crop).map(|b| b.to_pixel_rect(w, h));
    let mut result = Vec::new();
    for r in rows.iter().filter(|r| {
        !r.manual
            && r.authorized_for_removal()
            && r.independently_confirmed
            && r.confidence.is_some_and(|v| v >= 0.95)
    }) {
        let Some((x, y, end, b)) = local(r) else {
            continue;
        };
        let g = b - y;
        if !(36..=90).contains(&g) || x < 4 * g {
            continue;
        }
        let Some((_, _, unit_end, _)) = rows.iter().find_map(|u| {
            if u.kind != Kind::Unit
                || u.manual
                || u.remove
                || !u.independently_confirmed
                || !crate::numeric::is_known_unit(u.text.trim())
            {
                return None;
            }
            local(u).filter(|a| {
                a.0 + 2 >= end && a.0 <= end + g / 3 && (a.1 + a.3).abs_diff(y + b) < g / 2
            })
        }) else {
            continue;
        };
        if !rows.iter().any(|s| {
            s.kind == Kind::Alarm
                && !s.remove
                && !s.manual
                && matches!(s.text.trim(), "HH" | "LL")
                && s.confidence.is_some_and(|v| v >= 0.9)
                && local(s).is_some_and(|a| {
                    a.0 >= unit_end
                        && a.0 <= unit_end + 2 * g
                        && (a.1 + a.3).abs_diff(y + b) < g / 2
                })
        }) {
            continue;
        }
        let mid = (y + b) / 2;
        let d = g / 6;
        let dark = |i| {
            (mid - d..mid + d)
                .map(|j| u32::from(luma(img.get_pixel(i, j).0)))
                .sum::<u32>()
                < 2 * d * 130
        };
        let Some(last) = (x - 4 * g..x - g / 2).rev().find(|&i| dark(i)) else {
            continue;
        };
        let Some(first) = (x - 4 * g..last).rev().find(|&i| !dark(i)) else {
            continue;
        };
        let side = last - first;
        if !(g / 2..=g).contains(&side) {
            continue;
        }
        let left = (first + 1).saturating_sub(side / 2);
        let Some(top) = mid.checked_sub(side / 2) else {
            continue;
        };
        let field = [left, top, x, top + side].map(|n| n as usize);
        let Some([l, t, e, f]) = inspect(img, field, true) else {
            continue;
        };
        let bounds = BoxN {
            x: (l - 2) as f32 / w as f32,
            y: (t - 1) as f32 / h as f32,
            w: (e + 4 - l) as f32 / w as f32,
            h: (f + 3 - t) as f32 / h as f32,
        };
        if rows.iter().any(|u| {
            u.rect
                .clipped_local(crop)
                .is_some_and(|a| a.iou(bounds) > 0.)
        }) {
            continue;
        }
        let mut samples = Vec::new();
        for j in t + 3..f - 3 {
            samples.push(img.get_pixel((e + 4) as u32, j as u32).0);
        }
        let bg = luma(median_rgb_of(&samples, [221; 3]));
        if !(195..=235).contains(&bg) {
            continue;
        }
        let pixels = (t - 1..f + 2)
            .flat_map(|j| (l - 2..e + 2).map(move |i| (i as u32, j as u32)))
            .collect();
        result.push(Icon {
            bounds,
            pixels,
            background: [bg; 3],
        });
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_limit_icon_requires_a_separate_unit_and_does_not_touch_the_frame() {
        let mut img = RgbImage::from_pixel(512, 256, Rgb([221; 3]));
        for y in 70..186 {
            for x in 108..112 {
                img.put_pixel(x, y, Rgb([186, 66, 185]));
            }
            for x in 112..120 {
                img.put_pixel(x, y, Rgb([165; 3]));
            }
        }
        let expected = img.clone();
        for y in 108..148 {
            for x in 120..160 {
                let color = if (138..142).contains(&x) && (116..140).contains(&y) {
                    [78, 11, 10]
                } else {
                    [202, 33, 34]
                };
                img.put_pixel(x, y, Rgb(color));
            }
        }
        let make = |kind: Kind, text: &str, x: u32, w: u32| crate::model::Region {
            uid: crate::model::new_region_id(),
            kind,
            text: text.into(),
            rect: BoxN {
                x: x as f32 / 512.,
                y: 102. / 256.,
                w: w as f32 / 512.,
                h: 52. / 256.,
            },
            number_bbox: None,
            numeric_only: kind == Kind::Value,
            manual: false,
            remove: kind == Kind::Value,
            review_choice: None,
            removal_requested: false,
            confidence: Some(0.99),
            independently_confirmed: true,
        };
        let rows = vec![
            make(Kind::Value, "1.5", 240, 60),
            make(Kind::Unit, "bar g", 301, 84),
            make(Kind::Alarm, "HH", 402, 50),
        ];
        let found = paired_limit(&img, &rows, BoxN::default());
        assert_eq!(found.len(), 1);
        let (slots, split) = super::super::detect_for_cleanup(&img, &rows, BoxN::default());
        assert_eq!(slots.len() - split, 1);
        let mut reserve = crate::experion_theme::BorderReference::test_replacements(vec![
            (139, 128, [96; 3]),
            (174, 128, [180; 3]),
        ]);
        let mut deferred = img.clone();
        super::super::erase_paired(&mut deferred, &slots[split..], &mut reserve);
        assert_eq!(reserve.coordinates().collect::<Vec<_>>(), vec![(174, 128)]);
        assert_eq!(deferred.get_pixel(139, 128).0, [221; 3]);
        assert_eq!(deferred.get_pixel(110, 128), img.get_pixel(110, 128));
        let number = rows[0].rect;
        assert!(super::super::already_cleared(
            &found,
            number,
            img.dimensions()
        ));
        assert!(!super::super::already_cleared(
            &found,
            BoxN { y: 0.1, ..number },
            img.dimensions()
        ));
        assert!(!super::super::already_cleared(
            &found,
            BoxN { x: 0.8, ..number },
            img.dimensions()
        ));
        let mut stretched = img.clone();
        for y in (102..108).chain(148..153) {
            for x in 120..160 {
                stretched.put_pixel(x, y, Rgb([202, 33, 34]));
            }
        }
        assert!(compressed_inset(&stretched, [100, 108, 240, 148]).is_none());
        assert_eq!(paired_limit(&stretched, &rows, BoxN::default()).len(), 1);
        let mut after = img.clone();
        found[0].erase(&mut after);
        for y in 0..256 {
            for x in 0..512 {
                if (118..162).contains(&x) && (106..150).contains(&y) {
                    assert_eq!(after.get_pixel(x, y).0, [221; 3]);
                } else {
                    assert_eq!(after.get_pixel(x, y), expected.get_pixel(x, y));
                }
            }
        }
        for n in 0..5 {
            let mut test = rows.clone();
            match n {
                0 => test[0].independently_confirmed = false,
                1 => test[1].kind = Kind::Label,
                2 => test[2].kind = Kind::Label,
                3 => test.push(make(Kind::Protect, "", 129, 20)),
                _ => test.push(make(Kind::Alarm, "H", 129, 20)),
            }
            assert!(paired_limit(&img, &test, BoxN::default()).is_empty());
        }
    }

    #[test]
    fn compressed_warning_preserves_pill_wall_and_nearby_unit() {
        let mut img = RgbImage::from_pixel(160, 96, Rgb([221; 3]));
        for y in 16..80 {
            for x in 13..17 {
                img.put_pixel(x, y, Rgb([175, 104, 104]));
            }
        }
        for y in 28..68 {
            for x in 24..64 {
                let p = if (42..46).contains(&x) && (36..60).contains(&y) {
                    [78, 11, 10]
                } else {
                    [202, 33, 34]
                };
                img.put_pixel(x, y, Rgb(p));
            }
            img.put_pixel(85, y, Rgb([24; 3]));
        }
        let before = img.clone();
        let field = [8, 30, 124, 66];
        let keep = BoxN {
            x: 0.25,
            y: 0.45,
            w: 0.1,
            h: 0.1,
        };
        assert!(erase_compressed_inset(&mut img, field, &[keep]));
        assert_eq!(img, before);
        assert!(erase_compressed_inset(&mut img, field, &[]));
        assert!(erase_compressed_inset(&mut img, [8, 30, 23, 66], &[]));
        for (x, y, p) in img.enumerate_pixels() {
            if (24..64).contains(&x) && (28..68).contains(&y) {
                assert_eq!(p.0, [221; 3]);
            } else {
                assert_eq!(p, before.get_pixel(x, y));
            }
        }
        for x in 13..17 {
            img.put_pixel(x, 28, Rgb([221; 3]));
        }
        assert!(!erase_compressed_inset(&mut img, [8, 30, 23, 66], &[]));
    }
}

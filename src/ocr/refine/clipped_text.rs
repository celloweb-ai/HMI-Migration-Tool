//! Repair clipped captions and verify page indices only when the original
//! ink corroborates a new reading. The sole removable case is a page index
//! inside a separately verified Station pagination control.
use super::*;

type Bounds = (u32, u32, u32, u32);

fn eligible(r: &Region) -> bool {
    !r.manual
        && r.review_choice.is_none()
        && !r.remove
        && !r.removal_requested
        && (r.kind == Kind::Label
            || (r.kind == Kind::Value
                && r.numeric_only
                && matches!(r.text.trim().as_bytes(), [b'0'..=b'9'])))
        && r.rect.valid()
        && !r.independently_confirmed
}

fn ink(rgb: &RgbImage, x: u32, y: u32) -> bool {
    let p = rgb.get_pixel(x, y).0;
    crate::pixel_ops::luma(p) < 125 && crate::pixel_ops::px_sat(p) <= 45
}

/// Reject isolated fragments, unrelated fields and rules separated by a gap.
fn line(rgb: &RgbImage, (x, y, end, bottom): Bounds, max_gap: u32) -> Option<Bounds> {
    let mut columns = (x..end).filter(|&i| (y..bottom).any(|j| ink(rgb, i, j)));
    let left = columns.next()?;
    let mut last = left;
    for i in columns {
        if i - last > max_gap {
            return None;
        }
        last = i;
    }
    let mut rows = (y..bottom).filter(|&j| (left..=last).any(|i| ink(rgb, i, j)));
    Some((left, rows.next()?, last + 1, rows.next_back()? + 1))
}

fn cut_letter(rgb: &RgbImage, b: BoxN) -> Option<Bounds> {
    let (x, y, end, bottom) = b.to_pixel_rect(rgb.width(), rgb.height());
    let g = bottom - y;
    if !(16..=110).contains(&g) || end - x < 5 * g || end - x > 640 {
        return None;
    }
    // The ink must actually cross the cut. Stop at the first blank column,
    // well before any pipe connecting to the end of this label.
    let connected = |i| (y..bottom).any(|j| ink(rgb, i, j) && ink(rgb, i - 1, j));
    let right = (end..(end + g).min(rgb.width())).find(|&i| !connected(i))?;
    if right - end < g / 5 {
        return None;
    }
    let area = line(rgb, (x, y, right, bottom), g * 3 / 4)?;
    (area.3 - area.1 >= g / 2 && area.1 > y && area.3 < bottom).then_some(area)
}

/// A cropped mode prefix must have a further letter in the same right-aligned
/// readout. Never supply the missing letter from a tag or from this geometry.
fn clipped_mode(rgb: &RgbImage, rows: &[Region], i: usize) -> Option<(Role, Bounds)> {
    let old = rows[i].rect;
    let field = discrete_fields::bright_frame(rgb, old)?;
    let (w, h) = rgb.dimensions();
    let (left, top, right, bottom) = field.to_pixel_rect(w, h);
    let (x, y, end, stop) = old.to_pixel_rect(w, h);
    let g = stop - y;
    if !(3 * (bottom - top)..=10 * (bottom - top)).contains(&(right - left))
        || x < left + (right - left) / 2
        || y < top
        || stop > bottom
        || rows
            .iter()
            .enumerate()
            .any(|(j, r)| j != i && r.rect.iou(field) > 0.)
        || !rows.iter().any(|r| {
            r.kind == Kind::Tag
                && reliable(r)
                && normalize_tag(&r.text).is_some()
                && (0.0..=field.h).contains(&(field.y - r.rect.y - r.rect.h))
                && (r.rect.x + 0.5 * r.rect.w - field.x - 0.5 * field.w).abs() <= 0.35 * field.w
        })
    {
        return None;
    }
    let (a, t, r, b) = line(rgb, (left + 1, top + 1, right - 1, bottom - 1), g / 4)?;
    if a.abs_diff(x) > g / 4
        || t <= y
        || b >= stop
        || b - t < g / 2
        || !(g / 3..=g).contains(&r.checked_sub(end)?)
        || right - r > g / 3
    {
        return None;
    }
    Some((Role::Mode(right - 1), (a, t, r, b)))
}

#[derive(Clone, Copy)]
enum Role {
    Terminal,
    Heading,
    Pagination,
    Mode(u32),
}

fn agrees(role: Role, old: &str, fresh: &str) -> bool {
    match role {
        Role::Terminal => {
            old.is_ascii()
                && fresh.is_ascii()
                && old.len() == fresh.len()
                && old.len() >= 6
                && old != fresh
                && fresh.ends_with(|ch: char| ch.is_ascii_uppercase())
                && fresh.starts_with(&old[..old.len() - 1])
        }
        Role::Heading => {
            fresh.len() > old.len()
                && fresh.split_whitespace().count() > old.split_whitespace().count()
                && (fresh.strip_suffix(old).is_some_and(|s| s.ends_with(' '))
                    || fresh.strip_prefix(old).is_some_and(|s| s.starts_with(' ')))
        }
        Role::Pagination => {
            matches!(fresh.as_bytes(), [b'0'..=b'9'])
                && (!matches!(old.as_bytes(), [b'0'..=b'9']) || old == fresh)
        }
        Role::Mode(_) => matches!(old, "AUT" | "AUTC") && fresh == "AUTO",
    }
}

pub(super) fn verify(
    rgb: &RgbImage,
    rows: &mut [Region],
    models: &Path,
    cancel: &AtomicBool,
) -> Result<()> {
    let (w, h) = rgb.dimensions();
    let needs_banner = rows.iter().any(|r| {
        eligible(r)
            && r.rect.y < 0.25
            && (r.rect.w > 0.1 || r.text.chars().count() == 1 && r.rect.x > 0.66)
    });
    let banner = needs_banner
        .then(|| {
            let end = crate::experion_theme::detect_experion_chrome_top(rgb);
            crate::experion_theme::navigation(rgb, end as u32)
        })
        .flatten();
    let mut attempts = 0;
    for i in 0..rows.len() {
        let row = &rows[i];
        if !eligible(row) || attempts >= 8 {
            continue;
        }
        let old = row.text.trim();
        let (x, y, end, bottom) = row.rect.to_pixel_rect(w, h);
        let g = bottom - y;
        if !(12..=140).contains(&g) {
            continue;
        }
        let band = banner.as_ref().filter(|n| y >= n.top && bottom <= n.bottom);
        let (role, bounds) = if let Some(n) = band.filter(|n| {
            x >= n.number_span.0
                && end <= n.number_span.1
                && old.chars().count() == 1
                && (row.kind == Kind::Value || row.confidence.is_some_and(|s| s < 0.80))
        }) {
            let (left, right) = n.number_span;
            let Some(area) = line(rgb, (left, n.top, right, n.bottom), g / 4) else {
                continue;
            };
            if (area.0 + area.2).abs_diff(left + right) > g / 2
                || area.2 - area.0 > g
                || (area.3 - area.1).abs_diff(g) > g / 3
                || (area.1 + area.3).abs_diff(y + bottom) > g / 2
            {
                continue;
            }
            // A wide numeric detection can include blank space on one side.
            // Require all actual ink inside it before tightening the OCR crop.
            if row.kind == Kind::Value
                && (area.0 < x || area.1 < y || area.2 > end || area.3 > bottom)
            {
                continue;
            }
            (Role::Pagination, area)
        } else if row.kind == Kind::Value {
            // No verified page well. Never use caption recovery for values.
            continue;
        } else if let Some(n) = band.filter(|n| {
            end < n.left && reliable(row) && row.rect.w > 0.1 && old.split_whitespace().count() >= 2
        }) {
            let Some(area) = line(rgb, (0, y, n.left, bottom), g * 3 / 4) else {
                continue;
            };
            if area.2 - area.0 < end - x + g
                || area.3 - area.1 < g / 2
                || area.1 == y
                || area.3 == bottom
            {
                continue;
            }
            (Role::Heading, area)
        } else if matches!(old, "AUT" | "AUTC") && reliable(row) {
            let Some(area) = clipped_mode(rgb, rows, i) else {
                continue;
            };
            area
        } else if reliable(row)
            && old.is_ascii()
            && old.ends_with(" I")
            && old.split_whitespace().count() >= 3
        {
            let Some(area) = cut_letter(rgb, row.rect) else {
                continue;
            };
            (Role::Terminal, area)
        } else {
            continue;
        };
        let (a, t, r, b) = bounds;
        let pad = ((b - t) / 5).max(3);
        if r - a > 4000 || r - a > (b - t) * 64 || a < pad || t < pad || r + pad > w || b + pad > h
        {
            continue;
        }
        // Clip only the trailing padding, never the ink, at a field border.
        let width = match role {
            Role::Mode(limit) => (r + pad).min(limit) - (a - pad),
            _ => r - a + 2 * pad,
        };
        let rect = BoxN {
            x: (a - pad) as f32 / w as f32,
            y: (t - pad) as f32 / h as f32,
            w: width as f32 / w as f32,
            h: (b - t + pad * 2) as f32 / h as f32,
        };
        let aligned = if row.kind == Kind::Value {
            row.rect.contains_center(rect)
        } else {
            rect.contains_center(row.rect)
        };
        if !aligned
            || rows
                .iter()
                .enumerate()
                .any(|(j, other)| j != i && other.rect.iou(rect) > 0.)
        {
            continue;
        }
        check_cancel(cancel)?;
        attempts += 1;
        let source =
            image::imageops::crop_imm(rgb, a - pad, t - pad, width, b - t + 2 * pad).to_image();
        let Some((fresh, score)) = field_checks::reread_crop(models, &source, cancel)? else {
            continue;
        };
        if !agrees(role, old, &fresh) {
            continue;
        }
        let row = &mut rows[i];
        row.text = fresh;
        row.rect = rect;
        row.confidence = Some(score);
        row.independently_confirmed = true;
        if matches!(role, Role::Pagination) {
            row.kind = Kind::Value;
            row.refresh_numeric_confirmation();
            row.remove = true;
            row.removal_requested = true;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unconfirmed_single_digit_needs_a_physical_navigation_well() {
        let mut row = Region {
            uid: crate::model::new_region_id(),
            text: "1".into(),
            kind: Kind::Value,
            rect: BoxN {
                x: 0.90,
                y: 0.08,
                w: 0.02,
                h: 0.04,
            },
            confidence: Some(0.999),
            remove: false,
            removal_requested: false,
            manual: false,
            review_choice: None,
            independently_confirmed: false,
            numeric_only: true,
            number_bbox: None,
        };
        row.number_bbox = Some(row.rect);
        assert!(eligible(&row));
        let img = RgbImage::from_pixel(1000, 600, image::Rgb([221; 3]));
        let mut rows = [row.clone()];
        verify(&img, &mut rows, Path::new(""), &AtomicBool::new(false)).unwrap();
        assert_eq!(rows[0], row);
        for text in ["12", "0.1", "-1", "I", "1%"] {
            assert!(!eligible(&Region {
                text: text.into(),
                ..row.clone()
            }));
        }
        for choice in [
            ReviewChoice::Keep,
            ReviewChoice::Remove,
            ReviewChoice::Pending,
        ] {
            assert!(!eligible(&Region {
                review_choice: Some(choice),
                ..row.clone()
            }));
        }
        assert!(!eligible(&Region {
            manual: true,
            ..row.clone()
        }));
        assert!(!eligible(&Region {
            independently_confirmed: true,
            ..row.clone()
        }));
        assert!(!eligible(&Region {
            numeric_only: false,
            ..row
        }));
    }

    #[test]
    fn clipped_mode_requires_extra_ink_a_tag_and_an_exact_reread() {
        let mut img = RgbImage::from_pixel(500, 250, image::Rgb([192; 3]));
        let bounds = |x: u32, y: u32, w: u32, h: u32| BoxN {
            x: x as f32 / 500.,
            y: y as f32 / 250.,
            w: w as f32 / 500.,
            h: h as f32 / 250.,
        };
        let mode = Region {
            uid: crate::model::new_region_id(),
            text: "AUT".into(),
            kind: Kind::Label,
            rect: bounds(230, 109, 48, 24),
            confidence: Some(0.999),
            remove: false,
            removal_requested: false,
            manual: false,
            review_choice: None,
            independently_confirmed: false,
            numeric_only: false,
            number_bbox: None,
        };
        let tag = Region {
            uid: crate::model::new_region_id(),
            text: "SCA-1234-01".into(),
            kind: Kind::Tag,
            rect: bounds(166, 75, 125, 20),
            ..mode.clone()
        };
        let mut rows = vec![mode, tag];
        for x in 100..300 {
            for y in 105..137 {
                img.put_pixel(x, y, image::Rgb([221; 3]));
            }
        }
        for start in [232, 248, 264, 280] {
            if start == 280 {
                assert!(clipped_mode(&img, &rows, 0).is_none());
            }
            for x in start..start + 14 {
                for y in 112..130 {
                    img.put_pixel(x, y, image::Rgb([0; 3]));
                }
            }
        }
        let (role, area) = clipped_mode(&img, &rows, 0).unwrap();
        assert_eq!(area, (232, 112, 294, 130));
        assert!(agrees(role, "AUT", "AUTO"));
        assert!(agrees(role, "AUTC", "AUTO"));
        assert!(!agrees(role, "AUTC", "AUTC"));
        assert!(!agrees(role, "AUT", "AUT0"));
        assert!(!agrees(role, "AUT", "AUT"));
        assert!(clipped_mode(&img, &rows[..1], 0).is_none());
        rows.push(Region {
            uid: crate::model::new_region_id(),
            kind: Kind::Unit,
            text: "V".into(),
            rect: bounds(278, 110, 17, 20),
            ..rows[0].clone()
        });
        assert!(clipped_mode(&img, &rows, 0).is_none());
    }

    #[test]
    fn extension_follows_a_cut_letter_but_stops_before_a_pipe() {
        let mut img = RgbImage::from_pixel(400, 100, image::Rgb([211; 3]));
        for start in (22..=222).step_by(20) {
            for x in start..start + 6 {
                for y in 26..54 {
                    img.put_pixel(x, y, image::Rgb([0; 3]));
                }
            }
        }
        for x in 222..246 {
            for y in 26..32 {
                img.put_pixel(x, y, image::Rgb([0; 3]));
            }
        }
        for x in 252..400 {
            for y in 38..43 {
                img.put_pixel(x, y, image::Rgb([95; 3]));
            }
        }
        let b = BoxN {
            x: 0.05,
            y: 0.2,
            w: 0.52,
            h: 0.4,
        };
        assert_eq!(cut_letter(&img, b), Some((22, 26, 246, 54)));
        assert!(cut_letter(&img, BoxN { w: 0.57, ..b }).is_none());
        for y in 20..60 {
            img.put_pixel(227, y, image::Rgb([211; 3]));
        }
        assert!(cut_letter(&img, b).is_none());
    }

    #[test]
    fn corrected_label_keeps_all_prior_words_and_never_becomes_a_value() {
        assert!(agrees(Role::Terminal, "AUX PUMP I", "AUX PUMP B"));
        assert!(!agrees(Role::Terminal, "AUX PUMP I", "AUX PUMP 5"));
        assert!(!agrees(Role::Terminal, "AUX PUMP I", "AIR PUMP B"));
        assert!(agrees(Role::Heading, "SEAL SYSTEM", "PUMP A SEAL SYSTEM"));
        assert!(!agrees(
            Role::Heading,
            "SEAL SYSTEM",
            "PUMP A RESEAL SYSTEM"
        ));
        assert!(agrees(Role::Pagination, "1", "1"));
        assert!(!agrees(Role::Pagination, "1", "7"));
        assert!(!agrees(Role::Pagination, "?", "90"));
        assert!(!agrees(Role::Pagination, "?", "I"));
    }

    #[test]
    fn reviewed_or_protected_labels_are_never_reinterpreted() {
        let mut r = Region {
            uid: crate::model::new_region_id(),
            rect: BoxN::default(),
            text: "?".into(),
            kind: Kind::Label,
            confidence: Some(0.4),
            remove: false,
            removal_requested: false,
            manual: false,
            review_choice: None,
            independently_confirmed: false,
            numeric_only: false,
            number_bbox: None,
        };
        assert!(eligible(&r));
        for choice in [
            ReviewChoice::Pending,
            ReviewChoice::Keep,
            ReviewChoice::Remove,
        ] {
            r.review_choice = Some(choice);
            assert!(!eligible(&r));
        }
        r.review_choice = None;
        r.manual = true;
        assert!(!eligible(&r));
        r.manual = false;
        for kind in [Kind::Unit, Kind::Tag, Kind::Protect, Kind::Alarm] {
            r.kind = kind;
            assert!(!eligible(&r));
        }
    }

    #[test]
    #[ignore = "Requires a private native crop with truncated automatic labels"]
    fn native_clipped_labels() -> Result<()> {
        let folder = PathBuf::from(std::env::var("HMI_TEST_CLIPPED_CASE")?);
        let raw: serde_json::Value =
            serde_json::from_slice(&std::fs::read(folder.join("review-session.pivision"))?)?;
        let mut page: Page = serde_json::from_value(raw["pages"][0].clone())?;
        for r in &mut page.regions {
            r.rect = r.rect.local(page.crop);
            r.number_bbox = r.number_bbox.map(|b| b.local(page.crop));
        }
        let img = image::open(folder.join("original-crop.png"))?.to_rgb8();
        let models = models_dir().unwrap();
        let before = page.regions.clone();
        let cancel = AtomicBool::new(false);
        verify(&img, &mut page.regions, &models, &cancel)?;
        let changed: Vec<_> = before
            .iter()
            .zip(&page.regions)
            .filter(|(a, b)| a != b)
            .map(|(a, b)| {
                eprintln!(
                    "{:?} -> {:?}, confidence {:?}, remove {}",
                    a.text, b.text, b.confidence, b.remove
                );
                assert!(eligible(a) && b.independently_confirmed && a.uid == b.uid);
                assert!(b.kind == Kind::Label && !b.remove || b.authorized_for_removal());
                b.text.as_str()
            })
            .collect();
        for expected in std::env::var("HMI_TEST_CLIPPED_EXPECTED")?.split('|') {
            assert!(
                changed.contains(&expected),
                "No confirmed reading for {expected:?}"
            );
        }
        let again = page.regions.clone();
        verify(&img, &mut page.regions, &models, &cancel)?;
        assert_eq!(again, page.regions);
        Ok(())
    }
}

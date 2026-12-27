//! Nucleonic level displays. Phase swatches are fixed keys, whereas a
//! single-phase vessel and a bevelled density plot show live measurements.
//! Recognise all six swatches before using their colours as evidence.
use super::*;
use image::GrayImage;

const PHASES: [(&str, [u8; 3]); 6] = [
    ("GAS", [255, 255, 0]),
    ("FOAM", [0, 0, 255]),
    ("OIL", [0, 128, 0]),
    ("EMULSION", [255, 0, 255]),
    ("WATER", [128, 64, 64]),
    ("SAND", [255, 165, 0]),
];
const FACE: [u8; 3] = [192; 3];
type Rect = [u32; 4]; // left, top, width, height
fn phase(pixel: [u8; 3]) -> Option<usize> {
    PHASES.iter().position(|p| p.1 == pixel)
}

fn legends(
    swatches: &[(usize, Rect)],
    captions: &[(usize, u32, u32)],
    overview: bool,
) -> Vec<Rect> {
    let mut proven = vec![];
    for &(i, [x, y, w, h]) in swatches {
        if i != 0 {
            continue;
        }
        let mut group = vec![];
        let mut names = 0;
        for k in 0..6 {
            let (column, row) = if overview { (0, k) } else { (k / 3, k % 3) };
            let mut options = swatches.iter().filter(|&&(index, [a, b, u, v])| {
                if index != k || w.abs_diff(u) > w / 10 || h.abs_diff(v) > h / 10 {
                    return false;
                }
                let dx = if column == 0 {
                    a.abs_diff(x) < w / 8
                } else {
                    (2 * w..=3 * w).contains(&a.saturating_sub(x))
                };
                let pitch = if overview { h * 11 / 8 } else { h * 3 };
                dx && b.abs_diff(y + row as u32 * pitch) < h / 2
            });
            let Some(&(_, rect @ [a, b, u, v])) = options.next() else {
                break;
            };
            if options.next().is_some() {
                break;
            }
            let named = captions.iter().any(|&(index, cx, cy)| {
                index == k
                    && if overview {
                        cx > a + u && cx < a + 2 * u && cy.abs_diff(b + v / 2) < v / 3
                    } else {
                        cx.abs_diff(a + u / 2) < u / 4 && cy > b + v && cy < b + 2 * v
                    }
            });
            names += usize::from(named);
            group.push(rect);
        }
        // A compressed, short name may be lost. Its tile must still occupy
        // the unique remaining slot with the corresponding phase colour.
        if group.len() == 6 && names >= 5 {
            proven.extend(group)
        }
    }
    proven
}

fn disc(src: &RgbImage, out: &mut RgbImage, mask: &GrayImage, cx: u32, top: u32, glyph: u32) {
    let (w, h) = src.dimensions();
    if cx >= w || glyph == 0 {
        return;
    }
    let end = (top + glyph * 36).min(h);
    let Some(y) = (top..end).find(|&j| phase(src.get_pixel(cx, j).0).is_some()) else {
        return;
    };
    let color = *src.get_pixel(cx, y);
    let at = |x, y| *src.get_pixel(x, y) == color;
    let bottom = (y..end).find(|&j| !at(cx, j)).unwrap_or(end);
    if !(12 * glyph..=26 * glyph).contains(&(bottom - y)) {
        return;
    }
    let my = (y + bottom) / 2;
    let Some(left) = (0..cx).rev().find(|&i| !at(i, my)).map(|a| a + 1) else {
        return;
    };
    let Some(right) = (cx..w).find(|&i| !at(i, my)) else {
        return;
    };
    let mx = (left + right) / 2;
    if mx.abs_diff(cx) > glyph * 3 {
        return;
    }
    let Some(t) = (0..my).rev().find(|&j| !at(mx, j)).map(|a| a + 1) else {
        return;
    };
    let Some(b) = (my..h).find(|&j| !at(mx, j)) else {
        return;
    };
    let diameter = right - left;
    if !(100..=2400).contains(&diameter) || diameter.abs_diff(b - t) > 2 {
        return;
    }
    let rim =
        |i, j| src.get_pixel(i, j).0 == [128; 3] && src.get_pixel(i, j) == out.get_pixel(i, j);
    let radial = |i: u32, j: u32| {
        let dx = (2 * i + 1).abs_diff(left + right);
        let dy = (2 * j + 1).abs_diff(t + b);
        (dx * dx + dy * dy).abs_diff(diameter * diameter) <= diameter * 18
    };
    let mut spans = Vec::new();
    for j in t..b {
        let Some(l) = (left..right).find(|&i| at(i, j)) else {
            return;
        };
        let Some(r) = (left..right).rev().find(|&i| at(i, j)) else {
            return;
        };
        if !radial(l, j)
            || !radial(r, j)
            || (l + r + 1).abs_diff(left + right) > 3
            || !rim(l - 1, j)
            || !rim(r + 1, j)
            || !(l..=r).all(|i| {
                at(i, j)
                    && *out.get_pixel(i, j) == color
                    && mask.get_pixel(i, j)[0] == 0
                    && (at(i, j - 1) || rim(i, j - 1))
                    && (at(i, j + 1) || rim(i, j + 1))
            })
        {
            return;
        }
        spans.push((l, r, j));
    }
    for (l, r, j) in spans {
        for i in l..=r {
            out.put_pixel(i, j, Rgb(FACE));
        }
    }
}

/// A density plot comprises many active bands separated by continuous
/// dark and white bevels. Every line must be accounted for before editing.
fn plot(src: &RgbImage, out: &mut RgbImage, mask: &GrayImage, [x, y, w, h]: Rect) {
    if x == 0 || x + w >= src.width() || w < 300 || h < 200 || h * 2 < w || w * 2 < h {
        return;
    }
    let mut bands = 0;
    let mut in_band = false;
    let mut white = false;
    let mut dark = false;
    for j in y..y + h {
        let mut data = 0;
        let first = src.get_pixel(x, j).0;
        let mut uniform = true;
        for i in x..x + w {
            let p = src.get_pixel(i, j).0;
            if p != out.get_pixel(i, j).0 || mask.get_pixel(i, j)[0] != 0 {
                return;
            }
            uniform &= p == first;
            if phase(p).is_some() {
                data += 1
            } else if ![FACE, [255; 3], [63; 3]].contains(&p) {
                return;
            }
        }
        if data > 0 {
            if data * 3 < w
                || src.get_pixel(x - 1, j).0 != [63; 3]
                || src.get_pixel(x + w, j).0 != [255; 3]
            {
                return;
            }
            if !in_band {
                if bands > 0 && !(white && dark) {
                    return;
                }
                bands += 1;
                in_band = true;
                white = false;
                dark = false;
            }
        } else {
            if !uniform {
                return;
            }
            in_band = false;
            white |= first == [255; 3];
            dark |= first == [63; 3];
        }
    }
    if bands < 12 {
        return;
    }
    for j in y..y + h {
        for i in x..x + w {
            if phase(src.get_pixel(i, j).0).is_some() {
                out.put_pixel(i, j, Rgb(FACE));
            }
        }
    }
}

pub(super) fn clean(src: &RgbImage, out: &mut RgbImage, mask: &mut GrayImage, page: &Page) {
    let (w, h) = src.dimensions();
    if w < 320
        || h < 240
        || src.dimensions() != out.dimensions()
        || mask.dimensions() != src.dimensions()
    {
        return;
    }
    let mut tags = vec![];
    let mut percentages = vec![];
    let mut captions = vec![];
    for r in &page.regions {
        if r.manual || r.remove || !matches!(r.confidence, Some(c) if c >= 0.93) {
            continue;
        }
        let Some(rect) = r.rect.clipped_local(page.crop) else {
            continue;
        };
        let (l, t, a, b) = rect.to_pixel_rect(w, h);
        let text = r.text.trim();
        match r.kind {
            Kind::Tag if text.starts_with("LT-") && text.bytes().any(|c| c.is_ascii_digit()) => {
                tags.push(((l + a) / 2, b));
            }
            Kind::Unit if text == "%" => percentages.push(((l + a) / 2, (t + b) / 2)),
            Kind::Label => {
                if let Some(k) = PHASES.iter().position(|p| p.0.eq_ignore_ascii_case(text)) {
                    captions.push((k, (l + a) / 2, (t + b) / 2));
                }
            }
            _ => {}
        }
    }
    if tags.is_empty() || percentages.len() < 5 || !(5..=64).contains(&captions.len()) {
        return;
    }
    let mut tiles = vec![];
    let (mut left, mut top, mut right, mut bottom) = (w, h, 0, 0);
    for y in 0..h {
        let mut x = 0;
        let (mut lo, mut hi, mut amount) = (w, 0, 0);
        while x < w {
            let c = src.get_pixel(x, y).0;
            let Some(k) = phase(c) else {
                x += 1;
                continue;
            };
            let a = x;
            while x < w && src.get_pixel(x, y).0 == c {
                x += 1;
            }
            let width = x - a;
            if a >= w / 5 && x <= w - w / 6 {
                lo = lo.min(a);
                hi = hi.max(x);
                amount += width;
            }
            if !(60..=480).contains(&width) || y == 0 || src.get_pixel((a + x) / 2, y - 1).0 == c {
                continue;
            }
            let mut z = y;
            while z < h && z - y <= width && src.get_pixel((a + x) / 2, z).0 == c {
                z += 1;
            }
            let height = z - y;
            if !(width * 2 / 5..=width * 2 / 3).contains(&height) || a == 0 || x == w || z == h {
                continue;
            }
            if (y..z).all(|j| {
                src.get_pixel(a - 1, j).0 != c
                    && src.get_pixel(x, j).0 != c
                    && (a..x).all(|i| src.get_pixel(i, j).0 == c && out.get_pixel(i, j).0 == c)
            }) && (a..x).all(|i| src.get_pixel(i, y - 1).0 != c && src.get_pixel(i, z).0 != c)
            {
                if tiles.len() >= 64 {
                    return;
                }
                tiles.push((k, [a, y, width, height]));
            }
        }
        if amount >= w / 6 {
            left = left.min(lo);
            right = right.max(hi);
            top = top.min(y);
            bottom = y + 1;
        }
    }
    // Bind each key to its own level transmitter and percentage readouts.
    // A heading, a detached key or the other panel's tags cannot identify
    // the vessel. Both layouts use the measured swatch size as their scale.
    for overview in [true, false] {
        let proven = legends(&tiles, &captions, overview);
        for group in proven.as_chunks::<6>().0 {
            let [x, y, width, height] = group[0];
            let mut nearby = tags.iter().filter(|&&(cx, base)| {
                if overview {
                    (2 * width..=4 * width).contains(&x.saturating_sub(cx))
                        && base.abs_diff(y) < height
                } else {
                    (width..=3 * width).contains(&cx.saturating_sub(x))
                        && (9 * height..=16 * height).contains(&y.saturating_sub(base))
                }
            });
            let Some(&(cx, base)) = nearby.next() else {
                continue;
            };
            if nearby.next().is_some() {
                continue;
            }
            let values = group
                .iter()
                .filter(|&&[a, b, u, v]| {
                    percentages.iter().any(|&(i, j)| {
                        if overview {
                            (2 * u..=5 * u).contains(&i.saturating_sub(a))
                                && j.abs_diff(b + v / 2) < v / 2
                        } else {
                            (a..a + u).contains(&i) && (2 * v..3 * v).contains(&j.saturating_sub(b))
                        }
                    })
                })
                .count();
            if values < 5 {
                continue;
            }
            for &[a, b, u, v] in group {
                for j in b..b + v {
                    for i in a..a + u {
                        mask.put_pixel(i, j, image::Luma([255]));
                    }
                }
            }
            disc(src, out, mask, cx, base, height / 3);
            if !overview && left > group[3][0] + group[3][2] && right > left && bottom > top {
                plot(src, out, mask, [left, top, right - left, bottom - top]);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Region, Source};
    use imageproc::drawing::draw_filled_circle_mut;

    fn label(page: &mut Page, text: &str, [x, y, w, h]: Rect) {
        page.regions.push(Region {
            text: text.into(),
            kind: Kind::Label,
            rect: BoxN {
                x: x as f32 / 800.,
                y: y as f32 / 500.,
                w: w as f32 / 800.,
                h: h as f32 / 500.,
            },
            manual: false,
            remove: false,
            removal_requested: false,
            numeric_only: false,
            confidence: Some(0.995),
            uid: crate::model::new_region_id(),
            review_choice: None,
            independently_confirmed: false,
            number_bbox: None,
        });
    }

    fn profile_fixture() -> (Page, RgbImage) {
        let mut page = Page::new(0, "profiler".into(), Source::Image("profile.png".into()));
        label(&mut page, "LEVEL", [40, 10, 450, 15]);
        label(&mut page, "LT-678", [110, 50, 180, 10]);
        page.regions[1].kind = Kind::Tag;
        let mut src = RgbImage::from_pixel(800, 500, Rgb(FACE));
        draw_filled_circle_mut(&mut src, (200, 250), 105, Rgb([128; 3]));
        draw_filled_circle_mut(&mut src, (200, 250), 100, Rgb(PHASES[5].1));
        for (i, (key, c)) in PHASES.iter().enumerate() {
            let y = 90 + i as u32 * 55;
            for j in y..y + 40 {
                for x in 470..550 {
                    src.put_pixel(x, j, Rgb(*c));
                }
            }
            label(&mut page, key, [565, y + 10, 50, 20]);
            label(&mut page, "%", [695, y + 10, 20, 20]);
            page.regions.last_mut().unwrap().kind = Kind::Unit;
        }
        (page, src)
    }

    #[test]
    fn local_review_does_not_restore_a_remote_live_profile() {
        let (mut page, mut src) = profile_fixture();
        let path = std::env::temp_dir().join(format!(
            "local-profile-{}.png",
            crate::model::new_region_id()
        ));
        for x in 720..732 {
            for y in 420..425 {
                src.put_pixel(x, y, Rgb([200, 0, 200]));
            }
        }
        src.save(&path).unwrap();
        page.source = Source::Image(path.clone());
        let original = DynamicImage::ImageRgb8(src);
        let mut settings = Settings::default();
        settings.apply_preset_original();
        settings.remove_dynamic_status = true;
        let run = |page: &Page| {
            let mut native = None;
            let _ = clean_with_trace(&original, page, &settings, |stage, image| {
                if stage == "neutral-fill-v12" {
                    native = Some(image.clone());
                }
            });
            native.unwrap()
        };
        let before = run(&page);
        assert_eq!(before.get_pixel(200, 250).0, FACE);
        let mut probe = before.clone();
        let geometry = ImageGeometry::new((800, 500), (0, 0, 800, 500), 0., settings.size());
        let mut qa = crate::experion_theme::run_qa_gate(&probe, (800, 500), 0);
        review_cleanup::audit(&mut probe, &page, &[], &GrayImage::new(800, 500), &geometry)
            .report(&mut qa);
        let finding = qa
            .pixel_findings
            .iter()
            .find(|r| r.component.is_some() && r.pixels == 60)
            .unwrap();
        page.pixel_cleanups.push(crate::model::PixelCleanup {
            component: finding.component,
            keep: true,
            rect: finding.rect,
            reason: finding.reason.clone(),
            source: page.source.clone(),
            crop: page.crop,
            version: page.source.version().unwrap(),
        });
        assert_eq!(before, run(&page));
        page.pixel_cleanups[0].keep = false;
        assert_eq!(before, run(&page));
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn only_a_verified_phase_table_and_an_intact_disc_permit_clearing() {
        let (mut page, src) = profile_fixture();
        let check = |p: &Page, source: &RgbImage, guarded: bool| {
            let mut out = source.clone();
            let mut mask = GrayImage::new(800, 500);
            if guarded {
                mask.put_pixel(220, 285, image::Luma([255]));
            }
            clean(source, &mut out, &mut mask, p);
            (out, mask)
        };
        let (out, mask) = check(&page, &src, false);
        for (x, y, p) in src.enumerate_pixels() {
            if x < 400 && p.0 == PHASES[5].1 {
                assert_eq!(out.get_pixel(x, y).0, FACE)
            } else {
                assert_eq!(out.get_pixel(x, y), p)
            }
            assert_eq!(mask.get_pixel(x, y)[0] > 0, x >= 400 && p.0 != FACE);
        }
        assert_eq!(check(&page, &src, true).0, src);
        for (x, y) in [(200, 250), (301, 250), (474, 94)] {
            let mut damaged = src.clone();
            damaged.put_pixel(x, y, Rgb([0; 3]));
            assert_eq!(check(&page, &damaged, false).0, damaged);
        }
        let mut renamed = page.clone();
        renamed.regions[0].text = "MEDIÇÃO DE INTERFACE".into();
        assert_eq!(check(&renamed, &src, false), (out.clone(), mask.clone()));
        renamed.regions.remove(0);
        assert_eq!(check(&renamed, &src, false), (out, mask));
        for missing in [Kind::Tag, Kind::Unit, Kind::Label] {
            let mut incomplete = page.clone();
            incomplete.regions.retain(|r| r.kind != missing);
            let (unchanged, empty) = check(&incomplete, &src, false);
            assert_eq!(unchanged, src);
            assert!(empty.pixels().all(|p| p[0] == 0));
        }
        let mut detached = page.clone();
        detached.regions[1].rect.x += 0.4;
        assert_eq!(check(&detached, &src, false).0, src);
        page.regions.truncate(10);
        assert_eq!(check(&page, &src, false).0, src);
    }

    #[test]
    fn detached_key_labels_and_swapped_slots_fail_the_grid_proof() {
        let mut boxes = vec![];
        let mut captions = vec![];
        for k in 0..6 {
            let x = 5 + (k as u32 / 3) * 230;
            let y = 5 + (k as u32 % 3) * 150;
            boxes.push((k, [x, y, 100, 50]));
            if k != 0 {
                captions.push((k, x + 50, y + 70));
            }
        }
        assert_eq!(legends(&boxes, &captions, false).len(), 6);
        captions[0].1 += 80;
        assert!(legends(&boxes, &captions, false).is_empty());
        captions[0].1 -= 80;
        boxes[3].0 = 5;
        boxes[5].0 = 3;
        assert!(legends(&boxes, &captions, false).is_empty());
    }

    #[test]
    fn plot_preserves_separators_and_stops_on_an_unexplained_pixel_or_protection() {
        let mut src = RgbImage::from_pixel(380, 280, Rgb(FACE));
        let bounds = [10, 10, 360, 240];
        for j in 10..250 {
            src.put_pixel(9, j, Rgb([63; 3]));
            src.put_pixel(370, j, Rgb([255; 3]));
            for i in 10..370 {
                let ink = match (j - 10) % 20 {
                    18 => [255; 3],
                    19 => [63; 3],
                    _ if i < 250 => PHASES[5].1,
                    _ => FACE,
                };
                src.put_pixel(i, j, Rgb(ink));
            }
        }
        let mut mask = GrayImage::new(380, 280);
        let mut out = src.clone();
        plot(&src, &mut out, &mask, bounds);
        for (x, y, p) in src.enumerate_pixels() {
            assert_eq!(
                out.get_pixel(x, y).0,
                if p.0 == PHASES[5].1 { FACE } else { p.0 }
            );
        }
        for (i, j) in [(10, 28), (9, 125), (10, 146)] {
            let mut broken = src.clone();
            broken.put_pixel(i, j, Rgb([0; 3]));
            let mut out = broken.clone();
            plot(&broken, &mut out, &mask, bounds);
            assert_eq!(out, broken);
        }
        let mut out = src.clone();
        mask.put_pixel(80, 240, image::Luma([255]));
        plot(&src, &mut out, &mask, bounds);
        assert_eq!(out, src);
    }
}

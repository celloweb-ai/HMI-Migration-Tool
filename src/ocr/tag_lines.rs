//! Recover a tag obscured by a separate physical process trace. The old
//! spelling only schedules a bounded recheck; no letter is removed by text.
use super::*;

fn complete_tag(text: &str) -> Option<String> {
    let text = text
        .trim()
        .to_ascii_uppercase()
        .replace(char::is_whitespace, "")
        .replace(['_', '–', '—', '−'], "-");
    normalize_tag(&text).filter(|canonical| canonical == &text)
}

fn window(rgb: &RgbImage, rect: BoxN) -> Option<BoxN> {
    let (w, h) = rgb.dimensions();
    let (a, b, c, d) = rect.to_pixel_rect(w, h);
    let glyph = d - b;
    if !(16..=96).contains(&glyph)
        || c - a < glyph * 3
        || c - a > glyph * 18
        || b < glyph
        || d + glyph >= h
    {
        return None;
    }
    let gray = |x, y, tone: u8| {
        let p = rgb.get_pixel(x, y).0;
        crate::pixel_ops::px_sat(p) <= 12 && crate::pixel_ops::luma(p).abs_diff(tone) <= 3
    };
    let mut columns = Vec::new();
    for x in a..(a + glyph / 2).min(c) {
        let mut count = [0u16; 256];
        for y in b - glyph..d + glyph {
            let p = rgb.get_pixel(x, y).0;
            let l = crate::pixel_ops::luma(p);
            if crate::pixel_ops::px_sat(p) <= 12 && (55..=115).contains(&l) {
                count[l as usize] += 1;
            }
        }
        let (tone, frequency) = count.iter().enumerate().max_by_key(|(_, n)| *n)?;
        if *frequency < glyph as u16 / 2 {
            continue;
        }
        let [above, within, below] = [(b - glyph, b), (b, d), (d, d + glyph)]
            .map(|(t, b)| (t..b).filter(|&y| gray(x, y, tone as u8)).count());
        if above * 6 >= glyph as usize
            && within * 4 >= glyph as usize
            && below * 6 >= glyph as usize
        {
            columns.push(x);
        }
    }
    let left = *columns.first()?;
    let right = *columns.last()? + 1;
    if right - left > (glyph / 3).max(2) || columns.windows(2).any(|p| p[1] != p[0] + 1) {
        return None;
    }
    // Require an actual empty vertical strip before the first source letter.
    // A trace joined to a legitimate leading I/P may never choose a cut.
    let quiet = |x| {
        (b..d).all(|y| {
            let p = rgb.get_pixel(x, y).0;
            crate::pixel_ops::px_sat(p) <= 18 && crate::pixel_ops::luma(p) >= 175
        })
    };
    let gap = (glyph / 12).max(2);
    let limit = (right + glyph / 2).min(c.saturating_sub(glyph * 2));
    let cut = (right..limit).find_map(|x| ((x..x + gap).all(quiet)).then_some(x + gap))?;
    // Every excluded dark point must belong to that thin trace and its AA.
    // An earlier letter, symbol or adjacent caption vetoes the recheck.
    for y in b..d {
        for x in a..cut {
            let p = rgb.get_pixel(x, y).0;
            if crate::pixel_ops::luma(p) < 175 && (x + 2 < left || x > right + 1) {
                return None;
            }
        }
    }
    Some(BoxN {
        x: cut as f32 / w as f32,
        y: rect.y,
        w: (c - cut) as f32 / w as f32,
        h: rect.h,
    })
}

pub(super) fn verify(
    rgb: &RgbImage,
    rows: &mut [Region],
    models: &Path,
    cancel: &AtomicBool,
) -> Result<()> {
    check_cancel(cancel)?;
    let candidates = rows
        .iter()
        .enumerate()
        .filter_map(|(index, r)| {
            if r.kind != Kind::Tag
                || r.manual
                || r.review_choice.is_some()
                || r.confidence.unwrap_or_default() < 0.90
                || is_measurement_tag(&r.text)
                || is_digital_state_tag(&r.text)
                || crate::safety::is_safety(r)
            {
                return None;
            }
            Some((index, complete_tag(&r.text)?, window(rgb, r.rect)?))
        })
        .take(16)
        .collect::<Vec<_>>();
    for (index, old, area) in candidates {
        check_cancel(cancel)?;
        let Some((text, score)) = field_checks::reread(models, rgb, area, cancel)? else {
            continue;
        };
        let Some(fresh) = complete_tag(&text).filter(|tag| is_measurement_tag(tag)) else {
            continue;
        };
        if old.split_once('-').map(|(_, suffix)| suffix)
            != fresh.split_once('-').map(|(_, suffix)| suffix)
        {
            continue;
        }
        // Preserve the original source extent, including the process trace.
        // Only the twice-read identifier changes; no source pixel is painted.
        rows[index].text = fresh;
        rows[index].confidence = Some(score.min(rows[index].confidence.unwrap_or(score)));
        rows[index].independently_confirmed = true;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgb;
    fn fixture(joined: bool, letter: bool) -> (RgbImage, BoxN) {
        let mut rgb = RgbImage::from_pixel(500, 220, Rgb([192; 3]));
        for y in 15..205 {
            if letter && !(85..120).contains(&y) {
                continue;
            }
            if !letter && y % 28 >= 20 {
                continue;
            }
            for x in 51..54 {
                rgb.put_pixel(x, y, Rgb([if letter { 128 } else { 95 }; 3]));
            }
        }
        let font = ab_glyph::FontRef::try_from_slice(include_bytes!(
            "../../runtime/models/NotoSans-Regular.ttf"
        ))
        .unwrap();
        imageproc::drawing::draw_text_mut(
            &mut rgb,
            Rgb([128; 3]),
            68,
            85,
            36.,
            &font,
            "PDI-1234-01",
        );
        if joined {
            for y in 80..128 {
                for x in 54..78 {
                    rgb.put_pixel(x, y, Rgb([95; 3]));
                }
            }
        }
        (
            rgb,
            BoxN {
                x: 45. / 500.,
                y: 80. / 220.,
                w: 300. / 500.,
                h: 48. / 220.,
            },
        )
    }
    #[test]
    fn a_separate_process_trace_needs_continuation_and_an_empty_letter_gap() {
        let (rgb, rect) = fixture(false, false);
        let crop = window(&rgb, rect).expect("separate physical trace");
        let (x, y, r, b) = crop.to_pixel_rect(rgb.width(), rgb.height());
        assert!((54..68).contains(&x));
        assert_eq!(crop.y, rect.y);
        let original = rect.to_pixel_rect(rgb.width(), rgb.height());
        for yy in original.1..original.3 {
            for xx in 68..original.2 {
                if crate::pixel_ops::luma(rgb.get_pixel(xx, yy).0) < 175 {
                    assert!(xx >= x && xx < r && yy >= y && yy < b);
                }
            }
        }
        for (joined, letter) in [(true, false), (false, true)] {
            let (rgb, rect) = fixture(joined, letter);
            assert!(
                window(&rgb, rect).is_none(),
                "joined={joined}, real leading letter={letter}"
            );
        }
        let (mut rgb, rect) = fixture(false, false);
        for y in 0..80 {
            for x in 45..70 {
                rgb.put_pixel(x, y, Rgb([192; 3]));
            }
        }
        assert!(
            window(&rgb, rect).is_none(),
            "one isolated stem cannot prove a process trace"
        );
    }
    #[test]
    #[ignore = "Private native automatic inventory and verified OCR models"]
    fn private_native_tag_trace_verification() {
        let folder = std::path::PathBuf::from(std::env::var_os("HMI_TAG_REPLAY_CASE").unwrap());
        let report = std::path::PathBuf::from(std::env::var_os("HMI_TAG_REPLAY_REPORT").unwrap());
        assert!(!report.exists());
        let q: serde_json::Value =
            serde_json::from_slice(&std::fs::read(folder.join("quality.json")).unwrap()).unwrap();
        let mut rows: Vec<Region> = serde_json::from_value(q["regions"].clone()).unwrap();
        let before = rows.clone();
        let size = (
            q["source_dimensions"][0].as_u64().unwrap() as u32,
            q["source_dimensions"][1].as_u64().unwrap() as u32,
        );
        let crop: BoxN = serde_json::from_value(q["source_crop"].clone()).unwrap();
        let original = image::open(folder.join("original-crop.png"))
            .unwrap()
            .into_rgb8();
        let mut source = RgbImage::from_pixel(size.0, size.1, Rgb([192; 3]));
        let (x, y, _, _) = crop.to_pixel_rect(size.0, size.1);
        image::imageops::replace(&mut source, &original, i64::from(x), i64::from(y));
        verify(
            &source,
            &mut rows,
            &models_dir().unwrap(),
            &AtomicBool::new(false),
        )
        .unwrap();
        let mut changes = Vec::new();
        for (old, new) in before.iter().zip(&rows) {
            assert_eq!(old.uid, new.uid);
            assert_eq!(
                old.rect, new.rect,
                "A source trace lost its original protection"
            );
            if old.manual || old.review_choice.is_some() {
                assert_eq!(old, new);
            }
            if old != new {
                changes.push(serde_json::json!({"before":old,"after":new}));
            }
        }
        std::fs::write(report, serde_json::to_vec_pretty(&changes).unwrap()).unwrap();
        assert!(!changes.is_empty(), "no source-proved tag recovery");
    }
}

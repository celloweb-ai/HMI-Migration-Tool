use super::*;

fn settings() -> Settings {
    Settings {
        remove_dynamic_status: true,
        remove_colored_borders: true,
        ..Settings::default()
    }
}

fn fixture() -> Page {
    Page::new(
        0,
        "mark".into(),
        crate::model::Source::Image("unused".into()),
    )
}

#[test]
#[ignore = "Requires a private native trace with flagged color components"]
fn native_source_marks() -> anyhow::Result<()> {
    let folder = std::path::PathBuf::from(std::env::var_os("HMI_TEST_MARK_CASE").unwrap());
    let read = |name: &str| -> anyhow::Result<serde_json::Value> {
        Ok(serde_json::from_slice(&std::fs::read(folder.join(name))?)?)
    };
    let q = read("quality.json")?;
    let session = read("review-session.pivision")?;
    let mut page: Page = serde_json::from_value(session["pages"][0].clone())?;
    let [w, h]: [u32; 2] = serde_json::from_value(q["geometry"]["source_size"].clone())?;
    let [x0, y0, cw, ch]: [u32; 4] = serde_json::from_value(q["geometry"]["crop"].clone())?;
    page.crop = BoxN {
        x: x0 as f32 / w as f32,
        y: y0 as f32 / h as f32,
        w: cw as f32 / w as f32,
        h: ch as f32 / h as f32,
    };
    let src = image::open(folder.join("stage-captured-audit.png"))?.to_rgb8();
    let before = image::open(folder.join("stage-neutral-fill-v12.png"))?.to_rgb8();
    let mut after = before.clone();
    let guard = GrayImage::new(cw, ch);
    apply(&src, &mut after, &guard, &page, &settings());
    let mut total = 0;
    let mut failed = 0;
    for f in q["qa_gate"]["pixel_findings"].as_array().unwrap() {
        if f["component"].is_null() {
            continue;
        }
        let rect: BoxN = serde_json::from_value(f["rect"].clone())?;
        let (a, b, c, d) = rect.local(page.crop).to_pixel_rect(cw, ch);
        let mut left = 0;
        for y in b..d {
            for x in a..c {
                let [r, g, b] = after.get_pixel(x, y).0;
                left += usize::from(
                    crate::cv::is_red([r, g, b])
                        || g.saturating_add(55) < r.min(b) && r.min(b) > 135
                        || r > 160 && g > 130 && b < 95
                        || g > 100 && b > 100 && r < 90 && g > r.saturating_add(25),
                );
            }
        }
        println!("({a},{b}) {} -> {left}", f["pixels"]);
        failed += left;
        total += 1;
    }
    assert!(total > 0);
    assert_eq!(failed, 0);
    let changed = before
        .pixels()
        .zip(after.pixels())
        .filter(|(a, b)| a != b)
        .count();
    println!("{total} flagged areas inspected, {changed} source samples normalized");
    assert!(changed > 0);
    Ok(())
}

#[test]
fn uniform_strokes_and_unproven_badges_survive() {
    let mut src = RgbImage::from_pixel(256, 128, Rgb([192; 3]));
    for x in 10..210 {
        for y in 10..14 {
            src.put_pixel(x, y, Rgb([255, 0, 0]));
        }
    }
    for x in 60..100 {
        for y in 60..100 {
            src.put_pixel(x, y, Rgb([255, 0, 255]));
        }
    }
    let mut out = src.clone();
    apply(
        &src,
        &mut out,
        &GrayImage::new(256, 128),
        &fixture(),
        &settings(),
    );
    assert_eq!(out, src);
}

#[test]
fn hook_requires_the_dot_and_restores_the_rail_without_crossing_a_mask() {
    let mut clean = RgbImage::from_pixel(100, 100, Rgb([210; 3]));
    for y in 0..100 {
        for x in 35..38 {
            clean.put_pixel(x, y, Rgb([0; 3]));
        }
    }
    let mut src = clean.clone();
    for (x, y, w, h) in [
        (22, 10, 26, 7),
        (15, 16, 11, 11),
        (45, 15, 10, 16),
        (34, 29, 17, 8),
        (30, 35, 11, 15),
    ] {
        for j in y..y + h {
            for i in x..x + w {
                src.put_pixel(i, j, Rgb([255, 0, 255]));
            }
        }
    }
    let mut mask = GrayImage::new(100, 100);
    let mut out = src.clone();
    apply(&src, &mut out, &mask, &fixture(), &settings());
    assert_eq!(out, src);
    for y in 56..66 {
        for x in 30..40 {
            src.put_pixel(x, y, Rgb([255, 0, 255]));
        }
    }
    out = src.clone();
    mask.put_pixel(38, 58, image::Luma([255]));
    apply(&src, &mut out, &mask, &fixture(), &settings());
    clean.put_pixel(38, 58, Rgb([255, 0, 255]));
    assert_eq!(out, clean);
    apply(&src, &mut out, &mask, &fixture(), &settings());
    assert_eq!(out, clean);
}

#[test]
fn dashes_restore_the_paper_but_never_overwrite_dark_stems_or_protected_ink() {
    let mut src = RgbImage::from_pixel(160, 60, Rgb([221; 3]));
    for j in 20..24 {
        for i in 10..138 {
            let c = match (i - 10) % 32 {
                0..=2 => [228, 122, 45],
                3..=27 => [255, 0, 0],
                _ => [255, 86, 157],
            };
            src.put_pixel(i, j, Rgb(c));
        }
    }
    for j in 0..60 {
        for i in 50..53 {
            src.put_pixel(i, j, Rgb([105; 3]));
        }
    }
    let mut mask = GrayImage::new(160, 60);
    mask.put_pixel(20, 21, image::Luma([255]));
    let mut out = src.clone();
    apply(&src, &mut out, &mask, &fixture(), &settings());
    for (i, j, p) in out.enumerate_pixels() {
        assert_eq!(
            p.0,
            if (50..53).contains(&i) {
                [105; 3]
            } else if (i, j) == (20, 21) {
                [255, 0, 0]
            } else {
                [221; 3]
            }
        );
    }
}

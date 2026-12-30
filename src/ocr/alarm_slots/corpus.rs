//! Explicit private-corpus regression. Sources and annotations stay outside Git.
use super::*;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

fn diagnostic(src: &RgbImage, rows: &[Region], i: usize) -> serde_json::Value {
    let token = &rows[i];
    let (w, h) = src.dimensions();
    let (x, y, r, d) = token.rect.to_pixel_rect(w, h);
    let g = d - y;
    let cy = (y + d) / 2;
    let nearby = |p: &Region| {
        let (l, t, r, b) = p.rect.to_pixel_rect(w, h);
        (l, t, r, b, (t + b) / 2)
    };
    let trusted = |p: &Region| {
        !p.manual
            && p.review_choice != Some(ReviewChoice::Pending)
            && p.confidence.unwrap_or_default() >= 0.82
    };
    let tags: Vec<_> = rows
        .iter()
        .filter(|p| {
            let (_, _, end, b, _) = nearby(p);
            trusted(p)
                && p.kind == Kind::Tag
                && measuring_point(&p.text)
                && end + 2 * g >= x
                && end <= x + g / 2
                && b < y
                && b + 3 * g > y
        })
        .collect();
    let units: Vec<_> = rows
        .iter()
        .filter(|p| {
            let (l, _, end, _, m) = nearby(p);
            p.kind == Kind::Unit
                && trusted(p)
                && m.abs_diff(cy) < g
                && end + g < x
                && l + 12 * g > x
        })
        .collect();
    let mut value_count = 0;
    let mut edge = None;
    let mut glyph = None;
    if let [u] = units.as_slice() {
        let (ux, _, ur, _, um) = nearby(u);
        value_count = rows
            .iter()
            .filter(|v| {
                let (l, _, end, _, m) = nearby(v);
                !v.manual
                    && v.independently_confirmed
                    && m.abs_diff(um) < g / 2
                    && ((v.authorized_for_removal() && end <= ux + g / 3 && end + g > ux)
                        || (v.kind == Kind::Status
                            && v.remove
                            && matches!(v.text.as_str(), "M" | "M*")
                            && l > ur
                            && end < x))
            })
            .count();
        if x >= 2 * g + 6 {
            edge = (x - g * 2..x).rev().find(|&a| {
                let mut gaps = 0;
                (um.saturating_sub(g / 3)..um + g / 3).all(|j| {
                    let p = src.get_pixel(a, j).0;
                    if matches!(p, [150, 150, 150] | [133, 133, 133] | [153, 153, 153]) {
                        true
                    } else {
                        gaps += 1;
                        gaps <= (g / 6).clamp(2, 8)
                            && matches!(p, [95, 95, 95] | [96, 96, 96] | [105, 105, 105])
                            && (a - 2..=a + 2).all(|i| src.get_pixel(i, j).0 == p)
                    }
                }) && src.get_pixel(a - 6, um).0 == [221; 3]
            });
        }
        glyph = edge.and_then(|e| typed_glyphs(src, (x, y, r, d), e, &token.text));
    }
    serde_json::json!({"uid":token.uid,"box":[x,y,r,d],"g":g,"tags":tags,"units":units,"value_count":value_count,"edge":edge,"glyph":glyph,"typed_field":typed_field(src,rows,i)})
}

#[test]
#[ignore = "Requires HMI_TEST_ALARM_CASES and HMI_TEST_ALARM_REFERENCES"]
fn external_active_alarm_annotations_and_preserved_regions() {
    let cases =
        PathBuf::from(std::env::var_os("HMI_TEST_ALARM_CASES").expect("Private inspection cases"));
    let references = PathBuf::from(
        std::env::var_os("HMI_TEST_ALARM_REFERENCES").expect("Private alarm references"),
    );
    let report =
        PathBuf::from(std::env::var_os("HMI_TEST_ALARM_REPORT").expect("New private report path"));
    assert!(!report.exists(), "Keep previous evidence");
    let mut results = Vec::new();
    let mut matched = 0;
    let mut required = 0;
    let mut changed_kept = 0;
    let mut reference_paths: Vec<_> = std::fs::read_dir(references)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .collect();
    reference_paths.sort();
    for reference in reference_paths {
        if reference.extension().is_none_or(|e| e != "json") {
            continue;
        }
        let key = reference.file_stem().unwrap().to_string_lossy();
        let folder = cases.join(key.as_ref());
        if !folder.join("quality.json").is_file() {
            continue;
        }
        let image = image::open(folder.join("original-crop.png"))
            .unwrap()
            .to_rgb8();
        let saved: serde_json::Value =
            serde_json::from_slice(&std::fs::read(folder.join("review-session.pivision")).unwrap())
                .unwrap();
        let page: Page = serde_json::from_value(saved["pages"][0].clone()).unwrap();
        let mut rows = page.regions;
        for r in &mut rows {
            r.rect = r.rect.local(page.crop);
            r.number_bbox = r.number_bbox.map(|b| b.local(page.crop));
        }
        let preserved: Vec<_> = rows
            .iter()
            .filter(|r| r.kind != Kind::Alarm || r.manual)
            .cloned()
            .collect();
        let mut kept = rows.clone();
        for r in &mut kept {
            if r.kind == Kind::Alarm {
                r.choose(ReviewChoice::Keep);
            }
        }
        let kept_before = kept.clone();
        apply(&image, &mut kept);
        changed_kept += usize::from(
            kept_before
                .iter()
                .filter(|r| r.manual)
                .any(|r| !kept.contains(r)),
        );
        apply(&image, &mut rows);
        for expected in &preserved {
            assert!(
                rows.iter().any(|r| r == expected)
                    || rows.iter().any(|r| crate::safety::proven_active_alarm(r)
                        && weak_glyph_shadow(&image, expected, r.rect)),
                "Preserved region changed in {key}: {}",
                expected.text
            );
        }
        let spec: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&reference).unwrap()).unwrap();
        assert_eq!(
            spec["dimensions"],
            serde_json::json!([image.width(), image.height()])
        );
        assert_eq!(
            spec["crop_rgb_sha256"],
            format!("{:x}", Sha256::digest(image.as_raw()))
        );
        for e in spec["elements"].as_array().unwrap() {
            let [l, t, r, b] = e["box_px"]
                .as_array()
                .unwrap()
                .iter()
                .map(|v| v.as_u64().unwrap() as f32)
                .collect::<Vec<_>>()
                .try_into()
                .unwrap();
            let area = BoxN {
                x: l / image.width() as f32,
                y: t / image.height() as f32,
                w: (r - l) / image.width() as f32,
                h: (b - t) / image.height() as f32,
            };
            let text = e["text"].as_str().unwrap();
            let found = rows
                .iter()
                .filter(|r| {
                    crate::safety::proven_active_alarm(r)
                        && r.text == text
                        && r.rect.iou(area) >= 0.25
                })
                .count()
                == 1;
            required += 1;
            matched += usize::from(found);
            let diagnostics: Vec<_> = rows
                .iter()
                .enumerate()
                .filter(|(_, r)| r.kind == Kind::Alarm && r.text == text && r.rect.iou(area) > 0.)
                .map(|(i, _)| diagnostic(&image, &rows, i))
                .collect();
            results.push(serde_json::json!({"case":key,"id":e["id"],"text":text,"matched":found,"overlapping":rows.iter().filter(|r|r.rect.iou(area)>0.).collect::<Vec<_>>(),"diagnostics":diagnostics}));
        }
    }
    if let Some(parent) = report.parent().filter(|p| *p != Path::new("")) {
        std::fs::create_dir_all(parent).unwrap();
    }
    std::fs::write(report, serde_json::to_vec_pretty(&serde_json::json!({"required":required,"matched":matched,"manual_keep_changed_cases":changed_kept,"results":results})).unwrap()).unwrap();
    assert!(required >= 60, "Use the complete regression selection");
    assert_eq!(changed_kept, 0, "Explicit Keep changed");
    assert_eq!(matched, required, "See private alarm report");
}

#[test]
#[ignore = "Requires HMI_TEST_ALARM_IMAGE, HMI_TEST_ALARM_REPORT and local OCR assets"]
fn real_alarm_ocr_cold_and_warm_are_semantically_and_pixel_identical() {
    let input =
        PathBuf::from(std::env::var_os("HMI_TEST_ALARM_IMAGE").expect("Private readout fixture"));
    let report =
        PathBuf::from(std::env::var_os("HMI_TEST_ALARM_REPORT").expect("New private report path"));
    assert!(!report.exists());
    let cache =
        PathBuf::from(std::env::var_os("HMI_MIGRATION_CACHE_DIR").expect("New private cache"));
    assert!(
        !cache.exists(),
        "Start from a new cache; never alter earlier evidence"
    );
    let image = image::open(&input).unwrap();
    let cancel = AtomicBool::new(false);
    super::super::clear_memory_cache();
    let (cold, _) = super::super::recognize_with_pdf(&image, vec![], &cancel).unwrap();
    let cold_timing = super::super::last_timing_report().unwrap();
    let (warm, _) = super::super::recognize_with_pdf(&image, vec![], &cancel).unwrap();
    let warm_timing = super::super::last_timing_report().unwrap();
    let canonical = |rows: &[Region]| {
        let mut values: Vec<_> = rows
            .iter()
            .map(|r| {
                let mut value = serde_json::to_value(r).unwrap();
                value.as_object_mut().unwrap().remove("uid");
                value.to_string()
            })
            .collect();
        values.sort();
        values
    };
    let cold_active = cold
        .iter()
        .filter(|r| crate::safety::proven_active_alarm(r))
        .count();
    let settings = crate::model::Settings {
        trim_system_chrome: false,
        deskew: false,
        ..Default::default()
    };
    let render = |rows: Vec<Region>| {
        let mut page = Page::new(
            0,
            "readout fixture".into(),
            crate::model::Source::Image(input.clone()),
        );
        page.regions = rows;
        processing::render_final(&image, &page, &settings)
    };
    let a = render(cold.clone());
    let b = render(warm.clone());
    let result = serde_json::json!({
        "cold_cache_hit":cold_timing.cache_hit,"warm_cache_hit":warm_timing.cache_hit,
        "cold_active_alarms":cold_active,"warm_active_alarms":warm.iter().filter(|r|crate::safety::proven_active_alarm(r)).count(),
        "semantic_match":canonical(&cold)==canonical(&warm),"pixel_match":a.image==b.image,
        "cold_ocr_ms":cold_timing.elapsed_ms,"warm_ocr_ms":warm_timing.elapsed_ms,
        "png_rgb_sha256":format!("{:x}",Sha256::digest(a.image.as_raw())),
        "cold_qa":a.qa,"warm_qa":b.qa,
    });
    if let Some(parent) = report.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    std::fs::write(report, serde_json::to_vec_pretty(&result).unwrap()).unwrap();
    assert!(!cold_timing.cache_hit && warm_timing.cache_hit);
    assert!(cold_active > 0, "Fixture must exercise a proven alarm");
    assert_eq!(canonical(&cold), canonical(&warm));
    assert_eq!(a.image, b.image);
}

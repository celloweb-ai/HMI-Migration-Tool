//! Native private-corpus proof; inputs are supplied explicitly outside Git.
use super::*;
use sha2::{Digest, Sha256};

#[test]
#[ignore = "Requires the private source crop and its previous inspection"]
fn native_inverse_source_reconciles_the_old_ink_without_touching_source_pixels() {
    let root = PathBuf::from(std::env::var_os("HMI_TEST_INVERSE_CASE").unwrap());
    let output = PathBuf::from(std::env::var_os("HMI_TEST_INVERSE_OUTPUT").unwrap());
    assert!(!output.exists());
    let load = |name: &str| -> serde_json::Value {
        serde_json::from_slice(&std::fs::read(root.join(name)).unwrap()).unwrap()
    };
    let session = load("review-session.pivision");
    let qa = load("quality.json");
    let page = &session["pages"][0];
    let crop: BoxN = serde_json::from_value(page["crop"].clone()).unwrap();
    let mut rows: Vec<Region> = serde_json::from_value(page["regions"].clone()).unwrap();
    for r in &mut rows {
        r.rect = r.rect.local(crop);
        r.number_bbox = r.number_bbox.map(|a| a.local(crop));
    }
    let before = rows.clone();
    let rgb = image::open(root.join("original-crop.png"))
        .unwrap()
        .to_rgb8();
    let digest = Sha256::digest(rgb.as_raw());
    let models = super::super::models_dir().unwrap();
    sealed_units::apply(&rgb, &mut rows, &models, &AtomicBool::new(false)).unwrap();
    assert_eq!(Sha256::digest(rgb.as_raw()), digest);
    for old in before.iter().filter(|r| r.kind == Kind::Unit) {
        let unit = rows.iter().find(|r| r.uid == old.uid).unwrap();
        assert_eq!(old.text, unit.text);
        assert_eq!(old.review_choice, unit.review_choice);
        assert_eq!(old.remove, unit.remove);
        if old.manual {
            assert_eq!(old, unit);
        }
    }
    let mut matches = Vec::new();
    for finding in qa["qa_gate"]["pixel_findings"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|f| f["reason"] == "tinta residual em campo invertido")
    {
        let area: BoxN = serde_json::from_value(finding["rect"].clone()).unwrap();
        let local = area.local(crop);
        let covered = rows.iter().any(|r| {
            if r.kind != Kind::Value
                || !r.authorized_for_removal()
                || !r.independently_confirmed
                || !local.contains_center(r.rect)
            {
                return false;
            }
            let rect = r.effective_numeric_rect();
            let Some((l, t, u, d)) = sealed_bounds(&rgb, rect) else {
                return false;
            };
            let (x, y, a, b) = rect.to_pixel_rect(rgb.width(), rgb.height());
            rows.iter().any(|other| {
                let (i, j, k, m) = other.rect.to_pixel_rect(rgb.width(), rgb.height());
                other.kind == Kind::Unit
                    && other.independently_confirmed
                    && !other.remove
                    && i >= u
                    && i - u < d - t
                    && j >= t
                    && m <= d
                    && k > i
            }) && (t..d).all(|j| {
                (l..u).all(|i| {
                    crate::pixel_ops::luma(rgb.get_pixel(i, j).0) <= 12
                        || (x <= i && i < a && y <= j && j < b)
                })
            })
        });
        matches.push(serde_json::json!({"area":area,"covered":covered}));
    }
    let report = serde_json::json!({"original":root,"source_sha256":format!("{digest:x}"),
        "previous_findings":matches,"after":rows,"before":before});
    std::fs::write(output, serde_json::to_vec_pretty(&report).unwrap()).unwrap();
    assert!(
        !matches.is_empty() && matches.iter().all(|m| m["covered"] == true),
        "{matches:?}"
    );
}

#[test]
#[ignore = "Requires a private inverse-field fixture and a fresh cache"]
fn native_inverse_fields_are_identical_with_cold_and_warm_recognition() {
    let input = PathBuf::from(std::env::var_os("HMI_TEST_INVERSE_IMAGE").unwrap());
    let output = PathBuf::from(std::env::var_os("HMI_TEST_INVERSE_OUTPUT").unwrap());
    let cache = PathBuf::from(std::env::var_os("HMI_MIGRATION_CACHE_DIR").unwrap());
    assert!(
        !output.exists() && !cache.exists(),
        "Preserve earlier evidence"
    );
    std::fs::create_dir_all(&output).unwrap();
    let image = image::open(&input).unwrap();
    let rgb = image.to_rgb8();
    let cancel = AtomicBool::new(false);
    super::super::clear_memory_cache();
    let (cold, _) = super::super::recognize_with_pdf(&image, vec![], &cancel).unwrap();
    let cold_time = super::super::last_timing_report().unwrap();
    let (warm, _) = super::super::recognize_with_pdf(&image, vec![], &cancel).unwrap();
    let warm_time = super::super::last_timing_report().unwrap();
    let canonical = |regions: &[Region]| {
        let mut result: Vec<_> = regions
            .iter()
            .map(|r| {
                let mut value = serde_json::to_value(r).unwrap();
                value.as_object_mut().unwrap().remove("uid");
                value.to_string()
            })
            .collect();
        result.sort();
        result
    };
    let render = |regions: &[Region]| {
        let mut page = Page::new(
            0,
            "inverse fixture".into(),
            crate::model::Source::Image(input.clone()),
        );
        page.regions = regions.to_vec();
        processing::render_final(
            &image,
            &page,
            &crate::model::Settings {
                trim_system_chrome: false,
                deskew: false,
                ..Default::default()
            },
        )
    };
    let a = render(&cold);
    let b = render(&warm);
    a.image.save(output.join("cold-normalized.png")).unwrap();
    b.image.save(output.join("warm-normalized.png")).unwrap();
    std::fs::write(
        output.join("cold-regions.json"),
        serde_json::to_vec_pretty(&cold).unwrap(),
    )
    .unwrap();
    std::fs::write(
        output.join("warm-regions.json"),
        serde_json::to_vec_pretty(&warm).unwrap(),
    )
    .unwrap();
    let models = super::super::models_dir().unwrap();
    let raw = paddle::page(&models, &rgb, &[], &cancel).unwrap();
    let source_plan = Plan::from_detections(&rgb, &raw);
    let result = serde_json::json!({
        "input":input,"source_rgb_sha256":format!("{:x}",Sha256::digest(rgb.as_raw())),
        "source_inverse_fields":source_plan.fields.len(),"source_inverse_limited":source_plan.limited,
        "cold_cache_hit":cold_time.cache_hit,"warm_cache_hit":warm_time.cache_hit,
        "cold_ocr_ms":cold_time.elapsed_ms,"warm_ocr_ms":warm_time.elapsed_ms,
        "semantic_match":canonical(&cold)==canonical(&warm),"pixel_match":a.image==b.image,
        "cold_qa":a.qa,"warm_qa":b.qa,
        "raw_detections":raw.iter().map(|d| serde_json::json!({"text":d.text,"rect":d.rect,"confidence":d.confidence})).collect::<Vec<_>>()
    });
    std::fs::write(
        output.join("report.json"),
        serde_json::to_vec_pretty(&result).unwrap(),
    )
    .unwrap();
    assert!(!cold_time.cache_hit && warm_time.cache_hit);
    assert_eq!(
        canonical(&cold),
        canonical(&warm),
        "See native private report"
    );
    assert_eq!(a.image, b.image, "See native private report");
}

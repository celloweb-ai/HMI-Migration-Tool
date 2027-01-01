//! Opt-in local evidence from the current app, including its embedded model.
//! Source documents, OCR inventories and images stay in the supplied private root.
use super::*;
use anyhow::{Context, Result};
use std::{fs, path::PathBuf, sync::Arc, time::Instant};

#[test]
#[ignore = "requires private annotated canvases and local OCR assets"]
fn export_model_comparison_baseline() -> Result<()> {
    let root = PathBuf::from(
        std::env::var_os("HMI_MODEL_BENCHMARK_ROOT").context("Set HMI_MODEL_BENCHMARK_ROOT")?,
    );
    let manifest: serde_json::Value =
        serde_json::from_slice(&fs::read(root.join("manifest.json"))?)?;
    let output = root.join("app-baseline");
    fs::create_dir_all(&output)?;
    for sample in manifest["samples"].as_array().context("samples array")? {
        if sample["split"] == "train" {
            continue;
        }
        let sid = sample["id"].as_str().context("sample id")?;
        let destination = output.join(sid);
        // Resume completed immutable-source diagnostics without repeating OCR.
        if destination.join("complete.json").is_file() {
            let cached: serde_json::Value =
                serde_json::from_slice(&fs::read(destination.join("complete.json"))?)?;
            anyhow::ensure!(cached["render_source_sha256"] == env!("HMI_RENDER_SOURCE_SHA256") && cached["pipeline"] == crate::versions::RENDER_PIPELINE && cached["rgb_sha256"] == sample["rgb_sha256"] && cached["version"]==env!("CARGO_PKG_VERSION") && cached["model_identity"]==serde_json::json!(crate::neutral_fill::identity()),
                "Baseline from another render version: use a new dataset directory; immutable prior evidence was preserved");
            continue;
        }
        fs::create_dir_all(&destination)?;
        let source = root.join(sample["image"].as_str().context("image path")?);
        let original = Arc::new(image::open(&source)?);
        let mut page = Page::new(0, sid.into(), crate::model::Source::Image(source));
        page.selected = true;
        // Extracted canvases are the confirmed input. Station handling still
        // uses exactly the same prepare_canvas path as product preview/export.
        page.set_crop(BoxN::default());
        let settings = Settings::default();
        let started = Instant::now();
        let preview = crate::worker::render_preview(&page, original.clone(), &settings, false)?;
        let page = preview.analyzed_page.unwrap_or_else(|| Box::new(page));
        anyhow::ensure!(page.analyzed, "OCR failed for {sid}");
        let (prepared, geometry, _) = prepare_canvas(&original, &page, &settings);
        let cleaned = clean_with_geometry_impl(
            &original,
            &operational_page(&original, &page),
            &settings.operational(),
            None,
            true,
        );
        anyhow::ensure!(
            geometry.rotation == 0.,
            "Rotated native annotation projection is not implemented"
        );
        anyhow::ensure!(
            prepared.dimensions() == cleaned.image.dimensions(),
            "Native geometry mismatch"
        );
        let (x, y, w, h) = geometry.crop;
        original
            .crop_imm(x, y, w, h)
            .to_rgb8()
            .save(destination.join("prepared.png"))?;
        cleaned.image.save(destination.join("current-native.png"))?;
        if let Some(mask) = cleaned.protected_mask {
            mask.save(destination.join("protected.png"))?;
        }
        if let Some(image) = preview.normalized {
            image.save(destination.join("current-final.png"))?;
        }
        fs::write(
            destination.join("complete.json"),
            serde_json::to_vec_pretty(&serde_json::json!({
                "sample": sid, "rgb_sha256": sample["rgb_sha256"],
                "pipeline": crate::versions::RENDER_PIPELINE, "version": env!("CARGO_PKG_VERSION"),
                "model_identity":crate::neutral_fill::identity(),
                "render_source_sha256":env!("HMI_RENDER_SOURCE_SHA256"),
                "geometry": geometry, "regions": page.regions, "settings": settings,
                "qa": preview.qa_gate, "ocr_timing": crate::ocr::last_timing_report(),
                "seconds": started.elapsed().as_secs_f64(),
            }))?,
        )?;
        eprintln!(
            "model comparison baseline {sid}: {:.1}s",
            started.elapsed().as_secs_f64()
        );
    }
    Ok(())
}

#[test]
#[ignore = "requires completed private model comparison outputs"]
fn fit_model_comparison_candidates() -> Result<()> {
    let root = PathBuf::from(
        std::env::var_os("HMI_MODEL_BENCHMARK_ROOT").context("Set HMI_MODEL_BENCHMARK_ROOT")?,
    );
    let run =
        PathBuf::from(std::env::var_os("HMI_MODEL_RUN_ROOT").context("Set HMI_MODEL_RUN_ROOT")?);
    use sha2::{Digest, Sha256};
    let mut reports = Vec::new();
    let digest = |path: &std::path::Path| -> Result<String> {
        Ok(format!("{:x}", Sha256::digest(fs::read(path)?)))
    };
    let controller_sha256 = format!("{:x}", Sha256::digest(include_bytes!("model_benchmark.rs")));
    for split in ["validation", "test"] {
        let comparison = run.join(format!("comparison-{split}"));
        if !comparison.join("summary.json").is_file() {
            continue;
        }
        for entry in fs::read_dir(&comparison)? {
            let directory = entry?.path();
            if !directory.is_dir() || !directory.join("candidate-native.png").is_file() {
                continue;
            }
            let sid = directory.file_name().context("sample id")?;
            let baseline = root.join("app-baseline").join(sid);
            let complete: serde_json::Value =
                serde_json::from_slice(&fs::read(baseline.join("complete.json"))?)?;
            let settings: Settings = serde_json::from_value(complete["settings"].clone())?;
            let settings = settings.operational();
            let before = image::open(baseline.join("current-native.png"))?.to_rgb8();
            let after = image::open(directory.join("candidate-native.png"))?.to_rgb8();
            anyhow::ensure!(
                before.dimensions() == after.dimensions(),
                "Candidate changed native dimensions"
            );
            let mask_path = baseline.join("protected.png");
            let mask = mask_path
                .is_file()
                .then(|| image::open(mask_path).map(|i| i.to_luma8()))
                .transpose()?;
            let bg = settings.background.unwrap_or_else(|| dominant(&before));
            let (reference, _) = filters::fit_with_protection(
                &before,
                settings.size(),
                bg,
                &settings,
                mask.as_ref(),
            );
            let expected = image::open(baseline.join("current-final.png"))?.to_rgb8();
            anyhow::ensure!(
                reference == expected,
                "Benchmark final path differs from the app preview"
            );
            let (candidate, report) =
                filters::fit_with_protection(&after, settings.size(), bg, &settings, mask.as_ref());
            let protected_changes = report.protected_final_mask.as_ref().map_or(0, |mask| {
                reference
                    .pixels()
                    .zip(candidate.pixels())
                    .zip(mask.pixels())
                    .filter(|((a, b), keep)| keep[0] > 0 && a != b)
                    .count()
            });
            candidate.save(directory.join("candidate-final.png"))?;
            reports.push(serde_json::json!({
                "sample": sid.to_string_lossy(), "split": split,
                "baseline_preview_pixel_exact": true,
                "model_sha256": digest(&run.join("canvas_fill_candidate.onnx"))?,
                "comparison_summary_sha256": digest(&comparison.join("summary.json"))?,
                "controller_sha256": controller_sha256,
                "render_source_sha256": env!("HMI_RENDER_SOURCE_SHA256"),
                "candidate_native_sha256": digest(&directory.join("candidate-native.png"))?,
                "candidate_final_sha256": digest(&directory.join("candidate-final.png"))?,
                "baseline_final_sha256": digest(&baseline.join("current-final.png"))?,
                "baseline_complete_sha256": digest(&baseline.join("complete.json"))?,
                "final_dimensions": candidate.dimensions(),
                "protected_final_pixels": report.protected_pixels_checked,
                "extra_protected_final_changes": protected_changes,
            }));
        }
    }
    anyhow::ensure!(!reports.is_empty(), "No completed comparisons");
    fs::write(
        run.join("final-render-parity.json"),
        serde_json::to_vec_pretty(&reports)?,
    )?;
    Ok(())
}
